package dev.halixm.hokacepatcher

import android.annotation.TargetApi
import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.app.NotificationManager
import android.content.Context
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.util.Base64
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.TimeUnit

/**
 * The part of *Send log* that only Android can answer: the phone and why Android ended the app before. The
 * Flutter app adds the latest runs and the trace in the same layout (`LogReport` in `patcher_log.dart`). Each
 * section is read-only, bounded and best-effort, so a query that this phone refuses is named and never costs the
 * rest of the log. Nothing reads it back to decide recovery.
 */
class DiagnosticReport(private val context: Context) {
    fun read(): String = buildString {
        section("Environment") { environment() }
        section("Previous app process exits") { exits() }
        section("App storage") { "free ${context.filesDir.usableSpace} of ${context.filesDir.totalSpace} bytes\n" }
        section("App logcat (this app's own lines only)") { logcat() }
    }

    private fun environment(): String = buildString {
        val self = context.packageManager.getPackageInfo(context.packageName, 0)
        line("sent") { stamp(System.currentTimeMillis()) }
        line("app") { "${self.versionName} (${self.longVersionCode}), updated ${stamp(self.lastUpdateTime)}" }
        line("game app") {
            val game = context.packageManager.getPackageInfo(PrivilegedDeviceService.GAME, 0)
            "${game.versionName} (${game.longVersionCode}), updated ${stamp(game.lastUpdateTime)}"
        }
        line("shell provider") { ShellProvider.current(context).key }
        line("patch language") { PatchLanguage.current(context) }
        line("device") { "${Build.MANUFACTURER} / ${Build.MODEL} / ${Build.DEVICE}" }
        line("android") { "${Build.VERSION.RELEASE} API ${Build.VERSION.SDK_INT}, build ${Build.DISPLAY}" }
        // A restart closes every app and leaves no exit record.
        line("phone started") { stamp(System.currentTimeMillis() - SystemClock.elapsedRealtime()) }
        val activity = context.getSystemService(ActivityManager::class.java)
        line("memory") {
            ActivityManager.MemoryInfo().also { activity.getMemoryInfo(it) }.let {
                "total ${it.totalMem}, available ${it.availMem}, low ${it.lowMemory}, threshold ${it.threshold}"
            }
        }
        line("low-memory phone") { activity.isLowRamDevice }
        line("app background restricted") { activity.isBackgroundRestricted }
        val power = context.getSystemService(PowerManager::class.java)
        line("power saver") { power.isPowerSaveMode }
        line("app ignores battery optimization") { power.isIgnoringBatteryOptimizations(context.packageName) }
        line("notifications enabled") {
            context.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
        }
        line("action running") { PatchWorkerService.workerActive }
    }

    private fun exits(): String {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return "Process exit history requires Android 11 or later\n"
        val exits = context.getSystemService(ActivityManager::class.java)
            .getHistoricalProcessExitReasons(null, 0, EXIT_LIMIT)
        if (exits.isEmpty()) return "none recorded\n"
        return buildString {
            for (exit in exits) {
                append(
                    exitLine(
                        stamp(exit.timestamp), exit.processName, exit.reason, exit.status, exit.importance,
                        exit.pss, exit.rss, exit.description,
                    ),
                ).append('\n')
            }
            // Android keeps where a hang or a native crash happened. The latest one is enough.
            exits.firstOrNull { it.reason in TRACED_REASONS }?.let { line("latest crash or hang") { savedTrace(it) } }
        }
    }

    @TargetApi(Build.VERSION_CODES.R)
    private fun savedTrace(exit: ApplicationExitInfo): String {
        val bytes = exit.traceInputStream?.use { it.readAtMost(TRACE_BYTES) } ?: return "no record kept"
        // A hang is text. A native crash is a protobuf tombstone.
        return if (exit.reason == ApplicationExitInfo.REASON_ANR) "\n" + String(bytes, Charsets.UTF_8)
        else "tombstone, base64\n" + Base64.encodeToString(bytes, Base64.NO_WRAP)
    }

    private fun logcat(): String {
        // Into a private file, so a stalled tool cannot block the export.
        val target = File.createTempFile("diagnostic", ".txt", context.cacheDir)
        try {
            val process = ProcessBuilder("/system/bin/logcat", "-d", "-v", "threadtime", "-t", LOGCAT_LINES)
                .redirectErrorStream(true).redirectOutput(target).start()
            if (!process.waitFor(LOGCAT_SECONDS, TimeUnit.SECONDS)) process.destroyForcibly()
            return target.readText().takeLast(LOGCAT_CHARS)
        } finally {
            target.delete()
        }
    }

    internal companion object {
        private const val EXIT_LIMIT = 20
        private const val TRACE_BYTES = 256 * 1024
        private const val LOGCAT_LINES = "2000"
        private const val LOGCAT_SECONDS = 10L
        private const val LOGCAT_CHARS = 512 * 1024
        private val EXIT_REASONS = listOf(
            "UNKNOWN", "EXIT_SELF", "SIGNALED", "LOW_MEMORY", "CRASH", "CRASH_NATIVE", "ANR",
            "INITIALIZATION_FAILURE", "PERMISSION_CHANGE", "EXCESSIVE_RESOURCE_USAGE", "USER_REQUESTED",
            "USER_STOPPED", "DEPENDENCY_DIED", "OTHER", "FREEZER", "PACKAGE_STATE_CHANGE", "PACKAGE_UPDATED",
        )

        /** `CRASH_NATIVE` and `ANR`, the exits Android keeps a trace for. */
        private val TRACED_REASONS = setOf(5, 6)

        fun exitLine(
            time: String,
            process: String?,
            reason: Int,
            status: Int,
            importance: Int,
            pssKb: Long,
            rssKb: Long,
            description: String?,
        ): String = "$time $process: ${EXIT_REASONS.getOrElse(reason) { "reason $reason" }} status $status " +
            "importance $importance pss $pssKb kB rss $rssKb kB ${description.orEmpty()}".trimEnd()

        private fun InputStream.readAtMost(limit: Int): ByteArray {
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (out.size() < limit) {
                val count = read(buffer, 0, minOf(buffer.size, limit - out.size()))
                if (count < 0) break
                out.write(buffer, 0, count)
            }
            return out.toByteArray()
        }

        /** `logStamp` in `time_format.dart` writes the same on Windows. */
        private fun stamp(millis: Long): String =
            SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS Z", Locale.US).format(Date(millis))

        internal fun StringBuilder.section(title: String, body: () -> String) {
            append("== $title ==\n")
            append(runCatching(body).getOrElse { "Section failed: ${it.javaClass.name}: ${it.message}\n" })
            append('\n')
        }

        private fun StringBuilder.line(key: String, value: () -> Any?) {
            val text = runCatching { value().toString() }
                .getOrElse { "unavailable (${it.javaClass.simpleName}: ${it.message})" }
            append("$key: $text\n")
        }
    }
}
