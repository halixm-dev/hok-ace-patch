package dev.halixm.hokacepatcher

import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** Stream one release asset, checking its published size and digest before handing it off. */
internal class AppUpdateDownload(
    private val open: (URL) -> HttpURLConnection = { it.openConnection() as HttpURLConnection },
) {
    fun download(apk: AppUpdateChecker.Apk, target: File, progress: (Int) -> Unit) {
        var url = URL(apk.downloadUrl)
        require(url.host == "github.com")
        repeat(4) {
            require(url.protocol == "https" && url.host in GITHUB_DOWNLOAD_HOSTS &&
                url.userInfo == null && (url.port == -1 || url.port == 443))
            val connection = open(url)
            try {
                connection.connectTimeout = 10_000
                connection.readTimeout = 15_000
                connection.instanceFollowRedirects = false
                connection.useCaches = false
                connection.setRequestProperty("Accept-Encoding", "identity")
                connection.setRequestProperty("User-Agent", "HOK-ACE-Language-Patcher")
                when (connection.responseCode) {
                    HttpURLConnection.HTTP_OK -> {
                        val length = connection.contentLengthLong
                        if (length >= 0 && length != apk.bytes) throw IOException("Unexpected APK length")
                        connection.inputStream.use { input ->
                            val digest = apk.sha256?.let { MessageDigest.getInstance("SHA-256") }
                            val buffer = ByteArray(64 * 1024)
                            var received = 0L
                            var lastPercent = -1
                            target.outputStream().buffered().use { output ->
                                while (!Thread.currentThread().isInterrupted) {
                                    val count = input.read(buffer)
                                    if (count < 0) break
                                    received += count
                                    if (received > apk.bytes) throw IOException("APK exceeds release size")
                                    output.write(buffer, 0, count)
                                    digest?.update(buffer, 0, count)
                                    val percent = (received * 100 / apk.bytes).toInt()
                                    if (lastPercent != percent) {
                                        lastPercent = percent
                                        progress(percent)
                                    }
                                }
                            }
                            if (Thread.currentThread().isInterrupted || received != apk.bytes) {
                                throw IOException("APK download incomplete")
                            }
                            if (digest != null && digest.digest().joinToString("") { "%02x".format(it) } != apk.sha256) {
                                throw IOException("APK digest differs")
                            }
                        }
                        return
                    }
                    301, 302, 303, 307, 308 -> {
                        val location = connection.getHeaderField("Location") ?: throw IOException("Missing redirect")
                        url = URL(url, location)
                    }
                    else -> throw IOException("APK download failed")
                }
            } finally {
                connection.disconnect()
            }
        }
        throw IOException("Too many APK redirects")
    }

    private companion object {
        val GITHUB_DOWNLOAD_HOSTS = setOf("github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com")
    }
}
