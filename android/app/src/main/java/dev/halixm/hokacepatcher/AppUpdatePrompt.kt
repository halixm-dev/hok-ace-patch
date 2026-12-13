package dev.halixm.hokacepatcher

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.widget.LinearLayout
import android.widget.ProgressBar
import java.io.File
import java.nio.file.Files
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.Future

internal fun Context.installedPatcherVersion(): String =
    requireNotNull(packageManager.getPackageInfo(packageName, 0).versionName)

/** Owns the check, the cancellable download, and the handoff to Android's installer. */
internal class AppUpdatePrompt(private val activity: MainActivity) {
    private val worker = Executors.newSingleThreadExecutor()
    private var checking = false
    private var showCheckResult = false
    private var available: AppUpdateChecker.Result? = null
    private var dialog: AlertDialog? = null
    private var transfer: Future<*>? = null
    private var verifiedApk: File? = null
    private var externalRequest = 0
    val installing: Boolean get() = transfer != null || verifiedApk != null

    fun checkAppUpdate(manual: Boolean = true) = with(activity) {
        if (destroyed || isFinishing || installing) return
        if (manual) showCheckResult = true
        else if (available != null) return
        if (checking) return
        checking = true
        home.updateStatus(checking = true, available = false)
        worker.execute {
            val result = AppUpdateChecker().check(installedPatcherVersion())
            runOnUiThread {
                if (destroyed || isFinishing) return@runOnUiThread
                checking = false
                available = result.takeIf { it.apk != null }
                home.updateStatus(checking = false, available = available != null)
                if (showCheckResult) showResult(result)
                showCheckResult = false
            }
        }
    }

