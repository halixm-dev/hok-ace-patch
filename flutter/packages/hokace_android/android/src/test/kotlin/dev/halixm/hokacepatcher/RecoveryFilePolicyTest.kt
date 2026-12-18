package dev.halixm.hokacepatcher

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RecoveryFilePolicyTest {
    private fun sampleFiles(): JSONObject = JSONObject()
        .put(
            "packages/1/1.db",
            JSONObject()
                .put("absent", false)
                .put("states", JSONArray().put(JSONObject().put("sha256", "a".repeat(64)).put("bytes", 12)))
        )
        .put(
            "Watchdog/BrokenList.db",
            JSONObject()
                .put("absent", true)
                .put("states", JSONArray())
        )

    @Test
    fun clearWatchdogScriptAuditsFullPolicyBeforeRecreatingAndSyncing() {
        val files = sampleFiles()
        val script = RecoveryFilePolicy.clearWatchdogScript(files, watchdogAbsent = true)

        val auditIdx = script.indexOf("roots=packages;")
        val readLoopIdx = script.indexOf("while read -r path absent h1 n1 h2 n2;")
        val recreateIdx = script.indexOf("rm -rf Watchdog && mkdir Watchdog && own Watchdog")
        val dirCheckIdx = script.indexOf("[ -d Watchdog ] && [ ! -L Watchdog ]")
        val emptyCheckIdx = script.indexOf("find Watchdog | wc -l")
        val syncIdx = script.indexOf("sync Watchdog && sync .")

        assertTrue("expected full-policy audit", auditIdx >= 0)
        assertFalse("must not restrict audit to Watchdog only", script.contains("roots='';"))
        assertTrue("expected stdin policy loop", readLoopIdx > auditIdx)
        assertTrue("recreate must follow audit", recreateIdx > readLoopIdx)
        assertTrue("dir check must follow recreate", dirCheckIdx > recreateIdx)
        assertTrue("empty check must follow dir check", emptyCheckIdx > dirCheckIdx)
        assertTrue("count check must match empty directory", script.contains("[ \"\$count\" -eq 1 ]"))
        assertTrue("sync must follow empty check", syncIdx > emptyCheckIdx)

        val allRows = String(RecoveryFilePolicy.rows(files, watchdog = false), Charsets.UTF_8)
        assertTrue(allRows.contains("packages/1/1.db"))
        assertTrue(allRows.contains("Watchdog/BrokenList.db"))
        assertEquals(2, allRows.trimEnd('\n').lines().size)

        val wdRows = String(RecoveryFilePolicy.rows(files, watchdog = true), Charsets.UTF_8)
        assertFalse(wdRows.contains("packages/1/1.db"))
        assertTrue(wdRows.contains("Watchdog/BrokenList.db"))
    }
}
