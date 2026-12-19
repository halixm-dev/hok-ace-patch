package dev.halixm.hokacepatcher

import android.content.ActivityNotFoundException
import android.content.Intent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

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
    fun wirelessShellLineQuotesEachArgument() {
        assertEquals("'a' 'b c'", WirelessDebugging.shellLine(arrayOf("a", "b c")))
        assertEquals("'it'\\''s'", WirelessDebugging.shellLine(arrayOf("it's")))
    }
}
