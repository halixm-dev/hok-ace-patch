package dev.halixm.hokacepatcher

import android.content.Context
import android.os.ParcelFileDescriptor
import com.chaquo.python.Python
import com.chaquo.python.android.AndroidPlatform
import java.io.File
import java.io.InputStream

/**
 * Single host boundary for every Android patcher engine operation.
 *
 * Both adapters ([JniEngineHost] and [ChaquopyEngineHost]) canonicalize all [File] arguments with
 * [File.getCanonicalPath] and translate each method's parameters into the exact argument order expected
 * by the underlying runtime (`NativeEngine` vs `android_bridge`).
 */
interface EngineHost {
    fun preflight(engine: File): String
    fun diagnostics(engine: File): String
    fun manifestDebuggable(manifest: ByteArray): String
    fun prepareGameApks(engine: File, source: File, destination: File, signer: GameSigner): String
    fun unpackSnapshotStream(readEnd: ParcelFileDescriptor, destination: File, budget: Long): String
    fun beginSnapshotAttempt(session: File, runId: String): String
    fun snapshotCheckpoint(session: File, runId: String, identityJson: String, publish: Boolean): String
    fun resetCheckpointAttempt(session: File, runId: String, attemptId: String, stage: String): String
    fun checkpointIdentity(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        evidence: Array<String>,
    ): String

    fun estimateSnapshotBuild(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        language: String,
    ): String

    fun removalBytes(session: File, keep: File): Long

    fun buildCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        recoveryId: String,
        language: String,
        identityJson: String,
        remove: Boolean,
        clock: () -> String,
        metrics: (String) -> Unit,
    ): String

    fun redownloadPlan(
        engine: File,
        session: File,
        keep: File,
        folder: File,
        metrics: (String) -> Unit,
    ): String

    fun redownloadEvidence(keep: File): String
    fun keepRedownload(session: File, keep: File, folder: File): String
    fun keepDelta(result: File, keep: File): String

    fun inspectBuildCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        attemptId: String,
        identityJson: String,
    ): String

    fun copyCompletedCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        identityJson: String,
        priorResultRoot: File,
        completionSha256: String,
    ): String

    fun finalizationPlan(resultRoot: File, remove: Boolean): String
    fun resultCounts(summaryJson: String): String
}

