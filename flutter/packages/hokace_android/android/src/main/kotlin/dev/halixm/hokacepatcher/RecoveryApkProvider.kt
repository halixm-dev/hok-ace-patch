package dev.halixm.hokacepatcher

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest

/** Grant read access only to immutable verified normal recovery APKs, never access APKs or keys. */
class RecoveryApkProvider : ContentProvider() {
    override fun onCreate(): Boolean = true

    private fun file(uri: Uri, verifyContent: Boolean = false): File {
        val owner = checkNotNull(context)
        check(uri.authority == "${owner.packageName}.recovery") { "Unsupported recovery authority" }
        val parts = uri.pathSegments
        require(parts.size == 2 && parts[0].matches(Regex("[0-9a-f]{64}")) && parts[1] == "normal.apk") {
            "Unsupported recovery URI"
        }
        val id = parts[0]
        val folder = File(File(owner.filesDir, "recovery"), id)
        val identityFile = File(folder, "identity.json")
        check(identityFile.isFile) { "Recovery identity missing" }
        val expected = JSONObject(identityFile.readText(Charsets.UTF_8))
        check(expected.optString("sha256") == id) { "Recovery metadata identity differs" }
        val expectedBytes = expected.optLong("bytes", -1L)
        val apk = File(folder, "normal.apk")
        check(apk.isFile && (expectedBytes <= 0L || apk.length() == expectedBytes)) { "Recovery file differs" }
        if (verifyContent) {
            check(sha256(apk) == id) { "Recovery APK changed; do not install it" }
        }
        return apk
    }

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(1024 * 1024)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                digest.update(buffer, 0, count)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        require(mode == "r") { "Recovery material is read-only" }
        return ParcelFileDescriptor.open(file(uri, verifyContent = true), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri): String { file(uri); return "application/vnd.android.package-archive" }

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor {
        val apk = file(uri)
        val columns = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        require(columns.all { it == OpenableColumns.DISPLAY_NAME || it == OpenableColumns.SIZE })
        return MatrixCursor(columns).apply {
            addRow(columns.map { if (it == OpenableColumns.DISPLAY_NAME) "HOK-ACE-normal-recovery.apk" else apk.length() })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = throw UnsupportedOperationException()
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int =
        throw UnsupportedOperationException()
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int =
        throw UnsupportedOperationException()
}
