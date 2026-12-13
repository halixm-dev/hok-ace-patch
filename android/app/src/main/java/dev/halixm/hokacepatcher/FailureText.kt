package dev.halixm.hokacepatcher

import android.content.Context

/**
 * The home screen's one line for a failed step, from the worker's or engine's error message alone: what happened
 * and the one thing to do next. [recoverable] says whether recovery options sit below, so the line points there
 * instead of at Try again. Moved verbatim from `MainActivity` (tech-debt ticket 02); the strings it returns are
 * checked by `tools/research/check_ui_strings.py`.
 */
object FailureText {
    /** Why Wireless debugging, the only provider an Android version can rule out, cannot run on this phone. */
    fun wirelessNeedsAndroid11(context: Context): String =
        UiText.string(context, "wireless_requires_android_11")

    fun explain(context: Context, shell: ShellProvider, message: String, recoverable: Boolean): String = with(context) {
        // The names the body used as MainActivity members, so it moved unchanged.
        fun provider() = shell
        fun usesShizuku() = shell == ShellProvider.SHIZUKU
        fun ui(value: String) = UiText.text(context, value)

        StorageBudget.explainFailure(message, filesDir.usableSpace)?.let { return UiText.storage(this, it) }
        if (message.contains("GB free for this step")) return UiText.storage(this, message.removePrefix("ERROR: "))
        return when {
            // The engine's way out it cannot avoid; its path names Android's Storage page, not a lack of space.
            message.contains(StopCard.CLEAR_DATA) ->
                "The patcher cannot restore the original game files. For details, open Technical tools.\n\n1. In Android Settings, clear the game data.\n2. Open the game.\n3. Wait for the downloads to finish and the login screen to appear.\n4. Close the game.\n5. Tap Start."
            message.contains("space", true) || message.contains("storage", true) ->
                ui("Free now:") + " ${StorageBudget.freeSpaceLabel(filesDir.usableSpace)}.\n" +
                    ui("The phone did not report how much free space is necessary. Keep the saved recovery files. Make more space available elsewhere on the phone. Then, try again.")
            message.contains(ShellProvider.SHIZUKU_AS_ROOT) -> ShellProvider.SHIZUKU_AS_ROOT
            WirelessDebugging.REFUSALS.any { message.contains(it) } -> WirelessDebugging.REFUSALS.first { message.contains(it) }
            RootWorkerStarter.REFUSALS.any { message.contains(it) } -> RootWorkerStarter.REFUSALS.first { message.contains(it) }
            message.contains(PatchCoordinator.ROOT_ACCESS_INSTALLED) -> PatchCoordinator.ROOT_ACCESS_INSTALLED
            message.contains(PatchCoordinator.OTHER_PROVIDER) -> PatchCoordinator.OTHER_PROVIDER
            // A run's lost root: the root manager revoked HOK ACE, or its su ended.
            provider() == ShellProvider.ROOT && message.contains("disconnected", true) -> if (recoverable)
                "Root access stopped. Keep the game closed. Check HOK ACE in your root manager. Then, check the recovery options below."
                else "Root access stopped. Keep the game closed. Check HOK ACE in your root manager. Then, tap Try again."

            // A run's lost connection: Wi-Fi or wireless debugging went off under it.
            provider() == ShellProvider.WIRELESS && message.contains("disconnected", true) -> if (recoverable)
                "The Wireless debugging connection stopped.\n\n1. Keep the game closed.\n2. Enable Wi-Fi.\n3. Enable Wireless debugging.\n4. Check the recovery options below."
                else "The Wireless debugging connection stopped.\n\n1. Keep the game closed.\n2. Enable Wi-Fi.\n3. Enable Wireless debugging.\n4. Tap Try again."
            message.contains("Worker connection timed out") -> if (usesShizuku())
                "Shizuku is running, but the patcher helper did not start.\n\n1. Keep the game closed.\n2. Open Shizuku.\n3. Stop Shizuku.\n4. Start Shizuku again.\n5. Return to the patcher.\n6. Tap Try again.\n\nIf the problem continues, save the log for help."
                else "The patcher helper did not start. Keep the game closed. Tap Try again. If the problem continues, save the log for help."
            message.contains(PrivilegedDeviceService.GAME_MISSING) -> when (FirstSetupPackagePolicy.missingReason(message)) {
                FirstSetupPackagePolicy.Missing.HIDDEN ->
                    "The game is hidden or disabled in the main profile.\n\n1. If the game is hidden, make the game visible.\n2. If the game is disabled, enable the game.\n3. Open the game.\n4. Close the game.\n5. Tap Try again."
                FirstSetupPackagePolicy.Missing.OTHER_PROFILE_ONLY ->
                    "The game is installed only in Dual App.\n\n1. Install the game in the main profile.\n2. Open the game.\n3. Wait for all downloads to finish.\n4. Close the game.\n5. Tap Try again."
                FirstSetupPackagePolicy.Missing.ABSENT ->
                    "The game is missing from the main profile.\n\n1. Install the game in the main profile.\n2. Open the game.\n3. Wait for all downloads to finish.\n4. Close the game.\n5. Tap Try again."
            }
            message.contains(FirstSetupPackagePolicy.OTHER_PROFILE) ->
                "The game is also installed in another Android profile, such as Dual App or a work profile.\n\n1. Keep the game closed.\n2. Remove the game from that profile.\n3. Tap Try again."
            message.contains(FirstSetupPackagePolicy.UNCHECKED_PROFILE) ->
                "The patcher could not check another Android profile for the game.\n\n1. Keep the game closed.\n2. Remove the game from Dual App.\n3. Tap Try again.\n\nIf the problem continues, save the log for help."
            message.contains(InstalledGameVerifier.DIFFERENT_APP) ->
                "The installed game app is different from the saved app. Keep the game closed.\n\n• If you did not start a patch, tap Try again.\n• If you started a patch, check the recovery options below. You can also save the log for help."
            message.contains("USER_RESTRICTED", true) ->
                "The phone blocked installation. Unlock the phone. Accept the installation request. For details, open Technical tools."
            // The command ran, so the shell provider is working; the phone itself refused the step.
            message.contains("Device command failed") -> UiText.string(this,
                if (recoverable) "phone_refused_step_check_recovery" else "phone_refused_step_try_again", "provider" to ui(provider().label))
            message.contains("Shizuku", true) || message.contains("permission", true) ||
                message.contains("disconnected", true) || message.contains("is not available in this build") -> when {
                    !provider().available -> wirelessNeedsAndroid11(context)
                    usesShizuku() -> "1. Keep the game closed.\n2. Open Shizuku.\n3. Start Shizuku.\n4. Allow access for HOK ACE.\n5. Return to the patcher.\n6. Tap Try again."
                    else -> UiText.string(this, "work_could_not_start_check_provider", "provider" to ui(provider().label))
                }
            else -> if (recoverable) "Work stopped. Keep the game closed. Check recovery options below, or save a log for help."
                else "Work stopped. Keep the game closed. Tap Try again, or save a log for help."
        }
    }
}
