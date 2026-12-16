package dev.halixm.hokacepatcher

import android.content.Context
import android.content.ContextWrapper
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.security.MessageDigest
import java.util.UUID
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Captures authentic, sanitized Kotlin saved-state fixtures on a real Android device across
 * all durable boundaries listed in Ticket 06 (`.scratch/flutter-cutover/issues/06-saved-state-fixtures.md`).
 *
 * Uses an isolated `cacheDir/saved-state-fixtures/<boundary>/files` root via [ContextWrapper] so the
 * device's real `filesDir` and `shared_prefs` are never modified.
 */
class SavedStateFixturesCaptureTest {

    private companion object {
        const val SYNTHETIC_DEVICE = "fixture-device-0000000000000000"
        const val SYNTHETIC_WORK_ROOT = "/data/user/0/dev.halixm.hokacepatcher/files"
        const val SYNTHETIC_FINGERPRINT = "fixture/device/build:15/AP3A/1:user/release-keys"
        const val GAME_PACKAGE = PrivilegedDeviceService.GAME
        val ENGINE_ID: String = sha256("fixture-engine-v1".toByteArray(Charsets.UTF_8))
        val SOURCE_SHA256: String = sha256("fixture-source-apk".toByteArray(Charsets.UTF_8))
        val NORMAL_SHA256: String = sha256("fixture-normal-apk".toByteArray(Charsets.UTF_8))
        val ACCESS_SHA256: String = sha256("fixture-access-apk".toByteArray(Charsets.UTF_8))
        val CERT_SHA256: String = sha256("fixture-official-source-cert".toByteArray(Charsets.UTF_8))
        const val STABLE_CERT_SHA256: String = GameSigner.CERTIFICATE_SHA256

        fun sha256(bytes: ByteArray): String =
            MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
    }

    private class IsolatedContext(base: Context, private val rootFiles: File) : ContextWrapper(base) {
        override fun getFilesDir(): File = rootFiles.also { DurableFiles.createDirectories(it) }
        override fun getApplicationContext(): Context = this
    }

    private fun apkIdentityJson(sha256: String, certSha256: String, debuggable: Boolean): JSONObject =
        JSONObject()
            .put("bytes", 1024L)
            .put("sha256", sha256)
            .put("package", GAME_PACKAGE)
            .put("version_code", 1090001L)
            .put("version_name", "1.9.0.1")
            .put("certificate_sha256", certSha256)
            .put("debuggable", debuggable)

    private fun writeSanitizedSharedPrefs(boundaryDir: File, provider: String = "shizuku", language: String = "en") {
        val prefsDir = File(boundaryDir, "shared_prefs")
        DurableFiles.createDirectories(prefsDir)
        DurableFiles.writeAtomic(
            File(prefsDir, "shell-provider.xml"),
            """<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="provider">$provider</string>
</map>
""".toByteArray(Charsets.UTF_8),
        )
        DurableFiles.writeAtomic(
            File(prefsDir, "worker-starter.xml"),
            """<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <boolean name="own:$SYNTHETIC_FINGERPRINT:13:1300" value="true" />
</map>
""".toByteArray(Charsets.UTF_8),
        )
        DurableFiles.writeAtomic(
            File(prefsDir, "wireless-debugging.xml"),
            """<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <boolean name="paired" value="false" />
</map>
""".toByteArray(Charsets.UTF_8),
        )
        DurableFiles.writeAtomic(
            File(prefsDir, "patch-language.xml"),
            """<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="language">$language</string>
</map>
""".toByteArray(Charsets.UTF_8),
        )
        DurableFiles.writeAtomic(
            File(prefsDir, "notifications.xml"),
            """<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <boolean name="permission_asked" value="true" />
</map>
""".toByteArray(Charsets.UTF_8),
        )
    }

