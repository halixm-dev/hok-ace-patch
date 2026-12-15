package dev.halixm.hokacepatcher

import android.content.Context
import android.os.ParcelFileDescriptor
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

/**
 * JNI bridge between `libhokace_bridge.so` (Rust) and Kotlin's worker/service layer (trap T10).
 *
 * Initializes `ndk-context` with the application [Context] and `JavaVM` when the native library is loaded,
 * holds the active [WorkerDeviceConnection] + [IPrivilegedDeviceService] handle for Rust to call directly
 * over JNI (without round-tripping through Dart), and forwards `onTimeout` / cancel signals to Rust.
 */
object RustWorkerBridge {
    private val contextRef = AtomicReference<Context?>(null)
    private val connectionRef = AtomicReference<WorkerDeviceConnection?>(null)
    private val serviceRef = AtomicReference<IPrivilegedDeviceService?>(null)
    private val nativeLoaded = AtomicBoolean(false)

    @Volatile
    private var timeoutListener: (() -> Unit)? = null

    @Volatile
    private var cancelListener: (() -> Unit)? = null

    @Volatile
    private var lostListener: (() -> Unit)? = null

    /** Remember [context] and initialize Rust `ndk-context` if `libhokace_bridge.so` is available. */
    @JvmStatic
    fun init(context: Context): Boolean {
        val appContext = context.applicationContext
        contextRef.set(appContext)
        DiagnosticTrace.init(appContext)
        return ensureNativeContext(appContext)
    }

    @JvmStatic
    fun applicationContext(): Context? = contextRef.get()

    @JvmStatic
    fun setEventListeners(
        onTimeout: (() -> Unit)? = null,
        onCancel: (() -> Unit)? = null,
        onWorkerLost: (() -> Unit)? = null,
    ) {
        timeoutListener = onTimeout
        cancelListener = onCancel
        lostListener = onWorkerLost
    }

    /** Called by Rust or Kotlin to ensure `ndk-context` has been initialized with the application Context. */
    @JvmStatic
    fun ensureNativeContext(context: Context? = contextRef.get()): Boolean {
        val target = context?.applicationContext ?: return false
        if (!nativeLoaded.get()) {
            runCatching { System.loadLibrary("hokace_bridge") }.onSuccess {
                nativeLoaded.set(true)
            }
        }
        return runCatching {
            nativeInitContext(target)
            true
        }.getOrDefault(false)
    }

    /** Open and await the privileged worker for [providerKey] (`shizuku`, `wireless`, `root`). */
    @JvmStatic
    fun openWorker(providerKey: String): Boolean {
        val context = checkNotNull(contextRef.get()) { "RustWorkerBridge.init(context) not called" }
        closeWorker()
        val provider = ShellProvider.entries.firstOrNull { it.key == providerKey }
            ?: error("Unknown shell provider: $providerKey")
        val conn = WorkerDeviceConnection.open(context, provider) {
            serviceRef.set(null)
            runCatching { nativeOnWorkerLost() }
            lostListener?.invoke()
        }
        connectionRef.set(conn)
        return try {
            val svc = conn.await()
            serviceRef.set(svc)
            true
        } catch (error: Throwable) {
            closeWorker()
            throw error
        }
    }

    @JvmStatic
    fun closeWorker() {
        serviceRef.set(null)
        connectionRef.getAndSet(null)?.let { runCatching { it.close() } }
    }

    @JvmStatic
    fun isWorkerConnected(): Boolean = serviceRef.get()?.asBinder()?.isBinderAlive == true

    @JvmStatic
    fun getService(): IPrivilegedDeviceService? = serviceRef.get()

    @JvmStatic
    fun diagnostics(): String = checkService().diagnostics()

    @JvmStatic
    fun gameApkInfo(): String = checkService().gameApkInfo()

    @JvmStatic
    fun forceStopGame() = checkService().forceStopGame()

    @JvmStatic
    fun estimateGameSnapshot(): String = checkService().estimateGameSnapshot()

    @JvmStatic
    fun clearGameWatchdog() = checkService().clearGameWatchdog()

    @JvmStatic
    fun clearSessionTemp(session: String, relative: String) = checkService().clearSessionTemp(session, relative)

    @JvmStatic
    fun restoreWatchdogDirectory(relative: String) = checkService().restoreWatchdogDirectory(relative)

    @JvmStatic
    fun deleteGameFile(session: String, relative: String, sha256: String) =
        checkService().deleteGameFile(session, relative, sha256)

    @JvmStatic
    fun releaseReplacedGameApks(): String = checkService().releaseReplacedGameApks()

    @JvmStatic
    fun copyGameApkToFd(fd: Int): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().copyGameApk(pfd)
    }

    @JvmStatic
    fun snapshotGameToFd(fd: Int, maximumBytes: Long): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().snapshotGame(pfd, maximumBytes)
    }

    @JvmStatic
    fun writeGameFileFromFd(session: String, relative: String, fd: Int, length: Long, sha256: String): String =
        ParcelFileDescriptor.fromFd(fd).use { pfd ->
            checkService().writeGameFile(session, relative, pfd, length, sha256)
        }

    /** Push a foreground-service notification update from Rust. */
    @JvmStatic
    fun updateNotification(title: String, text: String, cancelLabel: String?, stopping: Boolean) {
        val context = contextRef.get() ?: return
        PatchWorkerService.updateNotification(context, title, text, cancelLabel, stopping)
    }

    /** Called by [PatchWorkerService.onTimeout] to signal Rust to save its checkpoint (trap T11). */
    @JvmStatic
    fun onServiceTimeout() {
        runCatching { nativeOnTimeout() }
        timeoutListener?.invoke()
    }

    /** Called by [PatchWorkerService] when the user taps the notification cancel action. */
    @JvmStatic
    fun onCancelRequested() {
        runCatching { nativeOnCancel() }
        cancelListener?.invoke()
    }

    private fun checkService(): IPrivilegedDeviceService =
        checkNotNull(serviceRef.get()) { "Privileged device service is not connected" }

    @JvmStatic
    private external fun nativeInitContext(context: Context)

    @JvmStatic
    private external fun nativeOnTimeout()

    @JvmStatic
    private external fun nativeOnCancel()

    @JvmStatic
    private external fun nativeOnWorkerLost()
}
