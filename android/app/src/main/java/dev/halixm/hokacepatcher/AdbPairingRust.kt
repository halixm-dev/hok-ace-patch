package dev.halixm.hokacepatcher

import java.io.IOException
import java.net.ConnectException

/** Rust-backed wireless debugging pairing via `libhokace_adb_rs.so`. */
object AdbPairingRust {
    init {
        System.loadLibrary("hokace_adb_rs")
    }

    @JvmStatic
    private external fun nativePair(host: String, port: String, code: String, keyDir: String): String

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
}
