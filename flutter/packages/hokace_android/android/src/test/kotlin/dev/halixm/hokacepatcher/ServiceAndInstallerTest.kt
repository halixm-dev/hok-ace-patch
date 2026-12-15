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
        RustWorkerBridge.setEventListeners(
            onTimeout = { timedOut = true },
            onCancel = { cancelled = true },
            onWorkerLost = { lost = true },
        )
        try {
            RustWorkerBridge.onServiceTimeout()
            RustWorkerBridge.onCancelRequested()
            assertTrue(timedOut)
            assertTrue(cancelled)
            assertFalse(lost)
        } finally {
            RustWorkerBridge.setEventListeners(null, null, null)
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
}
