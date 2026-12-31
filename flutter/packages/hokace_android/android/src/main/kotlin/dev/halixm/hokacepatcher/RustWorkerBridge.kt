package dev.halixm.hokacepatcher

import android.content.Context
import android.os.Build
import android.os.DeadObjectException
import android.os.ParcelFileDescriptor
import android.os.Process
import android.os.RemoteException
import android.provider.Settings
import java.io.EOFException
import java.io.File
import java.nio.file.Files
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import org.json.JSONArray
import org.json.JSONObject

/**
 * JNI bridge between `libhokace_bridge.so` (Rust) and Kotlin's worker/service layer (trap T10).
 *
 * Initializes `ndk-context` with the application [Context] and `JavaVM` when the native library is loaded,
 * holds the active [WorkerDeviceConnection] + [IPrivilegedDeviceService] handle for Rust to call directly
 * over JNI (without round-tripping through Dart), and forwards `onTimeout` / cancel signals to Rust.
 */
object RustWorkerBridge {
    private const val NOT_CONNECTED = "Privileged device service is not connected"

    private val contextRef = AtomicReference<Context?>(null)
    private val connectionRef = AtomicReference<WorkerDeviceConnection?>(null)
    private val serviceRef = AtomicReference<IPrivilegedDeviceService?>(null)
    private val nativeLoaded = AtomicBoolean(false)

    @Volatile
    private var timeoutListener: (() -> Unit)? = null

    @Volatile
    private var cancelListener: (() -> Unit)? = null

    @Volatile
    private var lostListener: (() -> Unit)? = null

    @Volatile
    private var progressListener: ((String) -> Unit)? = null

    @Volatile
    private var finishedListener: ((String?, String?) -> Unit)? = null

    /** Remember [context] and initialize Rust `ndk-context` if `libhokace_bridge.so` is available. */
    @JvmStatic
    fun init(context: Context): Boolean {
        val appContext = context.applicationContext
        contextRef.set(appContext)
        DiagnosticTrace.init(appContext)
        return ensureNativeContext(appContext)
    }

    @JvmStatic
    fun applicationContext(): Context? = contextRef.get()

    @JvmStatic
    fun setEventListeners(
        onTimeout: (() -> Unit)? = null,
        onCancel: (() -> Unit)? = null,
        onWorkerLost: (() -> Unit)? = null,
        onProgress: ((String) -> Unit)? = null,
        onWorkerFinished: ((record: String?, error: String?) -> Unit)? = null,
    ) {
        timeoutListener = onTimeout
        cancelListener = onCancel
        lostListener = onWorkerLost
        progressListener = onProgress
        finishedListener = onWorkerFinished
    }

    /** Called by Rust or Kotlin to ensure `ndk-context` has been initialized with the application Context. */
    @JvmStatic
    fun ensureNativeContext(context: Context? = contextRef.get()): Boolean {
        val target = context?.applicationContext ?: return false
        if (!nativeLoaded.get()) {
            runCatching { System.loadLibrary("hokace_bridge") }.onSuccess {
                nativeLoaded.set(true)
            }
        }
        return runCatching {
            nativeInitContext(target)
            true
        }.getOrDefault(false)
    }

    /** Open and await the privileged worker for [providerKey] (`shizuku`, `wireless`, `root`). */
    @JvmStatic
    fun openWorker(providerKey: String): Boolean {
        val context = checkNotNull(contextRef.get()) { "RustWorkerBridge.init(context) not called" }
        closeWorker()
        val provider = ShellProvider.entries.firstOrNull { it.key == providerKey }
            ?: error("Unknown shell provider: $providerKey")
        val conn = WorkerDeviceConnection.open(context, provider) {
            serviceRef.set(null)
            runCatching { nativeOnWorkerLost() }
            lostListener?.invoke()
        }
        connectionRef.set(conn)
        return try {
            val svc = conn.await()
            serviceRef.set(svc)
            traceGameExits(svc)
            true
        } catch (error: Throwable) {
            closeWorker()
            throw error
        }
    }

    /** Before the action adds its own force stops and installs, which push older exits out of Android's list. */
    private fun traceGameExits(service: IPrivilegedDeviceService) {
        val exits = runCatching { service.gameExits() }.getOrElse { "unavailable (${it.message})" }
        DiagnosticTrace.event("game", "Previous game process exits: $exits")
    }

