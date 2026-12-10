package dev.halixm.hokacepatcher

import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.ParcelFileDescriptor
import android.util.AtomicFile
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest

/** Upgrade the already converted game using the measured Tencent S2 download. */
internal class S2Update(private val context: Context, private val device: IPrivilegedDeviceService) {
    companion object {
        const val APK_NAME = "208505821_2400473_2.0.0.1_20261203094629_10537312_a.apk"
        const val BYTES = 273924625L
        private const val SHA256 = "57e773bd8f729023c9face1cf00690bc01d1fe51fa8659d8a7dcfe1555fbe7a2"
        private const val TENCENT = "7e3d6745d847a0fb00c2a2d5e1fedd71541b9ed3892cf98eb619b11a051f9b0c"
        private const val VERSION = 856397L
        private const val VERSION_NAME = "2.0.1"
    }

    private val intentFile = AtomicFile(File(context.filesDir, "s2-update.json"))
    private val staging = File(context.filesDir, "s2-update-staging")

    /** Called with the run coordinator lock. True means wait at the existing Downloads finished card. */
    fun waitForDownloads(run: RunStore.Run, report: (String) -> Unit, checkpoint: () -> Unit): Boolean {
        val installed = try {
            context.packageManager.getPackageInfo(PrivilegedDeviceService.GAME, PackageManager.GET_SIGNING_CERTIFICATES)
        } catch (_: PackageManager.NameNotFoundException) { return false }
        val signer = installed.signingInfo?.apkContentsSigners?.singleOrNull() ?: return false
        val certificate = MessageDigest.getInstance("SHA-256").digest(signer.toByteArray())
            .joinToString("") { "%02x".format(it) }
        if (certificate != GameSigner.CERTIFICATE_SHA256 || installed.longVersionCode > VERSION) return false
        val installedS2 = installed.longVersionCode == VERSION
        if (installedS2 && !intentFile.baseFile.isFile && !File(intentFile.baseFile.path + ".bak").isFile) return false
        if (!installedS2 && (run.action != "translate" || !device.copyS2Update(null))) return false

        check(installed.applicationInfo?.let { it.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0 } == true) {
            "Restore the normal game app before recovering the S2 update"
        }
        check(FirstSetupJournal.pending(context).isEmpty() &&
            SessionJournal.pending(File(context.filesDir, "sessions")).isEmpty()) {
            "Finish game recovery before installing the S2 update"
        }
        EmergencyRestoreStore(context).requireResolved()
        checkpoint()
        val runs = RunStore(context)
        if (!installedS2) runs.beginAttempt(run.id, "s2_update")
        val expected = if (installedS2) {
            cleanStaging(report)
            ApkIdentity.fromJson(JSONObject(String(DurableFiles.readCommitted(intentFile.baseFile), Charsets.UTF_8)))
        } else {
            install(report, checkpoint)
        }
        expected.requireRecovery()
        check(expected.versionCode == VERSION && expected.versionName == VERSION_NAME)
        InstalledGameVerifier(context, device).verify(expected)
        if (runs.sourceDownloadsConfirmed(run.id, expected.sha256)) {
            intentFile.delete()
            DurableFiles.syncDirectory(context.filesDir)
            runs.consumeSourceDownloads(run.id)
            return false
        }
        checkpoint()
        runs.requireSourceDownloads(run.id, expected.sha256)
        return true
    }

    private fun install(report: (String) -> Unit, checkpoint: () -> Unit): ApkIdentity {
        DurableFiles.deleteTree(staging)
        ApkPreparation.requirePreparationSpace(context.filesDir, BYTES, reclaim = null)
        DurableFiles.createDirectories(staging)
        try {
            val source = File(staging, "download.apk")
            report("Checking the downloaded S2 APK")
            device.forceStopGame()
            ParcelFileDescriptor.open(source, ParcelFileDescriptor.MODE_CREATE or
                ParcelFileDescriptor.MODE_WRITE_ONLY or ParcelFileDescriptor.MODE_TRUNCATE).use {
                check(device.copyS2Update(it)) { "The S2 APK download disappeared. Download it in the game again." }
            }
            val original = ApkIdentity.read(context, source)
            check(original.bytes == BYTES && original.sha256 == SHA256 && original.certificateSha256 == TENCENT &&
                original.versionCode == VERSION && original.versionName == VERSION_NAME && !original.debuggable) {
                "The downloaded S2 APK does not match the verified Tencent update"
            }
            checkpoint()
            val output = File(staging, "apks")
            val (_, signed) = ApkPreparation(context).buildApks(source, output, report, checkpoint)
            val normal = File(output, "normal.apk")
            val identity = ApkIdentity.read(context, normal)
            identity.requireRecovery()
            check(identity.versionCode == original.versionCode && identity.versionName == original.versionName &&
                identity.sha256 == signed.getJSONObject("normal").getString("sha256")) { "Re-signed S2 APK differs" }
            InstalledGameVerifier.verifyManifestOnlySource(source, normal)
            checkpoint()
            // Commit the intended bytes before Android can replace the package. A restart verifies those bytes
            // and shows the download checkpoint, even when it missed the install acknowledgment.
            val stream = intentFile.startWrite()
            try {
                stream.write(identity.json().toString().toByteArray(Charsets.UTF_8))
                stream.fd.sync()
                intentFile.finishWrite(stream)
                DurableFiles.syncDirectory(context.filesDir)
            } catch (error: Throwable) { intentFile.failWrite(stream); throw error }
            checkpoint()
            report("Installing the S2 update while keeping your game data")
            ParcelFileDescriptor.open(normal, ParcelFileDescriptor.MODE_READ_ONLY).use {
                device.replaceGameApk(it, identity.bytes)
            }
            return identity
        } finally {
            cleanStaging(report)
        }
    }

    private fun cleanStaging(report: (String) -> Unit) {
        runCatching { DurableFiles.deleteTree(staging) }
            .onFailure { report("Could not remove temporary S2 APK files") }
    }
}
