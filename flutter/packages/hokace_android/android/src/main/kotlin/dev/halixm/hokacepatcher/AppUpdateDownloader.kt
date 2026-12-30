package dev.halixm.hokacepatcher

import android.content.Context
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.nio.file.Files
import java.security.MessageDigest
import java.util.Locale
import java.util.UUID
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

internal const val RELEASE_DOWNLOAD_PREFIX =
    "https://github.com/halixm-dev/hok-ace-patch/releases/download/"
internal const val MAX_APK_BYTES = 1024L * 1024L * 1024L
internal const val MAX_REDIRECTS = 5
internal const val CONNECT_TIMEOUT_MS = 10_000
internal const val READ_TIMEOUT_MS = 15_000
internal val GITHUB_DOWNLOAD_HOSTS = setOf(
    "github.com",
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
)
internal val SHA256_REGEX = Regex("^[0-9a-f]{64}$")
internal const val STALE_CACHE_MS = 24L * 60L * 60L * 1000L
private const val STREAM_BUFFER_BYTES = 64 * 1024
private const val UPDATE_USER_AGENT = "HOK-ACE-Language-Patcher"

enum class UpdateDownloadErrorCode(val wire: String) {
    CANCELLED("cancelled"),
    STORAGE("storage"),
    INCOMPATIBLE("incompatible"),
    DOWNLOAD_FAILED("download_failed"),
    INVALID_URL("invalid_url"),
}

sealed class UpdateDownloadResult {
    data class Verified(val fileName: String) : UpdateDownloadResult()
    data class Failed(val code: UpdateDownloadErrorCode, val detail: String) : UpdateDownloadResult()
}

internal class UpdateDownloadException(
    val code: UpdateDownloadErrorCode,
    override val message: String,
    cause: Throwable? = null,
) : IOException(message, cause)

internal fun isAllowedInitialUpdateUrl(url: String): Boolean {
    if (!url.startsWith(RELEASE_DOWNLOAD_PREFIX)) return false
    val parsed = runCatching { URL(url) }.getOrNull() ?: return false
    return isAllowedDownloadUrl(parsed) && parsed.host.lowercase(Locale.US) == "github.com"
}

internal fun isAllowedDownloadUrl(url: URL): Boolean {
    if (!url.protocol.equals("https", ignoreCase = true)) return false
    if (url.host.lowercase(Locale.US) !in GITHUB_DOWNLOAD_HOSTS) return false
    if (url.userInfo != null) return false
    return url.port == -1 || url.port == 443
}

internal data class ApkIdentity(
    val packageName: String,
    val versionName: String?,
    val longVersionCode: Long,
    val hasMultipleSigners: Boolean,
    val currentSigners: Set<String>,
    val signingHistory: Set<String>,
)

internal fun isCompatibleUpdateApk(
    installed: ApkIdentity,
    candidate: ApkIdentity,
    expectedVersion: String,
): Boolean {
    if (expectedVersion.isEmpty()) return false
    if (candidate.packageName != installed.packageName) return false
    if (candidate.versionName != expectedVersion) return false
    if (candidate.longVersionCode <= installed.longVersionCode) return false
    if (installed.currentSigners.isEmpty() || candidate.currentSigners.isEmpty()) return false
    if (installed.hasMultipleSigners || candidate.hasMultipleSigners) {
        return candidate.currentSigners == installed.currentSigners
    }
    return candidate.currentSigners == installed.currentSigners ||
        (installed.currentSigners.size == 1 && candidate.signingHistory.contains(installed.currentSigners.single()))
}