    @JvmStatic
    fun closeWorker() {
        serviceRef.set(null)
        connectionRef.getAndSet(null)?.let { runCatching { it.close() } }
    }

    @JvmStatic
    fun isWorkerConnected(): Boolean = serviceRef.get()?.asBinder()?.isBinderAlive == true

    @JvmStatic
    fun getService(): IPrivilegedDeviceService? = serviceRef.get()

    @JvmStatic
    fun diagnostics(): String = checkService().diagnostics()

    @JvmStatic
    fun gameApkInfo(): String = checkService().gameApkInfo()

    @JvmStatic
    fun forceStopGame() = checkService().forceStopGame()

    @JvmStatic
    fun estimateGameSnapshot(): String = checkService().estimateGameSnapshot()

    @JvmStatic
    fun clearGameWatchdog() = checkService().clearGameWatchdog()

    @JvmStatic
    fun clearSessionTemp(session: String, relative: String) = checkService().clearSessionTemp(session, relative)

    @JvmStatic
    fun restoreWatchdogDirectory(relative: String) = checkService().restoreWatchdogDirectory(relative)

    @JvmStatic
    fun deleteGameFile(session: String, relative: String, sha256: String) =
        checkService().deleteGameFile(session, relative, sha256)

    @JvmStatic
    fun releaseReplacedGameApks(): String = checkService().releaseReplacedGameApks()

