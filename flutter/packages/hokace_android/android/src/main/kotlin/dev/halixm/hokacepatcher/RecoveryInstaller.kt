package dev.halixm.hokacepatcher

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings

/** Package installer intents and install-permission helpers for recovery and self-update APKs. */
object RecoveryInstaller {
    fun recoveryUri(context: Context, recoveryId: String): Uri {
        require(recoveryId.matches(Regex("[0-9a-f]{64}"))) { "Invalid recovery identity" }
        return Uri.parse("content://${context.packageName}.recovery/$recoveryId/normal.apk")
    }

    fun updateUri(context: Context, fileName: String): Uri {
        updateApk(context, fileName)
        return Uri.parse("content://${context.packageName}.update/$fileName")
    }

    fun canRequestPackageInstalls(context: Context): Boolean =
        context.packageManager.canRequestPackageInstalls()

    fun openUnknownAppSourcesSettings(activity: Activity): Boolean {
        val intent = Intent(
            Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
            Uri.parse("package:${activity.packageName}"),
        )
        return runCatching { activity.startActivity(intent) }.isSuccess
    }

    fun openApkInstaller(context: Context, contentUri: Uri): Boolean {
        val intent = Intent(Intent.ACTION_VIEW)
            .setDataAndType(contentUri, APK_MIME_TYPE)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return runCatching { context.startActivity(intent) }.isSuccess
    }
}
