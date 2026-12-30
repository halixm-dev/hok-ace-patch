package dev.halixm.hokacepatcher

import android.content.ContextWrapper
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.File
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

class AppUpdateTest {
    @get:Rule
    val tempFolder = TemporaryFolder()

    private val initialUrl =
        "${RELEASE_DOWNLOAD_PREFIX}android-v2.2.0.0/hok-ace-patch.apk"

    private class FakeHttpURLConnection(
        url: URL,
        private val status: Int,
        private val body: ByteArray = ByteArray(0),
        private val contentLengthOverride: Long = body.size.toLong(),
        private val headers: Map<String, String> = emptyMap(),
        private val inputStreamFactory: (() -> InputStream)? = null,
    ) : HttpURLConnection(url) {
        var disconnected = false
            private set

        override fun connect() {}

        override fun disconnect() {
            disconnected = true
        }

        override fun usingProxy(): Boolean = false

        override fun getResponseCode(): Int = status

        override fun getContentLengthLong(): Long = contentLengthOverride

        override fun getHeaderField(name: String?): String? {
            if (name == null) return null
            return headers.entries.firstOrNull { it.key.equals(name, ignoreCase = true) }?.value
        }

        override fun getInputStream(): InputStream =
            inputStreamFactory?.invoke() ?: ByteArrayInputStream(body)
    }

    private class CacheDirContext(private val dir: File) : ContextWrapper(null) {
        override fun getCacheDir(): File = dir
    }