    private fun stagePreparation(filesDir: File): JSONObject {
        val prepId = UUID.randomUUID().toString()
        val prepDir = File(filesDir, "preparations/$prepId")
        DurableFiles.createDirectories(File(prepDir, "apks"))
        val source = apkIdentityJson(SOURCE_SHA256, CERT_SHA256, debuggable = false)
        val normal = apkIdentityJson(NORMAL_SHA256, STABLE_CERT_SHA256, debuggable = false)
        val access = apkIdentityJson(ACCESS_SHA256, STABLE_CERT_SHA256, debuggable = true)
        val receipt = JSONObject()
            .put("schema", 1)
            .put("source", source)
            .put("normal", normal)
            .put("access", access)
            .put("engine_id", ENGINE_ID)
            .put("label_warning", false)
        val receiptFile = File(prepDir, "receipt.json")
        val receiptBytes = receipt.toString().toByteArray(Charsets.UTF_8)
        DurableFiles.writeAtomic(receiptFile, receiptBytes)

        val recoveryDir = File(filesDir, "recovery/$NORMAL_SHA256")
        DurableFiles.createDirectories(recoveryDir)
        DurableFiles.writeAtomic(File(recoveryDir, "identity.json"), normal.toString().toByteArray(Charsets.UTF_8))

        return JSONObject()
            .put("id", prepId)
            .put("receipt_sha256", sha256(receiptBytes))
            .put("root", false)
            .put("source", source)
            .put("normal", normal)
            .put("access", access)
    }

    private fun claimRun(ctx: Context, store: RunStore, prep: JSONObject, action: String): RunStore.Run {
        val run = store.start(action, "en", ShellProvider.SHIZUKU, RunStore.Target.local(ctx))
        store.bind(run.id, prep)
        return RunStore.coordinator(ctx) {
            store.claim(run.id, action, ShellProvider.SHIZUKU)
        }
    }

    private fun stageSnapshot(journalDir: File, runId: String): Pair<String, String> {
        val snapshotDir = File(journalDir, "snapshot")
        val pkgDir = File(snapshotDir, "packages/1")
        DurableFiles.createDirectories(pkgDir)
        val samplePayload = "fixture-snapshot-table".toByteArray(Charsets.UTF_8)
        val sampleHash = sha256(samplePayload)
        val manifest = JSONObject()
            .put("schema", 1)
            .put(
                "files",
                JSONObject().put(
                    "packages/1/1_0.db",
                    JSONObject().put("bytes", samplePayload.size).put("sha256", sampleHash),
                ),
            )
            .put("directories", JSONArray().put("1"))
        val manifestBytes = ArtifactReceipts.canonical(manifest).toByteArray(Charsets.UTF_8)
        DurableFiles.writeAtomic(File(snapshotDir, "manifest.json"), manifestBytes)

        val receipt = JSONObject()
            .put("schema", 1)
            .put("committed", true)
            .put("run_id", runId)
            .put("stage", "snapshot")
            .put("input_key", sha256("snapshot-input".toByteArray(Charsets.UTF_8)))
            .put("producer_key", ENGINE_ID)
        DurableFiles.writeAtomic(
            File(snapshotDir, ArtifactReceipts.NAME),
            ArtifactReceipts.canonical(receipt).toByteArray(Charsets.UTF_8),
        )
        return sha256(manifestBytes) to sampleHash
    }

