package dev.halixm.hokacepatcher

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Shrunk foreground-service lifecycle for active Rust jobs (`dataSync`).
 *
 * Manages start/stop, progress notification updates pushed from Rust/Dart, the cancel notification action,
 * and `onTimeout` (trap T11) which signals Rust to save its checkpoint and stops promptly.
 */
class PatchWorkerService : Service() {
    companion object {
        const val ACTION_START = "dev.halixm.hokacepatcher.action.START"
        const val ACTION_RUN_WORKER = "dev.halixm.hokacepatcher.action.RUN_WORKER"
        const val ACTION_UPDATE = "dev.halixm.hokacepatcher.action.UPDATE"
        const val ACTION_STOP = "dev.halixm.hokacepatcher.action.STOP"
        const val ACTION_CANCEL = "dev.halixm.hokacepatcher.action.CANCEL"

        const val EXTRA_TITLE = "title"
        const val EXTRA_TEXT = "text"
        const val EXTRA_CANCEL_LABEL = "cancel_label"
        const val EXTRA_CHANNEL_NAME = "channel_name"
        const val EXTRA_STOPPING = "stopping"
        const val EXTRA_REQUEST = "request"
        const val EXTRA_PROVIDER = "provider"

        private const val CHANNEL_ID = "patch"
        private const val NOTIFICATION_ID = 1402

        @Volatile
        var isWorking: Boolean = false
            internal set

        @Volatile
        internal var activeTitle: String = "HOK ACE Language Patcher"

        @Volatile
        internal var activeCancelLabel: String? = "Cancel and recover"

        @Volatile
        internal var activeStopping: Boolean = false

        @Volatile
        internal var progressNotificationSink: ((title: String, text: String, cancelLabel: String?, stopping: Boolean) -> Unit)? = null

        internal val workerBusy = AtomicBoolean(false)
        internal val workerEnqueued = AtomicBoolean(false)

        /**
         * Run a worker task and clear busy/working flags BEFORE notifying [RustWorkerBridge.onWorkerFinished]
         * so Dart's immediate `advanceFlow()` never observes a stale `isWorking == true` or `workerBusy == true`.
         */
        internal fun executeWorkerTask(
            task: () -> String,
            onCleanup: () -> Unit,
        ) {
            var record: String? = null
            var failure: String? = null
            try {
                record = task()
            } catch (error: Throwable) {
                runCatching { DiagnosticTrace.error("worker", "RustWorkerBridge.runWorker failed", error) }
                failure = RustWorkerBridge.describeFailure(error)
            } finally {
                workerBusy.set(false)
                workerEnqueued.set(false)
                isWorking = false
                activeStopping = false
                runCatching { onCleanup() }
            }
            RustWorkerBridge.onWorkerFinished(record, failure)
        }

        /**
         * Drive the foreground-service notification directly from Rust `WorkerHost.report` progress
         * lines so updates continue even when the Flutter UI is closed or backgrounded (trap T10).
         */
        fun reportProgress(context: Context?, line: String) {
            val trimmed = line.trim()
            if (trimmed.isEmpty() || !isWorking) return
            val title = activeTitle
            val cancelLabel = if (activeStopping) null else activeCancelLabel
            val sink = progressNotificationSink
            if (sink != null) {
                sink(title, trimmed, cancelLabel, activeStopping)
                return
            }
            if (context != null) {
                updateNotification(context, title, trimmed, cancelLabel, activeStopping)
            }
        }

        fun start(
            context: Context,
            title: String,
            text: String,
            cancelLabel: String = "Cancel and recover",
            channelName: String = "Game patch progress",
        ) {
            val intent = Intent(context, PatchWorkerService::class.java)
                .setAction(ACTION_START)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_TEXT, text)
                .putExtra(EXTRA_CANCEL_LABEL, cancelLabel)
                .putExtra(EXTRA_CHANNEL_NAME, channelName)
            context.startForegroundService(intent)
        }

