package dev.halixm.hokacepatcher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class GameExitsTest {
    /** One record as Android 12's `ApplicationExitInfo.dump` prints it. */
    private fun record(index: Int, reason: String, status: Int = 0) = """
        |        ApplicationExitInfo #$index:
        |          timestamp=2026-01-0${index + 1} 10:00:00.000
        |          pid=10$index
        |          realUid=10288
        |          packageUid=10288
        |          definingUid=10288
        |          user=0
        |          process=com.tencent.tmgp.osgame
        |          reason=$reason
        |          subreason=0 (UNKNOWN)
        |          status=$status
        |          importance=100
        |          pss=1.2GB
        |          rss=1.3GB
        |          description=null
        |          state=empty
        |          trace=null
    """.trimMargin()

    private fun dump(vararg records: String) = """
        |ACTIVITY MANAGER PROCESS EXIT INFO (dumpsys activity exit-info)
        |Last Timestamp of Persistence Into Persistent Storage: 2026-01-09 10:00:00.000
        |  package: com.tencent.tmgp.osgame
        |    Historical Process Exit for uid=10288
    """.trimMargin() + "\n" + records.joinToString("\n") + "\n"

    @Test
    fun aGameCrashIsKeptOnOneLine() {
        assertEquals(
            CRASH,
            GameExits.summary(dump(record(0, "2 (SIGNALED)", 11))),
        )
    }

    @Test
    fun theLayoutOfAndroid15ReadsTheSame() {
        val record = """
            |        ApplicationExitInfo #0:
            |          timestamp=2026-01-01 10:00:00.000 pid=100 realUid=10288 packageUid=10288 definingUid=10288 user=0
            |          process=com.tencent.tmgp.osgame reason=2 (SIGNALED) subreason=0 (UNKNOWN) status=11
            |          importance=100 pss=1.2GB rss=1.3GB description=null state=empty trace=null
        """.trimMargin()
        assertEquals(CRASH, GameExits.summary(dump(record)))
    }

    @Test
    fun closesSomebodyAskedForDoNotHideACrash() {
        val stops = (0 until GameExits.LIMIT).map { record(it, if (it % 2 == 0) "10 (USER REQUESTED)" else "16 (PACKAGE UPDATED)") }
        val summary = GameExits.summary(dump(*stops.toTypedArray(), record(8, "5 (APP CRASH(NATIVE))", 6)))
        assertEquals(1, summary.lines().size)
        assertTrue(summary.contains("reason=5 (APP CRASH(NATIVE))"))
    }

    @Test
    fun onlyTheNewestExitsAreKept() {
        val crashes = (0 until GameExits.LIMIT + 1).map { record(it, "6 (ANR)") }
        val lines = GameExits.summary(dump(*crashes.toTypedArray())).lines()
        assertEquals(GameExits.LIMIT, lines.size)
        assertTrue(lines.first().startsWith("timestamp=2026-01-01"))
    }

    @Test
    fun aPhoneWithoutRecordsSaysSo() {
        assertEquals(GameExits.NONE, GameExits.summary(dump()))
    }

    @Test
    fun aPhoneThatCannotListExitsIsNotCalledCleanOfThem() {
        assertEquals(GameExits.UNAVAILABLE, GameExits.summary(""))
        assertEquals(GameExits.UNAVAILABLE, GameExits.summary("Bad activity command, or no activities match: exit-info\n"))
    }

    private companion object {
        const val CRASH = "timestamp=2026-01-01 10:00:00.000 pid=100 realUid=10288 packageUid=10288 definingUid=10288 " +
            "user=0 process=com.tencent.tmgp.osgame reason=2 (SIGNALED) subreason=0 (UNKNOWN) status=11 " +
            "importance=100 pss=1.2GB rss=1.3GB description=null state=empty trace=null"
    }
}