    private fun sha256(bytes: ByteArray): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
        return digest.joinToString("") { "%02x".format(it) }
    }

    @Test
    fun urlValidationAllowsTrustedGitHubHostsAndRejectsUnsafeUrls() {
        assertTrue(isAllowedInitialUpdateUrl(initialUrl))
        assertTrue(isAllowedDownloadUrl(URL("https://github.com/halixm-dev/hok-ace-patch/releases/download/v1/app.apk")))
        assertTrue(isAllowedDownloadUrl(URL("https://release-assets.githubusercontent.com/asset/123")))
        assertTrue(isAllowedDownloadUrl(URL("https://objects.githubusercontent.com/asset/456")))
        assertTrue(isAllowedDownloadUrl(URL("https://github.com:443/halixm-dev/hok-ace-patch/releases/download/v1/app.apk")))

        assertFalse(isAllowedInitialUpdateUrl("https://github.com/other/repo/releases/download/v1/app.apk"))
        assertFalse(isAllowedInitialUpdateUrl("https://release-assets.githubusercontent.com/asset/123"))
        assertFalse(isAllowedInitialUpdateUrl("http://github.com/halixm-dev/hok-ace-patch/releases/download/v1/app.apk"))
        assertFalse(isAllowedDownloadUrl(URL("http://github.com/halixm-dev/hok-ace-patch/releases/download/v1/app.apk")))
        assertFalse(isAllowedDownloadUrl(URL("https://evil.example.com/hok-ace-patch.apk")))
        assertFalse(isAllowedDownloadUrl(URL("https://user:pass@github.com/halixm-dev/hok-ace-patch/releases/download/v1/app.apk")))
        assertFalse(isAllowedDownloadUrl(URL("https://github.com:8443/halixm-dev/hok-ace-patch/releases/download/v1/app.apk")))
    }

    @Test
    fun streamToFileFollowsTrustedRedirectVerifiesSha256AndReportsMonotonicProgress() {
        val payload = ByteArray(150_000) { (it % 251).toByte() }
        val expectedSha = sha256(payload)
        val redirectUrl = "https://release-assets.githubusercontent.com/github-production-release-asset/apk.bin"
        val requestedUrls = mutableListOf<String>()
        val downloader = AppUpdateDownloader { url ->
            requestedUrls.add(url.toString())
            when (url.host) {
                "github.com" -> FakeHttpURLConnection(
                    url = url,
                    status = 302,
                    headers = mapOf("Location" to redirectUrl),
                )
                "release-assets.githubusercontent.com" -> FakeHttpURLConnection(
                    url = url,
                    status = 200,
                    body = payload,
                )
                else -> error("Unexpected host: ${url.host}")
            }
        }

        val target = tempFolder.newFile("downloaded.apk")
        val percents = mutableListOf<Int>()
        downloader.streamToFile(
            url = initialUrl,
            expectedBytes = payload.size.toLong(),
            expectedSha256 = expectedSha,
            target = target,
            control = UpdateDownloadControl(),
            onProgress = { _, total, percent ->
                assertEquals(payload.size.toLong(), total)
                percents.add(percent)
            },
        )

        assertEquals(listOf(initialUrl, redirectUrl), requestedUrls)
        assertArrayEquals(payload, target.readBytes())
        assertTrue("Expected at least one progress callback", percents.isNotEmpty())
        assertEquals(100, percents.last())
        for (i in 1 until percents.size) {
            assertTrue("Progress must be strictly increasing", percents[i] > percents[i - 1])
        }
    }

    @Test
    fun streamToFileRejectsRedirectToUntrustedHost() {
        val downloader = AppUpdateDownloader { url ->
            FakeHttpURLConnection(
                url = url,
                status = 302,
                headers = mapOf("Location" to "https://evil.example.com/fake.apk"),
            )
        }
        val target = tempFolder.newFile("untrusted.apk")
        val ex = assertThrows(UpdateDownloadException::class.java) {
            downloader.streamToFile(
                url = initialUrl,
                expectedBytes = 16,
                expectedSha256 = null,
                target = target,
                control = UpdateDownloadControl(),
                onProgress = { _, _, _ -> },
            )
        }
        assertEquals(UpdateDownloadErrorCode.INVALID_URL, ex.code)
    }

    @Test
    fun streamToFileRejectsTooManyRedirects() {
        var hops = 0
        val downloader = AppUpdateDownloader { url ->
            hops += 1
            FakeHttpURLConnection(
                url = url,
                status = 302,
                headers = mapOf("Location" to "https://objects.githubusercontent.com/hop/$hops"),
            )
        }
        val target = tempFolder.newFile("redirects.apk")
        val ex = assertThrows(UpdateDownloadException::class.java) {
            downloader.streamToFile(
                url = initialUrl,
                expectedBytes = 16,
                expectedSha256 = null,
                target = target,
                control = UpdateDownloadControl(),
                onProgress = { _, _, _ -> },
            )
        }
        assertEquals(UpdateDownloadErrorCode.DOWNLOAD_FAILED, ex.code)
        assertEquals(MAX_REDIRECTS + 1, hops)
    }

    @Test
    fun streamToFileRejectsSizeMismatchesAndOversizedLimit() {
        val payload = "0123456789abcdef".toByteArray()
        val target = tempFolder.newFile("size.apk")

        // Content-Length mismatch
        val mismatchDownloader = AppUpdateDownloader { url ->
            FakeHttpURLConnection(url = url, status = 200, body = payload, contentLengthOverride = 999L)
        }
        val mismatchEx = assertThrows(UpdateDownloadException::class.java) {
            mismatchDownloader.streamToFile(
                url = initialUrl,
                expectedBytes = payload.size.toLong(),
                expectedSha256 = null,
                target = target,
                control = UpdateDownloadControl(),
                onProgress = { _, _, _ -> },
            )
        }
        assertEquals(UpdateDownloadErrorCode.DOWNLOAD_FAILED, mismatchEx.code)

        // Stream exceeding expectedBytes (unknown Content-Length)
        val overDownloader = AppUpdateDownloader { url ->
            FakeHttpURLConnection(url = url, status = 200, body = payload, contentLengthOverride = -1L)
        }
        val overEx = assertThrows(UpdateDownloadException::class.java) {
            overDownloader.streamToFile(
                url = initialUrl,
                expectedBytes = (payload.size - 4).toLong(),
                expectedSha256 = null,
                target = target,
                control = UpdateDownloadControl(),
                onProgress = { _, _, _ -> },
            )
        }
        assertEquals(UpdateDownloadErrorCode.DOWNLOAD_FAILED, overEx.code)

        // Short stream (unknown Content-Length)
        val shortEx = assertThrows(UpdateDownloadException::class.java) {
            overDownloader.streamToFile(
                url = initialUrl,
                expectedBytes = (payload.size + 4).toLong(),
                expectedSha256 = null,
                target = target,
                control = UpdateDownloadControl(),
                onProgress = { _, _, _ -> },
            )
        }
        assertEquals(UpdateDownloadErrorCode.DOWNLOAD_FAILED, shortEx.code)

        // expectedBytes > 1 GiB
        val tooLargeEx = assertThrows(UpdateDownloadException::class.java) {
            overDownloader.streamToFile(
                url = initialUrl,
                expectedBytes = MAX_APK_BYTES + 1L,
                expectedSha256 = null,
                target = target,
                control = UpdateDownloadControl(),
                onProgress = { _, _, _ -> },
            )
        }
        assertEquals(UpdateDownloadErrorCode.INVALID_URL, tooLargeEx.code)
    }

    @Test
    fun streamToFileRejectsSha256Mismatch() {
        val payload = "verified-apk-content".toByteArray()
        val downloader = AppUpdateDownloader { url ->
            FakeHttpURLConnection(url = url, status = 200, body = payload)
        }
        val target = tempFolder.newFile("sha.apk")
        val ex = assertThrows(UpdateDownloadException::class.java) {
            downloader.streamToFile(
                url = initialUrl,
                expectedBytes = payload.size.toLong(),
                expectedSha256 = "0".repeat(64),
                target = target,
                control = UpdateDownloadControl(),
                onProgress = { _, _, _ -> },
            )
        }
        assertEquals(UpdateDownloadErrorCode.DOWNLOAD_FAILED, ex.code)
    }

    @Test
    fun streamToFileHandlesMidStreamCancellation() {
        val control = UpdateDownloadControl()
        val chunk = ByteArray(1024) { 7 }
        val downloader = AppUpdateDownloader { url ->
            FakeHttpURLConnection(
                url = url,
                status = 200,
                contentLengthOverride = (chunk.size * 3).toLong(),
                inputStreamFactory = {
                    object : InputStream() {
                        private var reads = 0
                        override fun read(): Int = -1
                        override fun read(b: ByteArray, off: Int, len: Int): Int {
                            reads += 1
                            if (reads == 2) {
                                control.cancel()
                            }
                            if (reads > 3) return -1
                            val n = minOf(len, chunk.size)
                            System.arraycopy(chunk, 0, b, off, n)
                            return n
                        }
                    }
                },
            )
        }
        val target = tempFolder.newFile("cancel.apk")
        val ex = assertThrows(UpdateDownloadException::class.java) {
            downloader.streamToFile(
                url = initialUrl,
                expectedBytes = (chunk.size * 3).toLong(),
                expectedSha256 = null,
                target = target,
                control = control,
                onProgress = { _, _, _ -> },
            )
        }
        assertEquals(UpdateDownloadErrorCode.CANCELLED, ex.code)
    }

    @Test
    fun downloadAndVerifyCleansStaleFilesMovesVerifiedAndDeletesTempOnFailure() {
        val cacheDir = tempFolder.newFolder("cache")
        val staleFetch = File(cacheDir, "fetch-update-old.apk").apply {
            writeText("old")
            setLastModified(System.currentTimeMillis() - STALE_CACHE_MS - 60_000L)
        }
        val staleUpdate = File(cacheDir, "update-00000000-0000-0000-0000-000000000001.apk").apply {
            writeText("old")
            setLastModified(System.currentTimeMillis() - STALE_CACHE_MS - 60_000L)
        }
        val recentUpdate = File(cacheDir, "update-00000000-0000-0000-0000-000000000002.apk").apply {
            writeText("recent")
        }
        val unrelatedOld = File(cacheDir, "other.tmp").apply {
            writeText("keep")
            setLastModified(System.currentTimeMillis() - STALE_CACHE_MS - 60_000L)
        }

        val payload = "new-apk-bytes".toByteArray()
        val downloader = AppUpdateDownloader { url ->
            FakeHttpURLConnection(url = url, status = 200, body = payload)
        }
        val context = CacheDirContext(cacheDir)

        var verifyingCalled = false
        val verified = downloader.downloadAndVerify(
            context = context,
            url = initialUrl,
            expectedVersion = "2.2.0.0",
            expectedBytes = payload.size.toLong(),
            expectedSha256 = sha256(payload),
            control = UpdateDownloadControl(),
            onProgress = { _, _, _ -> },
            onVerifying = { verifyingCalled = true },
            verifyApk = { file, ver -> file.isFile && ver == "2.2.0.0" },
        )

        assertTrue(verifyingCalled)
        assertFalse(staleFetch.exists())
        assertFalse(staleUpdate.exists())
        assertTrue(recentUpdate.exists())
        assertTrue(unrelatedOld.exists())
        assertTrue(verified is UpdateDownloadResult.Verified)
        val fileName = (verified as UpdateDownloadResult.Verified).fileName
        val verifiedFile = File(cacheDir, fileName)
        assertTrue(verifiedFile.isFile)
        assertArrayEquals(payload, verifiedFile.readBytes())
        assertTrue(cacheDir.listFiles().orEmpty().none { it.name.startsWith("fetch-update-") })

        // Incompatible APK deletes temp file
        val incompatible = downloader.downloadAndVerify(
            context = context,
            url = initialUrl,
            expectedVersion = "2.2.0.0",
            expectedBytes = payload.size.toLong(),
            expectedSha256 = sha256(payload),
            control = UpdateDownloadControl(),
            onProgress = { _, _, _ -> },
            onVerifying = {},
            verifyApk = { _, _ -> false },
        )
        assertTrue(incompatible is UpdateDownloadResult.Failed)
        assertEquals(
            UpdateDownloadErrorCode.INCOMPATIBLE,
            (incompatible as UpdateDownloadResult.Failed).code,
        )
        assertTrue(cacheDir.listFiles().orEmpty().none { it.name.startsWith("fetch-update-") })

        // Cancelled during verify deletes temp file
        val cancelControl = UpdateDownloadControl()
        val cancelled = downloader.downloadAndVerify(
            context = context,
            url = initialUrl,
            expectedVersion = "2.2.0.0",
            expectedBytes = payload.size.toLong(),
            expectedSha256 = sha256(payload),
            control = cancelControl,
            onProgress = { _, _, _ -> },
            onVerifying = { cancelControl.cancel() },
            verifyApk = { _, _ -> true },
        )
        assertTrue(cancelled is UpdateDownloadResult.Failed)
        assertEquals(
            UpdateDownloadErrorCode.CANCELLED,
            (cancelled as UpdateDownloadResult.Failed).code,
        )
        assertTrue(cacheDir.listFiles().orEmpty().none { it.name.startsWith("fetch-update-") })
    }

    @Test
    fun apkCompatibilityChecksPackageVersionCodeAndSigners() {
        val installed = ApkIdentity(
            packageName = "dev.halixm.hokacepatcher",
            versionName = "2.1.4.1",
            longVersionCode = 21401L,
            hasMultipleSigners = false,
            currentSigners = setOf("signer-a"),
            signingHistory = setOf("signer-a"),
        )
        val validSameSigner = ApkIdentity(
            packageName = "dev.halixm.hokacepatcher",
            versionName = "2.2.0.0",
            longVersionCode = 22000L,
            hasMultipleSigners = false,
            currentSigners = setOf("signer-a"),
            signingHistory = setOf("signer-a"),
        )
        assertTrue(isCompatibleUpdateApk(installed, validSameSigner, "2.2.0.0"))

        val validRotatedSigner = validSameSigner.copy(
            currentSigners = setOf("signer-b"),
            signingHistory = setOf("signer-a", "signer-b"),
        )
        assertTrue(isCompatibleUpdateApk(installed, validRotatedSigner, "2.2.0.0"))

        // Reject different packageName
        assertFalse(isCompatibleUpdateApk(installed, validSameSigner.copy(packageName = "other.pkg"), "2.2.0.0"))
        // Reject wrong versionName or empty expectedVersion
        assertFalse(isCompatibleUpdateApk(installed, validSameSigner, "2.2.0.1"))
        assertFalse(isCompatibleUpdateApk(installed, validSameSigner, ""))
        // Reject equal or lower versionCode
        assertFalse(isCompatibleUpdateApk(installed, validSameSigner.copy(longVersionCode = 21401L), "2.2.0.0"))
        assertFalse(isCompatibleUpdateApk(installed, validSameSigner.copy(longVersionCode = 21400L), "2.2.0.0"))
        // Reject mismatched single signer without history
        assertFalse(
            isCompatibleUpdateApk(
                installed,
                validSameSigner.copy(currentSigners = setOf("signer-b"), signingHistory = setOf("signer-b")),
                "2.2.0.0",
            ),
        )
        // Reject mismatched multi-signer set
        val installedMulti = installed.copy(
            hasMultipleSigners = true,
            currentSigners = setOf("signer-a", "signer-b"),
        )
        assertTrue(
            isCompatibleUpdateApk(
                installedMulti,
                validSameSigner.copy(hasMultipleSigners = true, currentSigners = setOf("signer-a", "signer-b")),
                "2.2.0.0",
            ),
        )
        assertFalse(
            isCompatibleUpdateApk(
                installedMulti,
                validSameSigner.copy(hasMultipleSigners = true, currentSigners = setOf("signer-a", "signer-c")),
                "2.2.0.0",
            ),
        )
        // Reject empty signers
        assertFalse(isCompatibleUpdateApk(installed.copy(currentSigners = emptySet()), validSameSigner, "2.2.0.0"))
        assertFalse(isCompatibleUpdateApk(installed, validSameSigner.copy(currentSigners = emptySet()), "2.2.0.0"))
    }
}