    private fun stageBuildAttempt(
        ctx: Context,
        journal: SessionJournal,
        runId: String,
        sampleHash: String,
    ): String {
        val attemptId = UUID.randomUUID().toString()
        val attemptDir = File(journal.directory, "build-attempts/$attemptId")
        val resultDir = File(attemptDir, "result")
        DurableFiles.createDirectories(resultDir)

        val deltaBytes = "fixture-pristine-delta-v1".toByteArray(Charsets.UTF_8)
        val deltaFile = File(resultDir, PristineDelta.SESSION_DELTA)
        DurableFiles.writeAtomic(deltaFile, deltaBytes)
        val deltaHash = sha256(deltaBytes)

        val stagedFileBytes = "fixture-staged-table".toByteArray(Charsets.UTF_8)
        val stagedHash = sha256(stagedFileBytes)
        val stagedHashes = JSONObject().put("packages/1/1_0.db", stagedHash)
        val stagedHashesBytes = ArtifactReceipts.canonical(stagedHashes).toByteArray(Charsets.UTF_8)
        DurableFiles.writeAtomic(File(resultDir, "staged-hashes.json"), stagedHashesBytes)

        val summary = JSONObject()
            .put("schema", 1)
            .put("counts", JSONObject().put("text_tables", 12).put("applied_textures", 3))
        DurableFiles.writeAtomic(
            File(resultDir, "bridge-summary.json"),
            ArtifactReceipts.canonical(summary).toByteArray(Charsets.UTF_8),
        )

        val buildReceipt = JSONObject()
            .put("schema", 1)
            .put("committed", true)
            .put("run_id", runId)
            .put("stage", "staged")
            .put("input_key", sha256("build-input".toByteArray(Charsets.UTF_8)))
            .put("producer_key", ENGINE_ID)
        DurableFiles.writeAtomic(
            File(resultDir, ArtifactReceipts.NAME),
            ArtifactReceipts.canonical(buildReceipt).toByteArray(Charsets.UTF_8),
        )

        val plan = JSONObject()
            .put("schema", 1)
            .put("remove", false)
            .put("delta_sha256", deltaHash)
            .put("staged_hashes", JSONArray().put(stagedHash))
            .put("files", JSONObject().put("packages/1/1_0.db", sampleHash))
            .put("redownload_done", JSONObject.NULL)
        journal.record(JSONObject().put("build_attempt", attemptId))
        PristineDelta.seal(ctx, journal, plan)
        return attemptId
    }

    private fun stagePristineActive(filesDir: File, stagedHash: String) {
        val pristineDir = File(filesDir, "pristine")
        DurableFiles.createDirectories(pristineDir)
        DurableFiles.writeAtomic(
            File(pristineDir, "delta.bin"),
            "fixture-active-pristine-delta".toByteArray(Charsets.UTF_8),
        )
        val record = JSONObject().put("schema", 1).put("sha256", JSONArray().put(stagedHash))
        DurableFiles.writeAtomic(
            File(pristineDir, "staged-hashes.json"),
            ArtifactReceipts.canonical(record).toByteArray(Charsets.UTF_8),
        )
    }

    private fun stageRedownloadPlan(
        filesDir: File,
        journal: SessionJournal,
        runId: String,
        authKey: String,
        sampleHash: String,
        manifestSha256: String,
    ): Pair<String, String> {
        val planId = UUID.randomUUID().toString()
        val planDir = File(journal.directory, "redownload-plans/$planId")
        DurableFiles.createDirectories(planDir)
        val stagedHashes = JSONObject().put("packages/1/1_0.db", sampleHash)
        DurableFiles.writeAtomic(
            File(planDir, "staged-hashes.json"),
            ArtifactReceipts.canonical(stagedHashes).toByteArray(Charsets.UTF_8),
        )
        val plan = JSONObject()
            .put("schema", 1)
            .put("kind", "redownload")
            .put("run_id", runId)
            .put("session_id", journal.id)
            .put("authorization_key", authKey)
            .put("action", "translate")
            .put(
                "target",
                JSONObject()
                    .put("device", SYNTHETIC_DEVICE)
                    .put("android_user", 0)
                    .put("package", GAME_PACKAGE)
                    .put("provider", "shizuku"),
            )
            .put("snapshot_manifest_sha256", manifestSha256)
            .put("engine_id", ENGINE_ID)
            .put("producer_key", ENGINE_ID)
            .put(
                "apks",
                JSONObject()
                    .put("recovery_id", NORMAL_SHA256)
                    .put("root", false)
                    .put("access_sha256", ACCESS_SHA256),
            )
            .put("delta", JSONObject.NULL)
            .put("records", JSONObject())
            .put("packages", JSONObject().put("1", JSONObject().put("files", 1).put("bytes", 22)))
            .put("files", JSONObject().put("packages/1/1_0.db", JSONObject().put("bytes", 22).put("sha256", sampleHash)))
            .put("watchdog", JSONObject().put("change", "clear").put("files", JSONObject()))
            .put("consequences", JSONArray().put("Re-download clears affected game files"))
        val planBytes = ArtifactReceipts.canonical(plan).toByteArray(Charsets.UTF_8)
        DurableFiles.writeAtomic(File(planDir, "plan.json"), planBytes)
        return planId to sha256(planBytes)
    }

