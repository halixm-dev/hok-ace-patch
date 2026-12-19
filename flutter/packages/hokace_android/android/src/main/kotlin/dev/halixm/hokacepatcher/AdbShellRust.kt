package dev.halixm.hokacepatcher

import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.PipedInputStream
import java.io.PipedOutputStream

/** `adbd` did not accept the patcher's key: the patcher is not paired, or the pairing was forgotten. */
class AdbNotPaired(message: String) : IOException(message)

/**
 * One ADB connection to this phone's own `adbd`, carrying one shell stream through `hokace-adb` in
 * `libhokace_adb_rs.so`.
 *
 * The connection, key and protocol live in Rust; this class only pumps the stream into an
 * [InputStream] and reports why the stream ended.
 */
class AdbShellRust private constructor(private val handle: Long) : Closeable {
    private val lock = Any()
    @Volatile private var closed = false

    /**
     * Open `shell:<command>` and pump its output into the returned stream on a daemon thread, which
     * ends the stream when the command exits or the connection drops, then calls <ended> with the
     * reason. The shell must already be open; the stream stays open until it exits or [close] runs.
     */
    fun shell(ended: (String) -> Unit): InputStream {
        val sink = PipedOutputStream()
        val source = PipedInputStream(sink, 64 * 1024)
        Thread({
            val reason = try {
                pump(sink)
            } catch (error: IOException) {
                if (closed) "closed by the patcher" else "connection lost (${error.message ?: error.javaClass.simpleName})"
            } finally {
                runCatching { AdbPairingRust.closeShell(handle) }
            }
            // The reason first: the stream's reader also reports the end, with less to say.
            runCatching { ended(reason) }
            runCatching { sink.close() }
        }, "hokace-adb-shell").apply { isDaemon = true }.start()
        return source
    }

    private fun pump(sink: PipedOutputStream): String {
        while (true) {
            val chunk = AdbPairingRust.readShell(handle)
                ?: return if (closed) "closed by the patcher" else "shell exited"
            // Output nobody reads must not stall the connection.
            runCatching { sink.write(chunk); sink.flush() }
        }
    }

    override fun close() {
        synchronized(lock) {
            if (closed) return
            closed = true
        }
        runCatching { AdbPairingRust.closeShell(handle) }
    }

    companion object {
        /** Connects to <host>:<port> and opens `shell:<command>`, or throws [AdbNotPaired] or [IOException]. */
        fun open(host: String, port: Int, keyDir: String, command: String): AdbShellRust =
            AdbShellRust(AdbPairingRust.openShell(host, port, keyDir, command))
    }
}
