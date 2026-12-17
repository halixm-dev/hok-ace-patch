package dev.halixm.hokacepatcher

import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import java.io.File
import java.security.MessageDigest
import org.json.JSONObject
import org.xmlpull.v1.XmlPullParser

/** What only Android's package parser can say about a game APK. Rust adds its size and digest. */
internal object ApkMetadata {
    fun archive(context: Context, file: File): JSONObject {
        val info = context.packageManager.getPackageArchiveInfo(file.path, PackageManager.GET_SIGNING_CERTIFICATES)
            ?: error("Cannot read the game APK manifest")
        check(info.packageName == PrivilegedDeviceService.GAME) { "The APK does not belong to Honor of Kings: ACE" }
        return describe(info, declaresDebuggable(context, file, info))
    }

    fun installedGame(context: Context): JSONObject {
        val info = context.packageManager.getPackageInfo(PrivilegedDeviceService.GAME,
            PackageManager.GET_SIGNING_CERTIFICATES)
        return describe(info, checkNotNull(info.applicationInfo).flags and ApplicationInfo.FLAG_DEBUGGABLE != 0)
    }

    private fun describe(info: PackageInfo, debuggable: Boolean): JSONObject {
        val signers = checkNotNull(info.signingInfo) { "The APK has no signing identity" }.apkContentsSigners
        check(signers.size == 1) { "Multiple game APK signers are unsupported" }
        val certificate = MessageDigest.getInstance("SHA-256").digest(signers.single().toByteArray())
            .joinToString("") { "%02x".format(it) }
        return JSONObject().put("package", info.packageName).put("version_code", info.longVersionCode)
            .put("version_name", info.versionName ?: "").put("certificate_sha256", certificate)
            .put("debuggable", debuggable)
    }

    /**
     * android:debuggable as Android resolves it: by resource id, through the attribute walk the package
     * parser itself uses. Not ApplicationInfo.flags: Android 15's first release (android-15.0.0_r1, the
     * AP3A builds) never derives an APK file's flags, so FLAG_DEBUGGABLE reads false for every archive.
     */
    private fun declaresDebuggable(context: Context, file: File, info: PackageInfo): Boolean {
        val application = checkNotNull(info.applicationInfo) { "The APK has no application manifest" }
        application.sourceDir = file.path
        application.publicSourceDir = file.path
        val resources = context.packageManager.getResourcesForApplication(application)
        resources.assets.openXmlResourceParser("AndroidManifest.xml").use { parser ->
            var type = parser.next()
            while (type != XmlPullParser.END_DOCUMENT) {
                if (type == XmlPullParser.START_TAG && parser.depth == 1)
                    check(parser.getAttributeValue(null, "package") == info.packageName) {
                        "Cannot read the game APK manifest"
                    }
                if (type == XmlPullParser.START_TAG && parser.depth == 2 && parser.name == "application") {
                    val values = resources.obtainAttributes(parser, intArrayOf(android.R.attr.debuggable))
                    try { return values.getBoolean(0, false) } finally { values.recycle() }
                }
                type = parser.next()
            }
        }
        error("The APK has no application manifest")
    }
}