    private data class BoundarySetup(
        val dir: File,
        val files: File,
        val ctx: Context,
        val store: RunStore,
    )

    private fun prepareBoundary(root: File, targetContext: Context, name: String): BoundarySetup {
        val dir = File(root, name)
        val files = File(dir, "files")
        DurableFiles.createDirectories(files)
        writeSanitizedSharedPrefs(dir)
        val ctx = IsolatedContext(targetContext, files)
        return BoundarySetup(dir, files, ctx, RunStore(ctx))
    }

    private fun writeRunRecord(runFile: File, json: JSONObject) {
        json.remove("record_sha256")
        json.put("record_sha256", ArtifactReceipts.identityKey(json))
        DurableFiles.writeAtomic(
            runFile,
            ArtifactReceipts.canonical(json).toByteArray(Charsets.UTF_8),
        )
    }

    /**
     * Replaces real `Settings.Secure.ANDROID_ID` and temporary `cacheDir` work_root paths in
     * `runs/<id>.json` and `sessions/<id>/journal.json`, recomputing `authorization_key` and
     * `record_sha256` with [ArtifactReceipts.identityKey] so every checksum remains valid.
     */
    private fun sanitizeTree(filesDir: File, realDeviceId: String, rewriteWorkRoot: Boolean = false) {
        val runsDir = File(filesDir, "runs")
        if (runsDir.isDirectory) {
            runsDir.listFiles().orEmpty()
                .filter { it.name.endsWith(".json") }
                .forEach { runFile ->
                    val json = JSONObject(String(DurableFiles.readCommitted(runFile), Charsets.UTF_8))
                    val auth = json.getJSONObject("authorization")
                    val target = auth.getJSONObject("target")
                    if (target.optString("device") == realDeviceId) {
                        target.put("device", SYNTHETIC_DEVICE)
                    }
                    if (rewriteWorkRoot) {
                        auth.put("work_root", SYNTHETIC_WORK_ROOT)
                    }
                    val newAuthKey = ArtifactReceipts.identityKey(auth)
                    json.put("authorization_key", newAuthKey)
                    writeRunRecord(runFile, json)

                    val sessionId = json.getString("session_id")
                    val journalFile = File(filesDir, "sessions/$sessionId/journal.json")
                    if (journalFile.isFile) {
                        val journalJson = JSONObject(String(DurableFiles.readCommitted(journalFile), Charsets.UTF_8))
                        if (journalJson.optInt("schema") == 2) {
                            journalJson.put("authorization_key", newAuthKey)
                            DurableFiles.writeAtomic(
                                journalFile,
                                journalJson.toString().toByteArray(Charsets.UTF_8),
                            )
                        }
                    }

                    val plansDir = File(filesDir, "sessions/$sessionId/redownload-plans")
                    if (plansDir.isDirectory) {
                        plansDir.listFiles().orEmpty().filter { it.isDirectory }.forEach { planDir ->
                            val planFile = File(planDir, "plan.json")
                            if (planFile.isFile) {
                                val planJson = JSONObject(String(DurableFiles.readCommitted(planFile), Charsets.UTF_8))
                                planJson.put("authorization_key", newAuthKey)
                                val planBytes = ArtifactReceipts.canonical(planJson).toByteArray(Charsets.UTF_8)
                                DurableFiles.writeAtomic(planFile, planBytes)
                                val newPlanSha = sha256(planBytes)
                                json.optJSONObject("redownload")?.let { rd ->
                                    if (rd.optString("plan_id") == planDir.name) {
                                        rd.put("plan_sha256", newPlanSha)
                                        writeRunRecord(runFile, json)
                                    }
                                }
                            }
                        }
                    }

                    val finalJson = JSONObject(String(DurableFiles.readCommitted(runFile), Charsets.UTF_8))
                    val finalAuth = finalJson.getJSONObject("authorization")
                    assertEquals(ArtifactReceipts.identityKey(finalAuth), finalJson.getString("authorization_key"))
                    val expectedChecksum = finalJson.remove("record_sha256") as String
                    assertEquals(ArtifactReceipts.identityKey(finalJson), expectedChecksum)
                }
        }
    }

