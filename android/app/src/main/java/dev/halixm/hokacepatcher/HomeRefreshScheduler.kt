package dev.halixm.hokacepatcher

/**
 * Single-flight background refresh coalescer: keeps disk and IPC state reads off the UI thread while ensuring
 * a refresh requested during an in-flight read runs one follow-up pass instead of piling up or being dropped.
 */
class HomeRefreshScheduler<T>(
    private val execute: (() -> Unit) -> Unit,
    private val postUi: (() -> Unit) -> Unit,
    private val load: () -> T,
    private val apply: (T) -> Unit,
    private val cancelled: () -> Boolean = { false },
) {
    private var running = false
    private var rerun = false

    @Synchronized
    fun request() {
        if (cancelled()) return
        if (running) {
            rerun = true
            return
        }
        running = true
        submit()
    }

    private fun submit() {
        try {
            execute {
                val result = if (cancelled()) null else runCatching { load() }.getOrNull()
                val shouldRerun = synchronized(this) {
                    if (rerun && !cancelled()) {
                        rerun = false
                        true
                    } else {
                        running = false
                        false
                    }
                }
                if (result != null && !cancelled()) {
                    postUi {
                        if (!cancelled()) apply(result)
                    }
                }
                if (shouldRerun) submit()
            }
        } catch (error: RuntimeException) {
            synchronized(this) {
                running = false
                rerun = false
            }
            if (!cancelled()) throw error
        }
    }
}
