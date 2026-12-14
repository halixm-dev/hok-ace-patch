package dev.halixm.hokacepatcher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Home screen state snapshots must stay off the UI thread and coalesce burst requests into a single follow-up pass.
 */
class HomeRefreshSchedulerTest {
    @Test fun coalescesMultipleRequestsWhileLoadIsInFlightIntoOneFollowUp() {
        val bg = ArrayDeque<() -> Unit>()
        val ui = ArrayDeque<() -> Unit>()
        var loads = 0
        val applied = mutableListOf<Int>()
        val scheduler = HomeRefreshScheduler(
            execute = { bg.addLast(it) },
            postUi = { ui.addLast(it) },
            load = { ++loads },
            apply = { applied += it },
        )

        scheduler.request()
        scheduler.request()
        scheduler.request()
        assertEquals(1, bg.size)

        // First load completes and schedules exactly one follow-up.
        bg.removeFirst()()
        assertEquals(1, bg.size)
        assertEquals(1, ui.size)

        // Follow-up load completes with no further work queued.
        bg.removeFirst()()
        assertTrue(bg.isEmpty())
        assertEquals(2, ui.size)

        while (ui.isNotEmpty()) ui.removeFirst()()
        assertEquals(listOf(1, 2), applied)
    }

    @Test fun cancelledSchedulerSkipsDeliveryAndFollowUp() {
        val bg = ArrayDeque<() -> Unit>()
        val ui = ArrayDeque<() -> Unit>()
        var cancelled = false
        val applied = mutableListOf<String>()
        val scheduler = HomeRefreshScheduler(
            execute = { bg.addLast(it) },
            postUi = { ui.addLast(it) },
            load = { "snapshot" },
            apply = { applied += it },
            cancelled = { cancelled },
        )

        scheduler.request()
        scheduler.request()
        cancelled = true
        bg.removeFirst()()
        while (ui.isNotEmpty()) ui.removeFirst()()

        assertTrue(bg.isEmpty())
        assertTrue(applied.isEmpty())
    }

    @Test fun loadFailureDoesNotWedgeFutureRefreshes() {
        val bg = ArrayDeque<() -> Unit>()
        val ui = ArrayDeque<() -> Unit>()
        var attempt = 0
        val applied = mutableListOf<Int>()
        val scheduler = HomeRefreshScheduler(
            execute = { bg.addLast(it) },
            postUi = { ui.addLast(it) },
            load = {
                attempt++
                if (attempt == 1) error("transient lock error")
                attempt
            },
            apply = { applied += it },
        )

        scheduler.request()
        bg.removeFirst()()
        while (ui.isNotEmpty()) ui.removeFirst()()
        assertTrue(applied.isEmpty())

        scheduler.request()
        bg.removeFirst()()
        while (ui.isNotEmpty()) ui.removeFirst()()
        assertEquals(listOf(2), applied)
    }

    @Test fun ignoresRejectedExecutionWhenCancelled() {
        var cancelled = false
        val scheduler = HomeRefreshScheduler(
            execute = {
                cancelled = true
                throw java.util.concurrent.RejectedExecutionException("shut down")
            },
            postUi = { it() },
            load = { 1 },
            apply = { },
            cancelled = { cancelled },
        )

        scheduler.request()
    }
}
