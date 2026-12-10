package dev.halixm.hokacepatcher

import org.json.JSONObject
import java.io.IOException
import java.io.ByteArrayOutputStream
import java.math.BigInteger
import java.net.HttpURLConnection
import java.net.SocketTimeoutException
import java.net.URL

/** Read-only, unauthenticated release lookup, independent of the patch worker. */
class AppUpdateChecker(
    private val openConnection: () -> HttpURLConnection = {
        URL(API_URL).openConnection() as HttpURLConnection
    }
) {
    data class Apk(val version: String, val downloadUrl: String, val bytes: Long, val sha256: String?)
    data class Result(val message: String, val apk: Apk? = null)

    fun check(installed: String): Result {
        var connection: HttpURLConnection? = null
        return try {
            connection = openConnection()
            connection.connectTimeout = 10_000
            connection.readTimeout = 10_000
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            connection.setRequestProperty("Accept", "application/vnd.github+json")
            connection.setRequestProperty("X-GitHub-Api-Version", "2026-03-10")
            connection.setRequestProperty("User-Agent", "HOK-ACE-Language-Patcher/$installed")
            when (connection.responseCode) {
                200 -> {
                    val bytes = connection.inputStream.use { stream ->
                        val output = ByteArrayOutputStream()
                        val buffer = ByteArray(8192)
                        while (output.size() <= MAX_RESPONSE_BYTES) {
                            if (Thread.currentThread().isInterrupted) throw IOException("Check cancelled")
                            val count = stream.read(buffer, 0, minOf(buffer.size, MAX_RESPONSE_BYTES + 1 - output.size()))
                            if (count < 0) break
                            output.write(buffer, 0, count)
                        }
                        output.toByteArray()
                    }
                    if (bytes.size > MAX_RESPONSE_BYTES) Result(INVALID_RELEASE)
                    else parse(installed, String(bytes, Charsets.UTF_8))
                }
                403, 429 -> Result("GitHub is limiting update checks. Try again later.")
                404 -> Result("No published patcher release was found. Try again later.")
                else -> Result("GitHub could not check for updates. Try again later.")
            }
        } catch (_: SocketTimeoutException) {
            Result("Update check timed out. Try again.")
        } catch (_: IOException) {
            Result("Cannot reach GitHub. Check your internet connection and try again.")
        } catch (_: Exception) {
            Result(INVALID_RELEASE)
        } finally {
            connection?.disconnect()
        }
    }

    companion object {
        const val API_URL = "https://api.github.com/repos/halixm-dev/hok-ace-patch/releases/latest"
        private const val RELEASE_ROOT = "https://github.com/halixm-dev/hok-ace-patch/releases/download/"
        private const val MAX_RESPONSE_BYTES = 1_048_576
        private const val MAX_APK_BYTES = 1024L * 1024 * 1024
        private const val INVALID_RELEASE = "The release information could not be read. Try again later."
        private val VERSION = Regex("[0-9]+\\.[0-9]+\\.[0-9]+\\.[0-9]+(?:\\.[0-9]+)?")
        private val DIGEST = Regex("sha256:([0-9a-f]{64})")

        /** Compare numeric components, including releases from before the four-part version rule. */
        fun compareVersions(left: String, right: String): Int {
            versionParts(left).zip(versionParts(right)).forEach { (a, b) ->
                val order = a.compareTo(b)
                if (order != 0) return order
            }
            return 0
        }

        private fun versionParts(version: String): List<BigInteger> {
            require(VERSION.matches(version)) { "Invalid patcher version" }
            val parts = version.split('.').map(::BigInteger).toMutableList()
            if (parts.size == 5) {
                // Legacy tags included the game's extra zero in the middle: 1.6.0.1.2.
                val zero = (1..2).firstOrNull { parts[it] == BigInteger.ZERO }
                require(zero != null) { "Invalid legacy patcher version" }
                parts.removeAt(zero)
            }
            return parts
        }

        fun parse(installed: String, body: String): Result = try {
            val release = JSONObject(body)
            val tag = release.getString("tag_name")
            require(tag.startsWith("android-v"))
            require(!release.getBoolean("draft") && !release.getBoolean("prerelease"))
            val version = tag.removePrefix("android-v")
            when (compareVersions(version, installed)) {
                0 -> Result("You have the latest patcher version.")
                -1 -> Result("Your patcher version is newer than the latest release.")
                else -> {
                    val expectedUrl = "$RELEASE_ROOT$tag/hok-ace-patch.apk"
                    val assets = release.getJSONArray("assets")
                    val asset = (0 until assets.length()).asSequence().map(assets::getJSONObject).firstOrNull {
                        it.optString("name") == "hok-ace-patch.apk" && it.optString("state") == "uploaded" &&
                            it.optLong("size") in 1..MAX_APK_BYTES && it.optString("browser_download_url") == expectedUrl
                    }
                    if (asset == null) Result("A newer release has no downloadable Android APK yet. Try again later.")
                    else {
                        val digest = if (asset.isNull("digest")) null
                        else requireNotNull(DIGEST.matchEntire(asset.getString("digest"))).groupValues[1]
                        Result("A newer patcher version is available.", Apk(version, expectedUrl, asset.getLong("size"), digest))
                    }
                }
            }
        } catch (_: Exception) {
            Result(INVALID_RELEASE)
        }
    }
}
