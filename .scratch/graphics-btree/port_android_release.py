"""Apply the scoped recovery state/UI changes to the clean release."""
from pathlib import Path
import json

ROOT = Path(r"C:\Users\M1n3r4I5\.codex\worktrees\recovery-release\hok-ace-android-en")
PREFIX = "android/app/src/main/java/dev/halixm/hokacepatcher/"

def edit(name, old, new):
    path = ROOT / name
    text = path.read_text(encoding="utf-8")
    assert text.count(old) == 1, (name, old[:100], text.count(old))
    path.write_text(text.replace(old, new), encoding="utf-8")

def kt(name, old, new): edit(PREFIX + name + ".kt", old, new)

kt("SessionJournal", "RESTORING, COMPLETE, RECOVERY_REQUIRED, CANCELLED,", "RESTORING, REDOWNLOAD_REVIEW, COMPLETE, RECOVERY_REQUIRED, CANCELLED,")
kt("SessionJournal", "PatchPhase.CANCELLED, PatchPhase.WAITING_FOR_GAME_UPDATE)", "PatchPhase.CANCELLED, PatchPhase.WAITING_FOR_GAME_UPDATE, PatchPhase.REDOWNLOAD_REVIEW)")
kt("SessionJournal", "            PatchPhase.RECOVERY_REQUIRED -> setOf(PatchPhase.RESTORING)", """            PatchPhase.REDOWNLOAD_REVIEW -> setOf(PatchPhase.APPLY_ACCESS_INSTALLED, PatchPhase.APPLYING,
                PatchPhase.RESTORING)
            PatchPhase.RECOVERY_REQUIRED -> setOf(PatchPhase.RESTORING)""")
kt("SessionJournal", "    @Synchronized fun fileCommitted(relative: String)", """    /** An explicit answer after the game finished downloading; returning to the app is insufficient. */
    @Synchronized fun confirmRedownloadFinished() {
        check(phase == PatchPhase.COMPLETE && value.optBoolean("redownload") &&
            value.optBoolean("normal_verified") && !dirtyPackages && !hasMutationIntent)
        value.put("redownload_downloads_finished", true)
        persist()
    }

    @Synchronized fun fileCommitted(relative: String)""")