/** Native JNI adapter backed by [NativeEngine]. */
class JniEngineHost internal constructor(
    private val bindings: NativeBindings,
    private val trace: (String, () -> String) -> String = { _, block -> block() },
) : EngineHost {
    constructor() : this(DefaultNativeBindings, { name, block -> DiagnosticTrace.timed("engine", name, block) })

    internal interface NativeBindings {
        fun preflight(root: String): String
        fun manifestDebuggable(manifest: ByteArray): String
        fun prepareGameApks(
            engine: String,
            source: String,
            destination: String,
            certificate: ByteArray,
            publicKey: ByteArray,
            signer: (ByteArray) -> ByteArray,
        ): String

        fun unpackSnapshotStream(input: InputStream, destination: String, budget: Long): String
        fun beginSnapshotAttempt(session: String, runId: String): String
        fun snapshotCheckpoint(session: String, runId: String, identity: String, publish: Boolean): String
        fun resetCheckpointAttempt(session: String, runId: String, attemptId: String, stage: String): String
        fun checkpointIdentity(paths: Array<String>, evidence: Array<String>): String
        fun estimateSnapshotBuild(paths: Array<String>, language: String): String
        fun removalBytes(session: String, keep: String): String
        fun buildCheckpoint(
            paths: Array<String>,
            fields: Array<String>,
            remove: Boolean,
            clock: () -> String,
            metrics: (String) -> Unit,
        ): String

        fun redownloadPlan(
            engine: String,
            session: String,
            keep: String,
            folder: String,
            metrics: (String) -> Unit,
        ): String

        fun redownloadEvidence(keep: String): String
        fun keepRedownload(session: String, keep: String, folder: String): String
        fun keepDelta(result: String, keep: String): String
        fun inspectBuildCheckpoint(paths: Array<String>, runId: String, attemptId: String, identity: String): String
        fun copyCompletedCheckpoint(
            paths: Array<String>,
            runId: String,
            identity: String,
            prior: String,
            completionSha256: String,
        ): String

        fun finalizationPlan(result: String, remove: Boolean): String
        fun resultCounts(summary: String): String
    }

    private object DefaultNativeBindings : NativeBindings {
        override fun preflight(root: String) = NativeEngine.preflight(root)
        override fun manifestDebuggable(manifest: ByteArray) = NativeEngine.manifestDebuggable(manifest)
        override fun prepareGameApks(
            engine: String,
            source: String,
            destination: String,
            certificate: ByteArray,
            publicKey: ByteArray,
            signer: (ByteArray) -> ByteArray,
        ) = NativeEngine.prepareGameApks(engine, source, destination, certificate, publicKey, signer)

        override fun unpackSnapshotStream(input: InputStream, destination: String, budget: Long) =
            NativeEngine.unpackSnapshotStream(input, destination, budget)

        override fun beginSnapshotAttempt(session: String, runId: String) =
            NativeEngine.beginSnapshotAttempt(session, runId)

        override fun snapshotCheckpoint(session: String, runId: String, identity: String, publish: Boolean) =
            NativeEngine.snapshotCheckpoint(session, runId, identity, publish)

        override fun resetCheckpointAttempt(session: String, runId: String, attemptId: String, stage: String) =
            NativeEngine.resetCheckpointAttempt(session, runId, attemptId, stage)

        override fun checkpointIdentity(paths: Array<String>, evidence: Array<String>) =
            NativeEngine.checkpointIdentity(paths, evidence)

        override fun estimateSnapshotBuild(paths: Array<String>, language: String) =
            NativeEngine.estimateSnapshotBuild(paths, language)

        override fun removalBytes(session: String, keep: String) = NativeEngine.removalBytes(session, keep)

        override fun buildCheckpoint(
            paths: Array<String>,
            fields: Array<String>,
            remove: Boolean,
            clock: () -> String,
            metrics: (String) -> Unit,
        ) = NativeEngine.buildCheckpoint(paths, fields, remove, clock, metrics)

        override fun redownloadPlan(
            engine: String,
            session: String,
            keep: String,
            folder: String,
            metrics: (String) -> Unit,
        ) = NativeEngine.redownloadPlan(engine, session, keep, folder, metrics)

        override fun redownloadEvidence(keep: String) = NativeEngine.redownloadEvidence(keep)
        override fun keepRedownload(session: String, keep: String, folder: String) =
            NativeEngine.keepRedownload(session, keep, folder)

        override fun keepDelta(result: String, keep: String) = NativeEngine.keepDelta(result, keep)
        override fun inspectBuildCheckpoint(paths: Array<String>, runId: String, attemptId: String, identity: String) =
            NativeEngine.inspectBuildCheckpoint(paths, runId, attemptId, identity)

        override fun copyCompletedCheckpoint(
            paths: Array<String>,
            runId: String,
            identity: String,
            prior: String,
            completionSha256: String,
        ) = NativeEngine.copyCompletedCheckpoint(paths, runId, identity, prior, completionSha256)

        override fun finalizationPlan(result: String, remove: Boolean) = NativeEngine.finalizationPlan(result, remove)
        override fun resultCounts(summary: String) = NativeEngine.resultCounts(summary)
    }

    private fun checkpointPaths(engine: File, session: File, buildApk: File, keep: File): Array<String> =
        arrayOf(engine.canonicalPath, session.canonicalPath, buildApk.canonicalPath, keep.canonicalPath)

    override fun preflight(engine: File): String =
        trace("engine_preflight") { bindings.preflight(engine.canonicalPath) }

    override fun diagnostics(engine: File): String =
        trace("engine_preflight") { bindings.preflight(engine.canonicalPath) }

    override fun manifestDebuggable(manifest: ByteArray): String =
        bindings.manifestDebuggable(manifest)

    override fun prepareGameApks(engine: File, source: File, destination: File, signer: GameSigner): String =
        trace("prepare_game_apks") {
            bindings.prepareGameApks(
                engine.canonicalPath,
                source.canonicalPath,
                destination.canonicalPath,
                signer.certificateDer,
                signer.publicKeyDer,
                signer::sign,
            )
        }

    override fun unpackSnapshotStream(readEnd: ParcelFileDescriptor, destination: File, budget: Long): String =
        ParcelFileDescriptor.AutoCloseInputStream(readEnd).use { input ->
            trace("unpack_snapshot_stream") {
                bindings.unpackSnapshotStream(input, destination.canonicalPath, budget)
            }
        }

    override fun beginSnapshotAttempt(session: File, runId: String): String =
        trace("begin_snapshot_attempt") { bindings.beginSnapshotAttempt(session.canonicalPath, runId) }

    override fun snapshotCheckpoint(session: File, runId: String, identityJson: String, publish: Boolean): String =
        trace("snapshot_checkpoint") { bindings.snapshotCheckpoint(session.canonicalPath, runId, identityJson, publish) }

    override fun resetCheckpointAttempt(session: File, runId: String, attemptId: String, stage: String): String =
        trace("reset_checkpoint_attempt") {
            bindings.resetCheckpointAttempt(session.canonicalPath, runId, attemptId, stage)
        }

    override fun checkpointIdentity(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        evidence: Array<String>,
    ): String = trace("checkpoint_identity") {
        bindings.checkpointIdentity(checkpointPaths(engine, session, buildApk, keep), evidence)
    }

    override fun estimateSnapshotBuild(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        language: String,
    ): String = trace("estimate_snapshot_build") {
        bindings.estimateSnapshotBuild(checkpointPaths(engine, session, buildApk, keep), language)
    }

    override fun removalBytes(session: File, keep: File): Long =
        trace("removal_bytes") { bindings.removalBytes(session.canonicalPath, keep.canonicalPath) }.toLong()

    override fun buildCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        recoveryId: String,
        language: String,
        identityJson: String,
        remove: Boolean,
        clock: () -> String,
        metrics: (String) -> Unit,
    ): String = trace("build_checkpoint") {
        bindings.buildCheckpoint(
            checkpointPaths(engine, session, buildApk, keep),
            arrayOf(runId, recoveryId, language, identityJson),
            remove,
            clock,
            metrics,
        )
    }

    override fun redownloadPlan(
        engine: File,
        session: File,
        keep: File,
        folder: File,
        metrics: (String) -> Unit,
    ): String = trace("redownload_plan") {
        bindings.redownloadPlan(
            engine.canonicalPath,
            session.canonicalPath,
            keep.canonicalPath,
            folder.canonicalPath,
            metrics,
        )
    }

    override fun redownloadEvidence(keep: File): String =
        trace("redownload_evidence") { bindings.redownloadEvidence(keep.canonicalPath) }

    override fun keepRedownload(session: File, keep: File, folder: File): String =
        trace("keep_redownload") {
            bindings.keepRedownload(session.canonicalPath, keep.canonicalPath, folder.canonicalPath)
        }

    override fun keepDelta(result: File, keep: File): String =
        trace("keep_delta") { bindings.keepDelta(result.canonicalPath, keep.canonicalPath) }

    override fun inspectBuildCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        attemptId: String,
        identityJson: String,
    ): String = trace("inspect_build_checkpoint") {
        bindings.inspectBuildCheckpoint(
            checkpointPaths(engine, session, buildApk, keep),
            runId,
            attemptId,
            identityJson,
        )
    }

    override fun copyCompletedCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        identityJson: String,
        priorResultRoot: File,
        completionSha256: String,
    ): String = trace("copy_completed_checkpoint") {
        bindings.copyCompletedCheckpoint(
            checkpointPaths(engine, session, buildApk, keep),
            runId,
            identityJson,
            priorResultRoot.canonicalPath,
            completionSha256,
        )
    }

    override fun finalizationPlan(resultRoot: File, remove: Boolean): String =
        trace("finalization_plan") { bindings.finalizationPlan(resultRoot.canonicalPath, remove) }

    override fun resultCounts(summaryJson: String): String =
        trace("result_counts") { bindings.resultCounts(summaryJson) }
}