internal fun readPackageIdentity(info: PackageInfo): ApkIdentity? {
    val signingInfo = info.signingInfo ?: return null
    val currentSigners = signingInfo.apkContentsSigners
        ?.map { sha256Hex(it.toByteArray()) }
        ?.toSet()
        .orEmpty()
    val signingHistory = signingInfo.signingCertificateHistory
        ?.map { sha256Hex(it.toByteArray()) }
        ?.toSet()
        .orEmpty()
    return ApkIdentity(
        packageName = info.packageName,
        versionName = info.versionName,
        longVersionCode = info.longVersionCode,
        hasMultipleSigners = signingInfo.hasMultipleSigners(),
        currentSigners = currentSigners,
        signingHistory = signingHistory,
    )
}

@Suppress("DEPRECATION")
internal fun matchesInstalledPatcher(context: Context, apkFile: File, expectedVersion: String): Boolean {
    val pm = context.packageManager
    val flags = PackageManager.GET_SIGNING_CERTIFICATES
    val installedInfo = runCatching {
        if (Build.VERSION.SDK_INT >= 33) {
            pm.getPackageInfo(context.packageName, PackageManager.PackageInfoFlags.of(flags.toLong()))
        } else {
            pm.getPackageInfo(context.packageName, flags)
        }
    }.getOrNull() ?: return false
    val candidateInfo = runCatching {
        if (Build.VERSION.SDK_INT >= 33) {
            pm.getPackageArchiveInfo(apkFile.path, PackageManager.PackageInfoFlags.of(flags.toLong()))
        } else {
            pm.getPackageArchiveInfo(apkFile.path, flags)
        }
    }.getOrNull() ?: return false
    val installed = readPackageIdentity(installedInfo) ?: return false
    val candidate = readPackageIdentity(candidateInfo) ?: return false
    return isCompatibleUpdateApk(installed, candidate, expectedVersion)
}

class UpdateDownloadControl {
    private val cancelled = AtomicBoolean(false)
    private val activeConnection = AtomicReference<HttpURLConnection?>(null)

    val isCancelled: Boolean
        get() = cancelled.get()

    internal fun attach(connection: HttpURLConnection) {
        activeConnection.set(connection)
        if (cancelled.get()) {
            activeConnection.compareAndSet(connection, null)
            runCatching { connection.disconnect() }
            throw UpdateDownloadException(UpdateDownloadErrorCode.CANCELLED, "Download cancelled")
        }
    }

    internal fun clear(connection: HttpURLConnection) {
        activeConnection.compareAndSet(connection, null)
    }

    fun cancel() {
        cancelled.set(true)
        activeConnection.getAndSet(null)?.let { connection ->
            runCatching { connection.disconnect() }
        }
    }
}