        /**
         * Start the foreground service and execute [RustWorkerBridge.runWorker] on the service's
         * own background thread so work survives Flutter UI teardown (trap T10).
         * Returns `false` if a worker request is already active.
         */
        fun runWorker(
            context: Context,
            request: String,
            providerKey: String,
            title: String = "HOK ACE Language Patcher",
            text: String = "Starting",
            cancelLabel: String = "Cancel and recover",
            channelName: String = "Game patch progress",
        ): Boolean {
            if (!workerBusy.compareAndSet(false, true)) return false
            workerEnqueued.set(true)
            val intent = Intent(context, PatchWorkerService::class.java)
                .setAction(ACTION_RUN_WORKER)
                .putExtra(EXTRA_REQUEST, request)
                .putExtra(EXTRA_PROVIDER, providerKey)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_TEXT, text)
                .putExtra(EXTRA_CANCEL_LABEL, cancelLabel)
                .putExtra(EXTRA_CHANNEL_NAME, channelName)
            return try {
                context.startForegroundService(intent)
                true
            } catch (error: Throwable) {
                workerEnqueued.set(false)
                workerBusy.set(false)
                throw error
            }
        }

        fun updateNotification(
            context: Context,
            title: String,
            text: String,
            cancelLabel: String? = null,
            stopping: Boolean = false,
        ) {
            if (!isWorking) return
            val intent = Intent(context, PatchWorkerService::class.java)
                .setAction(ACTION_UPDATE)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_TEXT, text)
                .putExtra(EXTRA_STOPPING, stopping)
            if (cancelLabel != null) intent.putExtra(EXTRA_CANCEL_LABEL, cancelLabel)
            context.startService(intent)
        }

        fun stop(context: Context) {
            context.startService(Intent(context, PatchWorkerService::class.java).setAction(ACTION_STOP))
        }
    }

    @Volatile
    private var stopping = false

    private var workerExecutor: ExecutorService? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        workerExecutor = Executors.newSingleThreadExecutor { runnable ->
            Thread(runnable, "hokace-rust-worker")
        }
        DiagnosticTrace.init(this)
        DiagnosticTrace.event("worker", "PatchWorkerService created")
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START -> {
                isWorking = true
                stopping = false
                activeStopping = false
                activeTitle = intent.getStringExtra(EXTRA_TITLE) ?: "HOK ACE Language Patcher"
                activeCancelLabel = intent.getStringExtra(EXTRA_CANCEL_LABEL) ?: "Cancel and recover"
                showForeground(
                    title = activeTitle,
                    text = intent.getStringExtra(EXTRA_TEXT) ?: "Starting",
                    cancelLabel = activeCancelLabel,
                    channelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: "Game patch progress",
                )
            }
            ACTION_RUN_WORKER -> {
                val request = intent.getStringExtra(EXTRA_REQUEST)
                val providerKey = intent.getStringExtra(EXTRA_PROVIDER)
                val wasEnqueued = workerEnqueued.getAndSet(false)
                if (request.isNullOrBlank() || providerKey.isNullOrBlank()) {
                    if (wasEnqueued) workerBusy.set(false)
                    if (!isWorking) stopSelf(startId)
                    return START_NOT_STICKY
                }
                if (!wasEnqueued && !workerBusy.compareAndSet(false, true)) {
                    DiagnosticTrace.event("worker", "Ignoring duplicate ACTION_RUN_WORKER while busy")
                    return START_NOT_STICKY
                }
                isWorking = true
                stopping = false
                activeStopping = false
                activeTitle = intent.getStringExtra(EXTRA_TITLE) ?: "HOK ACE Language Patcher"
                activeCancelLabel = intent.getStringExtra(EXTRA_CANCEL_LABEL) ?: "Cancel and recover"
                showForeground(
                    title = activeTitle,
                    text = intent.getStringExtra(EXTRA_TEXT) ?: "Starting",
                    cancelLabel = activeCancelLabel,
                    channelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: "Game patch progress",
                )
                val executor = workerExecutor ?: Executors.newSingleThreadExecutor().also { workerExecutor = it }
                executor.execute {
                    executeWorkerTask(
                        task = {
                            RustWorkerBridge.init(applicationContext)
                            RustWorkerBridge.runWorker(request, providerKey)
                        },
                        onCleanup = {
                            stopping = false
                            runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
                            stopSelf(startId)
                        },
                    )
                }
            }
            ACTION_UPDATE -> {
                if (!isWorking) {
                    stopSelf(startId)
                    return START_NOT_STICKY
                }
                if (intent.getBooleanExtra(EXTRA_STOPPING, false)) {
                    stopping = true
                    activeStopping = true
                }
                activeTitle = intent.getStringExtra(EXTRA_TITLE) ?: activeTitle
                if (intent.hasExtra(EXTRA_CANCEL_LABEL)) {
                    activeCancelLabel = intent.getStringExtra(EXTRA_CANCEL_LABEL)
                }
                showForeground(
                    title = activeTitle,
                    text = intent.getStringExtra(EXTRA_TEXT) ?: "Working",
                    cancelLabel = if (stopping) null else activeCancelLabel,
                    channelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: "Game patch progress",
                )
            }
            ACTION_CANCEL -> {
                if (!isWorking) {
                    stopSelf(startId)
                    return START_NOT_STICKY
                }
                if (!stopping) {
                    stopping = true
                    activeStopping = true
                    DiagnosticTrace.event("worker", "Foreground notification cancel requested")
                    RustWorkerBridge.onCancelRequested()
                    showForeground(
                        title = intent.getStringExtra(EXTRA_TITLE) ?: activeTitle,
                        text = intent.getStringExtra(EXTRA_TEXT) ?: "Stopping safely",
                        cancelLabel = null,
                        channelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: "Game patch progress",
                    )
                }
            }
            ACTION_STOP -> {
                DiagnosticTrace.event("worker", "PatchWorkerService stopping")
                isWorking = false
                stopping = false
                activeStopping = false
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf(startId)
            }
            else -> {
                if (!isWorking) stopSelf(startId)
            }
        }
        return START_NOT_STICKY
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        DiagnosticTrace.event("worker", "Foreground service dataSync timeout (startId=$startId, type=$fgsType); signaling Rust checkpoint")
        isWorking = false
        stopping = true
        activeStopping = true
        RustWorkerBridge.onServiceTimeout()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf(startId)
    }

    override fun onDestroy() {
        isWorking = false
        activeStopping = false
        workerEnqueued.set(false)
        workerBusy.set(false)
        workerExecutor?.shutdown()
        workerExecutor = null
        DiagnosticTrace.event("worker", "PatchWorkerService destroyed")
        super.onDestroy()
    }

    private fun showForeground(
        title: String,
        text: String,
        cancelLabel: String?,
        channelName: String,
    ) {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, channelName, NotificationManager.IMPORTANCE_LOW),
        )
        val launchIntent = packageManager.getLaunchIntentForPackage(packageName) ?: Intent()
        val open = PendingIntent.getActivity(
            this,
            2,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val builder = Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(title)
            .setContentText(text.take(160))
            .setContentIntent(open)
            .setOngoing(true)
        if (!stopping && !cancelLabel.isNullOrBlank()) {
            val cancel = PendingIntent.getService(
                this,
                1,
                Intent(this, PatchWorkerService::class.java).setAction(ACTION_CANCEL),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder.addAction(Notification.Action.Builder(null, cancelLabel, cancel).build())
        }
        startForeground(NOTIFICATION_ID, builder.build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    }
}