coordinator = PREFIX + "PatchCoordinator.kt"
text = (ROOT / coordinator).read_text(encoding="utf-8")
start = text.index("    private fun redownloadLocked(")
end = text.index("    /**", start)
replacement = '''    private fun reviewRedownloadLocked(journal: SessionJournal, enginePath: String, apks: RunApks): JSONObject {
        journal.outcome(PatchPhase.BUILDING, JSONObject().put("redownload", true)
            .put("language", PatchLanguage.current(context)))
        report("Finding the package files the game update could not change")
        val review = JSONObject(bridge("review_redownload", enginePath, journal.directory.path, pristine.path))
        journal.outcome(PatchPhase.STAGED, JSONObject().put("redownload_review", review))
        journal.outcome(PatchPhase.RESTORING)
        restoreGameApp(journal, apks, PatchPhase.REDOWNLOAD_REVIEW)
        return review.put("status", "redownload_review").put("session", journal.id)
    }

    /** Review and deletion are separate user actions. Recheck exactly the displayed plan before access. */
    fun deleteReviewedRedownload(id: String, approved: String): JSONObject = exclusive {
        EmergencyRestoreStore(context).requireResolved()
        check(FirstSetupJournal.pending(context).isEmpty()) { "Finish game setup first" }
        val journal = SessionJournal.pending(sessions).single { it.id == id }
        check(journal.phase == PatchPhase.REDOWNLOAD_REVIEW && !journal.dirtyPackages && !journal.hasMutationIntent)
        val engine = EngineAssets.prepare(context)
        check(engine.name == journal.snapshot().getString("engine_id")) { "Review Re-download again with this patcher version" }
        check(approved == journal.snapshot().getJSONObject("redownload_review").getString("digest")) { "The Re-download plan changed" }
        check(journal.root == (WorkerAccess.of(device) == WorkerAccess.ROOT)) { OTHER_PROVIDER }
        val normal = journal.rootInstalled ?: store.verify(journal.recoveryId)
        verifyInstalled(normal)
        val summary = JSONObject(bridge("check_redownload_review", engine.path, journal.directory.path, pristine.path, approved))
        val transaction = GameFileTransaction(journal, device)
        transaction.verifyOriginals()
        val hashes = JSONObject(File(journal.directory, "staged-hashes.json").readText())
        hashes.keys().asSequence().forEach { GameFilePolicy.validate("packages/$it", writable = true) }
        val accessFile = if (journal.root) null else File(journal.directory, "access.apk")
        val access = accessFile?.let { ApkIdentity.read(context, it) }
        val apks = RunApks(journal.recoveryId, if (journal.root) normalFile(journal) else store.normal(journal.recoveryId),
            access, accessFile, journal.rootInstalled, if (journal.root) 0L else normal.bytes)
        requireSpace("normal restore", apks.restoreBytes)
        activeJournal.set(journal)
        try {
            checkpoint()
            device.forceStopGame()
            if (accessFile != null && access != null)
                install(journal, accessFile, true, PatchPhase.APPLY_ACCESS_INSTALLED, access)
            validateLayer(File(journal.directory, "snapshot/manifest.json"))
            checkpoint()
            // Approval binds both package hashes and the update records; the device rechecks the live layer.
            bridge("check_redownload_review", engine.path, journal.directory.path, pristine.path, approved)
            bridge("keep_redownload", engine.path, journal.directory.path, pristine.path)
            journal.outcome(PatchPhase.APPLYING)
            for (name in hashes.keys().asSequence().sorted()) {
                checkpoint()
                report("Deleting package file $name")
                transaction.delete("packages/$name", hashes.getString(name))
            }
            checkpoint()
            transaction.finishDeletion()
            restoreGameApp(journal, apks, PatchPhase.COMPLETE)
            summary.put("session", journal.id)
            return summary
        } catch (error: Throwable) {
            journal.recoveryRequired(reason(error))
            try { recoverLocked(journal) } catch (recovery: Throwable) {
                journal.recoveryRequired("${reason(error)}; recovery: ${reason(recovery)}")
                if (restoreNormalAfterFailure(journal, recovery)) closeIfNothingToRecover(journal)
                error.addSuppressed(recovery)
            }
            throw error
        } finally {
            activeJournal.set(null)
            releaseIfResolved(journal)
        }
    }

    private fun normalFile(journal: SessionJournal): File =
        File(context.filesDir, "preparations-root/${journal.recoveryId}/installed.apk")

'''
# The root build APK is never read during deletion. Keep its value local, without assuming its cache layout.
replacement = replacement.replace('if (journal.root) normalFile(journal) else store.normal(journal.recoveryId)', 'store.normal(journal.recoveryId)')
replacement = replacement[:replacement.index("    private fun normalFile(")] + "\n"
(ROOT / coordinator).write_text(text[:start] + replacement + text[end:], encoding="utf-8")
kt("PatchCoordinator", "val result = redownloadLocked(journal, transaction, engine.path, apks)", "val result = reviewRedownloadLocked(journal, engine.path, apks)") if False else None
path = ROOT / coordinator
text = path.read_text().replace("redownloadLocked(journal, transaction, engine.path, apks)", "reviewRedownloadLocked(journal, engine.path, apks)")
text = text.replace("// The same run goes on: the snapshot it holds is what Re-download would read, and Start\n                    // was the approval. The user's next step is the game's download.", "// Keep the snapshot, restore the normal app and wait for explicit deletion approval.")
path.write_text(text)

kt("PatchWorkerService", '                    "redownload" -> {', '''                    "redownload_delete" -> state(redownloadResult(worker.deleteReviewedRedownload(
                        checkNotNull(intent.getStringExtra("session")), checkNotNull(intent.getStringExtra("digest")))))
                    "redownload" -> {''')
kt("PatchWorkerService", '                        state(redownloadResult(summary))', '                        state(summary)')
kt("PatchWorkerService", '                        if (summary.has("redownload")) state(redownloadResult(summary)) else {', '                        if (summary.optString("status") == "redownload_review") state(summary) else {')
kt("PatchWorkerService", '.put("packages", summary.getJSONObject("packages").length()).put("root", rootRun)', '.put("packages", summary.getJSONObject("packages").length()).put("root", rootRun)\n        .put("session", summary.getString("session"))')

kt("StopCard", '    const val UPDATE_MIXED =', '    const val PACKAGE_UNREACHABLE = "A game package could not be patched safely"\n    const val UPDATE_MIXED =')
kt("StopCard", '            error.contains(UPDATE_MIXED) -> return Exit.REDOWNLOAD_MIXED', '            error.contains(UPDATE_MIXED) || error.contains(PACKAGE_UNREACHABLE) -> return Exit.REDOWNLOAD_MIXED')
kt("StopCard", 'message.contains(UPDATE_STUCK) || message.contains(UPDATE_MIXED)', 'message.contains(UPDATE_STUCK) || message.contains(UPDATE_MIXED) || message.contains(PACKAGE_UNREACHABLE)')

