package dev.halixm.hokacepatcher

import java.io.IOException
import java.net.ConnectException

/** Rust-backed wireless debugging support via `libhokace_adb_rs.so`: pairing, key checks, TLS probe, and shells. */
object AdbPairingRust {
    init {
        System.loadLibrary("hokace_adb_rs")
    }

    @JvmStatic
    private external fun nativePair(host: String, port: String, code: String, keyDir: String): String

    @JvmStatic
    private external fun nativeKeyExists(keyDir: String): Boolean

    @JvmStatic
    private external fun nativeAnswersStls(port: Int): Boolean

    @JvmStatic
    private external fun nativeOpenShell(host: String, port: Int, keyDir: String, command: String): String

    @JvmStatic
    private external fun nativeReadShell(handle: Long): ByteArray?

    @JvmStatic
    private external fun nativeCloseShell(handle: Long)

    /** Pair, or throw: [AdbWrongPairingCode] for a wrong code, [ConnectException] for connection errors, or [IOException] for anything else. */
    fun pair(host: String, port: Int, code: String, keyDir: String) {
        val status = nativePair(host, port.toString(), code, keyDir)
        when {
            status == "ok" -> return
            status == "wrong_code" -> throw AdbWrongPairingCode()
            status == "connect" -> throw ConnectException("Could not connect to wireless debugging pairing service")
            status.startsWith("error: ") -> throw IOException(status.removePrefix("error: "))
            else -> throw IOException(status.ifBlank { "Wireless debugging pairing failed" })
        }
    }

    /** Whether `keyDir` already holds the shared `adbkey.pk8`. */
    fun keyExists(keyDir: String): Boolean = nativeKeyExists(keyDir)

    /** Whether `127.0.0.1:<port>` answers an ADB CNXN with STLS, as wireless debugging's `adbd` does. */
    fun answersStls(port: Int): Boolean = nativeAnswersStls(port)

    /** Opens `shell:<command>` and returns its native handle, or throws [AdbNotPaired] or [IOException]. */
    fun openShell(host: String, port: Int, keyDir: String, command: String): Long {
        val status = nativeOpenShell(host, port, keyDir, command)
        return when {
            status.startsWith("ok:") -> status.removePrefix("ok:").toLongOrNull()
                ?: throw IOException("Wireless debugging returned an invalid shell handle")
            status.startsWith("not_paired: ") -> throw AdbNotPaired(status.removePrefix("not_paired: "))
            status.startsWith("error: ") -> throw IOException(status.removePrefix("error: "))
            else -> throw IOException(status.ifBlank { "Wireless debugging shell connection failed" })
        }
    }

    /** Reads the next shell output chunk, or null at stream end. Throws [IOException] on connection failure. */
    fun readShell(handle: Long): ByteArray? = nativeReadShell(handle)

    /** Closes a shell handle and wakes a blocked [readShell]. */
    fun closeShell(handle: Long) = nativeCloseShell(handle)
}
