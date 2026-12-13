package dev.halixm.hokacepatcher

import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

class AppUpdateDownloadTest {
    @get:Rule val files = TemporaryFolder()
    private val url = "https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v1.2.3.4/hok-ace-patch.apk"
    private val apk = AppUpdateChecker.Apk("1.2.3.4", url, 3,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")

    @Test fun followsGitHubAssetRedirectAndChecksDigest() {
        val target = files.newFile()
        val connections = mutableListOf<Connection>()
        val progress = mutableListOf<Int>()
        AppUpdateDownload { requested ->
            (if (connections.isEmpty()) Connection(requested, location = "https://release-assets.githubusercontent.com/apk")
            else Connection(requested, data = "abc")).also { connections += it }
        }.download(apk, target) { progress += it }
        assertEquals("abc", target.readText())
        assertEquals(listOf(100), progress)
        assertEquals("release-assets.githubusercontent.com", connections.last().url.host)
        assertTrue(connections.all { it.closed && !it.instanceFollowRedirects })
    }

    @Test fun refusesTruncatedOversizedAndChangedBytes() {
        for (body in listOf("ab", "abcd", "xyz")) {
            assertThrows(IOException::class.java) {
                AppUpdateDownload { Connection(it, data = body) }.download(apk, files.newFile()) { }
            }
        }
    }

    @Test fun refusesExternalOrInsecureRedirectsBeforeConnecting() {
        for (redirect in listOf("https://example.com/apk", "http://github.com/apk", "https://user@github.com/apk")) {
            var connections = 0
            assertThrows(IllegalArgumentException::class.java) {
                AppUpdateDownload {
                    connections++
                    Connection(it, location = redirect)
                }.download(apk, files.newFile()) { }
            }
            assertEquals(1, connections)
        }
    }

    private class Connection(url: URL, val location: String? = null, val data: String = "") : HttpURLConnection(url) {
        var closed = false
        override fun connect() = Unit
        override fun disconnect() { closed = true }
        override fun usingProxy() = false
        override fun getResponseCode() = if (location == null) HTTP_OK else HTTP_MOVED_TEMP
        override fun getHeaderField(name: String) = if (name == "Location") location else null
        override fun getInputStream() = ByteArrayInputStream(data.toByteArray())
    }
}