/** Chaquopy Python adapter backed by `android_bridge` and `axml_set_debuggable`. */
class ChaquopyEngineHost internal constructor(
    private val engineRoot: () -> File,
    private val bridgeCall: (String, Array<out Any>) -> String,
    private val axmlIsDebuggable: (ByteArray) -> Boolean,
    private val detachFd: (ParcelFileDescriptor) -> Int = { it.detachFd() },
) : EngineHost {
    constructor(context: Context, engineRoot: () -> File = { EngineAssets.prepare(context) }) : this(
        engineRoot = engineRoot,
        bridgeCall = { name, arguments ->
            if (!Python.isStarted()) Python.start(AndroidPlatform(context))
            DiagnosticTrace.timed("engine", name) {
                Python.getInstance().getModule("android_bridge").callAttr(name, *arguments).toString()
            }
        },
        axmlIsDebuggable = { manifest ->
            if (!Python.isStarted()) Python.start(AndroidPlatform(context))
            Python.getInstance().getModule("axml_set_debuggable").callAttr("is_debuggable", manifest).toBoolean()
        },
    )

    private fun enginePath(): String = engineRoot().canonicalPath

    override fun preflight(engine: File): String =
        bridgeCall("engine_preflight", arrayOf(engine.canonicalPath))

    override fun diagnostics(engine: File): String =
        bridgeCall("diagnostics", arrayOf(engine.canonicalPath))

    override fun manifestDebuggable(manifest: ByteArray): String =
        axmlIsDebuggable(manifest).toString()

    override fun prepareGameApks(engine: File, source: File, destination: File, signer: GameSigner): String =
        bridgeCall(
            "prepare_game_apks",
            arrayOf(engine.canonicalPath, source.canonicalPath, destination.canonicalPath, signer),
        )

    override fun unpackSnapshotStream(readEnd: ParcelFileDescriptor, destination: File, budget: Long): String =
        bridgeCall(
            "unpack_snapshot_stream",
            arrayOf(enginePath(), detachFd(readEnd), destination.canonicalPath, budget),
        )

    override fun beginSnapshotAttempt(session: File, runId: String): String =
        bridgeCall("begin_snapshot_attempt", arrayOf(enginePath(), session.canonicalPath, runId))

    override fun snapshotCheckpoint(session: File, runId: String, identityJson: String, publish: Boolean): String =
        bridgeCall(
            "snapshot_checkpoint",
            arrayOf(enginePath(), session.canonicalPath, runId, identityJson, publish),
        )

    override fun resetCheckpointAttempt(session: File, runId: String, attemptId: String, stage: String): String =
        bridgeCall(
            "reset_checkpoint_attempt",
            arrayOf(enginePath(), session.canonicalPath, runId, attemptId, stage),
        )

    override fun checkpointIdentity(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        evidence: Array<String>,
    ): String = bridgeCall(
        "checkpoint_identity",
        arrayOf(engine.canonicalPath, session.canonicalPath, buildApk.canonicalPath, keep.canonicalPath, *evidence),
    )

    override fun estimateSnapshotBuild(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        language: String,
    ): String = bridgeCall(
        "estimate_snapshot_build",
        arrayOf(engine.canonicalPath, session.canonicalPath, buildApk.canonicalPath, language, keep.canonicalPath),
    )

    override fun removalBytes(session: File, keep: File): Long =
        bridgeCall("removal_bytes", arrayOf(enginePath(), keep.canonicalPath, session.canonicalPath)).toLong()

    override fun buildCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        recoveryId: String,
        language: String,
        identityJson: String,
        remove: Boolean,
        clock: () -> String,
        metrics: (String) -> Unit,
    ): String = bridgeCall(
        "build_checkpoint",
        arrayOf(
            engine.canonicalPath,
            session.canonicalPath,
            runId,
            buildApk.canonicalPath,
            recoveryId,
            language,
            keep.canonicalPath,
            identityJson,
            remove,
        ),
    )

    override fun redownloadPlan(
        engine: File,
        session: File,
        keep: File,
        folder: File,
        metrics: (String) -> Unit,
    ): String = bridgeCall(
        "redownload_plan",
        arrayOf(engine.canonicalPath, session.canonicalPath, keep.canonicalPath, folder.canonicalPath),
    )

    override fun redownloadEvidence(keep: File): String =
        bridgeCall("redownload_evidence", arrayOf(enginePath(), keep.canonicalPath))

    override fun keepRedownload(session: File, keep: File, folder: File): String =
        bridgeCall(
            "keep_redownload",
            arrayOf(enginePath(), session.canonicalPath, keep.canonicalPath, folder.canonicalPath),
        )

    override fun keepDelta(result: File, keep: File): String =
        bridgeCall("keep_delta", arrayOf(enginePath(), result.canonicalPath, keep.canonicalPath))

    override fun inspectBuildCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        attemptId: String,
        identityJson: String,
    ): String = bridgeCall(
        "inspect_build_checkpoint",
        arrayOf(
            engine.canonicalPath,
            session.canonicalPath,
            runId,
            attemptId,
            buildApk.canonicalPath,
            keep.canonicalPath,
            identityJson,
        ),
    )

    override fun copyCompletedCheckpoint(
        engine: File,
        session: File,
        buildApk: File,
        keep: File,
        runId: String,
        identityJson: String,
        priorResultRoot: File,
        completionSha256: String,
    ): String = bridgeCall(
        "copy_completed_checkpoint",
        arrayOf(
            engine.canonicalPath,
            session.canonicalPath,
            runId,
            buildApk.canonicalPath,
            keep.canonicalPath,
            identityJson,
            priorResultRoot.canonicalPath,
            completionSha256,
        ),
    )

    override fun finalizationPlan(resultRoot: File, remove: Boolean): String =
        bridgeCall("finalization_plan", arrayOf(enginePath(), resultRoot.canonicalPath, remove))

    override fun resultCounts(summaryJson: String): String =
        bridgeCall("result_counts", arrayOf(enginePath(), summaryJson))
}

/** Single factory selecting the build's [EngineHost] implementation. */
object EngineHosts {
    fun create(context: Context, engineRoot: () -> File = { EngineAssets.prepare(context) }): EngineHost =
        if (BuildConfig.NATIVE_ENGINE_HOST) JniEngineHost() else ChaquopyEngineHost(context, engineRoot)
}