class AppUpdateDownloader(
    private val openConnection: (URL) -> HttpURLConnection = { it.openConnection() as HttpURLConnection },
) {
    fun streamToFile(
        url: String,
        expectedBytes: Long,
        expectedSha256: String?,
        target: File,
        control: UpdateDownloadControl,
        onProgress: (received: Long, total: Long, percent: Int) -> Unit,
    ) {
        if (!isAllowedInitialUpdateUrl(url)) {
            throw UpdateDownloadException(
                UpdateDownloadErrorCode.INVALID_URL,
                "Disallowed update download URL",
            )
        }
        if (expectedBytes !in 1L..MAX_APK_BYTES) {
            throw UpdateDownloadException(
                UpdateDownloadErrorCode.INVALID_URL,
                "Invalid expected APK size: $expectedBytes",
            )
        }
        val normalizedSha256 = expectedSha256?.trim()?.lowercase(Locale.US)?.takeIf { it.isNotEmpty() }
        if (normalizedSha256 != null && !SHA256_REGEX.matches(normalizedSha256)) {
            throw UpdateDownloadException(
                UpdateDownloadErrorCode.INVALID_URL,
                "Invalid expected SHA-256 checksum",
            )
        }

        var currentUrl = URL(url)
        for (redirectCount in 0..MAX_REDIRECTS) {
            checkNotCancelled(control)
            if (!isAllowedDownloadUrl(currentUrl)) {
                throw UpdateDownloadException(
                    UpdateDownloadErrorCode.INVALID_URL,
                    "Disallowed download host: ${currentUrl.host}",
                )
            }

            val connection = openConnection(currentUrl)
            connection.connectTimeout = CONNECT_TIMEOUT_MS
            connection.readTimeout = READ_TIMEOUT_MS
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            connection.setRequestProperty("Accept-Encoding", "identity")
            connection.setRequestProperty("User-Agent", UPDATE_USER_AGENT)

            control.attach(connection)
            try {
                when (val status = connection.responseCode) {
                    HttpURLConnection.HTTP_OK -> {
                        val contentLength = connection.contentLengthLong
                        if (contentLength >= 0L && contentLength != expectedBytes) {
                            throw UpdateDownloadException(
                                UpdateDownloadErrorCode.DOWNLOAD_FAILED,
                                "Content-Length mismatch: expected $expectedBytes, got $contentLength",
                            )
                        }
                        val digest = if (normalizedSha256 != null) {
                            MessageDigest.getInstance("SHA-256")
                        } else {
                            null
                        }
                        val buffer = ByteArray(STREAM_BUFFER_BYTES)
                        var received = 0L
                        var lastPercent = -1

                        connection.inputStream.use { input ->
                            target.outputStream().buffered().use { output ->
                                while (true) {
                                    checkNotCancelled(control)
                                    val count = input.read(buffer)
                                    if (count < 0) break
                                    if (count == 0) continue
                                    received += count
                                    if (received > expectedBytes) {
                                        throw UpdateDownloadException(
                                            UpdateDownloadErrorCode.DOWNLOAD_FAILED,
                                            "Download exceeded expected size of $expectedBytes bytes",
                                        )
                                    }
                                    output.write(buffer, 0, count)
                                    digest?.update(buffer, 0, count)
                                    val percent = ((received * 100L) / expectedBytes).toInt().coerceIn(0, 100)
                                    if (percent != lastPercent) {
                                        lastPercent = percent
                                        onProgress(received, expectedBytes, percent)
                                    }
                                }
                                output.flush()
                            }
                        }

                        checkNotCancelled(control)
                        if (received != expectedBytes) {
                            throw UpdateDownloadException(
                                UpdateDownloadErrorCode.DOWNLOAD_FAILED,
                                "Incomplete download: received $received of $expectedBytes bytes",
                            )
                        }
                        if (digest != null) {
                            val actualSha256 = bytesToHex(digest.digest())
                            if (actualSha256 != normalizedSha256) {
                                throw UpdateDownloadException(
                                    UpdateDownloadErrorCode.DOWNLOAD_FAILED,
                                    "SHA-256 checksum mismatch",
                                )
                            }
                        }
                        return
                    }

                    301, 302, 303, 307, 308 -> {
                        if (redirectCount == MAX_REDIRECTS) {
                            throw UpdateDownloadException(
                                UpdateDownloadErrorCode.DOWNLOAD_FAILED,
                                "Too many redirects",
                            )
                        }
                        val location = connection.getHeaderField("Location")?.trim().orEmpty()
                        if (location.isEmpty()) {
                            throw UpdateDownloadException(
                                UpdateDownloadErrorCode.DOWNLOAD_FAILED,
                                "Redirect response missing Location header",
                            )
                        }
                        currentUrl = runCatching { URL(currentUrl, location) }.getOrElse { error ->
                            throw UpdateDownloadException(
                                UpdateDownloadErrorCode.INVALID_URL,
                                "Malformed redirect URL",
                                error,
                            )
                        }
                    }

                    else -> {
                        throw UpdateDownloadException(
                            UpdateDownloadErrorCode.DOWNLOAD_FAILED,
                            "Unexpected HTTP status $status",
                        )
                    }
                }
            } finally {
                control.clear(connection)
                runCatching { connection.disconnect() }
            }
        }
        throw UpdateDownloadException(UpdateDownloadErrorCode.DOWNLOAD_FAILED, "Too many redirects")
    }

    fun downloadAndVerify(
        context: Context,
        url: String,
        expectedVersion: String,
        expectedBytes: Long,
        expectedSha256: String?,
        control: UpdateDownloadControl,
        onProgress: (received: Long, total: Long, percent: Int) -> Unit,
        onVerifying: () -> Unit,
        verifyApk: (File, String) -> Boolean = { file, ver -> matchesInstalledPatcher(context, file, ver) },
    ): UpdateDownloadResult {
        return try {
            val cacheDir = context.cacheDir
            cleanupStaleUpdateFiles(cacheDir)
            if (expectedBytes > 0L && cacheDir.usableSpace < expectedBytes) {
                return UpdateDownloadResult.Failed(
                    UpdateDownloadErrorCode.STORAGE,
                    "Not enough free storage in cache directory",
                )
            }
            val temporary = File.createTempFile("fetch-update-", ".apk", cacheDir)
            try {
                streamToFile(
                    url = url,
                    expectedBytes = expectedBytes,
                    expectedSha256 = expectedSha256,
                    target = temporary,
                    control = control,
                    onProgress = onProgress,
                )
                if (control.isCancelled) {
                    return UpdateDownloadResult.Failed(
                        UpdateDownloadErrorCode.CANCELLED,
                        "Download cancelled",
                    )
                }
                onVerifying()
                if (!verifyApk(temporary, expectedVersion)) {
                    return UpdateDownloadResult.Failed(
                        UpdateDownloadErrorCode.INCOMPATIBLE,
                        "Downloaded APK did not match installed package or signature",
                    )
                }
                if (control.isCancelled) {
                    return UpdateDownloadResult.Failed(
                        UpdateDownloadErrorCode.CANCELLED,
                        "Download cancelled",
                    )
                }
                val verified = updateApk(context, "update-${UUID.randomUUID()}.apk")
                Files.move(temporary.toPath(), verified.toPath())
                UpdateDownloadResult.Verified(verified.name)
            } finally {
                temporary.delete()
            }
        } catch (error: UpdateDownloadException) {
            val code = if (control.isCancelled) UpdateDownloadErrorCode.CANCELLED else error.code
            UpdateDownloadResult.Failed(code, error.message)
        } catch (error: Exception) {
            if (control.isCancelled) {
                UpdateDownloadResult.Failed(UpdateDownloadErrorCode.CANCELLED, "Download cancelled")
            } else {
                UpdateDownloadResult.Failed(
                    UpdateDownloadErrorCode.DOWNLOAD_FAILED,
                    error.message ?: error.javaClass.simpleName,
                )
            }
        }
    }

    private fun checkNotCancelled(control: UpdateDownloadControl) {
        if (control.isCancelled || Thread.currentThread().isInterrupted) {
            throw UpdateDownloadException(UpdateDownloadErrorCode.CANCELLED, "Download cancelled")
        }
    }

    private fun cleanupStaleUpdateFiles(cacheDir: File) {
        val cutoffMs = System.currentTimeMillis() - STALE_CACHE_MS
        cacheDir.listFiles()?.forEach { file ->
            if (file.isFile &&
                (file.name.startsWith("fetch-update-") || file.name.startsWith("update-")) &&
                file.name.endsWith(".apk") &&
                file.lastModified() < cutoffMs
            ) {
                file.delete()
            }
        }
    }
}

private fun sha256Hex(bytes: ByteArray): String =
    bytesToHex(MessageDigest.getInstance("SHA-256").digest(bytes))

private fun bytesToHex(bytes: ByteArray): String {
    val chars = CharArray(bytes.size * 2)
    val hex = "0123456789abcdef"
    for (i in bytes.indices) {
        val v = bytes[i].toInt() and 0xff
        chars[i * 2] = hex[v ushr 4]
        chars[i * 2 + 1] = hex[v and 0x0f]
    }
    return String(chars)
}
