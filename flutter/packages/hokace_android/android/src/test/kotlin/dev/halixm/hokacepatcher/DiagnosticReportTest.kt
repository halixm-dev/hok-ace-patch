package dev.halixm.hokacepatcher

import dev.halixm.hokacepatcher.DiagnosticReport.Companion.section
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DiagnosticReportTest {
    @Test
    fun exitLineNamesTheReason() {
        assertEquals(
            "T app: LOW_MEMORY status 0 importance 400 pss 10 kB rss 20 kB",
            DiagnosticReport.exitLine("T", "app", 3, 0, 400, 10, 20, null),
        )
        assertEquals(
            "T app: CRASH_NATIVE status 11 importance 125 pss 1 kB rss 2 kB signal",
            DiagnosticReport.exitLine("T", "app", 5, 11, 125, 1, 2, "signal"),
        )
        assertTrue(DiagnosticReport.exitLine("T", "app", 99, 0, 0, 0, 0, null).contains("reason 99"))
    }

    @Test
    fun aFailedSectionIsNamedAndTheNextOneStillRuns() {
        val report = buildString {
            section("First") { error("refused") }
            section("Second") { "kept\n" }
        }
        assertTrue(report.contains("Section failed: java.lang.IllegalStateException: refused"))
        assertTrue(report.contains("== Second ==\nkept"))
    }

    @Test
    fun memoryReadingsKeepFieldsThatExistAndTraceJumpsAtOnce() {
        val status = RunMemory.readStatus("Name:\tpatcher\nVmHWM:\t  900 kB\nVmRSS:\t  800 kB\n")
        assertEquals(RunMemory.Status(rssKb = 800, peakRssKb = 900, swapKb = -1), status)

        val pace = RunMemory.Pace()
        assertTrue(pace.due(nowMs = 0, rssKb = 100_000))
        assertFalse(pace.due(nowMs = 1_000, rssKb = 110_000))
        assertTrue(pace.due(nowMs = 2_000, rssKb = 100_000 + RunMemory.JUMP_KB))
        assertFalse(pace.due(nowMs = 3_000, rssKb = 100_000 + RunMemory.JUMP_KB))
        assertTrue(pace.due(nowMs = 2_000 + RunMemory.INTERVAL_MS, rssKb = 0))
    }
}