kt("GuidedHome", '    private val again = button("Start another patch", "start-again") { invoke("start") }', '    private var secondaryAction = "start"\n    private val again = button("Start another patch", "start-again") { invoke(secondaryAction) }')
kt("GuidedHome", '             stage: Stage = Stage.READY) {', '             stage: Stage = Stage.READY, secondaryLabel: String? = null, secondary: String = "start") {')
kt("GuidedHome", '        again.visibility = View.GONE\n        showItems(emptyList(), "")', '        secondaryAction = secondary\n        again.visibility = if (secondaryLabel == null) View.GONE else View.VISIBLE\n        if (secondaryLabel != null) again.text = ui(secondaryLabel)\n        showItems(emptyList(), "")')
kt("GuidedHome", '    fun result(result: UiText.Result, label: String) {', '    fun result(result: UiText.Result, label: String) {\n        secondaryAction = "start"')

kt("MainActivity", '    private var redownloading = false', '''    private var redownloading = false
    private var resumingRedownload = false
    private var shownRedownload: Pair<String, String>? = null''')
kt("MainActivity", '                "redownload" ->', '''                "redownload_delete" -> if (!busy && !automatic && !PatchWorkerService.isWorking) {
                    shownRedownload?.let { (id, digest) ->
                        startWorker(Intent(this, PatchWorkerService::class.java).setAction("redownload_delete")
                            .putExtra("session", id).putExtra("digest", digest))
                    }
                }
                "redownload_game" -> openRedownloadGame()
                "redownload_finished" -> finishRedownloadDownloads()
                "redownload" ->''')
kt("MainActivity", '            "complete" -> stopAutomatic()', '            "complete", "redownload_review" -> stopAutomatic()')
# Replace the old checkbox modal with read-only planning. The destructive action is on the review card.
path = ROOT / (PREFIX + "MainActivity.kt")
text = path.read_text()
start = text.index("    private fun showRedownloadConfirmation(")
end = text.index("    /**", start)
text = text[:start] + '''    private fun showRedownloadConfirmation(confirm: (Boolean) -> String) {
        runTask {
            val request = confirm(true)
            runOnUiThread { startWorker(Intent(this, PatchWorkerService::class.java)
                .setAction("redownload").putExtra("request", request)) }
        }
    }

    private fun redownloadDownloads(): SessionJournal? = SessionJournal.history(File(filesDir, "sessions"))
        .maxByOrNull { it.snapshot().getLong("created_ms") }?.takeIf {
            it.phase == PatchPhase.COMPLETE && it.snapshot().optBoolean("redownload") &&
                !it.snapshot().optBoolean("redownload_downloads_finished")
        }

    private fun openRedownloadGame() {
        if (busy || automatic || PatchWorkerService.isWorking) return
        runTask {
            checkNotNull(redownloadDownloads())
            check(SessionJournal.pending(File(filesDir, "sessions")).isEmpty())
            check(FirstSetupJournal.pending(this).isEmpty())
            EmergencyRestoreStore(this).requireResolved()
            runOnUiThread {
                val launch = packageManager.getLaunchIntentForPackage("com.tencent.tmgp.osgame")
                if (launch != null) startActivity(launch) else home.message("The game cannot be opened. Use recovery.", failure = true)
            }
        }
    }

    private fun finishRedownloadDownloads() {
        if (busy || automatic || PatchWorkerService.isWorking) return
        runTask {
            check(SessionJournal.pending(File(filesDir, "sessions")).isEmpty())
            check(FirstSetupJournal.pending(this).isEmpty())
            EmergencyRestoreStore(this).requireResolved()
            checkNotNull(redownloadDownloads()).confirmRedownloadFinished()
            runOnUiThread { resumingRedownload = true; beginAutomatic() }
        }
    }

''' + text[end:]
# runTask's completion clears busy only after task returns, so post continuation after its finally callback.
text = text.replace('runOnUiThread { resumingRedownload = true; beginAutomatic() }', 'runOnUiThread { resumingRedownload = true; statusHandler.post { beginAutomatic() } }')
text = text.replace('else showPatchConfirmation(confirm, removing, root = true)', '''else if (resumingRedownload) continueRedownloadPatch(confirm)
                        else showPatchConfirmation(confirm, removing, root = true)''')
text = text.replace('else showPatchConfirmation(confirm, removing)', '''else if (resumingRedownload) continueRedownloadPatch(confirm)
                        else showPatchConfirmation(confirm, removing)''')