    private fun showResult(result: AppUpdateChecker.Result) = with(activity) {
        val apk = result.apk
        val message = buildString {
            append(ui(result.message))
            if (apk != null) {
                append("\n${ui("Available version")}: ${apk.version}")
                append("\n\n${ui("What's new")}\n")
                append(result.changelog.ifEmpty { ui("This release has no published changelog.") })
            }
        }
        dialog?.dismiss()
        dialog = AlertDialog.Builder(this).setTitle(ui("Patcher updates"))
            .setMessage(message).setNegativeButton(ui("Close"), null)
            .apply { if (apk != null) setPositiveButton(ui("Download and install")) { _, _ -> download(apk) } }
            .show()
    }

    private fun patchIsActive() = with(activity) {
        busy || automatic || awaitingToken != null || PatchWorkerService.isWorking || savedRun != null ||
            runCatching {
                SessionJournal.pending(File(filesDir, "sessions")).isNotEmpty() ||
                    FirstSetupJournal.pending(this).isNotEmpty() ||
                    EmergencyRestoreStore(this).snapshot()?.optString("status") == "verification_pending"
            }.getOrDefault(true)
    }

    private fun download(apk: AppUpdateChecker.Apk) = with(activity) {
        if (installing) return
        if (patchIsActive()) {
            report("Finish patching or recovery before updating the patcher.")
            return
        }
        val bar = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply { max = 100 }
        val inset = (24 * resources.displayMetrics.density).toInt()
        val body = LinearLayout(this).apply {
            setPadding(inset, inset, inset, inset)
            addView(bar, LinearLayout.LayoutParams(-1, -2))
        }
        val progressDialog = AlertDialog.Builder(this).setTitle(ui("Downloading update…")).setView(body)
            .setNegativeButton(ui("Cancel")) { _, _ -> cancelTransfer() }
            .setOnCancelListener { cancelTransfer() }.show()
        dialog = progressDialog
        transfer = worker.submit {
            val result = runCatching {
                val staleBefore = System.currentTimeMillis() - 24 * 60 * 60 * 1000L
                cacheDir.listFiles { file ->
                    (file.name.startsWith("fetch-update-") || file.name.startsWith("update-")) &&
                        file.name.endsWith(".apk") && file.lastModified() < staleBefore
                }?.forEach { it.delete() }
                if (cacheDir.usableSpace < apk.bytes) throw UpdateFailure("Make more space available on the phone. Then, try again.")
                val temporary = File.createTempFile("fetch-update-", ".apk", cacheDir)
                try {
                    AppUpdateDownload().download(apk, temporary) { percent ->
                        runOnUiThread {
                            if (dialog === progressDialog && transfer != null) {
                                bar.progress = percent
                                if (percent == 100) progressDialog.setTitle(ui("Verifying update…"))
                            }
                        }
                    }
                    if (!matchesInstalledPatcher(temporary, apk)) {
                        throw UpdateFailure("This APK cannot update your installed patcher.")
                    }
                    val verified = updateApk(this, "update-${UUID.randomUUID()}.apk")
                    Files.move(temporary.toPath(), verified.toPath())
                    verified
                } finally {
                    temporary.delete()
                }
            }
            runOnUiThread {
                if (destroyed || isFinishing || dialog !== progressDialog || transfer == null) {
                    result.getOrNull()?.delete()
                    return@runOnUiThread
                }
                transfer = null
                progressDialog.dismiss()
                dialog = null
                result.onSuccess {
                    verifiedApk = it
                    installIfReady()
                }.onFailure {
                    report((it as? UpdateFailure)?.message ?: "The patcher could not download the update. Try again.")
                }
            }
        }
    }

    private fun matchesInstalledPatcher(file: File, apk: AppUpdateChecker.Apk): Boolean = with(activity.packageManager) {
        val flags = PackageManager.GET_SIGNING_CERTIFICATES
        val installed = getPackageInfo(activity.packageName, flags)
        val candidate = getPackageArchiveInfo(file.path, flags) ?: return false
        if (candidate.packageName != installed.packageName || candidate.versionName != apk.version ||
            candidate.longVersionCode <= installed.longVersionCode) return false
        val installedSigning = installed.signingInfo ?: return false
        val candidateSigning = candidate.signingInfo ?: return false
        val currentSigners = installedSigning.apkContentsSigners.toSet()
        if (currentSigners.isEmpty()) return false
        if (installedSigning.hasMultipleSigners() || candidateSigning.hasMultipleSigners()) {
            return candidateSigning.apkContentsSigners.toSet() == currentSigners
        }
        return candidateSigning.signingCertificateHistory?.contains(currentSigners.single()) == true
    }

    /** The verified APK can finish downloading while the app is in the background. */
    @Suppress("DEPRECATION")
    fun installIfReady() = with(activity) {
        val file = verifiedApk ?: return
        if (!MainActivity.shown || externalRequest != 0 || destroyed || isFinishing) return
        if (patchIsActive()) {
            clearInstall()
            report("Finish patching or recovery before updating the patcher.")
            return
        }
        try {
            check(file.isFile)
            if (!packageManager.canRequestPackageInstalls()) {
                if (dialog?.isShowing == true) return
                dialog = AlertDialog.Builder(this).setTitle(ui("Patcher updates"))
                    .setMessage(ui("Allow this patcher to install apps. Then, return to the patcher to complete the update."))
                    .setNegativeButton(ui("Cancel")) { _, _ -> clearInstall() }
                    .setOnCancelListener { clearInstall() }
                    .setPositiveButton(ui("Open settings")) { _, _ ->
                        try {
                            externalRequest = ALLOW_INSTALL
                            startActivityForResult(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                                Uri.fromParts("package", packageName, null)), ALLOW_INSTALL)
                        } catch (_: Exception) { installerFailed() }
                    }.show()
                return
            }
            val uri = Uri.Builder().scheme("content").authority("$packageName.update").appendPath(file.name).build()
            val intent = Intent(Intent.ACTION_INSTALL_PACKAGE).setDataAndType(uri, APK_MIME_TYPE)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION).putExtra(Intent.EXTRA_RETURN_RESULT, true)
            val installer = checkNotNull(packageManager.resolveActivity(intent,
                PackageManager.MATCH_DEFAULT_ONLY or PackageManager.MATCH_SYSTEM_ONLY))
            intent.setClassName(installer.activityInfo.packageName, installer.activityInfo.name)
            externalRequest = INSTALL_UPDATE
            startActivityForResult(intent, INSTALL_UPDATE)
        } catch (_: Exception) { installerFailed() }
    }

    fun activityResult(request: Int, result: Int): Boolean {
        when (request) {
            ALLOW_INSTALL -> {
                externalRequest = 0
                if (activity.packageManager.canRequestPackageInstalls()) installIfReady()
                else {
                    clearInstall()
                    if (available == null) checkAppUpdate(manual = false)
                }
            }
            INSTALL_UPDATE -> {
                clearInstall()
                if (result == Activity.RESULT_FIRST_USER) report("Android could not install the update. Try again.")
                if (available == null) checkAppUpdate(manual = false)
            }
            else -> return false
        }
        return true
    }

    fun save(state: Bundle) {
        state.putInt("update-request", externalRequest)
        state.putString("verified-update-apk", verifiedApk?.name)
    }

    fun restore(state: Bundle?) {
        externalRequest = state?.getInt("update-request") ?: 0
        verifiedApk = state?.getString("verified-update-apk")?.let { updateApk(activity, it) }
    }

    private fun cancelTransfer() {
        transfer?.cancel(true)
        transfer = null
    }

    private fun clearInstall() {
        verifiedApk?.delete()
        verifiedApk = null
        externalRequest = 0
    }

    private fun installerFailed() {
        clearInstall()
        report("Android could not open the update installer. Try again.")
    }

    private fun report(message: String) = with(activity) {
        dialog?.dismiss()
        dialog = AlertDialog.Builder(this).setTitle(ui("Patcher updates")).setMessage(ui(message))
            .setPositiveButton(ui("Close"), null).show()
    }

    fun close() {
        dialog?.dismiss()
        cancelTransfer()
        worker.shutdownNow()
    }

    private class UpdateFailure(override val message: String) : Exception(message)

    private companion object {
        const val ALLOW_INSTALL = 1406
        const val INSTALL_UPDATE = 1407
    }
}
