package dev.halixm.hokacepatcher

import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import android.os.PowerManager
import android.os.SystemClock
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit

/**
 * Trace this process's memory and the phone's heat while an action runs. Android gives a closed app no chance
 * to report, so each reading goes to the trace at once. It is evidence only, never a limit.
 */
class RunMemory(private val context: Context) {
    private var sampler: ScheduledExecutorService? = null
    private val pace = Pace()

    fun start() {
        runCatching {
            sampler = Executors.newSingleThreadScheduledExecutor { Thread(it, "hokace-run-memory") }.also {
                it.scheduleWithFixedDelay({ sample() }, 0, 1, TimeUnit.SECONDS)
            }
        }
    }

    fun stop() {
        sampler?.shutdownNow()
        sampler = null
        sample(last = true)
    }

    // A throwing task would end the schedule, and no reading may end the action.
    private fun sample(last: Boolean = false) {
        runCatching {
            val status = readStatus(File("/proc/self/status").readText())
            if (last || pace.due(SystemClock.elapsedRealtime(), status.rssKb)) {
                DiagnosticTrace.event("memory", "$status; ${phone()}")
            }
        }
    }

    private fun phone(): String {
        val memory = ActivityManager.MemoryInfo()
        context.getSystemService(ActivityManager::class.java).getMemoryInfo(memory)
        val thermal = context.getSystemService(PowerManager::class.java).currentThermalStatus
        val battery = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
            ?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, Int.MIN_VALUE)?.takeIf { it != Int.MIN_VALUE }
        return "phone available ${memory.availMem / 1024} kB, low ${memory.lowMemory}, thermal $thermal, " +
            "battery ${battery?.let { "${it / 10.0} C" } ?: "unknown"}"
    }

    /** One reading of `/proc/self/status`; a field this kernel leaves out reads as -1. */
    internal data class Status(val rssKb: Long, val peakRssKb: Long, val swapKb: Long) {
        override fun toString() = "app rss $rssKb kB, peak $peakRssKb kB, swap $swapKb kB"
    }

    /** Trace a reading every [INTERVAL_MS], and at once when memory jumped since the last one traced. */
    internal class Pace {
        private var tracedAt: Long? = null
        private var tracedRssKb = 0L

        fun due(nowMs: Long, rssKb: Long): Boolean {
            val before = tracedAt
            val due = before == null || nowMs - before >= INTERVAL_MS || rssKb - tracedRssKb >= JUMP_KB
            if (due) {
                tracedAt = nowMs
                tracedRssKb = rssKb
            }
            return due
        }
    }

    internal companion object {
        const val INTERVAL_MS = 15_000L
        const val JUMP_KB = 128L * 1024

        fun readStatus(text: String): Status {
            val fields = text.lineSequence().associate { it.substringBefore(':') to it.substringAfter(':').trim() }
            fun kb(name: String) = fields[name]?.substringBefore(' ')?.toLongOrNull() ?: -1L
            return Status(rssKb = kb("VmRSS"), peakRssKb = kb("VmHWM"), swapKb = kb("VmSwap"))
        }
    }
}
