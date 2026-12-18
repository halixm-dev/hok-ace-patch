package dev.halixm.hokacepatcher

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build

/**
 * The notification a finished run posts, and the one-time ask for the permission it needs.
 */
object RunNotification {
    private const val CHANNEL = "result"
    private const val ID = 1403
    private const val PREFERENCES = "notifications"
    private const val ASKED = "permission_asked"
    const val REQUEST = 1403
    const val GAME = "com.tencent.tmgp.osgame"

    /** Post a result notification when the app is backgrounded; a refused permission simply means nothing shows. */
    fun post(
        context: Context,
        title: String,
        text: String,
        openGame: Boolean,
        channelName: String = "Patch results",
        openGameLabel: String = "Open game",
    ) {
        runCatching {
            val manager = context.getSystemService(NotificationManager::class.java)
            manager.createNotificationChannel(
                NotificationChannel(CHANNEL, channelName, NotificationManager.IMPORTANCE_DEFAULT),
            )
            val launchIntent = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: Intent()
            val patcher = PendingIntent.getActivity(
                context,
                3,
                launchIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val builder = Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download_done)
                .setContentTitle(title)
                .setContentText(text)
                .setStyle(Notification.BigTextStyle().bigText(text))
                .setContentIntent(patcher)
                .setAutoCancel(true)
            val game = context.packageManager.getLaunchIntentForPackage(GAME)
            if (openGame && game != null) {
                builder.addAction(
                    Notification.Action.Builder(
                        null,
                        openGameLabel,
                        PendingIntent.getActivity(
                            context,
                            4,
                            game,
                            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                        ),
                    ).build(),
                )
            }
            manager.notify(ID, builder.build())
        }.onFailure {
            DiagnosticTrace.event("worker", "Result notification not posted: ${it.message}")
        }
    }

    /** Ask once, on Android 13+; true when the ask was made now. */
    fun askOnce(activity: Activity): Boolean {
        if (Build.VERSION.SDK_INT < 33) return false
        if (activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) {
            return false
        }
        val preferences = activity.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)
        if (preferences.getBoolean(ASKED, false)) return false
        preferences.edit().putBoolean(ASKED, true).apply()
        activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), REQUEST)
        return true
    }
}