    private fun deleteLocks(dir: File) {
        dir.walkTopDown().filter { it.isFile && it.name.endsWith(".lock") }.forEach { it.delete() }
    }

    private fun verifyAndRecordReopen(
        boundaryDir: File,
        filesDir: File,
        ctx: Context,
        expectedLaunch: AutomaticRoute.Launch,
        expectedStep: AutomaticRoute.Step,
        expectedWait: StopCard.Wait?,
        notes: String,
    ) {
        val runs = RunStore(ctx).pending()
        val patches = SessionJournal.pending(File(filesDir, "sessions"))
        val setups = FirstSetupJournal.pending(ctx)
        val emergency = EmergencyRestoreStore(ctx).snapshot()
            ?.takeIf { it.getString("status") == "verification_pending" }
            ?.getString("id")

        val primaryRun = runs.singleOrNull()
        val setupList = setups.map { AutomaticRoute.Setup(it.id, it.phase == FirstSetupPhase.WAITING_FOR_GAME_UPDATE) }
        val setupReady = primaryRun?.let { r ->
            setups.singleOrNull { it.parentRun == r.id }?.phase == FirstSetupPhase.READY
        } ?: false
        val saved = primaryRun?.let {
            AutomaticRoute.Saved(
                it.id,
                it.action,
                it.lifecycle,
                it.mayContinue,
                it.stopRequested,
                it.retryExhausted,
                setupReady,
            )
        }
        val actualLaunch = AutomaticRoute.onLaunch(saved, runs.size, setupList)
        val routeRuns = runs.map { AutomaticRoute.Run(it.id, it.lifecycle, it.mayContinue, it.sessionId) }
        val actualDecision = AutomaticRoute.choose(
            emergency,
            patches.map { it.id },
            setupList,
            routeRuns,
        )
        val pendingWork = patches.isNotEmpty() || setups.isNotEmpty() || emergency != null
        val actualWait = if (primaryRun != null) {
            StopCard.savedWait(
                null,
                pendingWork,
                primaryRun.mayContinue,
                primaryRun.waiting,
                primaryRun.sourceDownloads,
                primaryRun.redownload?.needsAnswer ?: false,
                primaryRun.redownload?.state,
            )
        } else {
            null
        }

        assertEquals("Launch mismatch for ${boundaryDir.name}", expectedLaunch, actualLaunch)
        assertEquals("Step mismatch for ${boundaryDir.name}", expectedStep, actualDecision.step)
        assertEquals("Wait mismatch for ${boundaryDir.name}", expectedWait, actualWait)

        val reopen = JSONObject()
            .put("boundary", boundaryDir.name)
            .put("launch", actualLaunch.name)
            .put("step", actualDecision.step.name)
            .put("decision_id", actualDecision.id ?: JSONObject.NULL)
            .put("wait", actualWait?.name ?: JSONObject.NULL)
            .put("pending_work", pendingWork)
            .put("notes", notes)
        DurableFiles.writeAtomic(
            File(boundaryDir, "expected-reopen.json"),
            ArtifactReceipts.canonical(reopen).toByteArray(Charsets.UTF_8),
        )
        sanitizeTree(filesDir, "", rewriteWorkRoot = true)
        deleteLocks(filesDir)
    }

    @Test
    fun captureAllDurableBoundaries() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val targetContext = instrumentation.targetContext
        val realTarget = RunStore.Target.local(targetContext)
        val root = File(targetContext.cacheDir.canonicalFile, "saved-state-fixtures")
        if (root.exists()) DurableFiles.deleteTree(root)
        DurableFiles.createDirectories(root)

