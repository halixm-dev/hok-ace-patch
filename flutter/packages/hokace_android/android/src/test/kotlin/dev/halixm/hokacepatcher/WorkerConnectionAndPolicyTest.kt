package dev.halixm.hokacepatcher

import android.content.ActivityNotFoundException
import android.content.Intent
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.DataInputStream
import java.io.IOException

class WorkerConnectionAndPolicyTest {
    @Test
    fun shizukuLauncherFallsBackAcrossCandidates() {
        val launched = mutableListOf<Intent>()
        val ok = ShizukuLauncher.open(Intent()) { intent ->
            launched += intent
            if (launched.size == 1) throw ActivityNotFoundException("missing")
        }
        assertTrue(ok)
        assertEquals(2, launched.size)

        val failed = ShizukuLauncher.open(Intent()) {
            throw SecurityException("denied")
        }
        assertFalse(failed)
    }

    @Test
    fun adbMessageRoundTripAndValidation() {
        val original = AdbMessage(AdbProtocol.A_CNXN, AdbProtocol.A_VERSION, AdbProtocol.A_MAXDATA, "host::")
        val parsed = AdbMessage.read(DataInputStream(ByteArrayInputStream(original.toByteArray())))
        assertEquals(AdbProtocol.A_CNXN, parsed.command)
        assertEquals(AdbProtocol.A_VERSION, parsed.arg0)
        assertArrayEquals(original.data, parsed.data)

        val corrupted = original.toByteArray().also { it[20] = (it[20].toInt() xor 0xff).toByte() }
        assertThrows(IOException::class.java) {
            AdbMessage.read(DataInputStream(ByteArrayInputStream(corrupted)))
        }
    }

    @Test
    fun pairingCipherEncryptsAndRejectsTamperedPayload() {
        val material = ByteArray(32) { it.toByte() }
        val alice = PairingCipher(material)
        val bob = PairingCipher(material)
        val plain = "hello-adb".toByteArray()
        val sealed = alice.encrypt(plain)
        assertArrayEquals(plain, bob.decrypt(sealed))
        sealed[sealed.lastIndex] = (sealed.last().toInt() xor 0x01).toByte()
        assertNull(bob.decrypt(sealed))
    }

    @Test
    fun workerStatusAfterStopPromotesFinalizedPatch() {
        val stopped = JSONObject().put("status", "stopped_consistent")
        val journal = JSONObject()
            .put("patch_payload_verified", true)
            .put("finalized", true)
            .put("counts", JSONObject().put("text_tables", 10).put("applied_textures", 2).put("skipped_tables", 0).put("skipped_textures", 0))
        val promoted = WorkerStatus.afterStop(stopped, journal)
        assertEquals("complete", promoted.getString("status"))
        assertTrue(promoted.getBoolean("stopped_after_finish"))
    }
}
