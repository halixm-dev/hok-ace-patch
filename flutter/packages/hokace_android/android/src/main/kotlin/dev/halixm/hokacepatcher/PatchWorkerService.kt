package dev.halixm.hokacepatcher

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.app.ServiceStartNotAllowedException
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Android refused to start the foreground service, as Android 12 and later do while the patcher is in the
 * background. Nothing ran: the same request may be sent again when the player returns.
 */
class WorkerStartRefused(cause: Throwable? = null) :
    IllegalStateException("Android refused to start the patch service in the background", cause)

/**
 * Shrunk foreground-service lifecycle for active Rust jobs (`dataSync`).
 *
 * Manages start/stop, progress notification updates pushed from Rust/Dart, the cancel notification action,
 * and `onTimeout` (trap T11) which signals Rust to save its checkpoint and stops promptly. `onDestroy` sends
 * the same signal when Android ends the service under a running action.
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
        internal var activeChannelName: String = "Game patch progress"

        @Volatile
        internal var activeStopping: Boolean = false

        @Volatile
        internal var minProgressIntervalMs: Long = 250L

        @Volatile
        internal var clockMs: () -> Long = { System.currentTimeMillis() }

        @Volatile
        internal var lastProgressUpdateMs: Long = 0L

        @Volatile
        internal var lastNotifiedStopping: Boolean = false

        @Volatile
        internal var progressNotificationSink: ((title: String, text: String, cancelLabel: String?, stopping: Boolean) -> Unit)? = null

        internal val workerBusy = AtomicBoolean(false)
        internal val workerEnqueued = AtomicBoolean(false)

        /**
         * Whether an action is queued or still running. It outlives [isWorking] when Android ends the service
         * first: Rust needs a moment to reach its checkpoint, and a second action must not start before then.
         */
        val workerActive: Boolean
            get() = isWorking || workerBusy.get()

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
                lastProgressUpdateMs = 0L
                lastNotifiedStopping = false
                runCatching { onCleanup() }
            }
            RustWorkerBridge.onWorkerFinished(record, failure)
        }

        /**
         * Drive the foreground-service notification directly from Rust `WorkerHost.report` progress
         * lines so updates continue even when the Flutter UI is closed or backgrounded (trap T10).
         * Uses [NotificationManager.notify] directly (rate-limited) instead of repeated `startService`
         * calls to stay safe under Android 12+ background-start restrictions.
         */
        fun reportProgress(context: Context?, line: String) {
            val trimmed = line.trim()
            if (trimmed.isEmpty() || !isWorking) return
            val stoppingNow = activeStopping
            val now = clockMs()
            val stoppingChanged = stoppingNow != lastNotifiedStopping
            if (!stoppingChanged && lastProgressUpdateMs > 0L && now - lastProgressUpdateMs < minProgressIntervalMs) {
                return
            }
            lastProgressUpdateMs = now
            lastNotifiedStopping = stoppingNow
            val title = activeTitle
            val cancelLabel = if (stoppingNow) null else activeCancelLabel
            val sink = progressNotificationSink
            if (sink != null) {
                sink(title, trimmed, cancelLabel, stoppingNow)
                return
            }
            if (context != null) {
                postNotificationUpdate(context, title, trimmed, cancelLabel, stoppingNow, activeChannelName)
            }
        }

        /**
         * Mark the active foreground notification as stopping (hiding its Cancel action) when Stop
         * is triggered from the Flutter UI rather than the notification button itself.
         */
        fun markStopping(context: Context?, text: String = "Stopping safely") {
            if (!isWorking) return
            activeStopping = true
            lastNotifiedStopping = true
            lastProgressUpdateMs = clockMs()
            val title = activeTitle
            val sink = progressNotificationSink
            if (sink != null) {
                sink(title, text, null, true)
                return
            }
            if (context != null) {
                postNotificationUpdate(context, title, text, null, true, activeChannelName)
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
         * Returns `false` if a worker request is already active or the request is blank. Throws
         * [WorkerStartRefused] when Android does not allow the start now.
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
            if (request.isBlank() || providerKey.isBlank()) return false
            val intent = Intent(context, PatchWorkerService::class.java)
                .setAction(ACTION_RUN_WORKER)
                .putExtra(EXTRA_REQUEST, request)
                .putExtra(EXTRA_PROVIDER, providerKey)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_TEXT, text)
                .putExtra(EXTRA_CANCEL_LABEL, cancelLabel)
                .putExtra(EXTRA_CHANNEL_NAME, channelName)
            return enqueueWorker { context.startForegroundService(intent) != null }
        }

        /** Mark a worker as queued, then [start] its service. A failed start leaves nothing queued. */
        internal fun enqueueWorker(start: () -> Boolean): Boolean {
            if (!workerBusy.compareAndSet(false, true)) return false
            workerEnqueued.set(true)
            lastProgressUpdateMs = 0L
            lastNotifiedStopping = false
            try {
                if (!start()) throw WorkerStartRefused()
                return true
            } catch (error: Throwable) {
                workerEnqueued.set(false)
                workerBusy.set(false)
                val refused = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
                    error is ServiceStartNotAllowedException
                throw if (refused) WorkerStartRefused(error) else error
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
            if (stopping) {
                activeStopping = true
            }
            activeTitle = title
            if (cancelLabel != null) {
                activeCancelLabel = cancelLabel
            }
            val effectiveStopping = activeStopping
            val effectiveCancel = if (effectiveStopping) null else activeCancelLabel
            lastNotifiedStopping = effectiveStopping
            lastProgressUpdateMs = clockMs()
            val sink = progressNotificationSink
            if (sink != null) {
                sink(activeTitle, text, effectiveCancel, effectiveStopping)
                return
            }
            postNotificationUpdate(context, activeTitle, text, effectiveCancel, effectiveStopping, activeChannelName)
        }

        fun stop(context: Context) {
            if (!isWorking) return
            runCatching {
                context.startService(Intent(context, PatchWorkerService::class.java).setAction(ACTION_STOP))
            }
        }

        internal fun buildNotification(
            context: Context,
            title: String,
            text: String,
            cancelLabel: String?,
            stopping: Boolean,
            channelName: String,
        ): Notification {
            val manager = context.getSystemService(NotificationManager::class.java)
            manager.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, channelName, NotificationManager.IMPORTANCE_LOW),
            )
            val launchIntent = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: Intent()
            val open = PendingIntent.getActivity(
                context,
                2,
                launchIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val builder = Notification.Builder(context, CHANNEL_ID)
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setContentTitle(title)
                .setContentText(text.take(160))
                .setContentIntent(open)
                .setOngoing(true)
            if (!stopping && !cancelLabel.isNullOrBlank()) {
                val cancel = PendingIntent.getService(
                    context,
                    1,
                    Intent(context, PatchWorkerService::class.java).setAction(ACTION_CANCEL),
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                builder.addAction(Notification.Action.Builder(null, cancelLabel, cancel).build())
            }
            return builder.build()
        }

        private fun postNotificationUpdate(
            context: Context,
            title: String,
            text: String,
            cancelLabel: String?,
            stopping: Boolean,
            channelName: String,
        ) {
            runCatching {
                val notification = buildNotification(context, title, text, cancelLabel, stopping, channelName)
                val manager = context.getSystemService(NotificationManager::class.java)
                manager.notify(NOTIFICATION_ID, notification)
            }.onFailure {
                DiagnosticTrace.event("worker", "Foreground notification update skipped: ${it.message}")
            }
        }
    }

    @Volatile
    private var stopping = false

    @Volatile
    private var inForeground = false

    @Volatile
    internal var hasActiveTask = false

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
                lastProgressUpdateMs = 0L
                lastNotifiedStopping = false
                activeTitle = intent.getStringExtra(EXTRA_TITLE) ?: "HOK ACE Language Patcher"
                activeCancelLabel = intent.getStringExtra(EXTRA_CANCEL_LABEL) ?: "Cancel and recover"
                activeChannelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: "Game patch progress"
                showForeground(
                    title = activeTitle,
                    text = intent.getStringExtra(EXTRA_TEXT) ?: "Starting",
                    cancelLabel = activeCancelLabel,
                    channelName = activeChannelName,
                )
            }
            ACTION_RUN_WORKER -> {
                val request = intent.getStringExtra(EXTRA_REQUEST)
                val providerKey = intent.getStringExtra(EXTRA_PROVIDER)
                val title = intent.getStringExtra(EXTRA_TITLE) ?: "HOK ACE Language Patcher"
                val text = intent.getStringExtra(EXTRA_TEXT) ?: "Starting"
                val cancelLabel = intent.getStringExtra(EXTRA_CANCEL_LABEL) ?: "Cancel and recover"
                val channelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: "Game patch progress"
                val wasEnqueued = workerEnqueued.getAndSet(false)
                if (request.isNullOrBlank() || providerKey.isNullOrBlank()) {
                    if (wasEnqueued) workerBusy.set(false)
                    if (!inForeground) {
                        // Satisfy startForegroundService() before stopping to avoid Android 8+/12+ FGS crash.
                        showForeground(title = title, text = text, cancelLabel = null, channelName = channelName)
                        runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
                        inForeground = false
                    }
                    if (!isWorking) stopSelf(startId)
                    return START_NOT_STICKY
                }
                if (!wasEnqueued && !workerBusy.compareAndSet(false, true)) {
                    DiagnosticTrace.event("worker", "Ignoring duplicate ACTION_RUN_WORKER while busy")
                    if (!inForeground) {
                        showForeground(title = title, text = text, cancelLabel = null, channelName = channelName)
                        runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
                        inForeground = false
                    }
                    return START_NOT_STICKY
                }
                isWorking = true
                stopping = false
                activeStopping = false
                hasActiveTask = true
                lastProgressUpdateMs = 0L
                lastNotifiedStopping = false
                activeTitle = title
                activeCancelLabel = cancelLabel
                activeChannelName = channelName
                try {
                    showForeground(
                        title = activeTitle,
                        text = text,
                        cancelLabel = activeCancelLabel,
                        channelName = activeChannelName,
                    )
                } catch (error: IllegalStateException) {
                    // Android may accept the service and still refuse the foreground state, for example when the
                    // daily dataSync time is used up. Uncaught, that closes the whole app.
                    executeWorkerTask(
                        task = { throw error },
                        onCleanup = {
                            hasActiveTask = false
                            stopSelf(startId)
                        },
                    )
                    return START_NOT_STICKY
                }
                val executor = workerExecutor ?: Executors.newSingleThreadExecutor().also { workerExecutor = it }
                executor.execute {
                    val memory = RunMemory(applicationContext)
                    executeWorkerTask(
                        task = {
                            memory.start()
                            RustWorkerBridge.init(applicationContext)
                            RustWorkerBridge.runWorker(request, providerKey)
                        },
                        onCleanup = {
                            memory.stop()
                            hasActiveTask = false
                            stopping = false
                            inForeground = false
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
                activeChannelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: activeChannelName
                postNotificationUpdate(
                    context = this,
                    title = activeTitle,
                    text = intent.getStringExtra(EXTRA_TEXT) ?: "Working",
                    cancelLabel = if (stopping || activeStopping) null else activeCancelLabel,
                    stopping = stopping || activeStopping,
                    channelName = activeChannelName,
                )
            }
            ACTION_CANCEL -> {
                if (!isWorking) {
                    stopSelf(startId)
                    return START_NOT_STICKY
                }
                if (!stopping && !activeStopping) {
                    stopping = true
                    activeStopping = true
                    lastNotifiedStopping = true
                    lastProgressUpdateMs = clockMs()
                    DiagnosticTrace.event("worker", "Foreground notification cancel requested")
                    RustWorkerBridge.onCancelRequested(notifyListener = true)
                    postNotificationUpdate(
                        context = this,
                        title = intent.getStringExtra(EXTRA_TITLE) ?: activeTitle,
                        text = intent.getStringExtra(EXTRA_TEXT) ?: "Stopping safely",
                        cancelLabel = null,
                        stopping = true,
                        channelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: activeChannelName,
                    )
                }
            }
            ACTION_STOP -> {
                DiagnosticTrace.event("worker", "PatchWorkerService stopping")
                isWorking = false
                stopping = false
                activeStopping = false
                inForeground = false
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
        inForeground = false
        RustWorkerBridge.onServiceTimeout()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf(startId)
    }

    override fun onDestroy() {
        inForeground = false
        DiagnosticTrace.event("worker", "PatchWorkerService destroyed; action running $hasActiveTask")
        // Android ended the service under a running action: Rust must reach its checkpoint, as after a timeout.
        // [executeWorkerTask] clears the busy flags when the action has really ended.
        if (hasActiveTask && !stopping) {
            stopping = true
            activeStopping = true
            RustWorkerBridge.onServiceTimeout()
        }
        workerExecutor?.shutdown()
        workerExecutor = null
        super.onDestroy()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        DiagnosticTrace.event("memory", "Android asked for memory back (level $level)")
    }

    private fun showForeground(
        title: String,
        text: String,
        cancelLabel: String?,
        channelName: String,
    ) {
        val notification = buildNotification(
            context = this,
            title = title,
            text = text,
            cancelLabel = cancelLabel,
            stopping = stopping || activeStopping,
            channelName = channelName,
        )
        startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        inForeground = true
    }
}