        // 1. Idle
        run {
            val dir = File(root, "01-idle")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.NONE, AutomaticRoute.Step.PREPARE, null,
                "Idle launch: onLaunch returns NONE; Start tap chooses PREPARE.",
            )
        }

        // 2. Mid-Translate after snapshot
        run {
            val dir = File(root, "02-translate-snapshot")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            val store = RunStore(ctx)
            val prep = stagePreparation(files)
            val claimed = claimRun(ctx, store, prep, "translate")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            stageSnapshot(journal.directory, claimed.id)
            journal.outcome(PatchPhase.SNAPSHOT_ACCESS_INSTALLED)
            journal.outcome(PatchPhase.SNAPSHOT_READY)
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.CONTINUE_RUN, null,
                "Auto-resumes translate; continueExisting reuses verified snapshot and proceeds to buildStage.",
            )
        }

        // 3. Mid-Translate after staging
        run {
            val dir = File(root, "03-translate-staged")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            val store = RunStore(ctx)
            val prep = stagePreparation(files)
            val claimed = claimRun(ctx, store, prep, "translate")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            val (_, sampleHash) = stageSnapshot(journal.directory, claimed.id)
            journal.outcome(PatchPhase.SNAPSHOT_ACCESS_INSTALLED)
            journal.outcome(PatchPhase.SNAPSHOT_READY)
            journal.outcome(PatchPhase.BUILDING)
            stageBuildAttempt(ctx, journal, claimed.id, sampleHash)
            journal.outcome(PatchPhase.STAGED)
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.CONTINUE_RUN, null,
                "Auto-resumes translate; continueExisting reuses snapshot + staged build-receipt and proceeds to apply.",
            )
        }

        // 4a. Mid-Translate mid-apply (dirty packages, before verification -> rollback)
        run {
            val (dir, files, ctx, store) = prepareBoundary(root, targetContext, "04a-translate-mid-apply")
            val prep = stagePreparation(files)
            val claimed = claimRun(ctx, store, prep, "translate")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            val (_, sampleHash) = stageSnapshot(journal.directory, claimed.id)
            journal.outcome(PatchPhase.SNAPSHOT_ACCESS_INSTALLED)
            journal.outcome(PatchPhase.SNAPSHOT_READY)
            journal.outcome(PatchPhase.BUILDING)
            stageBuildAttempt(ctx, journal, claimed.id, sampleHash)
            journal.outcome(PatchPhase.STAGED)
            journal.outcome(PatchPhase.APPLYING)
            journal.intent("write_file", JSONObject().put("path", "packages/1/1_0.db"))
            journal.fileCommitted("packages/1/1_0.db")
            journal.intent("clear_watchdog")
            DurableFiles.writeAtomic(
                File(journal.directory, "recovery-policy.json"),
                JSONObject().put("schema", 1).put("watchdog_absent", false)
                    .put("files", JSONObject()).toString().toByteArray(Charsets.UTF_8),
            )
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.CONTINUE_RUN, null,
                "Auto-resumes translate; dirtyPackages=true causes continueExisting to run recoverWithNormalFallback rollback before continuing.",
            )
        }

        // 4b. Mid-Translate after apply before normal-APK verification (finishApply -> forward completion)
        run {
            val (dir, files, ctx, store) = prepareBoundary(root, targetContext, "04b-translate-post-apply")
            val prep = stagePreparation(files)
            val claimed = claimRun(ctx, store, prep, "translate")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            val (_, sampleHash) = stageSnapshot(journal.directory, claimed.id)
            journal.outcome(PatchPhase.SNAPSHOT_ACCESS_INSTALLED)
            journal.outcome(PatchPhase.SNAPSHOT_READY)
            journal.outcome(PatchPhase.BUILDING)
            stageBuildAttempt(ctx, journal, claimed.id, sampleHash)
            journal.outcome(PatchPhase.STAGED)
            journal.outcome(PatchPhase.APPLYING)
            journal.intent("write_file", JSONObject().put("path", "packages/1/1_0.db"))
            journal.fileCommitted("packages/1/1_0.db")
            val stagedFileBytes = "fixture-staged-table".toByteArray(Charsets.UTF_8)
            val appliedManifest = JSONObject()
                .put("schema", 1)
                .put(
                    "files",
                    JSONObject().put(
                        "packages/1/1_0.db",
                        JSONObject().put("bytes", stagedFileBytes.size).put("sha256", sha256(stagedFileBytes)),
                    ),
                )
                .put("directories", JSONArray().put("1"))
            DurableFiles.writeAtomic(
                File(journal.directory, "applied-manifest.json"),
                appliedManifest.toString().toByteArray(Charsets.UTF_8),
            )
            journal.outcome(
                PatchPhase.RESTORING,
                JSONObject().put("packages_dirty", false).put("patch_payload_verified", true),
            )
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.CONTINUE_RUN, null,
                "Auto-resumes translate; patch_payload_verified=true and applied-manifest.json present causes recoverLocked to finish forward (restore normal APK + finalize).",
            )
        }

        // 5. Stop and Close pending
        run {
            val dir = File(root, "05-stop-pending")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            val store = RunStore(ctx)
            val prep = stagePreparation(files)
            val claimed = claimRun(ctx, store, prep, "translate")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            stageSnapshot(journal.directory, claimed.id)
            journal.outcome(PatchPhase.SNAPSHOT_ACCESS_INSTALLED)
            journal.outcome(PatchPhase.SNAPSHOT_READY)
            journal.outcome(PatchPhase.BUILDING)
            journal.outcome(PatchPhase.STAGED)
            journal.outcome(PatchPhase.APPLYING)
            journal.intent("write_file", JSONObject().put("path", "packages/1/1_0.db"))
            store.stop(claimed.id)
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.STOP, AutomaticRoute.Step.RECOVER_PATCH, null,
                "Stop flow auto-starts: RECOVER_PATCH rolls back dirty files and restores normal APK, then RESOLVE_STOPPED marks run stopped.",
            )
        }

        // 6. Mid-Remove
        run {
            val dir = File(root, "06-remove")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            val store = RunStore(ctx)
            val prep = stagePreparation(files)
            stagePristineActive(files, sha256("fixture-staged-table".toByteArray(Charsets.UTF_8)))
            val claimed = claimRun(ctx, store, prep, "remove")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            journal.record(JSONObject().put("remove", true))
            stageSnapshot(journal.directory, claimed.id)
            journal.outcome(PatchPhase.SNAPSHOT_ACCESS_INSTALLED)
            journal.outcome(PatchPhase.SNAPSHOT_READY)
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.CONTINUE_RUN, null,
                "Auto-resumes remove; continueExisting reuses snapshot and finishes Remove (which drops pristine/delta.bin on finalize).",
            )
        }

        // 7a. Re-download pending (awaiting_consent)
        run {
            val dir = File(root, "07a-redownload-consent")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            val store = RunStore(ctx)
            val prep = stagePreparation(files)
            val claimed = claimRun(ctx, store, prep, "translate")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            val (manifestSha, sampleHash) = stageSnapshot(journal.directory, claimed.id)
            val (planId, planSha) = stageRedownloadPlan(
                files, journal, claimed.id, claimed.authorizationKey, sampleHash, manifestSha,
            )
            RunStore.coordinator(ctx) {
                store.proposeRedownload(claimed.id, planId, planSha, 1, listOf("1"), 22L, automatic = false)
            }
            journal.record(
                JSONObject()
                    .put("redownload_plan", planId)
                    .put("redownload_plan_sha256", planSha)
                    .put("waiting_reason", "redownload_consent"),
            )
            journal.closeUnconfirmed("redownload_consent")
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.CONTINUE_RUN, StopCard.Wait.REDOWNLOAD_ANSWER,
                "MainActivity.resumeSavedAction returns early (redownload.needsAnswer); Home shows Re-download review card.",
            )
        }

        // 7b. Re-download pending (approved)
        run {
            val dir = File(root, "07b-redownload-approved")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            val store = RunStore(ctx)
            val prep = stagePreparation(files)
            val claimed = claimRun(ctx, store, prep, "translate")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            val (manifestSha, sampleHash) = stageSnapshot(journal.directory, claimed.id)
            val (planId, planSha) = stageRedownloadPlan(
                files, journal, claimed.id, claimed.authorizationKey, sampleHash, manifestSha,
            )
            RunStore.coordinator(ctx) {
                store.proposeRedownload(claimed.id, planId, planSha, 1, listOf("1"), 22L, automatic = true)
            }
            journal.record(
                JSONObject()
                    .put("redownload_plan", planId)
                    .put("redownload_plan_sha256", planSha),
            )
            journal.outcome(PatchPhase.SNAPSHOT_ACCESS_INSTALLED)
            journal.outcome(PatchPhase.SNAPSHOT_READY)
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.CONTINUE_RUN, null,
                "Auto-resumes translate; approved Re-download enters redownloadStage to delete damaged files.",
            )
        }

        // 7c. Re-download pending (deleted, waiting for game downloads)
        run {
            val dir = File(root, "07c-redownload-deleted")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            val store = RunStore(ctx)
            val prep = stagePreparation(files)
            val claimed = claimRun(ctx, store, prep, "translate")
            val journal = SessionJournal.create(
                File(files, "sessions"), NORMAL_SHA256, ENGINE_ID,
                runId = claimed.id, authorizationKey = claimed.authorizationKey,
            )
            val (manifestSha, sampleHash) = stageSnapshot(journal.directory, claimed.id)
            val (planId, planSha) = stageRedownloadPlan(
                files, journal, claimed.id, claimed.authorizationKey, sampleHash, manifestSha,
            )
            RunStore.coordinator(ctx) {
                val approved = store.proposeRedownload(claimed.id, planId, planSha, 1, listOf("1"), 22L, automatic = true)
                val approvedSha = approved.redownload!!.planSha256
                store.redownloadProgress(claimed.id, approvedSha, RedownloadConsent.DELETING)
                store.redownloadProgress(claimed.id, approvedSha, RedownloadConsent.DELETED)
            }
            journal.record(
                JSONObject()
                    .put("redownload_plan", planId)
                    .put("redownload_plan_sha256", planSha)
                    .put("waiting_reason", "redownload_download"),
            )
            journal.closeUnconfirmed("redownload_download")
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.CONTINUE_RUN, StopCard.Wait.REDOWNLOAD_DOWNLOAD,
                "MainActivity.resumeSavedAction returns early (redownload.state == deleted); Home shows Open game + Downloads finished.",
            )
        }

        // 8. Emergency restore armed
        run {
            val dir = File(root, "08-emergency-restore")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            stagePreparation(files)
            val armed = EmergencyRestoreStore(ctx).begin(NORMAL_SHA256)
            assertEquals("verification_pending", armed.getString("status"))
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.NONE, AutomaticRoute.Step.VERIFY, null,
                "Does not auto-start on launch; Home shows Finish your game safely with Check restored game app (Step.VERIFY).",
            )
        }

        // 9. First-setup waiting for game update
        run {
            val dir = File(root, "09-first-setup-waiting")
            val files = File(dir, "files")
            DurableFiles.createDirectories(files)
            writeSanitizedSharedPrefs(dir)
            val ctx = IsolatedContext(targetContext, files)
            val store = RunStore(ctx)
            val prep = stagePreparation(files)
            val run = store.start("translate", "en", ShellProvider.SHIZUKU, realTarget)
            val source = ApkIdentity.fromJson(prep.getJSONObject("source"))
            val normal = ApkIdentity.fromJson(prep.getJSONObject("normal"))
            val access = ApkIdentity.fromJson(prep.getJSONObject("access"))
            val prepared = ApkPreparation.Prepared(
                File(files, "preparations/${prep.getString("id")}"),
                source, normal, access,
            )
            val reqStore = FirstSetupRequestStore(ctx)
            val reqId = reqStore.confirm(prepared, dataLossConfirmed = true, scanLoginConfirmed = true, parentRun = run.id)
            val setup = FirstSetupJournal.create(
                File(files, "first-setups"), prepared, ENGINE_ID,
                dataLossConfirmed = true, consentRequest = reqId, parentRun = run.id,
            )
            setup.beforeUninstall()
            setup.beforeInstall()
            setup.normalInstalled(normal)
            sanitizeTree(files, realTarget.device)
            deleteLocks(files)
            verifyAndRecordReopen(
                dir, files, ctx,
                AutomaticRoute.Launch.CONTINUE, AutomaticRoute.Step.WAIT_FOR_DOWNLOADS, null,
                "Auto-launches WAIT_FOR_DOWNLOADS confirmation dialog while parent translate run may continue.",
            )
        }

        assertNotNull(root.listFiles())
        assertTrue(File(root, "01-idle/expected-reopen.json").isFile)
        assertNull(File(root, "01-idle/files/runs").listFiles()?.firstOrNull())
    }
}