text = text.replace('    private fun redownloadDownloads()', '''    private fun continueRedownloadPatch(confirm: (Boolean) -> String) {
        resumingRedownload = false
        runTask {
            val request = confirm(true)
            runOnUiThread { startWorker(Intent(this, PatchWorkerService::class.java)
                .setAction("patch").putExtra("request", request)) }
        }
    }

    private fun redownloadDownloads()''')
# Existing code calls the confirmation on the UI thread while runTask is still completing. Queue it.
text = text.replace('if (redownloading) showRedownloadConfirmation(confirm)', 'if (redownloading) statusHandler.post { showRedownloadConfirmation(confirm) }')
text = text.replace('else if (redownloading) showRedownloadConfirmation(confirm)', 'else if (redownloading) statusHandler.post { showRedownloadConfirmation(confirm) }')
text = text.replace('if (resumingRedownload) continueRedownloadPatch(confirm)', 'if (resumingRedownload) statusHandler.post { continueRedownloadPatch(confirm) }')
(ROOT / (PREFIX + "MainActivity.kt")).write_text(text)
kt("MainActivity", '        val state = runCatching { savedWorker() }.getOrNull()\n        val pending', '''        val state = runCatching { savedWorker() }.getOrNull()
        shownRedownload = null
        val review = runCatching { SessionJournal.pending(File(filesDir, "sessions")).singleOrNull()
            ?.takeIf { it.phase == PatchPhase.REDOWNLOAD_REVIEW } }.getOrNull()
        val downloading = runCatching { redownloadDownloads() }.getOrNull()
        val pending''')
kt("MainActivity", '            // Space freed hands back plain Start;', '''            review != null -> {
                val scope = review.snapshot().getJSONObject("redownload_review")
                shownRedownload = review.id to scope.getString("digest")
                val names = scope.getJSONArray("packages")
                val packages = (0 until names.length()).joinToString(", ") { names.getString(it) }
                home.show("Review Re-download", UiText.string(this, "recovery_review_scope",
                    "files" to scope.getInt("files"), "size" to StorageBudget.freeSpaceLabel(scope.getLong("bytes")),
                    "packages" to packages) + "\\n\\n" + UiText.string(this, "recovery_review_consequences"),
                    "Delete and re-download", "redownload_delete", false, GuidedHome.Stage.ATTENTION)
            }
            downloading != null -> home.show("Finish game downloads", UiText.string(this, "recovery_download_instructions"),
                "Open game", "redownload_game", false, GuidedHome.Stage.ATTENTION,
                "Downloads finished", "redownload_finished")
            // Space freed hands back plain Start;''')
# Recovery stop cards now enter planning, not a destructive confirmation.
path = ROOT / (PREFIX + "MainActivity.kt")
text = path.read_text().replace('"Re-download damaged files", "redownload", false', '"Review Re-download", "redownload", false')
path.write_text(text)

# Bilingual inline copy, independent of the unfinished continuation strings.
path = ROOT / "resources/ui/strings.json"
value = json.loads(path.read_text(encoding="utf-8"))
strings = {
    "recovery_review_title": ("Review Re-download", "Tinjau unduh ulang"),
    "recovery_review_scope": ("Delete {files} package files ({size}): packages {packages}.", "Hapus {files} berkas paket ({size}): paket {packages}."),
    "recovery_review_consequences": ("This deletes only the listed package files and resets the game's update records. Other game data stays. Keep the game closed. Tap Delete and re-download, then open the game to finish downloading. Close the game, return here and tap Downloads finished to continue the translation.", "Ini hanya menghapus berkas paket yang terdaftar dan mereset catatan pembaruan game. Data game lainnya tetap ada. Tutup game. Ketuk Hapus dan unduh ulang, lalu buka game sampai unduhan selesai. Tutup game, kembali ke sini dan ketuk Unduhan selesai untuk melanjutkan terjemahan."),
    "recovery_download_title": ("Finish game downloads", "Selesaikan unduhan game"),
    "recovery_download_instructions": ("Open the game and let every download finish to the login screen. Close the game, return here and tap Downloads finished to continue the translation.", "Buka game dan tunggu semua unduhan selesai hingga layar masuk. Tutup game, kembali ke sini dan ketuk Unduhan selesai untuk melanjutkan terjemahan."),
    "recovery_download_finished": ("Downloads finished", "Unduhan selesai"),
}
for key, (en, ind) in strings.items():
    value["strings"][key] = {"platforms": ["android"], "en": en, "id": ind}
path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
