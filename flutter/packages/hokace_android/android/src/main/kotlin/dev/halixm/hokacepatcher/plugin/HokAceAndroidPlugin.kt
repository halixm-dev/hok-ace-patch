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
import java.util.concurrent.Executors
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
 * package installer, SAF log export, launcher shortcuts, and Rust `ndk-context` initialization)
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
        const val REQUEST_EXPORT_LOG = 1405
        const val GAME_PACKAGE = "com.tencent.tmgp.osgame"
    }

    private lateinit var appContext: Context
    private lateinit var methodChannel: MethodChannel
    private lateinit var eventChannel: EventChannel
    private val mainHandler = Handler(Looper.getMainLooper())
    private val flowExecutor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "hokace-flow-call")
    }

    private var activityBinding: ActivityPluginBinding? = null
    private var eventSink: EventChannel.EventSink? = null
    private var pendingExportResult: MethodChannel.Result? = null
    private var pendingExportText: String? = null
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
            "isPatchServiceWorking" -> result.success(PatchWorkerService.isWorking)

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

            "exportLogDocument" -> {
                val activity = activityBinding?.activity
                if (activity == null) {
                    result.error("NO_ACTIVITY", "Cannot open document picker without a foreground activity", null)
                    return
                }
                if (pendingExportResult != null) {
                    result.error("EXPORT_IN_PROGRESS", "Log export picker is already open", null)
                    return
                }
                val fileName = call.argument<String>("fileName") ?: "hokace-patcher-log.txt"
                val content = call.argument<String>("content") ?: ""
                pendingExportResult = result
                pendingExportText = content
                val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("text/plain")
                    .putExtra(Intent.EXTRA_TITLE, fileName)
                runCatching {
                    activity.startActivityForResult(intent, REQUEST_EXPORT_LOG)
                }.onFailure { error ->
                    pendingExportResult = null
                    pendingExportText = null
                    result.error("EXPORT_FAILED", error.message, null)
                }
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
                val started = PatchWorkerService.runWorker(
                    context = appContext,
                    request = request,
                    providerKey = provider,
                    title = title,
                    text = text,
                    cancelLabel = cancelLabel,
                    channelName = channelName,
                )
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
            "getElapsedRealtimeMs" -> result.success(SystemClock.elapsedRealtime())
            "getFilesDir" -> result.success(appContext.filesDir.path)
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
        if (requestCode != REQUEST_EXPORT_LOG) return false
        val callback = pendingExportResult
        val text = pendingExportText
        pendingExportResult = null
        pendingExportText = null
        if (callback == null) return true
        if (resultCode != Activity.RESULT_OK || data?.data == null) {
            callback.success(false)
            return true
        }
        val uri = data.data!!
        Thread({
            val ok = runCatching {
                appContext.contentResolver.openOutputStream(uri)?.use { stream ->
                    stream.write((text ?: "").toByteArray(Charsets.UTF_8))
                } ?: error("Cannot open output stream for $uri")
            }.onFailure {
                DiagnosticTrace.error("ui", "Failed to export log document", it)
            }.isSuccess
            mainHandler.post { callback.success(ok) }
        }, "hokace-log-export").start()
        return true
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