    @JvmStatic
    fun copyGameApkToFd(fd: Int): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().copyGameApk(pfd)
    }

    @JvmStatic
    fun hashGameSnapshotToFd(fd: Int, maximumBytes: Long): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().hashGameSnapshot(pfd, maximumBytes)
    }

    @JvmStatic
    fun snapshotGameMetadataToFd(fd: Int, maximumBytes: Long): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().snapshotGameMetadata(pfd, maximumBytes)
    }

    @JvmStatic
    fun snapshotGameFilesFromFd(selectionFd: Int, destinationFd: Int, maximumBytes: Long): String =
        ParcelFileDescriptor.fromFd(selectionFd).use { selPfd ->
            ParcelFileDescriptor.fromFd(destinationFd).use { destPfd ->
                checkService().snapshotGameFiles(selPfd, destPfd, maximumBytes)
            }
        }

    @JvmStatic
    fun snapshotGameToFd(fd: Int, maximumBytes: Long): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().snapshotGame(pfd, maximumBytes)
    }

    @JvmStatic
    fun writeGameFileFromFd(session: String, relative: String, fd: Int, length: Long, sha256: String): String =
        ParcelFileDescriptor.fromFd(fd).use { pfd ->
            checkService().writeGameFile(session, relative, pfd, length, sha256)
        }

    @JvmStatic
    fun replaceGameApkFromFd(fd: Int, length: Long): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().replaceGameApk(pfd, length)
    }

    @JvmStatic
    fun validateGameSnapshotFromFd(fd: Int): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().validateGameSnapshot(pfd)
    }

    @JvmStatic
    fun firstSetupGameAbsent(): Boolean = checkService().firstSetupGameAbsent()

    @JvmStatic
    fun removeGameForFirstSetup(expectedSourceSha256: String) =
        checkService().removeGameForFirstSetup(expectedSourceSha256)

    @JvmStatic
    fun installFirstSetupGameFromFd(fd: Int, length: Long): String = ParcelFileDescriptor.fromFd(fd).use { pfd ->
        checkService().installFirstSetupGame(pfd, length)
    }

    @JvmStatic
    fun validateFirstSetupSource(expectedSourceSha256: String) =
        checkService().validateFirstSetupSource(expectedSourceSha256)

    @JvmStatic
    fun checkGameProfiles() = checkService().checkGameProfiles()

    /** [sourceFd] is -1 when the original had no such file. */
    @JvmStatic
    fun reconcileGameFilesFromFd(
        session: String,
        operation: String,
        relative: String,
        policyFd: Int,
        sourceFd: Int,
        length: Long,
        sha256: String,
    ): String = ParcelFileDescriptor.fromFd(policyFd).use { policy ->
        if (sourceFd < 0) checkService().reconcileGameFiles(session, operation, relative, policy, null, 0, "")
        else ParcelFileDescriptor.fromFd(sourceFd).use { source ->
            checkService().reconcileGameFiles(session, operation, relative, policy, source, length, sha256)
        }
    }

    /** With [fd] -1, only ask whether the game has a finished S2 download. */
    @JvmStatic
    fun copyS2UpdateToFd(fd: Int): Boolean =
        if (fd < 0) checkService().copyS2Update(null)
        else ParcelFileDescriptor.fromFd(fd).use { pfd -> checkService().copyS2Update(pfd) }

    /**
     * The app's private folder, which holds every saved record, canonicalized once: every private
     * record path is built from it, so Rust's exact canonical comparisons hold. Android may reach the
     * app's data folder through its own per-user alias (`/data/user/0/<package>` for
     * `/data/data/<package>`); that alias, at or above the data folder, is the only one trusted.
     * Every folder from the data folder down to the files folder must be unlinked and resolve to the
     * same relative path under the canonical data folder.
     */
    private fun privateRoot(context: Context): File {
        val files = context.filesDir.absoluteFile.toPath().normalize()
        val data = context.dataDir.absoluteFile.toPath().normalize()
        val canonicalData = context.dataDir.canonicalFile.toPath()
        val from = listOf(data, canonicalData).firstOrNull { files.startsWith(it) && files != it }
        checkNotNull(from) { "Private files folder is outside the app data folder" }
        var current = files
        while (current != from) {
            check(!Files.isSymbolicLink(current)) { "Linked private root" }
            current = checkNotNull(current.parent)
        }
        check(!Files.isSymbolicLink(from)) { "Linked app data folder" }
        val canonical = context.filesDir.canonicalFile
        check(canonical.toPath() == canonicalData.resolve(from.relativize(files))) { "Private path alias" }
        return canonical
    }

    /** The app's private folder, which holds every saved record. */
    @JvmStatic
    fun filesDir(): String = privateRoot(checkContext()).path

    @JvmStatic
    fun usableBytes(): Long = checkContext().filesDir.usableSpace

    /** Local time as the kept delta records it. */
    @JvmStatic
    fun localTime(): String =
        LocalDateTime.now().format(DateTimeFormatter.ofPattern("uuuu-MM-dd'T'HH:mm:ss", Locale.ROOT))

    /** This phone as a saved action names it. Only the primary Android user is supported. */
    @JvmStatic
    fun deviceId(): String {
        check(Process.myUid() / 100000 == 0) { "Only the primary Android user is supported" }
        val id = Settings.Secure.getString(checkContext().contentResolver, Settings.Secure.ANDROID_ID)
        check(!id.isNullOrBlank()) { "Device identity is unavailable" }
        return id
    }

    /** Package, version, signer and debug flag of one APK file, as JSON. Rust measures its bytes. */
    @JvmStatic
    fun apkMetadata(path: String): String = ApkMetadata.archive(checkContext(), File(path)).toString()

    /** The same fields for the installed game app. */
    @JvmStatic
    fun installedGameMetadata(): String = ApkMetadata.installedGame(checkContext()).toString()

    /** The installed patcher's own files, which identify the producer of a checkpoint. */
    @JvmStatic
    fun installedPatcher(): String {
        val info = checkContext().applicationInfo
        return JSONObject()
            .put("base", info.sourceDir)
            .put("splits", JSONArray(info.splitSourceDirs.orEmpty().toList()))
            .put("native", info.nativeLibraryDir)
            .put("abis", JSONArray(Build.SUPPORTED_ABIS.toList()))
            .toString()
    }

    @JvmStatic
    fun copyAssetToFd(name: String, fd: Int) {
        ParcelFileDescriptor.AutoCloseOutputStream(ParcelFileDescriptor.fromFd(fd)).use { out ->
            checkContext().assets.open(name).use { it.copyTo(out) }
        }
    }

    /**
     * Class and message of a Java failure, as `<kind>\n<message>`, for Rust's `WorkerError`. The lost kinds
     * mean the shell provider went away: they say nothing about the game app or its files.
     */
    @JvmStatic
    fun describeFailure(error: Throwable): String {
        val causes = generateSequence(error) { it.cause }.take(16).toList()
        val kind = when {
            causes.any { it is DeadObjectException || it.message == NOT_CONNECTED } -> "disconnected"
            causes.any { it is RemoteException } -> "remote"
            causes.any { it is EOFException } -> "eof"
            causes.any { it is TimeoutException } -> "timeout"
            else -> "refusal"
        }
        val message = causes.firstNotNullOfOrNull { cause -> cause.message?.takeIf { it.isNotBlank() } }
        return "$kind\n${message ?: error.javaClass.simpleName}"
    }

    /**
     * Run one worker request to its end and return the record it saved in `worker-state.json`. It blocks for
     * minutes: call it off the main thread while [PatchWorkerService] is in the foreground. Throws when another
     * request is running or the record cannot be saved.
     *
     * [request] holds the action's name, its own fields and the `flow` that asked for it. [providerKey] is the
     * player's provider; a saved Start keeps its own.
     */
    @JvmStatic
    fun runWorker(request: String, providerKey: String): String {
        check(ensureNativeContext()) { "The Rust library is not loaded" }
        return nativeRunWorker(request, providerKey)
    }

    /**
     * Dispatch one JSON command (`status`, `choose`, `start`, `remove`, `recover`, `stop`, `advance`,
     * `resume_storage_wait`, `confirm_first_setup`, `confirm_setup_update`, `opened_game_for_setup`,
     * `launch`, `end`, `reset`) to the Rust `AutomaticFlow` state machine and return its JSON response.
     */
    @JvmStatic
    fun flow(command: String): String {
        check(ensureNativeContext()) { "The Rust library is not loaded" }
        return nativeFlow(command)
    }

    /** Push a foreground-service notification update from Rust. */
    @JvmStatic
    fun updateNotification(title: String, text: String, cancelLabel: String?, stopping: Boolean) {
        val context = contextRef.get() ?: return
        PatchWorkerService.updateNotification(context, title, text, cancelLabel, stopping)
    }

    /** Called by Rust on each worker progress/log line. */
    @JvmStatic
    fun onWorkerProgress(line: String) {
        runCatching { DiagnosticTrace.event("worker", line) }
        runCatching { PatchWorkerService.reportProgress(contextRef.get(), line) }
        progressListener?.invoke(line)
    }

    /** Called by [PatchWorkerService] when a background `runWorker` request finishes or fails. */
    @JvmStatic
    fun onWorkerFinished(record: String?, error: String?) {
        finishedListener?.invoke(record, error)
    }

    /** Read the latest persisted `worker-state.json` from the app's private files directory, or null if absent. */
    @JvmStatic
    fun readWorkerState(): String? {
        val file = File(checkContext().filesDir, "worker-state.json")
        if (!file.isFile) return null
        return runCatching { file.readText(Charsets.UTF_8) }.getOrNull()
    }

    /** Read rotated + active diagnostic trace logs (`trace.log.1` + `trace.log`) for *Send log*. */
    @JvmStatic
    fun readDiagnosticTrace(): String {
        val dir = checkContext().filesDir
        return buildString {
            val previous = File(dir, DiagnosticTrace.PREVIOUS)
            if (previous.isFile) {
                runCatching { append(previous.readText(Charsets.UTF_8)) }
            }
            val current = File(dir, DiagnosticTrace.FILE)
            if (current.isFile) {
                runCatching { append(current.readText(Charsets.UTF_8)) }
            }
        }
    }

    /** Called by [PatchWorkerService.onTimeout] to signal Rust to save its checkpoint (trap T11). */
    @JvmStatic
    fun onServiceTimeout() {
        runCatching { nativeOnTimeout() }
        timeoutListener?.invoke()
    }

    /** Called by [PatchWorkerService] (notification cancel) or [HokAceAndroidPlugin] (UI stop). */
    @JvmOverloads
    @JvmStatic
    fun onCancelRequested(notifyListener: Boolean = true) {
        runCatching { nativeOnCancel() }
        if (notifyListener) {
            cancelListener?.invoke()
        }
    }

    private fun checkService(): IPrivilegedDeviceService =
        checkNotNull(serviceRef.get()) { NOT_CONNECTED }

    private fun checkContext(): Context =
        checkNotNull(contextRef.get()) { "RustWorkerBridge.init(context) not called" }

    @JvmStatic
    private external fun nativeInitContext(context: Context)

    @JvmStatic
    private external fun nativeRunWorker(request: String, providerKey: String): String

    @JvmStatic
    private external fun nativeFlow(command: String): String

    @JvmStatic
    private external fun nativeOnTimeout()

    @JvmStatic
    private external fun nativeOnCancel()

    @JvmStatic
    private external fun nativeOnWorkerLost()
}
