package dev.halixm.hokacepatcher

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * On-device ARM64 JNI probe for [RustWorkerBridge.flow] and [RustWorkerBridge.runWorker] (Ticket 08).
 *
 * Runs inside the `hokace_android` example app with no Kotlin coordinator and no Python runtime.
 * Build with `-PrustBridgeSo=<path/to/libhokace_bridge.so>` so `libhokace_bridge.so` is bundled.
 *
 * Instrumentation arguments:
 * - `-e workerProvider shizuku|wireless|root` enables the live-worker tests.
 * - `-e probeRealPrepare true` additionally runs one `flow(start) -> runWorker(prepare) -> flow(advance)`
 *   cycle against the real worker (requires `workerProvider`).
 */
@RunWith(AndroidJUnit4::class)
class RustWorkerProbeTest {
    private val context by lazy { InstrumentationRegistry.getInstrumentation().targetContext }
    private val args by lazy { InstrumentationRegistry.getArguments() }

    private fun workerProvider(): String = args.getString("workerProvider", "").orEmpty().trim()

    @Before
    fun setUp() {
        assertTrue(
            "RustWorkerBridge.init failed — pass -PrustBridgeSo=<path/to/libhokace_bridge.so>",
            RustWorkerBridge.init(context),
        )
        RustWorkerBridge.flow("""{"op":"reset"}""")
    }

    @After
    fun tearDown() {
        runCatching { RustWorkerBridge.flow("""{"op":"reset"}""") }
        runCatching { RustWorkerBridge.closeWorker() }
    }

    @Test
    fun jniInitAndFlowRoundTrip() {
        val status = JSONObject(RustWorkerBridge.flow("""{"op":"status"}"""))
        assertFalse(status.getBoolean("active"))
        assertFalse(status.getBoolean("stopping"))
        assertEquals("en", status.getString("language"))
        assertEquals("shizuku", status.getString("provider"))

        val chosen = JSONObject(
            RustWorkerBridge.flow("""{"op":"choose","language":"id","provider":"root"}"""),
        )
        assertEquals("id", chosen.getString("language"))
        assertEquals("root", chosen.getString("provider"))

        val reset = JSONObject(RustWorkerBridge.flow("""{"op":"reset"}"""))
        assertFalse(reset.getBoolean("active"))
        assertEquals("en", reset.getString("language"))
        assertEquals("shizuku", reset.getString("provider"))
    }

    @Test
    fun runWorkerFreeSpaceOnRealProvider() {
        val provider = workerProvider()
        Assume.assumeTrue(
            "Pass -e workerProvider shizuku|wireless|root to run the live worker probe",
            provider.isNotEmpty(),
        )
        val flowId = UUID.randomUUID().toString()
        val request = JSONObject()
            .put("action", "free_space")
            .put("remove_saved_apks", false)
            .put("flow", flowId)
            .toString()

        val raw = runOffMainThread { RustWorkerBridge.runWorker(request, provider) }
        val record = JSONObject(raw)
        assertEquals("free_space", record.getString("action"))
        assertEquals(flowId, record.getString("flow"))
        assertTrue("Expected a non-empty status in $record", record.optString("status").isNotEmpty())
        assertFalse("Worker connection must be closed on return", RustWorkerBridge.isWorkerConnected())

        val onDiskFile = File(context.filesDir, "worker-state.json")
        assertTrue("worker-state.json should exist on disk", onDiskFile.isFile)
        val onDisk = JSONObject(onDiskFile.readText())
        assertEquals(flowId, onDisk.getString("flow"))
        assertEquals(record.getString("status"), onDisk.getString("status"))
    }

    @Test
    fun preQueuedCancelSignalReachesRunWorker() {
        val provider = workerProvider()
        Assume.assumeTrue(
            "Pass -e workerProvider shizuku|wireless|root to run the live worker probe",
            provider.isNotEmpty(),
        )
        val flowId = UUID.randomUUID().toString()
        val request = JSONObject()
            .put("action", "free_space")
            .put("remove_saved_apks", false)
            .put("flow", flowId)
            .toString()

        RustWorkerBridge.onCancelRequested()
        val raw = runOffMainThread { RustWorkerBridge.runWorker(request, provider) }
        val record = JSONObject(raw)
        assertEquals("free_space", record.getString("action"))
        assertEquals(flowId, record.getString("flow"))
        assertFalse("Worker connection must be closed on return", RustWorkerBridge.isWorkerConnected())
    }

    @Test
    fun flowStartAndAdvanceDrivesRunWorker() {
        val provider = workerProvider()
        val allowPrepare = args.getString("probeRealPrepare", "false").equals("true", ignoreCase = true)
        Assume.assumeTrue(
            "Pass -e workerProvider <provider> -e probeRealPrepare true to probe prepare via AutomaticFlow",
            provider.isNotEmpty() && allowPrepare,
        )

        RustWorkerBridge.flow(
            JSONObject()
                .put("op", "choose")
                .put("language", "en")
                .put("provider", provider)
                .toString(),
        )
        val startStep = JSONObject(
            RustWorkerBridge.flow(
                JSONObject()
                    .put("op", "start")
                    .put(
                        "moment",
                        JSONObject()
                            .put("provider", "ready")
                            .put("worker_running", false)
                            .put("elapsed_ms", 100L),
                    )
                    .toString(),
            ),
        )
        assertEquals("start", startStep.getString("step"))
        val workerRequest = startStep.getJSONObject("request")
        assertEquals("prepare", workerRequest.getString("action"))

        val record = JSONObject(
            runOffMainThread { RustWorkerBridge.runWorker(workerRequest.toString(), provider) },
        )
        assertEquals("prepare", record.getString("action"))
        assertEquals(workerRequest.getString("flow"), record.getString("flow"))
        assertFalse(RustWorkerBridge.isWorkerConnected())

        val nextStep = JSONObject(
            RustWorkerBridge.flow(
                JSONObject()
                    .put("op", "advance")
                    .put(
                        "moment",
                        JSONObject()
                            .put("provider", "ready")
                            .put("worker_running", false)
                            .put("elapsed_ms", 200L),
                    )
                    .toString(),
            ),
        )
        assertTrue(
            "Unexpected follow-up step from AutomaticFlow: $nextStep",
            nextStep.getString("step") in setOf("confirm_first_setup", "start", "end", "wait"),
        )
    }

    private fun <T> runOffMainThread(block: () -> T): T {
        val executor = Executors.newSingleThreadExecutor()
        return try {
            executor.submit(block).get(90, TimeUnit.SECONDS)
        } finally {
            executor.shutdownNow()
        }
    }
}
