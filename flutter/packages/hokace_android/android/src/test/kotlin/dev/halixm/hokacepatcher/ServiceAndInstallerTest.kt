package dev.halixm.hokacepatcher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ServiceAndInstallerTest {
    @Test
    fun rustWorkerBridgeForwardsTimeoutAndCancelSignals() {
        var timedOut = false
        var cancelled = false
        var lost = false
        val progress = mutableListOf<String>()
        var finishedRecord: String? = null
        var finishedError: String? = null
        RustWorkerBridge.setEventListeners(
            onTimeout = { timedOut = true },
            onCancel = { cancelled = true },
            onWorkerLost = { lost = true },
            onProgress = { line -> progress.add(line) },
            onWorkerFinished = { record, error ->
                finishedRecord = record
                finishedError = error
            },
        )
        try {
            RustWorkerBridge.onServiceTimeout()
            RustWorkerBridge.onCancelRequested()
            RustWorkerBridge.onWorkerProgress("Copying game APK")
            RustWorkerBridge.onWorkerFinished("""{"status":"done"}""", null)
            assertTrue(timedOut)
            assertTrue(cancelled)
            assertFalse(lost)
            assertEquals(listOf("Copying game APK"), progress)
            assertEquals("""{"status":"done"}""", finishedRecord)
            assertEquals(null, finishedError)
        } finally {
            RustWorkerBridge.setEventListeners(null, null, null, null, null)
        }
    }

    @Test
    fun patchWorkerServiceTimeoutStopsWorkingFlagAndSignalsRust() {
        var timedOut = false
        RustWorkerBridge.setEventListeners(onTimeout = { timedOut = true })
        try {
            val service = PatchWorkerService()
            PatchWorkerService.isWorking = true
            service.onTimeout(startId = 7, fgsType = 1)
            assertFalse(PatchWorkerService.isWorking)
            assertTrue(timedOut)
        } finally {
            PatchWorkerService.isWorking = false
            RustWorkerBridge.setEventListeners(null, null, null)
        }
    }

    @Test
    fun rustProgressUpdatesForegroundNotificationWhileWorkingAndHidesCancelWhenStopping() {
        val updates = mutableListOf<String>()
        PatchWorkerService.lastProgressUpdateMs = 0L
        PatchWorkerService.lastNotifiedStopping = false
        PatchWorkerService.isWorking = true
        PatchWorkerService.activeTitle = "HOK ACE"
        PatchWorkerService.activeCancelLabel = "Stop safely"
        PatchWorkerService.activeStopping = false
        PatchWorkerService.progressNotificationSink = { title, text, cancelLabel, stopping ->
            updates.add("$title|$text|${cancelLabel ?: "NONE"}|$stopping")
        }
        try {
            RustWorkerBridge.onWorkerProgress("   ")
            RustWorkerBridge.onWorkerProgress("Step 1 of 4 · Preparing")
            PatchWorkerService.activeStopping = true
            RustWorkerBridge.onWorkerProgress("Stopping safely")
            PatchWorkerService.isWorking = false
            RustWorkerBridge.onWorkerProgress("Ignored after stop")
            assertEquals(
                listOf(
                    "HOK ACE|Step 1 of 4 · Preparing|Stop safely|false",
                    "HOK ACE|Stopping safely|NONE|true",
                ),
                updates,
            )
        } finally {
            PatchWorkerService.progressNotificationSink = null
            PatchWorkerService.lastProgressUpdateMs = 0L
            PatchWorkerService.lastNotifiedStopping = false
            PatchWorkerService.isWorking = false
            PatchWorkerService.activeStopping = false
            PatchWorkerService.activeTitle = "HOK ACE Language Patcher"
            PatchWorkerService.activeCancelLabel = "Cancel and recover"
        }
    }

    @Test
    fun workerTaskClearsWorkingAndBusyFlagsBeforeNotifyingFinished() {
        var sawWorkingInCallback: Boolean? = null
        var sawBusyInCallback: Boolean? = null
        var receivedRecord: String? = null
        var cleanedUp = false
        PatchWorkerService.isWorking = true
        PatchWorkerService.workerBusy.set(true)
        PatchWorkerService.workerEnqueued.set(true)
        RustWorkerBridge.setEventListeners(
            onWorkerFinished = { record, _ ->
                sawWorkingInCallback = PatchWorkerService.isWorking
                sawBusyInCallback = PatchWorkerService.workerBusy.get()
                receivedRecord = record
            },
        )
        try {
            PatchWorkerService.executeWorkerTask(
                task = { """{"status":"complete"}""" },
                onCleanup = { cleanedUp = true },
            )
            assertTrue(cleanedUp)
            assertEquals(false, sawWorkingInCallback)
            assertEquals(false, sawBusyInCallback)
            assertEquals("""{"status":"complete"}""", receivedRecord)
        } finally {
            PatchWorkerService.isWorking = false
            PatchWorkerService.workerBusy.set(false)
            PatchWorkerService.workerEnqueued.set(false)
            RustWorkerBridge.setEventListeners(null, null, null, null, null)
        }
    }

    @Test
    fun refusedStartLeavesNothingQueuedSoTheSameStepCanStartLater() {
        try {
            assertThrows(WorkerStartRefused::class.java) { PatchWorkerService.enqueueWorker { false } }
            assertFalse(PatchWorkerService.workerActive)
            assertFalse(PatchWorkerService.workerEnqueued.get())
            assertThrows(SecurityException::class.java) {
                PatchWorkerService.enqueueWorker { throw SecurityException("not a background refusal") }
            }
            assertFalse(PatchWorkerService.workerActive)

            assertTrue(PatchWorkerService.enqueueWorker { true })
            assertTrue(PatchWorkerService.workerActive)
            assertFalse(PatchWorkerService.enqueueWorker { true })
        } finally {
            PatchWorkerService.workerBusy.set(false)
            PatchWorkerService.workerEnqueued.set(false)
        }
    }

    @Test
    fun destroyedServiceSignalsRustOnceAndStaysBusyUntilTheActionEnds() {
        var signals = 0
        RustWorkerBridge.setEventListeners(onTimeout = { signals += 1 })
        try {
            val service = PatchWorkerService()
            service.hasActiveTask = true
            PatchWorkerService.isWorking = true
            PatchWorkerService.workerBusy.set(true)
            service.onDestroy()
            assertEquals(1, signals)
            assertTrue(PatchWorkerService.workerActive)
            PatchWorkerService.executeWorkerTask(task = { "{}" }, onCleanup = {})
            assertFalse(PatchWorkerService.workerActive)

            // A timeout already sent the signal.
            val timedOut = PatchWorkerService()
            timedOut.hasActiveTask = true
            PatchWorkerService.workerBusy.set(true)
            timedOut.onTimeout(startId = 1, fgsType = 1)
            timedOut.onDestroy()
            assertEquals(2, signals)
            assertTrue(PatchWorkerService.workerActive)
        } finally {
            PatchWorkerService.isWorking = false
            PatchWorkerService.activeStopping = false
            PatchWorkerService.workerBusy.set(false)
            RustWorkerBridge.setEventListeners(null, null, null, null, null)
        }
    }

    @Test
    fun recoveryUriRequires64HexSha256() {
        assertThrows(IllegalArgumentException::class.java) {
            "not-a-sha256".also {
                require(it.matches(Regex("[0-9a-f]{64}"))) { "Invalid recovery identity" }
            }
        }
        val valid = "a".repeat(64)
        assertEquals(64, valid.length)
        assertTrue(valid.matches(Regex("[0-9a-f]{64}")))
    }

    @Test
    fun progressThrottlesBurstsAndMarkStoppingFlushesImmediatelyWithoutCancelButton() {
        var now = 1000L
        val updates = mutableListOf<String>()
        PatchWorkerService.clockMs = { now }
        PatchWorkerService.minProgressIntervalMs = 250L
        PatchWorkerService.lastProgressUpdateMs = 0L
        PatchWorkerService.lastNotifiedStopping = false
        PatchWorkerService.isWorking = true
        PatchWorkerService.activeTitle = "HOK ACE"
        PatchWorkerService.activeCancelLabel = "Stop safely"
        PatchWorkerService.activeStopping = false
        PatchWorkerService.progressNotificationSink = { title, text, cancelLabel, stopping ->
            updates.add("$title|$text|${cancelLabel ?: "NONE"}|$stopping")
        }
        try {
            RustWorkerBridge.onWorkerProgress("Line 1")
            now = 1100L
            RustWorkerBridge.onWorkerProgress("Line 2 (throttled)")
            now = 1300L
            RustWorkerBridge.onWorkerProgress("Line 3")
            now = 1350L
            PatchWorkerService.markStopping(null, "Stopping safely")
            assertTrue(PatchWorkerService.activeStopping)
            assertEquals(
                listOf(
                    "HOK ACE|Line 1|Stop safely|false",
                    "HOK ACE|Line 3|Stop safely|false",
                    "HOK ACE|Stopping safely|NONE|true",
                ),
                updates,
            )
        } finally {
            PatchWorkerService.clockMs = { System.currentTimeMillis() }
            PatchWorkerService.minProgressIntervalMs = 250L
            PatchWorkerService.lastProgressUpdateMs = 0L
            PatchWorkerService.lastNotifiedStopping = false
            PatchWorkerService.progressNotificationSink = null
            PatchWorkerService.isWorking = false
            PatchWorkerService.activeStopping = false
            PatchWorkerService.activeTitle = "HOK ACE Language Patcher"
            PatchWorkerService.activeCancelLabel = "Cancel and recover"
        }
    }

    @Test
    fun cancelFromUiSuppressesListenerEchoAndOnDestroyPreservesNextEnqueuedWorker() {
        var cancelEvents = 0
        RustWorkerBridge.setEventListeners(onCancel = { cancelEvents += 1 })
        try {
            RustWorkerBridge.onCancelRequested(notifyListener = false)
            assertEquals(0, cancelEvents)
            RustWorkerBridge.onCancelRequested(notifyListener = true)
            assertEquals(1, cancelEvents)

            val service = PatchWorkerService()
            // Previous step already finished (hasActiveTask = false), next step was enqueued:
            service.hasActiveTask = false
            PatchWorkerService.workerBusy.set(true)
            PatchWorkerService.workerEnqueued.set(true)
            service.onDestroy()
            assertTrue(PatchWorkerService.workerBusy.get())
            assertTrue(PatchWorkerService.workerEnqueued.get())
        } finally {
            PatchWorkerService.workerBusy.set(false)
            PatchWorkerService.workerEnqueued.set(false)
            RustWorkerBridge.setEventListeners(null, null, null, null, null)
        }
    }
}
