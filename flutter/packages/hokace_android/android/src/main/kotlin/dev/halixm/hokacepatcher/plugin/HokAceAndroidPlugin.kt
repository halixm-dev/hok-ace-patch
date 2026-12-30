package dev.halixm.hokacepatcher.plugin

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference
import dev.halixm.hokacepatcher.AppUpdateDownloader
import dev.halixm.hokacepatcher.UpdateDownloadControl
import dev.halixm.hokacepatcher.UpdateDownloadErrorCode
import dev.halixm.hokacepatcher.UpdateDownloadResult
import dev.halixm.hokacepatcher.DiagnosticReport
import dev.halixm.hokacepatcher.DiagnosticTrace
import dev.halixm.hokacepatcher.LauncherShortcuts
import dev.halixm.hokacepatcher.PatchLanguage
import dev.halixm.hokacepatcher.PatchWorkerService
import dev.halixm.hokacepatcher.RecoveryInstaller
import dev.halixm.hokacepatcher.RunNotification
import dev.halixm.hokacepatcher.RustWorkerBridge
import dev.halixm.hokacepatcher.ShellProvider
import dev.halixm.hokacepatcher.ShizukuLauncher
import dev.halixm.hokacepatcher.WirelessDebugging
import dev.halixm.hokacepatcher.WorkerStartRefused
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.embedding.engine.plugins.activity.ActivityAware
import io.flutter.embedding.engine.plugins.activity.ActivityPluginBinding
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import io.flutter.plugin.common.PluginRegistry
import rikka.shizuku.Shizuku

/**
 * Flutter Android platform plugin for HOK ACE Language Patcher.
 *
 * Exposes Android-only capabilities (Shizuku, Root, wireless debugging, foreground service,
 * package installer, launcher shortcuts, and Rust `ndk-context` initialization)
 * while keeping the privileged worker classes free of Flutter/FRB dependencies (trap T7).
 */
