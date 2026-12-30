package dev.halixm.hokacepatcher

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.drawable.Icon

/**
 * The launcher icon's long-press shortcuts: Start patch, Send log and Check for updates.
 *
 * Each one opens the non-exported `ShortcutEntry` alias, which the launcher starts on this app's behalf,
 * so no other app can start a patch through them. Labels are passed from Dart in the active UI language.
 */
object LauncherShortcuts {
    private val DEFAULT_SHORTCUTS = listOf(
        "start" to "Start patch",
        "export" to "Send log",
        "check_update" to "Check for updates",
    )
    private const val ALIAS = "dev.halixm.hokacepatcher.ShortcutEntry"
    private const val EXTRA = "home-action"

    /** Publish the shortcuts [labels] names (key -> localized text), or all of them in English without it. */
    fun publish(context: Context, labels: Map<String, String> = emptyMap()): Boolean = runCatching {
        val iconRes = context.applicationInfo.icon
        val icon = if (iconRes != 0) Icon.createWithResource(context, iconRes)
        else Icon.createWithResource(context, android.R.drawable.sym_def_app_icon)
        context.getSystemService(ShortcutManager::class.java).dynamicShortcuts = DEFAULT_SHORTCUTS.filter { labels.isEmpty() || it.first in labels }.map { (key, fallback) ->
            val text = labels[key]?.takeIf { it.isNotBlank() } ?: fallback
            ShortcutInfo.Builder(context, key)
                .setShortLabel(text)
                .setLongLabel(text)
                .setIcon(icon)
                .setIntent(
                    Intent(Intent.ACTION_VIEW)
                        .setComponent(ComponentName(context.packageName, ALIAS))
                        .putExtra(EXTRA, key),
                )
                .build()
        }
        true
    }.onFailure {
        DiagnosticTrace.event("ui", "Launcher shortcuts not published: ${it.message}")
    }.getOrDefault(false)

    /**
     * The home-screen action [intent] asks for, only when it came through the shortcut alias. Reopening
     * the app from Recents hands the same intent back; that is opening the app, so it asks for nothing.
     */
    fun action(intent: Intent?): String? = intent
        ?.takeIf { it.component?.className == ALIAS && it.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY == 0 }
        ?.getStringExtra(EXTRA)
        ?.takeIf { key -> DEFAULT_SHORTCUTS.any { it.first == key } }
}
