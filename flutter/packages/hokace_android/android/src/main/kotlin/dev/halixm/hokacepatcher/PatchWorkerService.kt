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

/**
 * Shrunk foreground-service lifecycle for active Rust jobs (`dataSync`).
 *
 * Manages start/stop, progress notification updates pushed from Rust/Dart, the cancel notification action,
 * and `onTimeout` (trap T11) which signals Rust to save its checkpoint and stops promptly.
 */
class PatchWorkerService : Service() {
    companion object {
        const val ACTION_START = "dev.halixm.hokacepatcher.action.START"
        const val ACTION_UPDATE = "dev.halixm.hokacepatcher.action.UPDATE"
        const val ACTION_STOP = "dev.halixm.hokacepatcher.action.STOP"
        const val ACTION_CANCEL = "dev.halixm.hokacepatcher.action.CANCEL"

        const val EXTRA_TITLE = "title"
        const val EXTRA_TEXT = "text"
        const val EXTRA_CANCEL_LABEL = "cancel_label"
        const val EXTRA_CHANNEL_NAME = "channel_name"
        const val EXTRA_STOPPING = "stopping"

        private const val CHANNEL_ID = "patch"
        private const val NOTIFICATION_ID = 1402

        @Volatile
        var isWorking: Boolean = false
            internal set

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

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        DiagnosticTrace.init(this)
        DiagnosticTrace.event("worker", "PatchWorkerService created")
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START -> {
                isWorking = true
                stopping = false
                showForeground(
                    title = intent.getStringExtra(EXTRA_TITLE) ?: "HOK ACE Language Patcher",
                    text = intent.getStringExtra(EXTRA_TEXT) ?: "Starting",
                    cancelLabel = intent.getStringExtra(EXTRA_CANCEL_LABEL) ?: "Cancel and recover",
                    channelName = intent.getStringExtra(EXTRA_CHANNEL_NAME) ?: "Game patch progress",
                )
            }
            ACTION_UPDATE -> {
                if (!isWorking) {
                    stopSelf(startId)
                    return START_NOT_STICKY
                }
                if (intent.getBooleanExtra(EXTRA_STOPPING, false)) {
                    stopping = true
                }
                showForeground(
                    title = intent.getStringExtra(EXTRA_TITLE) ?: "HOK ACE Language Patcher",
                    text = intent.getStringExtra(EXTRA_TEXT) ?: "Working",
                    cancelLabel = intent.getStringExtra(EXTRA_CANCEL_LABEL),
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
                    DiagnosticTrace.event("worker", "Foreground notification cancel requested")
                    RustWorkerBridge.onCancelRequested()
                    showForeground(
                        title = intent.getStringExtra(EXTRA_TITLE) ?: "HOK ACE Language Patcher",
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
        RustWorkerBridge.onServiceTimeout()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf(startId)
    }

    override fun onDestroy() {
        isWorking = false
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
