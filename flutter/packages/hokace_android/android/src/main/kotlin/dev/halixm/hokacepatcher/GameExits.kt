package dev.halixm.hokacepatcher

/**
 * Why Android ended the game before. Android tells an app only about its own exits, so *Send log* alone cannot
 * say whether the game crashed: [PrivilegedDeviceService.gameExits] reads the record as shell or root at the
 * start of each action, and the trace keeps it. It is evidence only; nothing decides anything from it.
 */
internal object GameExits {
    const val LIMIT = 8
    const val NONE = "none recorded that the player, an installer or the patcher did not ask for"
    const val UNAVAILABLE = "not available on this phone (Android 11 or later keeps them)"
    /** `REASON_USER_REQUESTED`, and `REASON_PACKAGE_UPDATED` from Android 14: every patch adds force stops and installs. */
    private val ASKED_FOR = Regex("""\breason=(10|16)\b""")
    /** Printed even when there are no records. An older Android answers with an error text and still exits with 0. */
    private const val HEADER = "ACTIVITY MANAGER PROCESS EXIT INFO"
    private val RECORD = Regex("""ApplicationExitInfo #\d+:""")
    /** Android 12 prints one field on a line, Android 15 several. */
    private val FIELD = Regex("""^\w+=""")

    /** The newest exits in `dumpsys activity exit-info <package>`, one line each. */
    fun summary(dump: String): String = if (HEADER !in dump) UNAVAILABLE else dump.split(RECORD).drop(1)
        .map { record ->
            record.lineSequence().map { it.trim() }.filter { FIELD.containsMatchIn(it) }.joinToString(" ")
        }
        .filter { it.isNotEmpty() && !ASKED_FOR.containsMatchIn(it) }
        .take(LIMIT).joinToString("\n").ifEmpty { NONE }
}
