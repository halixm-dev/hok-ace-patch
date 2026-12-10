package dev.halixm.hokacepatcher

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File

/** Grant the Android installer read access to one verified update in the patcher's private cache. */
class AppUpdateApkProvider : ContentProvider() {
    override fun onCreate() = true

    private fun file(uri: Uri): File {
        val owner = checkNotNull(context)
        require(uri.authority == "${owner.packageName}.update")
        return updateApk(owner, uri.pathSegments.single())
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        require(mode == "r")
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun getType(uri: Uri): String {
        file(uri)
        return APK_MIME_TYPE
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?,
                       selectionArgs: Array<out String>?, sortOrder: String?): Cursor {
        val apk = file(uri)
        val columns = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        return MatrixCursor(columns).apply {
            addRow(columns.map {
                when (it) {
                    OpenableColumns.DISPLAY_NAME -> "hok-ace-patch.apk"
                    OpenableColumns.SIZE -> apk.length()
                    else -> null
                }
            })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = throw UnsupportedOperationException()
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = throw UnsupportedOperationException()
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int =
        throw UnsupportedOperationException()
}

internal const val APK_MIME_TYPE = "application/vnd.android.package-archive"
private val UPDATE_NAME = Regex("update-[0-9a-f-]{36}\\.apk")

internal fun updateApk(context: Context, name: String): File {
    require(UPDATE_NAME.matches(name))
    return File(context.cacheDir, name)
}