class HokAceAndroidPlugin :
    FlutterPlugin,
    ActivityAware,
    MethodChannel.MethodCallHandler,
    EventChannel.StreamHandler,
    PluginRegistry.ActivityResultListener,
    PluginRegistry.RequestPermissionsResultListener,
    PluginRegistry.NewIntentListener {

    private companion object {
        const val METHOD_CHANNEL = "dev.halixm.hokacepatcher/android"
        const val EVENT_CHANNEL = "dev.halixm.hokacepatcher/android_events"
        const val REQUEST_SHIZUKU_PERMISSION = 1401
        const val REQUEST_INSTALL_UPDATE = 1407
        const val GAME_PACKAGE = "com.tencent.tmgp.osgame"
    }

    private lateinit var appContext: Context
    private lateinit var methodChannel: MethodChannel
    private lateinit var eventChannel: EventChannel
    private val mainHandler = Handler(Looper.getMainLooper())
    private val updateExecutor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "hokace-update-io")
    }
    private val updateDownloader = AppUpdateDownloader()
    private val activeUpdateDownload = AtomicReference<UpdateDownloadControl?>(null)
    private var activeUpdateInstallApkName: String? = null
    private val flowExecutor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "hokace-flow-call")
    }

    private var activityBinding: ActivityPluginBinding? = null
    private var eventSink: EventChannel.EventSink? = null
    private var pendingNotificationResult: MethodChannel.Result? = null
    private var pendingShortcutAction: String? = null

    private val shizukuPermissionListener = Shizuku.OnRequestPermissionResultListener { requestCode, grantResult ->
        if (requestCode == REQUEST_SHIZUKU_PERMISSION) {
            emitEvent(
                mapOf(
                    "type" to "shizuku_permission",
                    "granted" to (grantResult == PackageManager.PERMISSION_GRANTED),
                ),
            )
        }
    }

    private val shizukuBinderReceivedListener = Shizuku.OnBinderReceivedListener {
        emitEvent(mapOf("type" to "shizuku_binder", "alive" to true))
    }

    private val shizukuBinderDeadListener = Shizuku.OnBinderDeadListener {
        emitEvent(mapOf("type" to "shizuku_binder", "alive" to false))
    }

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        appContext = binding.applicationContext
        RustWorkerBridge.init(appContext)
        RustWorkerBridge.setEventListeners(
            onTimeout = { emitEvent(mapOf("type" to "service_timeout")) },
            onCancel = { emitEvent(mapOf("type" to "service_cancel")) },
            onWorkerLost = { emitEvent(mapOf("type" to "worker_lost")) },
            onProgress = { line ->
                emitEvent(mapOf("type" to "worker_progress", "line" to line))
            },
            onWorkerFinished = { record, error ->
                emitEvent(
                    mapOf(
                        "type" to "worker_finished",
                        "record" to record,
                        "error" to error,
                    ),
                )
            },
        )
        methodChannel = MethodChannel(binding.binaryMessenger, METHOD_CHANNEL).also {
            it.setMethodCallHandler(this)
        }
        eventChannel = EventChannel(binding.binaryMessenger, EVENT_CHANNEL).also {
            it.setStreamHandler(this)
        }
        runCatching {
            Shizuku.addRequestPermissionResultListener(shizukuPermissionListener)
            Shizuku.addBinderReceivedListenerSticky(shizukuBinderReceivedListener)
            Shizuku.addBinderDeadListener(shizukuBinderDeadListener)
        }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        methodChannel.setMethodCallHandler(null)
        eventChannel.setStreamHandler(null)
        RustWorkerBridge.setEventListeners(null, null, null, null, null)
        activeUpdateDownload.getAndSet(null)?.cancel()
        updateExecutor.shutdownNow()
        flowExecutor.shutdown()
        runCatching {
            Shizuku.removeRequestPermissionResultListener(shizukuPermissionListener)
            Shizuku.removeBinderReceivedListener(shizukuBinderReceivedListener)
            Shizuku.removeBinderDeadListener(shizukuBinderDeadListener)
        }
    }

    override fun onAttachedToActivity(binding: ActivityPluginBinding) {
        activityBinding = binding
        binding.addActivityResultListener(this)
        binding.addRequestPermissionsResultListener(this)
        binding.addOnNewIntentListener(this)
        pendingShortcutAction = LauncherShortcuts.action(binding.activity.intent)
    }

    override fun onDetachedFromActivityForConfigChanges() {
        detachActivity()
    }

    override fun onReattachedToActivityForConfigChanges(binding: ActivityPluginBinding) {
        onAttachedToActivity(binding)
    }

    override fun onDetachedFromActivity() {
        detachActivity()
    }

    private fun detachActivity() {
        activityBinding?.let {
            it.removeActivityResultListener(this)
            it.removeRequestPermissionsResultListener(this)
            it.removeOnNewIntentListener(this)
        }
        activityBinding = null
    }

    override fun onNewIntent(intent: Intent): Boolean {
        val shortcut = LauncherShortcuts.action(intent) ?: return false
        pendingShortcutAction = shortcut
        emitEvent(mapOf("type" to "launch_shortcut", "action" to shortcut))
        return false
    }

    override fun onListen(arguments: Any?, events: EventChannel.EventSink?) {
        eventSink = events
    }

    override fun onCancel(arguments: Any?) {
        eventSink = null
    }

    private fun emitEvent(payload: Map<String, Any?>) {
        mainHandler.post { eventSink?.success(payload) }
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "initRustContext" -> result.success(RustWorkerBridge.ensureNativeContext(appContext))

            "getLanguage" -> result.success(PatchLanguage.current(appContext))
            "setLanguage" -> {
                val code = call.argument<String>("language")
                if (code == null || code !in PatchLanguage.choices) {
                    result.error("INVALID_LANGUAGE", "Unknown language: $code", null)
                } else {
                    runCatching { PatchLanguage.set(appContext, code) }
                        .onSuccess { result.success(null) }
                        .onFailure { error ->
                            result.error("LANGUAGE_SAVE_FAILED", error.message ?: "Cannot save language", null)
                        }
                }
            }

            "getProvider" -> result.success(ShellProvider.current(appContext).key)
            "setProvider" -> {
                val key = call.argument<String>("provider")
                val provider = ShellProvider.entries.firstOrNull { it.key == key }
                if (provider == null) {
                    result.error("INVALID_PROVIDER", "Unknown provider: $key", null)
                } else {
                    ShellProvider.set(appContext, provider)
                    result.success(null)
                }
            }
            "getAvailableProviders" -> {
                result.success(ShellProvider.entries.filter { it.available }.map { it.key })
            }
            "getProviderEnvironment" -> {
                result.success(
                    mapOf(
                        "sdkInt" to Build.VERSION.SDK_INT,
                        "release" to Build.VERSION.RELEASE,
                        "manufacturer" to Build.MANUFACTURER,
                        "model" to Build.MODEL,
                        "shizukuInstalled" to ShizukuLauncher.isInstalled(appContext),
                        "shizukuAlive" to runCatching { Shizuku.pingBinder() }.getOrDefault(false),
                        "shizukuPermission" to (
                            runCatching { Shizuku.pingBinder() }.getOrDefault(false) &&
                                runCatching { Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED }
                                    .getOrDefault(false)
                            ),
                        "shizukuUid" to runCatching {
                            if (Shizuku.pingBinder()) Shizuku.getUid() else -1
                        }.getOrDefault(-1),
                        "wifiConnected" to WirelessDebugging.onWifi(appContext),
                        "wirelessPaired" to WirelessDebugging.paired(appContext),
                        "wirelessSwitchedOn" to WirelessDebugging.switchedOn(appContext),
                    ),
                )
            }

            "isShizukuInstalled" -> result.success(ShizukuLauncher.isInstalled(appContext))
            "openShizuku" -> {
                val activity = activityBinding?.activity
                val ok = if (activity != null) ShizukuLauncher.open(activity) else ShizukuLauncher.open(appContext)
                result.success(ok)
            }
            "pingShizuku" -> result.success(runCatching { Shizuku.pingBinder() }.getOrDefault(false))
            "hasShizukuPermission" -> {
                val granted = runCatching {
                    Shizuku.pingBinder() && Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED
                }.getOrDefault(false)
                result.success(granted)
            }
            "requestShizukuPermission" -> {
                if (!runCatching { Shizuku.pingBinder() }.getOrDefault(false)) {
                    result.success(false)
                    return
                }
                if (runCatching { Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED }.getOrDefault(false)) {
                    result.success(true)
                    return
                }
                runCatching { Shizuku.requestPermission(REQUEST_SHIZUKU_PERMISSION) }
                    .onSuccess { result.success(true) }
                    .onFailure { result.error("SHIZUKU_PERMISSION", it.message, null) }
            }
            "getShizukuUid" -> result.success(runCatching { Shizuku.getUid() }.getOrDefault(-1))

            "startPatchService" -> {
                val title = call.argument<String>("title") ?: "HOK ACE Language Patcher"
                val text = call.argument<String>("text") ?: "Starting"
                val cancelLabel = call.argument<String>("cancelLabel") ?: "Cancel and recover"
                val channelName = call.argument<String>("channelName") ?: "Game patch progress"
                PatchWorkerService.start(appContext, title, text, cancelLabel, channelName)
                result.success(null)
            }
            "updatePatchNotification" -> {
                val title = call.argument<String>("title") ?: "HOK ACE Language Patcher"
                val text = call.argument<String>("text") ?: "Working"
                val cancelLabel = call.argument<String>("cancelLabel")
                val stopping = call.argument<Boolean>("stopping") ?: false
                PatchWorkerService.updateNotification(appContext, title, text, cancelLabel, stopping)
                result.success(null)
            }
            "stopPatchService" -> {
                PatchWorkerService.stop(appContext)
                result.success(null)
            }
            "isPatchServiceWorking" -> result.success(PatchWorkerService.workerActive)

            "askNotificationPermission" -> {
                val activity = activityBinding?.activity
                if (activity == null) {
                    result.success(false)
                    return
                }
                if (Build.VERSION.SDK_INT < 33 ||
                    activity.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) ==
                    PackageManager.PERMISSION_GRANTED
                ) {
                    result.success(true)
                    return
                }
                val asked = RunNotification.askOnce(activity)
                if (!asked) {
                    result.success(false)
                } else {
                    pendingNotificationResult = result
                }
            }
            "postResultNotification" -> {
                val title = call.argument<String>("title") ?: ""
                val text = call.argument<String>("text") ?: ""
                val openGame = call.argument<Boolean>("openGame") ?: false
                val channelName = call.argument<String>("channelName") ?: "Patch results"
                val openGameLabel = call.argument<String>("openGameLabel") ?: "Open game"
                RunNotification.post(appContext, title, text, openGame, channelName, openGameLabel)
                result.success(null)
            }

            "canRequestPackageInstalls" -> result.success(RecoveryInstaller.canRequestPackageInstalls(appContext))
            "openUnknownAppSourcesSettings" -> {
                val activity = activityBinding?.activity
                result.success(if (activity != null) RecoveryInstaller.openUnknownAppSourcesSettings(activity) else false)
            }
            "openApkInstaller" -> {
                val kind = call.argument<String>("kind") ?: "recovery"
                val idOrName = call.argument<String>("idOrName") ?: ""
                if (kind == "update") {
                    val activity = activityBinding?.activity
                    if (activity == null) {
                        result.success(false)
                        return
                    }
                    val ok = runCatching {
                        RecoveryInstaller.openUpdateApkInstallerForResult(
                            activity,
                            idOrName,
                            REQUEST_INSTALL_UPDATE,
                        )
                    }.getOrDefault(false)
                    if (ok) {
                        activeUpdateInstallApkName = idOrName
                    }
                    result.success(ok)
                    return
                }
                val host: Context = activityBinding?.activity ?: appContext
                val ok = runCatching {
                    val uri = when (kind) {
                        "update" -> RecoveryInstaller.updateUri(host, idOrName)
                        else -> RecoveryInstaller.recoveryUri(host, idOrName)
                    }
                    RecoveryInstaller.openApkInstaller(host, uri)
                }.getOrDefault(false)
                result.success(ok)
            }
            "downloadAndVerifyUpdateApk" -> {
                val url = call.argument<String>("url") ?: ""
                val expectedVersion = call.argument<String>("expectedVersion") ?: ""
                val expectedBytes = call.argument<Number>("expectedBytes")?.toLong() ?: -1L
                val expectedSha256 = call.argument<String>("expectedSha256")
                val control = UpdateDownloadControl()
                if (!activeUpdateDownload.compareAndSet(null, control)) {
                    result.success(
                        mapOf(
                            "ok" to false,
                            "code" to UpdateDownloadErrorCode.DOWNLOAD_FAILED.wire,
                            "detail" to "Download already in progress",
                        ),
                    )
                    return
                }
                updateExecutor.execute {
                    val outcome = try {
                        updateDownloader.downloadAndVerify(
                            context = appContext,
                            url = url,
                            expectedVersion = expectedVersion,
                            expectedBytes = expectedBytes,
                            expectedSha256 = expectedSha256,
                            control = control,
                            onProgress = { received, total, percent ->
                                emitEvent(
                                    mapOf(
                                        "type" to "update_download_progress",
                                        "phase" to "downloading",
                                        "received" to received,
                                        "total" to total,
                                        "percent" to percent,
                                    ),
                                )
                            },
                            onVerifying = {
                                emitEvent(
                                    mapOf(
                                        "type" to "update_download_progress",
                                        "phase" to "verifying",
                                        "received" to expectedBytes,
                                        "total" to expectedBytes,
                                        "percent" to 100,
                                    ),
                                )
                            },
                        )
                    } finally {
                        activeUpdateDownload.compareAndSet(control, null)
                    }
                    val payload = when (outcome) {
                        is UpdateDownloadResult.Verified -> mapOf(
                            "ok" to true,
                            "fileName" to outcome.fileName,
                        )
                        is UpdateDownloadResult.Failed -> mapOf(
                            "ok" to false,
                            "code" to outcome.code.wire,
                            "detail" to outcome.detail,
                        )
                    }
                    mainHandler.post { result.success(payload) }
                }
            }
            "cancelUpdateDownload" -> {
                val active = activeUpdateDownload.get()
                if (active != null) {
                    active.cancel()
                    result.success(true)
                } else {
                    result.success(false)
                }
            }
            "deleteUpdateApk" -> {
                val fileName = call.argument<String>("fileName") ?: ""
                result.success(RecoveryInstaller.deleteUpdateApk(appContext, fileName))
            }
            "openGame" -> {
                val host: Context = activityBinding?.activity ?: appContext
                val launch = host.packageManager.getLaunchIntentForPackage(GAME_PACKAGE)
                if (launch == null) {
                    result.success(false)
                } else {
                    if (host !is Activity) launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    result.success(runCatching { host.startActivity(launch) }.isSuccess)
                }
            }
            "openUrl" -> {
                val url = call.argument<String>("url") ?: ""
                val host: Context = activityBinding?.activity ?: appContext
                val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
                if (host !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                result.success(runCatching { host.startActivity(intent) }.isSuccess)
            }

            "isWifiConnected" -> result.success(WirelessDebugging.onWifi(appContext))
            "isWirelessPaired" -> result.success(WirelessDebugging.paired(appContext))
            "isWirelessSwitchedOn" -> result.success(WirelessDebugging.switchedOn(appContext))
            "openWirelessSettings" -> {
                val activity = activityBinding?.activity
                result.success(if (activity != null) WirelessDebugging.openSettings(activity) else false)
            }
            "askForPairingCode" -> {
                val text = call.argument<String>("text")
                val ok = if (text != null) WirelessDebugging.askForCode(appContext, text)
                else WirelessDebugging.askForCode(appContext)
                result.success(ok)
            }
            "pairWireless" -> {
                val code = call.argument<String>("code") ?: ""
                Thread({
                    WirelessDebugging.pair(appContext, code)
                    mainHandler.post { result.success(WirelessDebugging.paired(appContext)) }
                }, "hokace-pair-call").start()
            }
            "forgetWirelessPairing" -> {
                WirelessDebugging.forget(appContext)
                result.success(null)
            }

            "publishShortcuts" -> {
                val labels = call.argument<Map<String, String>>("labels") ?: emptyMap()
                result.success(LauncherShortcuts.publish(appContext, labels))
            }
            "consumeLaunchShortcutAction" -> {
                val action = pendingShortcutAction
                pendingShortcutAction = null
                result.success(action)
            }

            "isWorkerConnected" -> result.success(RustWorkerBridge.isWorkerConnected())
            "closeWorker" -> {
                RustWorkerBridge.closeWorker()
                result.success(null)
            }

            "flow" -> {
                val command = call.argument<String>("command")
                if (command.isNullOrBlank()) {
                    result.error("INVALID_FLOW_COMMAND", "Flow command is required", null)
                    return
                }
                flowExecutor.execute {
                    runCatching { RustWorkerBridge.flow(command) }
                        .onSuccess { response -> mainHandler.post { result.success(response) } }
                        .onFailure { error ->
                            DiagnosticTrace.error("flow", "RustWorkerBridge.flow failed", error)
                            mainHandler.post {
                                result.error("FLOW_FAILED", error.message ?: error.javaClass.simpleName, null)
                            }
                        }
                }
            }
            "startWorkerAction" -> {
                val request = call.argument<String>("request")
                val provider = call.argument<String>("provider")
                if (request.isNullOrBlank() || provider.isNullOrBlank()) {
                    result.error("INVALID_WORKER_REQUEST", "Worker request and provider are required", null)
                    return
                }
                val title = call.argument<String>("title") ?: "HOK ACE Language Patcher"
                val text = call.argument<String>("text") ?: "Starting"
                val cancelLabel = call.argument<String>("cancelLabel") ?: "Cancel and recover"
                val channelName = call.argument<String>("channelName") ?: "Game patch progress"
                val started = try {
                    PatchWorkerService.runWorker(
                        context = appContext,
                        request = request,
                        providerKey = provider,
                        title = title,
                        text = text,
                        cancelLabel = cancelLabel,
                        channelName = channelName,
                    )
                } catch (refused: WorkerStartRefused) {
                    DiagnosticTrace.event("worker", "${refused.message}: ${refused.cause?.message}")
                    result.error("WORKER_START_REFUSED", refused.message, null)
                    return
                }
                result.success(started)
            }
            "runWorker" -> {
                val request = call.argument<String>("request")
                val provider = call.argument<String>("provider")
                if (request.isNullOrBlank() || provider.isNullOrBlank()) {
                    result.error("INVALID_WORKER_REQUEST", "Worker request and provider are required", null)
                    return
                }
                Thread({
                    runCatching { RustWorkerBridge.runWorker(request, provider) }
                        .onSuccess { record -> mainHandler.post { result.success(record) } }
                        .onFailure { error ->
                            DiagnosticTrace.error("worker", "RustWorkerBridge.runWorker failed", error)
                            mainHandler.post {
                                result.error("WORKER_FAILED", error.message ?: error.javaClass.simpleName, null)
                            }
                        }
                }, "hokace-run-worker-call").start()
            }
            "requestWorkerCancel" -> {
                val text = call.argument<String>("text") ?: "Stopping safely"
                PatchWorkerService.markStopping(appContext, text)
                RustWorkerBridge.onCancelRequested(notifyListener = false)
                result.success(null)
            }
            "readWorkerState" -> {
                flowExecutor.execute {
                    val state = runCatching { RustWorkerBridge.readWorkerState() }.getOrNull()
                    mainHandler.post { result.success(state) }
                }
            }
            "readDiagnosticTrace" -> {
                flowExecutor.execute {
                    val trace = runCatching { RustWorkerBridge.readDiagnosticTrace() }.getOrDefault("")
                    mainHandler.post { result.success(trace) }
                }
            }
            "readDiagnosticReport" -> {
                // Off the flow thread: logcat and the saved crash record may take seconds.
                Thread({
                    val report = DiagnosticReport(appContext).read()
                    mainHandler.post { result.success(report) }
                }, "hokace-diagnostic-report").start()
            }
            "getElapsedRealtimeMs" -> result.success(SystemClock.elapsedRealtime())
            "getFilesDir" -> result.success(appContext.filesDir.path)
            "getDeviceId" -> result.success(
                Settings.Secure.getString(appContext.contentResolver, Settings.Secure.ANDROID_ID),
            )
            "getAppVersion" -> {
                val version = runCatching {
                    appContext.packageManager.getPackageInfo(appContext.packageName, 0).versionName
                }.getOrNull().orEmpty()
                result.success(version)
            }

            else -> result.notImplemented()
        }
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?): Boolean {
        if (requestCode == REQUEST_INSTALL_UPDATE) {
            val name = activeUpdateInstallApkName
            activeUpdateInstallApkName = null
            if (name != null) {
                RecoveryInstaller.deleteUpdateApk(appContext, name)
            }
            emitEvent(
                mapOf(
                    "type" to "update_install_result",
                    "failed" to (resultCode == Activity.RESULT_FIRST_USER),
                ),
            )
            return true
        }
        return false
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ): Boolean {
        if (requestCode != RunNotification.REQUEST) return false
        val callback = pendingNotificationResult
        pendingNotificationResult = null
        val granted = grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED
        callback?.success(granted)
        return true
    }
}
