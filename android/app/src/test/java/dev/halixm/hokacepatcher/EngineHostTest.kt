package dev.halixm.hokacepatcher

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.io.path.createTempDirectory

class EngineHostTest {
    private data class RecordedCall(val name: String, val args: List<Any?>)

    @Test
    fun `removalBytes passes session then keep to JNI and keep then session to Chaquopy with canonical paths`() {
        val root = createTempDirectory("engine-host-test").toFile()
        try {
            val engine = File(root, "engine")
            val session = File(root, "sub/../session")
            val keep = File(root, "sub/../keep")
            engine.mkdirs()
            File(root, "session").mkdirs()
            File(root, "keep").mkdirs()

            val jniCalls = mutableListOf<RecordedCall>()
            val jni = JniEngineHost(object : JniEngineHost.NativeBindings {
                override fun preflight(root: String) = ""
                override fun manifestDebuggable(manifest: ByteArray) = "false"
                override fun prepareGameApks(
                    engine: String, source: String, destination: String,
                    certificate: ByteArray, publicKey: ByteArray, signer: (ByteArray) -> ByteArray,
                ) = "{}"
                override fun unpackSnapshotStream(input: java.io.InputStream, destination: String, budget: Long) = "{}"
                override fun beginSnapshotAttempt(session: String, runId: String) = "{}"
                override fun snapshotCheckpoint(session: String, runId: String, identity: String, publish: Boolean) = "{}"
                override fun resetCheckpointAttempt(session: String, runId: String, attemptId: String, stage: String) = "{}"
                override fun checkpointIdentity(paths: Array<String>, evidence: Array<String>) = "{}"
                override fun estimateSnapshotBuild(paths: Array<String>, language: String) = "{}"
                override fun removalBytes(session: String, keep: String): String {
                    jniCalls += RecordedCall("removalBytes", listOf(session, keep))
                    return "4096"
                }
                override fun buildCheckpoint(
                    paths: Array<String>, fields: Array<String>, remove: Boolean,
                    clock: () -> String, metrics: (String) -> Unit,
                ) = "{}"
                override fun redownloadPlan(
                    engine: String, session: String, keep: String, folder: String, metrics: (String) -> Unit,
                ) = "{}"
                override fun redownloadEvidence(keep: String) = "{}"
                override fun keepRedownload(session: String, keep: String, folder: String) = "{}"
                override fun keepDelta(result: String, keep: String) = "{}"
                override fun inspectBuildCheckpoint(
                    paths: Array<String>, runId: String, attemptId: String, identity: String,
                ) = "{}"
                override fun copyCompletedCheckpoint(
                    paths: Array<String>, runId: String, identity: String, prior: String, completionSha256: String,
                ) = "{}"
                override fun finalizationPlan(result: String, remove: Boolean) = "{}"
                override fun resultCounts(summary: String) = "{}"
            })

            val pyCalls = mutableListOf<RecordedCall>()
            val chaquopy = ChaquopyEngineHost(
                engineRoot = { engine },
                bridgeCall = { name, args ->
                    pyCalls += RecordedCall(name, args.toList())
                    if (name == "removal_bytes") "4096" else "{}"
                },
                axmlIsDebuggable = { false },
                detachFd = { 99 },
            )

            assertEquals(4096L, jni.removalBytes(session, keep))
            assertEquals(4096L, chaquopy.removalBytes(session, keep))

            assertEquals(
                listOf(RecordedCall("removalBytes", listOf(session.canonicalPath, keep.canonicalPath))),
                jniCalls,
            )
            assertEquals(
                listOf(RecordedCall("removal_bytes", listOf(engine.canonicalPath, keep.canonicalPath, session.canonicalPath))),
                pyCalls,
            )
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun `both adapters canonicalize paths and preserve argument order across all engine operations`() {
        val root = createTempDirectory("engine-host-all").toFile()
        try {
            val engine = File(root, "a/../engine")
            val session = File(root, "a/../session")
            val apk = File(root, "a/../normal.apk")
            val keep = File(root, "a/../keep")
            val folder = File(root, "a/../folder")
            val prior = File(root, "a/../prior")
            val result = File(root, "a/../result")

            val jniCalls = mutableListOf<RecordedCall>()
            val jni = JniEngineHost(object : JniEngineHost.NativeBindings {
                override fun preflight(root: String): String {
                    jniCalls += RecordedCall("preflight", listOf(root)); return "ok"
                }
                override fun manifestDebuggable(manifest: ByteArray): String {
                    jniCalls += RecordedCall("manifestDebuggable", listOf(manifest.size)); return "true"
                }
                override fun prepareGameApks(
                    engine: String, source: String, destination: String,
                    certificate: ByteArray, publicKey: ByteArray, signer: (ByteArray) -> ByteArray,
                ) = "{}"
                override fun unpackSnapshotStream(input: java.io.InputStream, destination: String, budget: Long) = "{}"
                override fun beginSnapshotAttempt(session: String, runId: String): String {
                    jniCalls += RecordedCall("beginSnapshotAttempt", listOf(session, runId)); return "{}"
                }
                override fun snapshotCheckpoint(session: String, runId: String, identity: String, publish: Boolean): String {
                    jniCalls += RecordedCall("snapshotCheckpoint", listOf(session, runId, identity, publish)); return "{}"
                }
                override fun resetCheckpointAttempt(session: String, runId: String, attemptId: String, stage: String): String {
                    jniCalls += RecordedCall("resetCheckpointAttempt", listOf(session, runId, attemptId, stage)); return "{}"
                }
                override fun checkpointIdentity(paths: Array<String>, evidence: Array<String>): String {
                    jniCalls += RecordedCall("checkpointIdentity", listOf(paths.toList(), evidence.toList())); return "{}"
                }
                override fun estimateSnapshotBuild(paths: Array<String>, language: String): String {
                    jniCalls += RecordedCall("estimateSnapshotBuild", listOf(paths.toList(), language)); return "{}"
                }
                override fun removalBytes(session: String, keep: String): String = "0"
                override fun buildCheckpoint(
                    paths: Array<String>, fields: Array<String>, remove: Boolean,
                    clock: () -> String, metrics: (String) -> Unit,
                ): String {
                    jniCalls += RecordedCall("buildCheckpoint", listOf(paths.toList(), fields.toList(), remove)); return "{}"
                }
                override fun redownloadPlan(
                    engine: String, session: String, keep: String, folder: String, metrics: (String) -> Unit,
                ): String {
                    jniCalls += RecordedCall("redownloadPlan", listOf(engine, session, keep, folder)); return "{}"
                }
                override fun redownloadEvidence(keep: String): String {
                    jniCalls += RecordedCall("redownloadEvidence", listOf(keep)); return "{}"
                }
                override fun keepRedownload(session: String, keep: String, folder: String): String {
                    jniCalls += RecordedCall("keepRedownload", listOf(session, keep, folder)); return "{}"
                }
                override fun keepDelta(result: String, keep: String): String {
                    jniCalls += RecordedCall("keepDelta", listOf(result, keep)); return "{}"
                }
                override fun inspectBuildCheckpoint(
                    paths: Array<String>, runId: String, attemptId: String, identity: String,
                ): String {
                    jniCalls += RecordedCall("inspectBuildCheckpoint", listOf(paths.toList(), runId, attemptId, identity)); return "{}"
                }
                override fun copyCompletedCheckpoint(
                    paths: Array<String>, runId: String, identity: String, prior: String, completionSha256: String,
                ): String {
                    jniCalls += RecordedCall("copyCompletedCheckpoint", listOf(paths.toList(), runId, identity, prior, completionSha256)); return "{}"
                }
                override fun finalizationPlan(result: String, remove: Boolean): String {
                    jniCalls += RecordedCall("finalizationPlan", listOf(result, remove)); return "{}"
                }
                override fun resultCounts(summary: String): String {
                    jniCalls += RecordedCall("resultCounts", listOf(summary)); return "{}"
                }
            })

            val pyCalls = mutableListOf<RecordedCall>()
            val chaquopy = ChaquopyEngineHost(
                engineRoot = { engine },
                bridgeCall = { name, args -> pyCalls += RecordedCall(name, args.toList()); "{}" },
                axmlIsDebuggable = { true },
                detachFd = { 99 },
            )

            val hosts: List<EngineHost> = listOf(jni, chaquopy)
            for (host in hosts) {
                host.preflight(engine)
                host.diagnostics(engine)
                assertEquals("true", host.manifestDebuggable(byteArrayOf(1, 2, 3)))
                host.beginSnapshotAttempt(session, "run-1")
                host.snapshotCheckpoint(session, "run-1", "{\"id\":1}", true)
                host.resetCheckpointAttempt(session, "run-1", "att-1", "snapshot")
                host.checkpointIdentity(engine, session, apk, keep, arrayOf("e1", "e2"))
                host.estimateSnapshotBuild(engine, session, apk, keep, "en")
                host.buildCheckpoint(engine, session, apk, keep, "run-1", "rec-1", "id", "{}", false, { "t" }, {})
                host.redownloadPlan(engine, session, keep, folder, {})
                host.redownloadEvidence(keep)
                host.keepRedownload(session, keep, folder)
                host.keepDelta(result, keep)
                host.inspectBuildCheckpoint(engine, session, apk, keep, "run-1", "att-1", "{}")
                host.copyCompletedCheckpoint(engine, session, apk, keep, "run-1", "{}", prior, "sha")
                host.finalizationPlan(result, true)
                host.resultCounts("{\"ok\":true}")
            }

            val e = engine.canonicalPath
            val s = session.canonicalPath
            val a = apk.canonicalPath
            val k = keep.canonicalPath
            val f = folder.canonicalPath
            val p = prior.canonicalPath
            val r = result.canonicalPath
            val paths = listOf(e, s, a, k)

            assertTrue(jniCalls.contains(RecordedCall("preflight", listOf(e))))
            assertTrue(jniCalls.contains(RecordedCall("checkpointIdentity", listOf(paths, listOf("e1", "e2")))))
            assertTrue(jniCalls.contains(RecordedCall("estimateSnapshotBuild", listOf(paths, "en"))))
            assertTrue(jniCalls.contains(RecordedCall("buildCheckpoint", listOf(paths, listOf("run-1", "rec-1", "id", "{}"), false))))
            assertTrue(jniCalls.contains(RecordedCall("redownloadPlan", listOf(e, s, k, f))))
            assertTrue(jniCalls.contains(RecordedCall("redownloadEvidence", listOf(k))))
            assertTrue(jniCalls.contains(RecordedCall("keepRedownload", listOf(s, k, f))))
            assertTrue(jniCalls.contains(RecordedCall("keepDelta", listOf(r, k))))
            assertTrue(jniCalls.contains(RecordedCall("inspectBuildCheckpoint", listOf(paths, "run-1", "att-1", "{}"))))
            assertTrue(jniCalls.contains(RecordedCall("copyCompletedCheckpoint", listOf(paths, "run-1", "{}", p, "sha"))))
            assertTrue(jniCalls.contains(RecordedCall("finalizationPlan", listOf(r, true))))
            assertTrue(jniCalls.contains(RecordedCall("resultCounts", listOf("{\"ok\":true}"))))

            assertTrue(pyCalls.contains(RecordedCall("engine_preflight", listOf(e))))
            assertTrue(pyCalls.contains(RecordedCall("diagnostics", listOf(e))))
            assertTrue(pyCalls.contains(RecordedCall("checkpoint_identity", listOf(e, s, a, k, "e1", "e2"))))
            assertTrue(pyCalls.contains(RecordedCall("estimate_snapshot_build", listOf(e, s, a, "en", k))))
            assertTrue(pyCalls.contains(RecordedCall("build_checkpoint", listOf(e, s, "run-1", a, "rec-1", "id", k, "{}", false))))
            assertTrue(pyCalls.contains(RecordedCall("redownload_plan", listOf(e, s, k, f))))
            assertTrue(pyCalls.contains(RecordedCall("redownload_evidence", listOf(e, k))))
            assertTrue(pyCalls.contains(RecordedCall("keep_redownload", listOf(e, s, k, f))))
            assertTrue(pyCalls.contains(RecordedCall("keep_delta", listOf(e, r, k))))
            assertTrue(pyCalls.contains(RecordedCall("inspect_build_checkpoint", listOf(e, s, "run-1", "att-1", a, k, "{}"))))
            assertTrue(pyCalls.contains(RecordedCall("copy_completed_checkpoint", listOf(e, s, "run-1", a, k, "{}", p, "sha"))))
            assertTrue(pyCalls.contains(RecordedCall("finalization_plan", listOf(e, r, true))))
            assertTrue(pyCalls.contains(RecordedCall("result_counts", listOf(e, "{\"ok\":true}"))))
        } finally {
            root.deleteRecursively()
        }
    }
}
