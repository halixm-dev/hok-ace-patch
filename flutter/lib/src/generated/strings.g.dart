// GENERATED CODE - DO NOT MODIFY BY HAND.
// Source: resources/ui/strings.json (ADR-018)
// Regenerate: cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui

enum AceLocale {
  en('en'),
  id('id');

  const AceLocale(this.code);
  final String code;

  static AceLocale fromCode(String code) =>
      code == 'id' ? AceLocale.id : AceLocale.en;
}

class AceStrings {
  const AceStrings(this.locale);

  final AceLocale locale;

  String lookup(String key, [Map<String, String> values = const {}]) {
    final entry = _table[key];
    if (entry == null) {
      return key;
    }
    var text = entry[locale] ?? entry[AceLocale.en] ?? key;
    for (final pair in values.entries) {
      text = text.replaceAll('{${pair.key}}', pair.value);
    }
    return text;
  }

  String formatError(
    List<String> keys,
    Map<String, String> values,
    String fallbackDetail,
  ) {
    if (keys.isEmpty) {
      return fallbackDetail;
    }
    return keys.map((key) => lookup(key, values)).join('\n\n');
  }

  String get patcherVersion => lookup('patcher_version');
  String get checkForUpdates => lookup('check_for_updates');
  String get checkingForUpdates => lookup('checking_for_updates');
  String get patcherUpdates => lookup('patcher_updates');
  String get availableVersion => lookup('available_version');
  String get close => lookup('close');
  String get whatsNew => lookup('whats_new');
  String get releaseHasNoChangelog => lookup('release_has_no_changelog');
  String get downloadUpdate => lookup('download_update');
  String get overflowMenu => lookup('overflow_menu');
  String get overflowMenuUpdateAvailable => lookup('overflow_menu_update_available');
  String get sendLog => lookup('send_log');
  String get sendLogDetail => lookup('send_log_detail');
  String get sendLogDetailPc => lookup('send_log_detail_pc');
  String get sendLogNow => lookup('send_log_now');
  String get sendingLog => lookup('sending_log');
  String get logSent => lookup('log_sent');
  String get logNotSent => lookup('log_not_sent');
  String get reportToDiscord => lookup('report_to_discord');
  String get helpLinkUnavailable => lookup('help_link_unavailable');
  String get githubSource => lookup('github_source');
  String get sourceLinkUnavailable => lookup('source_link_unavailable');
  String get updateAvailable => lookup('update_available');
  String get downloadingUpdate => lookup('downloading_update');
  String downloadingUpdateProgress({required String percent}) => lookup('downloading_update_progress', {'percent': percent});
  String get verifyingUpdate => lookup('verifying_update');
  String get preparingUpdateRestart => lookup('preparing_update_restart');
  String get selfUpdateStorage => lookup('self_update_storage');
  String get selfUpdateIncompatible => lookup('self_update_incompatible');
  String get selfUpdateDownloadFailed => lookup('self_update_download_failed');
  String get windowsUpdateVerifyFailed => lookup('windows_update_verify_failed');
  String get windowsUpdateInstallFailed => lookup('windows_update_install_failed');
  String get selfUpdateAllowInstall => lookup('self_update_allow_install');
  String get selfUpdateOpenSettings => lookup('self_update_open_settings');
  String get selfUpdateInstallFailed => lookup('self_update_install_failed');
  String get aNewerPatcherVersionIsAvailable => lookup('a_newer_patcher_version_is_available');
  String get youHaveTheLatestPatcherVersion => lookup('you_have_the_latest_patcher_version');
  String get yourPatcherVersionIsNewerThanThe => lookup('your_patcher_version_is_newer_than_the');
  String get githubIsLimitingUpdateChecksTry => lookup('github_is_limiting_update_checks_try');
  String get noPublishedPatcherReleaseWasFound => lookup('no_published_patcher_release_was_found');
  String get githubCouldNotCheckForUpdatesTry => lookup('github_could_not_check_for_updates_try');
  String get updateCheckTimedOutTryAgain => lookup('update_check_timed_out_try_again');
  String get cannotReachGithubCheckYourInternet => lookup('cannot_reach_github_check_your_internet');
  String get theReleaseInformationCouldNotBe => lookup('the_release_information_could_not_be');
  String get aNewerReleaseHasNoDownloadable => lookup('a_newer_release_has_no_downloadable');
  String get aNewerReleaseHasNoDownloadableWindows => lookup('a_newer_release_has_no_downloadable_windows');
  String get finishPatchingOrRecoveryBefore => lookup('finish_patching_or_recovery_before');
  String get selfUpdateInstallerUnavailable => lookup('self_update_installer_unavailable');
  String get freeNow => lookup('free_now');
  String get savedApk => lookup('saved_apk');
  String get interruptedRun => lookup('interrupted_run');
  String get letsGetStarted => lookup('lets_get_started');
  String get startShizukuThenComeBackHere => lookup('start_shizuku_then_come_back_here');
  String get start => lookup('start');
  String get stopSafely => lookup('stop_safely');
  String get patchingActivity => lookup('patching_activity');
  String get newMessagesAppearHereAsWeWork => lookup('new_messages_appear_here_as_we_work');
  String get restoreInterruptedPatch => lookup('restore_interrupted_patch');
  String get freeUpSpace => lookup('free_up_space');
  String get freeUpSpaceQuestion => lookup('free_up_space_question');
  String get freeSpace => lookup('free_space');
  String get freeUpSpaceConfirmation => lookup('free_up_space_confirmation');
  String removeSavedApks({required String prepare, required String saved}) => lookup('remove_saved_apks', {'prepare': prepare, 'saved': saved});
  String get finishWorkBeforeFreeingSpace => lookup('finish_work_before_freeing_space');
  String get spaceFreed => lookup('space_freed');
  String get freedKept => lookup('freed_kept');
  String get freedRemovedApks => lookup('freed_removed_apks');
  String freedAmounts({required String free, required String freed}) => lookup('freed_amounts', {'free': free, 'freed': freed});
  String get keptSavedAppsInstalledNotOne => lookup('kept_saved_apps_installed_not_one');
  String storageWaitFreed({required String size}) => lookup('storage_wait_freed', {'size': size});
  String get storageWaitNothingFreed => lookup('storage_wait_nothing_freed');
  String get keptSavedAppsActionNeedsThem => lookup('kept_saved_apps_action_needs_them');
  String get translationWritten => lookup('translation_written');
  String get closedRunNothingHalfChanged => lookup('closed_run_nothing_half_changed');
  String get closedRunGameChangedFiles => lookup('closed_run_game_changed_files');
  String get recoveredUnconfirmed => lookup('recovered_unconfirmed');
  String get finishOrRepairFirstSetup => lookup('finish_or_repair_first_setup');
  String get reinstallSavedGameApp => lookup('reinstall_saved_game_app');
  String get afterReinstallingCheckTheGameApp => lookup('after_reinstalling_check_the_game_app');
  String get checkRestoredGameApp => lookup('check_restored_game_app');
  String get s01YourTranslation => lookup('01_your_translation');
  String get language => lookup('language');
  String get languageNoteNoClear => lookup('language_note_no_clear');
  String get languageNoteClearFirst => lookup('language_note_clear_first');
  String get removeTranslation => lookup('remove_translation');
  String get removeTheTranslation => lookup('remove_the_translation');
  String get removeConfirmation => lookup('remove_confirmation');
  String get removeTheTranslationQuestion => lookup('remove_the_translation_question');
  String get nothingToRemoveNoRecord => lookup('nothing_to_remove_no_record');
  String get nothingToRemoveOfficial => lookup('nothing_to_remove_official');
  String get translationRemoved => lookup('translation_removed');
  String get removalVerified => lookup('removal_verified');
  String get removalVerifiedRoot => lookup('removal_verified_root');
  String originalFilesRestored({required String count}) => lookup('original_files_restored', {'count': count});
  String get removedLoginNote => lookup('removed_login_note');
  String get addedLoginNote => lookup('added_login_note');
  String get s02ReadyToPlay => lookup('02_ready_to_play');
  String get s03NeedsAccess => lookup('03_needs_access');
  String get s03ReadyToPlay => lookup('03_ready_to_play');
  String get s03Working => lookup('03_working');
  String get s03Done => lookup('03_done');
  String get s03NeedsAttention => lookup('03_needs_attention');
  String get s02ShellProvider => lookup('02_shell_provider');
  String get shellProviderHeading => lookup('shell_provider_heading');
  String get shellProviderNote => lookup('shell_provider_note');
  String get providerShizuku => lookup('provider_shizuku');
  String get providerWireless => lookup('provider_wireless');
  String get providerRoot => lookup('provider_root');
  String get shizukuGuideInstall => lookup('shizuku_guide_install');
  String get shizukuGuideStart => lookup('shizuku_guide_start');
  String get shizukuGuideAllow => lookup('shizuku_guide_allow');
  String get shizukuGuideStartAndroid10 => lookup('shizuku_guide_start_android_10');
  String get wirelessRequiresAndroid11 => lookup('wireless_requires_android_11');
  String get chooseAShellProvider => lookup('choose_a_shell_provider');
  String get shizukuAsRoot => lookup('shizuku_as_root');
  String get helperDidNotStart => lookup('helper_did_not_start');
  String get wirelessGuideWifi => lookup('wireless_guide_wifi');
  String get wirelessGuideDeveloper => lookup('wireless_guide_developer');
  String get wirelessGuideSwitch => lookup('wireless_guide_switch');
  String get wirelessGuidePair => lookup('wireless_guide_pair');
  String get wirelessGuideStart => lookup('wireless_guide_start');
  String get wirelessNoWifi => lookup('wireless_no_wifi');
  String get wirelessNotPaired => lookup('wireless_not_paired');
  String get pairBeforeRecovery => lookup('pair_before_recovery');
  String get wirelessSwitchedOff => lookup('wireless_switched_off');
  String get wirelessRefused => lookup('wireless_refused');
  String get wirelessDisconnectedCheckRecovery => lookup('wireless_disconnected_check_recovery');
  String get wirelessDisconnectedTryAgain => lookup('wireless_disconnected_try_again');
  String get connectToWifi => lookup('connect_to_wifi');
  String get pairWirelessDebugging => lookup('pair_wireless_debugging');
  String get turnOnWirelessDebugging => lookup('turn_on_wireless_debugging');
  String get wirelessOffIdle => lookup('wireless_off_idle');
  String get openWirelessDebuggingButton => lookup('open_wireless_debugging_button');
  String get wirelessLostInPrepare => lookup('wireless_lost_in_prepare');
  String get rootLostInPrepare => lookup('root_lost_in_prepare');
  String get pairWirelessInstruction => lookup('pair_wireless_instruction');
  String get pair => lookup('pair');
  String get pairAllowNotifications => lookup('pair_allow_notifications');
  String get pairNotificationsOff => lookup('pair_notifications_off');
  String get openWirelessDebugging => lookup('open_wireless_debugging');
  String get pairingChannel => lookup('pairing_channel');
  String get pairingNotificationTitle => lookup('pairing_notification_title');
  String get pairingNotificationText => lookup('pairing_notification_text');
  String get pairingCode => lookup('pairing_code');
  String get enterPairingCode => lookup('enter_pairing_code');
  String get pairingInProgress => lookup('pairing_in_progress');
  String get pairingCheckingCode => lookup('pairing_checking_code');
  String get pairingDone => lookup('pairing_done');
  String get pairingDoneText => lookup('pairing_done_text');
  String get pairingNotSixDigits => lookup('pairing_not_six_digits');
  String get pairingWrongCode => lookup('pairing_wrong_code');
  String get pairingScreenNotFound => lookup('pairing_screen_not_found');
  String get pairingDidNotFinish => lookup('pairing_did_not_finish');
  String get forgetWirelessPairing => lookup('forget_wireless_pairing');
  String get s02Working => lookup('02_working');
  String get s02Done => lookup('02_done');
  String get s02NeedsAttention => lookup('02_needs_attention');
  String get gameWontOpen => lookup('game_wont_open');
  String get keepTheGameClosedUseRecoveryFirst => lookup('keep_the_game_closed_use_recovery_first');
  String get showRecoveryOptions => lookup('show_recovery_options');
  String get hideRecoveryOptions => lookup('hide_recovery_options');
  String get moreRecoveryTools => lookup('more_recovery_tools');
  String get technicalTools => lookup('technical_tools');
  String get forTestingOrSupport => lookup('for_testing_or_support');
  String get communityPatcherHokAce => lookup('community_patcher_hok_ace');
  String get keepTheGameClosedAnyUnfinished => lookup('keep_the_game_closed_any_unfinished');
  String get accessWasNotAllowedTapStartToTry => lookup('access_was_not_allowed_tap_start_to_try');
  String get theGameIsNotInstalledInstallIt => lookup('the_game_is_not_installed_install_it');
  String get cannotOpenShizukuOrGooglePlay => lookup('cannot_open_shizuku_or_google_play');
  String get moreThanOneUnfinishedRunWasFound => lookup('more_than_one_unfinished_run_was_found');
  String get savedProgressCannotBeReadKeepThe => lookup('saved_progress_cannot_be_read_keep_the');
  String workCouldNotStartCheckProvider({required String provider}) => lookup('work_could_not_start_check_provider', {'provider': provider});
  String get workWasInterruptedTapStartToCheck => lookup('work_was_interrupted_tap_start_to_check');
  String get updateShizukuBeforeStarting => lookup('update_shizuku_before_starting');
  String get workingOnYourGame => lookup('working_on_your_game');
  String get checkingAndPreparingFiles => lookup('checking_and_preparing_files');
  String get pleaseWait => lookup('please_wait');
  String get checkingGameFiles => lookup('checking_game_files');
  String get pleaseWaitWeAreCheckingTheSaved => lookup('please_wait_we_are_checking_the_saved');
  String get recoveryNeedsAttention => lookup('recovery_needs_attention');
  String get keepTheGameClosedSaveALogForHelp => lookup('keep_the_game_closed_save_a_log_for_help');
  String get startShizuku => lookup('start_shizuku');
  String get shizukuMustBeRunningStartItThen => lookup('shizuku_must_be_running_start_it_then');
  String get openShizuku => lookup('open_shizuku');
  String get installShizuku => lookup('install_shizuku');
  String get shizukuIsRequiredInstallItFrom => lookup('shizuku_is_required_install_it_from');
  String get getShizuku => lookup('get_shizuku');
  String get translationAdded => lookup('translation_added');
  String get startAnotherPatch => lookup('start_another_patch');
  String get notificationPermissionReason => lookup('notification_permission_reason');
  String get patchResultsChannel => lookup('patch_results_channel');
  String get workStoppedNotification => lookup('work_stopped_notification');
  String get workStopped => lookup('work_stopped');
  String get openRecoveryOptions => lookup('open_recovery_options');
  String get tryAgain => lookup('try_again');
  String get finishYourGameSafely => lookup('finish_your_game_safely');
  String get weWillCheckUnfinishedWorkAnd => lookup('we_will_check_unfinished_work_and');
  String get continueAction => lookup('continue');
  String get readyWhenYouAre => lookup('ready_when_you_are');
  String get shizukuIsRunningButThePatchers => lookup('shizuku_is_running_but_the_patchers');
  String get openShizukuStartItAndAllowHokAce => lookup('open_shizuku_start_it_and_allow_hok_ace');
  String get theGameIsAlsoInstalledInAnother => lookup('the_game_is_also_installed_in_another');
  String get thisPhoneHasAnotherAndroidProfile => lookup('this_phone_has_another_android_profile');
  String get theInstalledGameAppIsNotTheSaved => lookup('the_installed_game_app_is_not_the_saved');
  String phoneRefusedStepCheckRecovery({required String provider}) => lookup('phone_refused_step_check_recovery', {'provider': provider});
  String phoneRefusedStepTryAgain({required String provider}) => lookup('phone_refused_step_try_again', {'provider': provider});
  String get workStoppedKeepTheGameClosedTryAgain => lookup('work_stopped_keep_the_game_closed_try_again');
  String get thePhoneBlockedInstallationUnlockIt => lookup('the_phone_blocked_installation_unlock_it');
  String get workStoppedKeepTheGameClosedCheck => lookup('work_stopped_keep_the_game_closed_check');
  String get thePhoneDidNotReportHowMuchMore => lookup('the_phone_did_not_report_how_much_more');
  String get choosePreparedGameFiles => lookup('choose_prepared_game_files');
  String get chooseGameFilesForFirstSetup => lookup('choose_game_files_for_first_setup');
  String get cancel => lookup('cancel');
  String get iAcceptDeletionOfTheGamesLocal => lookup('i_accept_deletion_of_the_games_local');
  String get iWillUseScanToLogin => lookup('i_will_use_scan_to_login');
  String get firstSetupDeletesLocalGameData => lookup('first_setup_deletes_local_game_data');
  String get deleteDataAndSetUp => lookup('delete_data_and_set_up');
  String get recoverOrFinishGameSetup => lookup('recover_or_finish_game_setup');
  String get recoverGameInstallation => lookup('recover_game_installation');
  String get recover => lookup('recover');
  String get checkTheInstalledAppAndRestoreThe => lookup('check_the_installed_app_and_restore_the');
  String get everyFreshGameUpdateFinishedAndI => lookup('every_fresh_game_update_finished_and_i');
  String get finishGameSetup => lookup('finish_game_setup');
  String get openGame => lookup('open_game');
  String get theGameCannotBeOpenedUseRecovery => lookup('the_game_cannot_be_opened_use_recovery');
  String get confirmUpdates => lookup('confirm_updates');
  String get startPatch => lookup('start_patch');
  String get recoverInterruptedPatch => lookup('recover_interrupted_patch');
  String get chooseEmergencyNormalApk => lookup('choose_emergency_normal_apk');
  String get restoreNormalGameApk => lookup('restore_normal_game_apk');
  String get openInstaller => lookup('open_installer');
  String get authorizeShizuku => lookup('authorize_shizuku');
  String get checkPythonAndCodecs => lookup('check_python_and_codecs');
  String get prepareGameFilesNoInstallation => lookup('prepare_game_files_no_installation');
  String get firstSetupTool => lookup('first_setup_tool');
  String get patchAfterTheGameUpdateFinishes => lookup('patch_after_the_game_update_finishes');
  String get checkShellAndGameApkPath => lookup('check_shell_and_game_apk_path');
  String get copyAndVerifyInstalledApkAbout2Gb => lookup('copy_and_verify_installed_apk_about_2_gb');
  String get roundTripDisposableFixture => lookup('round_trip_disposable_fixture');
  String get forceStopGame => lookup('force_stop_game');
  String get verifyRetainedNormalRecoveryApk => lookup('verify_retained_normal_recovery_apk');
  String get emergencyNormalApkInstaller => lookup('emergency_normal_apk_installer');
  String get verifyInstalledNormalApkWith => lookup('verify_installed_normal_apk_with');
  String get readWorkerResult => lookup('read_worker_result');
  String get exportDiagnosticLogs => lookup('export_diagnostic_logs');
  String get prepareGameFilesFirst => lookup('prepare_game_files_first');
  String get noPendingGameSetup => lookup('no_pending_game_setup');
  String get noInterruptedPatchToRecover => lookup('no_interrupted_patch_to_recover');
  String get preparingVerifiedRecoveryMaterial => lookup('preparing_verified_recovery_material');
  String get checkingTheInstalledNormalGameApp => lookup('checking_the_installed_normal_game_app');
  String get gamePatchProgress => lookup('game_patch_progress');
  String get cancelPreparation => lookup('cancel_preparation');
  String get stopAfterSafeInstallation => lookup('stop_after_safe_installation');
  String get cancelAndRecover => lookup('cancel_and_recover');
  String get checkingOtherAndroidProfilesForThe => lookup('checking_other_android_profiles_for_the');
  String get errorDetails => lookup('error_details');
  String get copyErrorDetails => lookup('copy_error_details');
  String get errorDetailsCopied => lookup('error_details_copied');
  String get theGameIsInstalledButHiddenOr => lookup('the_game_is_installed_but_hidden_or');
  String get theGameIsInstalledOnlyInDualApp => lookup('the_game_is_installed_only_in_dual_app');
  String get theGameIsNotInstalledInThisPhones => lookup('the_game_is_not_installed_in_this_phones');
  String storageShortage({required String free, required String more, required String need}) => lookup('storage_shortage', {'free': free, 'more': more, 'need': need});
  String storageEnough({required String need}) => lookup('storage_enough', {'need': need});
  String get progressFallback => lookup('progress_fallback');
  String completedCounts({required String appliedTextures, required String skippedTables, required String skippedTextures, required String textTables}) => lookup('completed_counts', {'applied_textures': appliedTextures, 'skipped_tables': skippedTables, 'skipped_textures': skippedTextures, 'text_tables': textTables});
  String completedCountsRoot({required String appliedTextures, required String skippedTables, required String skippedTextures, required String textTables}) => lookup('completed_counts_root', {'applied_textures': appliedTextures, 'skipped_tables': skippedTables, 'skipped_textures': skippedTextures, 'text_tables': textTables});
  String get completedNoCounts => lookup('completed_no_counts');
  String get completedNoCountsRoot => lookup('completed_no_counts_root');
  String get firstSetupConsent => lookup('first_setup_consent');
  String get setupUpdate => lookup('setup_update');
  String restoreApkOnly({required String version}) => lookup('restore_apk_only', {'version': version});
  String progressStep({required String n, required String step, required String total}) => lookup('progress_step', {'n': n, 'step': step, 'total': total});
  String get stepDevice => lookup('step_device');
  String get stepApk => lookup('step_apk');
  String get stepAccess => lookup('step_access');
  String get stepPull => lookup('step_pull');
  String get stepTranslate => lookup('step_translate');
  String get stepInstall => lookup('step_install');
  String get stepRestore => lookup('step_restore');
  String get androidStepCheckGame => lookup('android_step_check_game');
  String get androidStepPrepareFiles => lookup('android_step_prepare_files');
  String get androidStepUnlockAccess => lookup('android_step_unlock_access');
  String get androidStepWrite => lookup('android_step_write');
  String get androidStepRestoreGameApp => lookup('android_step_restore_game_app');
  String get androidStepBuildOriginal => lookup('android_step_build_original');
  String get androidStepWriteOriginal => lookup('android_step_write_original');
  String get deviceLabel => lookup('device_label');
  String get deviceNotConnected => lookup('device_not_connected');
  String get beforeYouStart => lookup('before_you_start');
  String get beforeYouStartTips => lookup('before_you_start_tips');
  String get workingFolderLabel => lookup('working_folder_label');
  String get changeFolder => lookup('change_folder');
  String get chooseFolderTitle => lookup('choose_folder_title');
  String get driveNotAvailable => lookup('drive_not_available');
  String driveFree({required String free}) => lookup('drive_free', {'free': free});
  String get readyConnectPhone => lookup('ready_connect_phone');
  String get runAgain => lookup('run_again');
  String get alreadyUntranslated => lookup('already_untranslated');
  String get readsChineseAgain => lookup('reads_chinese_again');
  String get failedStatus => lookup('failed_status');
  String get resultOpenGame => lookup('result_open_game');
  String get unexpectedError => lookup('unexpected_error');
  String get closeWhileBusyTitle => lookup('close_while_busy_title');
  String get closeWhileBusy => lookup('close_while_busy');
  String get reinstallRequiredTitle => lookup('reinstall_required_title');
  String get reinstallRequired => lookup('reinstall_required');
  String get downloadGameDataTitle => lookup('download_game_data_title');
  String get downloadGameData => lookup('download_game_data');
  String get retryInstallTitle => lookup('retry_install_title');
  String get retryInstall => lookup('retry_install');
  String get ok => lookup('ok');
  String get theGameUpdateIsStuck => lookup('the_game_update_is_stuck');
  String get theGameCouldNotUpdateTranslated => lookup('the_game_could_not_update_translated');
  String get someGameFilesAreStillTranslated => lookup('some_game_files_are_still_translated');
  String get aGameUpdateKeptPartOfTranslation => lookup('a_game_update_kept_part_of_translation');
  String get thePatcherCannotRestoreUntranslated => lookup('the_patcher_cannot_restore_untranslated');
  String get redownloadDamagedFiles => lookup('redownload_damaged_files');
  String get finishTheGameUpdate => lookup('finish_the_game_update');
  String get openTheGameFinishUpdateThenStart => lookup('open_the_game_finish_update_then_start');
  String get iClosedTheGame => lookup('i_closed_the_game');
  String get deleteAndRedownload => lookup('delete_and_redownload');
  String get damagedFilesDeleted => lookup('damaged_files_deleted');
  String get redownloadVerified => lookup('redownload_verified');
  String get redownloadVerifiedRoot => lookup('redownload_verified_root');
  String redownloadFilesDeleted({required String count}) => lookup('redownload_files_deleted', {'count': count});
  String get redownloadNextStep => lookup('redownload_next_step');
  String get redownloadReviewTitle => lookup('redownload_review_title');
  String redownloadReviewScope({required String files, required String packages, required String size}) => lookup('redownload_review_scope', {'files': files, 'packages': packages, 'size': size});
  String get redownloadReviewConsequences => lookup('redownload_review_consequences');
  String get notNow => lookup('not_now');
  String get redownloadRepeatReview => lookup('redownload_repeat_review');
  String get redownloadDownloadTitle => lookup('redownload_download_title');
  String get redownloadDownloadBody => lookup('redownload_download_body');
  String get downloadsFinished => lookup('downloads_finished');
  String get notYet => lookup('not_yet');
  String get redownloadPlanChanged => lookup('redownload_plan_changed');
  String get androidStepFindDamaged => lookup('android_step_find_damaged');
  String get androidStepDeleteDamaged => lookup('android_step_delete_damaged');
  String get redownloadingDamagedGameFiles => lookup('redownloading_damaged_game_files');
  String get findingPackageFilesUpdateCouldNotChange => lookup('finding_package_files_update_could_not_change');
  String driveFreeNotEnough({required String free}) => lookup('drive_free_not_enough', {'free': free});
  String deviceConnected({required String name, required String release}) => lookup('device_connected', {'name': name, 'release': release});
  String get deviceOnePhoneOnly => lookup('device_one_phone_only');
  String get deviceAllowUsbDebugging => lookup('device_allow_usb_debugging');
  String get deviceConnectUsb => lookup('device_connect_usb');
  String appliedCounts({required String appliedTextures, required String skippedTables, required String skippedTextures, required String textTables}) => lookup('applied_counts', {'applied_textures': appliedTextures, 'skipped_tables': skippedTables, 'skipped_textures': skippedTextures, 'text_tables': textTables});
  String get clearGameData => lookup('clear_game_data');
  String get useOtherPatcher => lookup('use_other_patcher');
  String errorWorkDirUnusable({required String error, required String path}) => lookup('error_work_dir_unusable', {'error': error, 'path': path});
  String errorWorkDirFull({required String free, required String path}) => lookup('error_work_dir_full', {'free': free, 'path': path});
  String errorAdbFailed({required String command, required String output}) => lookup('error_adb_failed', {'command': command, 'output': output});
  String errorReadFailed({required String output}) => lookup('error_read_failed', {'output': output});
  String get errorPlayProtectBlocked => lookup('error_play_protect_blocked');
  String errorInstallFailed({required String output}) => lookup('error_install_failed', {'output': output});
  String get errorGameNotInstalled => lookup('error_game_not_installed');
  String get errorSplitApks => lookup('error_split_apks');
  String get errorOfficialNothingToRemove => lookup('error_official_nothing_to_remove');
  String get errorCancelled => lookup('error_cancelled');
  String get errorGameDataMissing => lookup('error_game_data_missing');
  String errorDeltaDamaged({required String error}) => lookup('error_delta_damaged', {'error': error});
  String get errorCannotRebuild => lookup('error_cannot_rebuild');
  String get errorFilesChanged => lookup('error_files_changed');
  String get errorUncoveredFiles => lookup('error_uncovered_files');
  String get errorUpdateKeptTranslation => lookup('error_update_kept_translation');
  String get errorTranslatedElsewhere => lookup('error_translated_elsewhere');
  String get errorNoRecordToRemove => lookup('error_no_record_to_remove');
  String get rootGuideRoot => lookup('root_guide_root');
  String get rootGuideAllow => lookup('root_guide_allow');
  String get rootGuideStart => lookup('root_guide_start');
  String get rootGuideHiding => lookup('root_guide_hiding');
  String get rootNoAccess => lookup('root_no_access');
  String get rootNotRoot => lookup('root_not_root');
  String get rootAccessBuildInstalled => lookup('root_access_build_installed');
  String get recoverWithOtherProvider => lookup('recover_with_other_provider');
  String get rootDisconnectedCheckRecovery => lookup('root_disconnected_check_recovery');
  String get rootDisconnectedTryAgain => lookup('root_disconnected_try_again');
  String get progressRootSkipsAccess => lookup('progress_root_skips_access');
  String get progressRootSkipsRestore => lookup('progress_root_skips_restore');
  String get progressRootCheckCopy => lookup('progress_root_check_copy');
  String get progressRootReuseCopy => lookup('progress_root_reuse_copy');
  String get progressRootCheckInstalled => lookup('progress_root_check_installed');
  String get progressRootRecovered => lookup('progress_root_recovered');
  String get progressCheckOriginals => lookup('progress_check_originals');
  String get progressRestoreOriginals => lookup('progress_restore_originals');
  String get removeConfirmationRoot => lookup('remove_confirmation_root');
  String errorRunState({required String detail}) => lookup('error_run_state', {'detail': detail});
  String errorRunBusy({required String detail}) => lookup('error_run_busy', {'detail': detail});
  String errorRunMissing({required String detail}) => lookup('error_run_missing', {'detail': detail});
  String get abortSavedWork => lookup('abort_saved_work');
  String get abortSavedWorkQuestion => lookup('abort_saved_work_question');
  String get abortSavedWorkConfirmation => lookup('abort_saved_work_confirmation');
  String errorRunAmbiguous({required String detail}) => lookup('error_run_ambiguous', {'detail': detail});
  String errorRunTarget({required String detail}) => lookup('error_run_target', {'detail': detail});
  String errorRunPending({required String detail}) => lookup('error_run_pending', {'detail': detail});
  String errorRunRetry({required String detail}) => lookup('error_run_retry', {'detail': detail});
  String errorApkIdentity({required String detail}) => lookup('error_apk_identity', {'detail': detail});
  String errorNormalRecovery({required String detail}) => lookup('error_normal_recovery', {'detail': detail});
  String get errorSetupConsent => lookup('error_setup_consent');
  String get errorSetupUpdate => lookup('error_setup_update');
  String errorSetupSpace({required String path}) => lookup('error_setup_space', {'path': path});
  String get stoppingSafely => lookup('stopping_safely');
  String get savingStopRequest => lookup('saving_stop_request');
  String get closingSafely => lookup('closing_safely');
  String get closeContinuationNote => lookup('close_continuation_note');
  String get continuingSavedWork => lookup('continuing_saved_work');
  String get waitingForYou => lookup('waiting_for_you');
  String get stoppedSafelyNote => lookup('stopped_safely_note');
  String progressBytes({required String done, required String total}) => lookup('progress_bytes', {'done': done, 'total': total});
  String get connectSavedPhone => lookup('connect_saved_phone');
  String get controlSaveFailed => lookup('control_save_failed');
  String get waitingOperationBoundary => lookup('waiting_operation_boundary');
  String get errorClosePreserved => lookup('error_close_preserved');
  String progressItems({required String done, required String total}) => lookup('progress_items', {'done': done, 'total': total});
  String progressBytesRead({required String done}) => lookup('progress_bytes_read', {'done': done});
  String progressBytesRate({required String done, required String rate}) => lookup('progress_bytes_rate', {'done': done, 'rate': rate});
  String get normalInstallProgress => lookup('normal_install_progress');
  String get accessInstallProgress => lookup('access_install_progress');
  String get stopNotSaved => lookup('stop_not_saved');
  String get retryingSavedAction => lookup('retrying_saved_action');
  String get restoringYourGame => lookup('restoring_your_game');
  String get continueSavedWork => lookup('continue_saved_work');
  String get finishStoppingSafely => lookup('finish_stopping_safely');
  String get restoreGameApp => lookup('restore_game_app');
  String get checkSavedWork => lookup('check_saved_work');
  String get attentionSavedAction => lookup('attention_saved_action');
  String get attentionStopSaved => lookup('attention_stop_saved');
  String get attentionRestoreNormal => lookup('attention_restore_normal');
  String get attentionCheckSavedWork => lookup('attention_check_saved_work');
  String get choicesLocked => lookup('choices_locked');
  String get waitingDownloadsDetail => lookup('waiting_downloads_detail');
  String get waitingSetupConsent => lookup('waiting_setup_consent');
  String get nothingLeftToRecover => lookup('nothing_left_to_recover');
  String get nothingLeftToRecoverClick => lookup('nothing_left_to_recover_click');
  String get readyBeforeStart => lookup('ready_before_start');
  String get readyBeforeStartRoot => lookup('ready_before_start_root');
  String pcGameFolderInvalid({required String path}) => lookup('pc_game_folder_invalid', {'path': path});
  String pcCloseGame({required String processes}) => lookup('pc_close_game', {'processes': processes});
  String pcFileInUse({required String file}) => lookup('pc_file_in_use', {'file': file});
  String pcFileInUseBy({required String file, required String programs}) => lookup('pc_file_in_use_by', {'file': file, 'programs': programs});
  String pcFileRefused({required String file}) => lookup('pc_file_refused', {'file': file});
  String pcEngineFailed({required String detail}) => lookup('pc_engine_failed', {'detail': detail});
  String pcJobExited({required String code}) => lookup('pc_job_exited', {'code': code});
  String get pcNoReceipt => lookup('pc_no_receipt');
  String get pcReceiptsMismatch => lookup('pc_receipts_mismatch');
  String get pcForeignInstall => lookup('pc_foreign_install');
  String get pcRepairAdvice => lookup('pc_repair_advice');
  String pcCatalogMissing({required String language}) => lookup('pc_catalog_missing', {'language': language});
  String pcDiskFull({required String folder}) => lookup('pc_disk_full', {'folder': folder});
  String get targetEyebrow => lookup('target_eyebrow');
  String get targetTitle => lookup('target_title');
  String get targetPhone => lookup('target_phone');
  String get targetPc => lookup('target_pc');
  String get targetLocked => lookup('target_locked');
  String get pcLanguageNote => lookup('pc_language_note');
  String get pcBeforeYouStartTips => lookup('pc_before_you_start_tips');
  String get pcWorkspace => lookup('pc_workspace');
  String get pcSetup => lookup('pc_setup');
  String get pcSetupTip => lookup('pc_setup_tip');
  String get pcInstallTranslation => lookup('pc_install_translation');
  String get pcReapply => lookup('pc_reapply');
  String get pcSwitch => lookup('pc_switch');
  String pcSwitchDetail({required String language}) => lookup('pc_switch_detail', {'language': language});
  String get pcUpdateAvailable => lookup('pc_update_available');
  String get pcUpdateTranslation => lookup('pc_update_translation');
  String get pcUpdateDetail => lookup('pc_update_detail');
  String get pcStateInstalling => lookup('pc_state_installing');
  String get pcStateRemoving => lookup('pc_state_removing');
  String get pcStateWorking => lookup('pc_state_working');
  String get pcResume => lookup('pc_resume');
  String get pcResumeDetail => lookup('pc_resume_detail');
  String get pcGameFolderLabel => lookup('pc_game_folder_label');
  String get pcChooseFolder => lookup('pc_choose_folder');
  String get pcChooseFolderTitle => lookup('pc_choose_folder_title');
  String get pcNoGameFound => lookup('pc_no_game_found');
  String get pcStatusLabel => lookup('pc_status_label');
  String get pcWorkingFolderLabel => lookup('pc_working_folder_label');
  String get pcStateUnknown => lookup('pc_state_unknown');
  String get pcStateChecking => lookup('pc_state_checking');
  String pcStateInstalled({required String language}) => lookup('pc_state_installed', {'language': language});
  String get pcStateNotInstalled => lookup('pc_state_not_installed');
  String get pcStateReplacedByUpdate => lookup('pc_state_replaced_by_update');
  String get pcStatePartlyInstalled => lookup('pc_state_partly_installed');
  String get pcStateForeign => lookup('pc_state_foreign');
  String get pcHeadingInstalled => lookup('pc_heading_installed');
  String get pcHeadingReplaced => lookup('pc_heading_replaced');
  String get pcHeadingPartly => lookup('pc_heading_partly');
  String get pcHeadingForeign => lookup('pc_heading_foreign');
  String get pcHeadingNoGame => lookup('pc_heading_no_game');
  String get pcDetailNoGame => lookup('pc_detail_no_game');
  String get pcDetailUnknown => lookup('pc_detail_unknown');
  String get pcDetailNotInstalled => lookup('pc_detail_not_installed');
  String get pcDetailInstalled => lookup('pc_detail_installed');
  String get pcDetailReplaced => lookup('pc_detail_replaced');
  String get pcDetailPartly => lookup('pc_detail_partly');
  String get pcOutcomeSuccess => lookup('pc_outcome_success');
  String get pcOutcomeFailed => lookup('pc_outcome_failed');
  String get pcResultAdded => lookup('pc_result_added');
  String get pcInstalling => lookup('pc_installing');
  String get pcRemoving => lookup('pc_removing');
  String get pcChecking => lookup('pc_checking');
  String get pcBusyNote => lookup('pc_busy_note');
  String pcElapsed({required String elapsed}) => lookup('pc_elapsed', {'elapsed': elapsed});
  String pcFinishedIn({required String elapsed}) => lookup('pc_finished_in', {'elapsed': elapsed});
  String get pcInstall => lookup('pc_install');
  String get pcCheck => lookup('pc_check');
  String get pcRemoveConfirmation => lookup('pc_remove_confirmation');
  String get pcFailedStatus => lookup('pc_failed_status');
  String get pcCloseWaitTitle => lookup('pc_close_wait_title');
  String get pcCloseWait => lookup('pc_close_wait');
  String get communityPatcher => lookup('community_patcher');
  String get startPatching => lookup('start_patching');
  String get translationLanguage => lookup('translation_language');
  String get connectionMethod => lookup('connection_method');
  String get connectionWirelessDescription => lookup('connection_wireless_description');
  String get connectionShizukuDescription => lookup('connection_shizuku_description');
  String get connectionRootDescription => lookup('connection_root_description');
  String get showConnectionGuide => lookup('show_connection_guide');
  String get hideConnectionGuide => lookup('hide_connection_guide');
  String get windowsEdition => lookup('windows_edition');
  String get targetAndroidShort => lookup('target_android_short');
  String get targetPcShort => lookup('target_pc_short');
  String get usbWaiting => lookup('usb_waiting');
  String get usbConnected => lookup('usb_connected');
  String get usbDriverInstall => lookup('usb_driver_install');
  String get usbDriverRunning => lookup('usb_driver_running');
  String get usbDriverInstalled => lookup('usb_driver_installed');
  String get usbDriverRestart => lookup('usb_driver_restart');
  String get usbDriverCancelled => lookup('usb_driver_cancelled');
  String get usbDriverFailed => lookup('usb_driver_failed');
  String get usbWaitingHint => lookup('usb_waiting_hint');
  String get usbReadyHint => lookup('usb_ready_hint');
  String get usbWaitingHeading => lookup('usb_waiting_heading');
  String get usbReadyHeading => lookup('usb_ready_heading');
  String get usbRunningHint => lookup('usb_running_hint');
  String get statusReady => lookup('status_ready');
  String get statusNeedsAccess => lookup('status_needs_access');
  String get statusWorking => lookup('status_working');
  String get statusDone => lookup('status_done');
  String get statusNeedsAttention => lookup('status_needs_attention');
  String communityPatcherVersion({required String version}) => lookup('community_patcher_version', {'version': version});
  String get pcForeignWarningBackup => lookup('pc_foreign_warning_backup');
  String get pcForeignWarningOverpatch => lookup('pc_foreign_warning_overpatch');
  String get pcForeignInstalledNote => lookup('pc_foreign_installed_note');
  String get pcForeignRestoredBackupNote => lookup('pc_foreign_restored_backup_note');
  String get pcForeignAlreadyCurrent => lookup('pc_foreign_already_current');
  String get pcForeignRemoveNote => lookup('pc_foreign_remove_note');
  String get mobileForeignInstalledNote => lookup('mobile_foreign_installed_note');
  String get mobileForeignRemoveNote => lookup('mobile_foreign_remove_note');
  String pcForeignWarningRedownload({required String packages, required String size}) => lookup('pc_foreign_warning_redownload', {'packages': packages, 'size': size});
  String get pcRedownloadWaitingHeading => lookup('pc_redownload_waiting_heading');
  String pcRedownloadWaitingBody({required String packages}) => lookup('pc_redownload_waiting_body', {'packages': packages});
  String get pcRedownloadOpenLauncher => lookup('pc_redownload_open_launcher');
  String get pcRedownloadDownloadsFinished => lookup('pc_redownload_downloads_finished');
  String get pcRedownloadLauncherMissing => lookup('pc_redownload_launcher_missing');

  static const Map<String, Map<AceLocale, String>> _table = {
    'patcher_version': {AceLocale.en: 'Patcher version', AceLocale.id: 'Versi patcher'},
    'check_for_updates': {AceLocale.en: 'Check for updates', AceLocale.id: 'Periksa pembaruan'},
    'checking_for_updates': {AceLocale.en: 'Checking for updates…', AceLocale.id: 'Memeriksa pembaruan…'},
    'patcher_updates': {AceLocale.en: 'Patcher updates', AceLocale.id: 'Pembaruan patcher'},
    'available_version': {AceLocale.en: 'Available version', AceLocale.id: 'Versi tersedia'},
    'close': {AceLocale.en: 'Close', AceLocale.id: 'Tutup'},
    'whats_new': {AceLocale.en: 'What\'s new', AceLocale.id: 'Yang baru'},
    'release_has_no_changelog': {AceLocale.en: 'This release has no published changelog.', AceLocale.id: 'Rilis ini tidak memiliki catatan perubahan.'},
    'download_update': {AceLocale.en: 'Download and install', AceLocale.id: 'Unduh dan instal'},
    'overflow_menu': {AceLocale.en: 'More options', AceLocale.id: 'Opsi lainnya'},
    'overflow_menu_update_available': {AceLocale.en: 'More options, update available', AceLocale.id: 'Opsi lainnya, pembaruan tersedia'},
    'send_log': {AceLocale.en: 'Send log', AceLocale.id: 'Kirim log'},
    'send_log_detail': {AceLocale.en: 'The log lists the patcher\'s steps, its errors, and your phone\'s model and settings. It goes to the patcher\'s Discord server, where other people can read it.', AceLocale.id: 'Log berisi langkah patcher, error, serta model dan pengaturan ponsel. Log dikirim ke server Discord patcher, jadi orang lain bisa membacanya.'},
    'send_log_detail_pc': {AceLocale.en: 'The log lists the patcher\'s steps, its errors, your PC\'s hardware and Windows version, the folders you use, and Windows\' crash records for the patcher and the game. Your Windows user name is hidden. It goes to the patcher\'s Discord server, where other people can read it.', AceLocale.id: 'Log berisi langkah patcher, error, perangkat keras dan versi Windows, folder yang dipakai, serta catatan crash Windows untuk patcher dan game. Nama pengguna Windows disembunyikan. Log dikirim ke server Discord patcher, jadi orang lain bisa membacanya.'},
    'send_log_now': {AceLocale.en: 'Send', AceLocale.id: 'Kirim'},
    'sending_log': {AceLocale.en: 'Sending the log…', AceLocale.id: 'Mengirim log…'},
    'log_sent': {AceLocale.en: 'Log sent. Mention this code when you ask for help in Discord:', AceLocale.id: 'Log terkirim. Sebutkan kode ini saat meminta bantuan di Discord:'},
    'log_not_sent': {AceLocale.en: 'The log was not sent. Check your internet connection. Then, try again.', AceLocale.id: 'Log tidak terkirim. Periksa koneksi internet. Lalu, coba lagi.'},
    'report_to_discord': {AceLocale.en: 'Report to Discord', AceLocale.id: 'Laporkan ke Discord'},
    'help_link_unavailable': {AceLocale.en: 'Install a browser or Discord to open the help link.', AceLocale.id: 'Instal browser atau Discord untuk membuka tautan bantuan.'},
    'github_source': {AceLocale.en: 'GitHub source', AceLocale.id: 'Sumber GitHub'},
    'source_link_unavailable': {AceLocale.en: 'Install a browser to open the GitHub link.', AceLocale.id: 'Instal browser untuk membuka tautan GitHub.'},
    'update_available': {AceLocale.en: 'Update available', AceLocale.id: 'Pembaruan tersedia'},
    'downloading_update': {AceLocale.en: 'Downloading update…', AceLocale.id: 'Mengunduh pembaruan…'},
    'downloading_update_progress': {AceLocale.en: 'Downloading update ({percent}%)…', AceLocale.id: 'Mengunduh pembaruan ({percent}%)…'},
    'verifying_update': {AceLocale.en: 'Verifying update…', AceLocale.id: 'Memverifikasi pembaruan…'},
    'preparing_update_restart': {AceLocale.en: 'Preparing update and restarting…', AceLocale.id: 'Menyiapkan pembaruan dan memulai ulang…'},
    'self_update_storage': {AceLocale.en: 'Make more space available on the phone. Then, try again.', AceLocale.id: 'Kosongkan ruang di ponsel. Coba lagi.'},
    'self_update_incompatible': {AceLocale.en: 'This APK cannot update your installed patcher.', AceLocale.id: 'APK ini tidak dapat memperbarui patcher yang terpasang.'},
    'self_update_download_failed': {AceLocale.en: 'The patcher could not download the update. Try again.', AceLocale.id: 'Pembaruan gagal diunduh. Coba lagi.'},
    'windows_update_verify_failed': {AceLocale.en: 'The downloaded update could not be verified. Try again.', AceLocale.id: 'Pembaruan yang diunduh tidak dapat diverifikasi. Coba lagi.'},
    'windows_update_install_failed': {AceLocale.en: 'The patcher could not apply the update. Try again.', AceLocale.id: 'Patcher gagal menerapkan pembaruan. Coba lagi.'},
    'self_update_allow_install': {AceLocale.en: 'Allow this patcher to install apps. Then, return to the patcher to complete the update.', AceLocale.id: 'Izinkan patcher memasang aplikasi. Kembali ke patcher untuk menyelesaikan pembaruan.'},
    'self_update_open_settings': {AceLocale.en: 'Open settings', AceLocale.id: 'Buka pengaturan'},
    'self_update_install_failed': {AceLocale.en: 'Android could not install the update. Try again.', AceLocale.id: 'Android gagal memasang pembaruan. Coba lagi.'},
    'a_newer_patcher_version_is_available': {AceLocale.en: 'A newer patcher version is available.', AceLocale.id: 'Versi patcher terbaru tersedia.'},
    'you_have_the_latest_patcher_version': {AceLocale.en: 'You have the latest patcher version.', AceLocale.id: 'Anda sudah memakai versi patcher terbaru.'},
    'your_patcher_version_is_newer_than_the': {AceLocale.en: 'Your patcher version is newer than the latest release.', AceLocale.id: 'Versi patcher Anda lebih baru dari rilis terbaru.'},
    'github_is_limiting_update_checks_try': {AceLocale.en: 'GitHub is limiting update checks. Try again later.', AceLocale.id: 'GitHub membatasi pemeriksaan pembaruan. Coba lagi nanti.'},
    'no_published_patcher_release_was_found': {AceLocale.en: 'No published patcher release was found. Try again later.', AceLocale.id: 'Rilis patcher belum ditemukan. Coba lagi nanti.'},
    'github_could_not_check_for_updates_try': {AceLocale.en: 'GitHub could not check for updates. Try again later.', AceLocale.id: 'GitHub tidak dapat memeriksa pembaruan. Coba lagi nanti.'},
    'update_check_timed_out_try_again': {AceLocale.en: 'Update check timed out. Try again.', AceLocale.id: 'Waktu pemeriksaan pembaruan habis. Coba lagi.'},
    'cannot_reach_github_check_your_internet': {AceLocale.en: 'The patcher cannot connect to GitHub. Check your internet connection. Then, try again.', AceLocale.id: 'Patcher tidak bisa terhubung ke GitHub. Periksa koneksi internet. Coba lagi.'},
    'the_release_information_could_not_be': {AceLocale.en: 'The release information could not be read. Try again later.', AceLocale.id: 'Informasi rilis tidak dapat dibaca. Coba lagi nanti.'},
    'a_newer_release_has_no_downloadable': {AceLocale.en: 'A newer release has no downloadable Android APK yet. Try again later.', AceLocale.id: 'Rilis terbaru belum menyediakan APK Android untuk diunduh. Coba lagi nanti.'},
    'a_newer_release_has_no_downloadable_windows': {AceLocale.en: 'A newer release has no downloadable Windows update yet. Try again later.', AceLocale.id: 'Rilis terbaru belum menyediakan pembaruan Windows untuk diunduh. Coba lagi nanti.'},
    'finish_patching_or_recovery_before': {AceLocale.en: 'Finish patching or recovery before updating the patcher.', AceLocale.id: 'Selesaikan patch atau pemulihan sebelum memperbarui patcher.'},
    'self_update_installer_unavailable': {AceLocale.en: 'Android could not open the update installer. Try again.', AceLocale.id: 'Android gagal membuka penginstal pembaruan. Coba lagi.'},
    'free_now': {AceLocale.en: 'Free now:', AceLocale.id: 'Ruang tersedia:'},
    'saved_apk': {AceLocale.en: 'Saved APK', AceLocale.id: 'APK tersimpan'},
    'interrupted_run': {AceLocale.en: 'Interrupted run', AceLocale.id: 'Proses terhenti'},
    'lets_get_started': {AceLocale.en: 'Setup', AceLocale.id: 'Mari mulai'},
    'start_shizuku_then_come_back_here': {AceLocale.en: 'Start Shizuku. Then, return to the patcher.', AceLocale.id: 'Jalankan Shizuku. Kembali ke patcher.'},
    'start': {AceLocale.en: 'Start', AceLocale.id: 'Mulai'},
    'stop_safely': {AceLocale.en: 'Stop safely', AceLocale.id: 'Hentikan dengan aman'},
    'patching_activity': {AceLocale.en: 'Patching activity', AceLocale.id: 'Aktivitas patch'},
    'new_messages_appear_here_as_we_work': {AceLocale.en: 'Scroll to see earlier messages.', AceLocale.id: 'Pesan baru muncul selama proses. Gulir untuk melihat pesan sebelumnya.'},
    'restore_interrupted_patch': {AceLocale.en: 'Restore interrupted patch', AceLocale.id: 'Pulihkan patch yang terhenti'},
    'free_up_space': {AceLocale.en: 'Free up space', AceLocale.id: 'Kosongkan ruang'},
    'free_up_space_question': {AceLocale.en: 'Free up space?', AceLocale.id: 'Kosongkan ruang?'},
    'free_space': {AceLocale.en: 'Free space', AceLocale.id: 'Kosongkan'},
    'free_up_space_confirmation': {AceLocale.en: 'The patcher deletes old files and saved game apps for other versions. It keeps the game data and the original files to change languages or remove the translation.\n\nKeep the game closed until the operation is complete.', AceLocale.id: 'Patcher menghapus file lama dan salinan aplikasi game untuk versi lain. Data game dan file game asli tetap disimpan untuk mengganti bahasa atau menghapus terjemahan.\n\nJangan buka game sampai proses selesai.'},
    'remove_saved_apks': {AceLocale.en: 'Also delete all saved game apps and the recovery copy to make approximately {saved} available. The next patch needs approximately {prepare} of available space.', AceLocale.id: 'Hapus juga semua salinan aplikasi game dan salinan pemulihan untuk mengosongkan sekitar {saved}. Pemasangan berikutnya memerlukan sekitar {prepare} ruang kosong.'},
    'finish_work_before_freeing_space': {AceLocale.en: 'Finish the current work before freeing space.', AceLocale.id: 'Selesaikan pekerjaan saat ini sebelum mengosongkan ruang.'},
    'space_freed': {AceLocale.en: 'Space freed', AceLocale.id: 'Ruang dikosongkan'},
    'freed_kept': {AceLocale.en: 'Space freed. The record for switching languages and the saved game app were kept.', AceLocale.id: 'Ruang dikosongkan. Catatan untuk mengganti bahasa dan aplikasi game tersimpan tetap disimpan.'},
    'freed_removed_apks': {AceLocale.en: 'The patcher made space available and kept the files necessary to switch languages.\n\nThe patcher deleted the saved game apps. The next patch prepares the game apps again.', AceLocale.id: 'Patcher mengosongkan ruang dan menyimpan file yang diperlukan untuk mengganti bahasa.\n\nPatcher menghapus salinan aplikasi game. Pemasangan berikutnya akan menyiapkan salinan baru.'},
    'freed_amounts': {AceLocale.en: 'Freed: {freed}\nFree now: {free}', AceLocale.id: 'Dikosongkan: {freed}\nRuang tersedia: {free}'},
    'kept_saved_apps_installed_not_one': {AceLocale.en: 'Kept the saved game apps: the installed game app is not one of them', AceLocale.id: 'Aplikasi game tersimpan tetap disimpan: aplikasi game yang terpasang bukan salah satunya'},
    'storage_wait_freed': {AceLocale.en: 'The patcher made {size} available.\n\n1. Keep the game closed.\n2. Tap Try again to continue the saved patch.', AceLocale.id: 'Patcher mengosongkan {size}.\n\n1. Jangan buka game.\n2. Ketuk Coba lagi untuk melanjutkan pemasangan yang tersimpan.'},
    'storage_wait_nothing_freed': {AceLocale.en: 'The patcher cannot make more space available.\n\n1. Keep the game closed.\n2. Make more space available on the phone.\n3. Tap Try again.', AceLocale.id: 'Patcher tidak bisa mengosongkan lebih banyak ruang.\n\n1. Jangan buka game.\n2. Kosongkan ruang di ponsel.\n3. Ketuk Coba lagi.'},
    'kept_saved_apps_action_needs_them': {AceLocale.en: 'Kept the saved game apps: the saved action still needs them', AceLocale.id: 'Aplikasi game tersimpan tetap disimpan: tindakan tersimpan masih memerlukannya'},
    'translation_written': {AceLocale.en: 'Translation written', AceLocale.id: 'Terjemahan ditulis'},
    'closed_run_nothing_half_changed': {AceLocale.en: 'Closed an interrupted run that left no game file half-changed', AceLocale.id: 'Proses terhenti yang tidak meninggalkan file game setengah berubah telah ditutup'},
    'closed_run_game_changed_files': {AceLocale.en: 'The game changed its files after the translation was written; closing the run without checking them again', AceLocale.id: 'Game mengubah file setelah patcher menulis terjemahan. Patcher menutup proses tanpa memeriksa ulang file.'},
    'recovered_unconfirmed': {AceLocale.en: 'Recovery is complete. The patcher verified the normal APK.\n\nThe game changed its files after the patcher checked the translation. The patcher did not check the files again.\n\nIf some game text is Chinese, tap Start to install the translation again.', AceLocale.id: 'Pemulihan selesai. Patcher telah memeriksa APK normal.\n\nGame mengubah file setelah patcher memeriksa terjemahan. Patcher belum memeriksa ulang file itu.\n\nJika masih ada teks berbahasa Tionghoa, ketuk Mulai untuk memasang terjemahan lagi.'},
    'finish_or_repair_first_setup': {AceLocale.en: 'Finish or repair first setup', AceLocale.id: 'Selesaikan atau perbaiki penyiapan awal'},
    'reinstall_saved_game_app': {AceLocale.en: 'Reinstall saved game app', AceLocale.id: 'Pasang ulang aplikasi game tersimpan'},
    'after_reinstalling_check_the_game_app': {AceLocale.en: 'After reinstalling, check the game app below. Unfinished file changes still need recovery.', AceLocale.id: 'Setelah memasang ulang, periksa aplikasi game di bawah. Perubahan file yang belum selesai tetap perlu dipulihkan.'},
    'check_restored_game_app': {AceLocale.en: 'Check restored game app', AceLocale.id: 'Periksa aplikasi game yang dipulihkan'},
    '01_your_translation': {AceLocale.en: '01  /  YOUR TRANSLATION', AceLocale.id: '01  /  BAHASA PILIHAN'},
    'language': {AceLocale.en: 'Language', AceLocale.id: 'Bahasa'},
    'language_note_no_clear': {AceLocale.en: 'The patcher keeps the original files so that you can switch languages.', AceLocale.id: 'File original tetap disimpan sehingga bisa mengganti kapan saja.'},
    'language_note_clear_first': {AceLocale.en: 'If another patcher or an older version translated this game, clear its data before you switch languages.', AceLocale.id: 'Jika game ini diterjemahkan patcher lain atau versi lama, hapus datanya sebelum mengganti bahasa.'},
    'remove_translation': {AceLocale.en: 'Remove translation', AceLocale.id: 'Hapus terjemahan'},
    'remove_the_translation': {AceLocale.en: 'Remove the translation', AceLocale.id: 'Hapus terjemahan'},
    'remove_confirmation': {AceLocale.en: 'The patcher restores the original game files. The game shows Chinese text again. The patcher keeps the game data. No download is necessary.\n\nThe game keeps the patcher-signed app. Use Scan to login. If you want the official app, reinstall the game from the store.', AceLocale.id: 'Patcher memulihkan file game asli. Teks game kembali berbahasa Tionghoa. Data game tetap ada. Anda tidak perlu mengunduh ulang.\n\nGame tetap memakai aplikasi dengan tanda tangan patcher. Gunakan Scan to login. Jika ingin memakai aplikasi resmi, instal ulang game dari toko aplikasi.'},
    'remove_the_translation_question': {AceLocale.en: 'Remove the translation?', AceLocale.id: 'Hapus terjemahan?'},
    'nothing_to_remove_no_record': {AceLocale.en: 'This patcher has no record of a translation on this phone, so there is nothing to remove.', AceLocale.id: 'Patcher ini tidak punya catatan terjemahan di ponsel ini, jadi tidak ada yang dihapus.'},
    'nothing_to_remove_official': {AceLocale.en: 'The game on this phone is the official build, which this patcher never translated, so there is nothing to remove.', AceLocale.id: 'Game di ponsel ini adalah versi resmi yang belum pernah diterjemahkan patcher ini, jadi tidak ada yang dihapus.'},
    'translation_removed': {AceLocale.en: 'Translation removed', AceLocale.id: 'Terjemahan dihapus'},
    'removal_verified': {AceLocale.en: 'Translation removed. Normal game app verified.', AceLocale.id: 'Terjemahan dihapus. Aplikasi game normal terverifikasi.'},
    'removal_verified_root': {AceLocale.en: 'Translation removed. The game app was not replaced.', AceLocale.id: 'Terjemahan dihapus. Aplikasi game tidak diganti.'},
    'original_files_restored': {AceLocale.en: 'Original game files restored: {count}', AceLocale.id: 'File game asli dipulihkan: {count}'},
    'removed_login_note': {AceLocale.en: 'Use Scan to login. To get the official app, reinstall the game from the store.', AceLocale.id: 'Tetap gunakan Scan to login. Untuk aplikasi resmi, instal ulang game dari toko.'},
    'added_login_note': {AceLocale.en: 'Use Scan to login. Direct WeChat or QQ login does not work with this game app.', AceLocale.id: 'Masuk dengan Scan to login. Login langsung WeChat atau QQ tidak berfungsi dengan aplikasi game ini.'},
    '02_ready_to_play': {AceLocale.en: '02  /  READY TO PLAY', AceLocale.id: '02  /  SIAP BERMAIN'},
    '03_needs_access': {AceLocale.en: '03  /  NEEDS ACCESS', AceLocale.id: '03  /  PERLU AKSES'},
    '03_ready_to_play': {AceLocale.en: '03  /  READY TO PLAY', AceLocale.id: '03  /  SIAP BERMAIN'},
    '03_working': {AceLocale.en: '03  /  IN PROGRESS', AceLocale.id: '03  /  SEDANG BERJALAN'},
    '03_done': {AceLocale.en: '03  /  DONE', AceLocale.id: '03  /  SELESAI'},
    '03_needs_attention': {AceLocale.en: '03  /  NEEDS ATTENTION', AceLocale.id: '03  /  PERLU PERHATIAN'},
    '02_shell_provider': {AceLocale.en: '02  /  SHELL PROVIDER', AceLocale.id: '02  /  PENYEDIA SHELL'},
    'shell_provider_heading': {AceLocale.en: 'Select a shell provider', AceLocale.id: 'Cara patcher menjangkau game'},
    'shell_provider_note': {AceLocale.en: 'The shell provider gives the patcher access to the game files. Change the shell provider only when the patcher is idle.', AceLocale.id: 'Pilih yang memberi patcher akses ke file game. Pilihan ini bisa diganti kapan saja selama tidak ada proses berjalan.'},
    'provider_shizuku': {AceLocale.en: 'Shizuku', AceLocale.id: 'Shizuku'},
    'provider_wireless': {AceLocale.en: 'Wireless debugging', AceLocale.id: 'Debugging nirkabel'},
    'provider_root': {AceLocale.en: 'Root', AceLocale.id: 'Root'},
    'shizuku_guide_install': {AceLocale.en: '1. Install Shizuku from Google Play.', AceLocale.id: '1. Pasang Shizuku dari Google Play.'},
    'shizuku_guide_start': {AceLocale.en: '2. Follow the instructions in Shizuku to start it.', AceLocale.id: '2. Jalankan Shizuku dengan mengikuti langkah yang ditampilkannya.'},
    'shizuku_guide_allow': {AceLocale.en: '3. Return to the patcher. Tap Start. When Shizuku asks for permission, allow access for HOK ACE.', AceLocale.id: '3. Kembali ke patcher. Ketuk Mulai. Saat Shizuku meminta izin, izinkan akses untuk HOK ACE.'},
    'shizuku_guide_start_android_10': {AceLocale.en: '2. In Shizuku, follow the instructions in Start by connecting to a computer. Do this again after each phone restart.', AceLocale.id: '2. Di Shizuku, ikuti petunjuk Mulai dengan menghubungkan ke komputer. Ulangi langkah ini setiap kali ponsel dimulai ulang.'},
    'wireless_requires_android_11': {AceLocale.en: 'Wireless debugging requires Android 11 or later.', AceLocale.id: 'Debugging nirkabel memerlukan Android 11 atau yang lebih baru.'},
    'choose_a_shell_provider': {AceLocale.en: 'Choose a shell provider', AceLocale.id: 'Pilih penyedia shell'},
    'shizuku_as_root': {AceLocale.en: 'Shizuku is running with root access. Select Root.', AceLocale.id: 'Shizuku berjalan dengan root. Pilih penyedia Root sebagai gantinya.'},
    'helper_did_not_start': {AceLocale.en: 'The patcher helper did not start. Keep the game closed. Tap Try again. If the problem continues, send the log.', AceLocale.id: 'Layanan pendukung patcher tidak berjalan. Jangan buka game. Ketuk Coba lagi. Jika masalah berlanjut, kirim log.'},
    'wireless_guide_wifi': {AceLocale.en: '1. Connect this phone to Wi-Fi.', AceLocale.id: '1. Hubungkan ponsel ini ke Wi-Fi.'},
    'wireless_guide_developer': {AceLocale.en: '2. In About phone, tap Build number seven times to enable Developer options.', AceLocale.id: '2. Di Tentang ponsel, ketuk Nomor build tujuh kali untuk mengaktifkan Opsi pengembang.'},
    'wireless_guide_switch': {AceLocale.en: '3. In Developer options, enable Wireless debugging.', AceLocale.id: '3. Di Opsi pengembang, aktifkan Debugging nirkabel.'},
    'wireless_guide_pair': {AceLocale.en: '4. Tap Pair. In Wireless debugging, tap Pair device with pairing code. Enter the six-digit code in the patcher notification.', AceLocale.id: '4. Ketuk Sambungkan. Di Debugging nirkabel, ketuk Sambungkan perangkat dengan kode penyambungan. Masukkan kode enam digit di notifikasi patcher.'},
    'wireless_guide_start': {AceLocale.en: '5. Return to the patcher. Tap Start. Keep Wi-Fi enabled. Keep Wireless debugging enabled until the patcher stops.', AceLocale.id: '5. Kembali ke patcher. Ketuk Mulai. Biarkan Wi-Fi tetap aktif. Biarkan Debugging nirkabel tetap aktif sampai patcher selesai.'},
    'wireless_no_wifi': {AceLocale.en: 'Wireless debugging requires Wi-Fi. Connect the phone to Wi-Fi. Then, tap Start again.', AceLocale.id: 'Debugging nirkabel memerlukan Wi-Fi. Sambungkan ponsel ke Wi-Fi. Ketuk Mulai lagi.'},
    'wireless_not_paired': {AceLocale.en: 'Pair the patcher before you start. Tap Pair. Enter the pairing code in the patcher notification.', AceLocale.id: 'Sambungkan patcher sebelum memulai. Ketuk Sambungkan. Masukkan kode penyambungan di notifikasi patcher.'},
    'pair_before_recovery': {AceLocale.en: 'Keep the game closed. Pair the patcher before recovery.\n\n1. Tap Pair.\n2. Enter the pairing code in the patcher notification.', AceLocale.id: 'Jangan buka game. Sambungkan patcher sebelum memulai pemulihan.\n\n1. Ketuk Sambungkan.\n2. Masukkan kode penyambungan di notifikasi patcher.'},
    'wireless_switched_off': {AceLocale.en: 'Wireless debugging is off. Enable Wireless debugging in Developer options. Then, tap Start again.', AceLocale.id: 'Debugging nirkabel nonaktif. Aktifkan Debugging nirkabel di Opsi pengembang. Ketuk Mulai lagi.'},
    'wireless_refused': {AceLocale.en: 'Wireless debugging refused the connection. Tap Pair.', AceLocale.id: 'Debugging nirkabel tidak lagi memercayai patcher. Ketuk Sambungkan untuk menyambungkannya lagi.'},
    'wireless_disconnected_check_recovery': {AceLocale.en: 'The Wireless debugging connection stopped.\n\n1. Keep the game closed.\n2. Enable Wi-Fi.\n3. Enable Wireless debugging.\n4. Check the recovery options below.', AceLocale.id: 'Koneksi Debugging nirkabel terputus.\n\n1. Jangan buka game.\n2. Aktifkan Wi-Fi.\n3. Aktifkan Debugging nirkabel.\n4. Periksa pilihan pemulihan di bawah.'},
    'wireless_disconnected_try_again': {AceLocale.en: 'The Wireless debugging connection stopped.\n\n1. Keep the game closed.\n2. Enable Wi-Fi.\n3. Enable Wireless debugging.\n4. Tap Try again.', AceLocale.id: 'Koneksi Debugging nirkabel terputus.\n\n1. Jangan buka game.\n2. Aktifkan Wi-Fi.\n3. Aktifkan Debugging nirkabel.\n4. Ketuk Coba lagi.'},
    'connect_to_wifi': {AceLocale.en: 'Connect to Wi-Fi', AceLocale.id: 'Hubungkan ke Wi-Fi'},
    'pair_wireless_debugging': {AceLocale.en: 'Pair wireless debugging', AceLocale.id: 'Sambungkan debugging nirkabel'},
    'turn_on_wireless_debugging': {AceLocale.en: 'Enable Wireless debugging', AceLocale.id: 'Aktifkan debugging nirkabel'},
    'wireless_off_idle': {AceLocale.en: 'Wireless debugging is off. Enable Wireless debugging. Return to the patcher. Then, tap Start.', AceLocale.id: 'Debugging nirkabel nonaktif. Aktifkan Debugging nirkabel. Kembali ke patcher. Ketuk Mulai.'},
    'open_wireless_debugging_button': {AceLocale.en: 'Open Wireless debugging', AceLocale.id: 'Buka Debugging nirkabel'},
    'wireless_lost_in_prepare': {AceLocale.en: 'The Wireless debugging connection stopped. The game files did not change.\n\n1. Enable Wi-Fi.\n2. Enable Wireless debugging.\n3. Tap Start.', AceLocale.id: 'Koneksi Debugging nirkabel terputus. File game tidak berubah.\n\n1. Aktifkan Wi-Fi.\n2. Aktifkan Debugging nirkabel.\n3. Ketuk Mulai.'},
    'root_lost_in_prepare': {AceLocale.en: 'Root access stopped. The game files did not change. Check HOK ACE in your root manager. Then, tap Start.', AceLocale.id: 'Akses root terputus. File game tidak berubah. Periksa HOK ACE di pengelola root. Ketuk Mulai.'},
    'pair_wireless_instruction': {AceLocale.en: 'Enable Wireless debugging. Tap Pair. Enter the pairing code in the patcher notification.', AceLocale.id: 'Aktifkan Debugging nirkabel. Ketuk Sambungkan. Masukkan kode penyambungan di notifikasi patcher.'},
    'pair': {AceLocale.en: 'Pair', AceLocale.id: 'Sambungkan'},
    'pair_allow_notifications': {AceLocale.en: 'Allow notifications. The patcher uses a notification for the pairing code. Then, tap Pair again.', AceLocale.id: 'Izinkan notifikasi. Patcher memakai notifikasi untuk menerima kode penyambungan. Ketuk Sambungkan lagi.'},
    'pair_notifications_off': {AceLocale.en: 'Notifications for HOK ACE are off. Enable them in Android Settings. The patcher uses a notification for the pairing code.', AceLocale.id: 'Notifikasi HOK ACE nonaktif. Aktifkan notifikasi HOK ACE di Setelan Android. Patcher memakai notifikasi untuk menerima kode penyambungan.'},
    'open_wireless_debugging': {AceLocale.en: 'In Settings, open Developer options. Then, open Wireless debugging.', AceLocale.id: 'Di Setelan, buka Opsi pengembang. Buka Debugging nirkabel.'},
    'pairing_channel': {AceLocale.en: 'Wireless debugging pairing', AceLocale.id: 'Penyambungan debugging nirkabel'},
    'pairing_notification_title': {AceLocale.en: 'Pair HOK ACE with wireless debugging', AceLocale.id: 'Sambungkan HOK ACE dengan debugging nirkabel'},
    'pairing_notification_text': {AceLocale.en: 'In Wireless debugging, tap Pair device with pairing code. Then, enter the six-digit code here.', AceLocale.id: 'Di Debugging nirkabel, ketuk Sambungkan perangkat dengan kode penyambungan. Lalu ketik kode enam digit di sini.'},
    'pairing_code': {AceLocale.en: 'Pairing code', AceLocale.id: 'Kode penyambungan'},
    'enter_pairing_code': {AceLocale.en: 'Enter pairing code', AceLocale.id: 'Masukkan kode penyambungan'},
    'pairing_in_progress': {AceLocale.en: 'Pairing…', AceLocale.id: 'Menyambungkan…'},
    'pairing_checking_code': {AceLocale.en: 'Checking the code with wireless debugging.', AceLocale.id: 'Memeriksa kode dengan debugging nirkabel.'},
    'pairing_done': {AceLocale.en: 'Paired with wireless debugging', AceLocale.id: 'Tersambung dengan debugging nirkabel'},
    'pairing_done_text': {AceLocale.en: 'Return to the patcher. Then, tap Start.', AceLocale.id: 'Kembali ke patcher dan ketuk Mulai.'},
    'pairing_not_six_digits': {AceLocale.en: 'The code must have six digits. Enter the code from Wireless debugging.', AceLocale.id: 'Itu bukan kode enam digit. Ketik kode yang ditampilkan Debugging nirkabel.'},
    'pairing_wrong_code': {AceLocale.en: 'The code is incorrect. Check the code in Wireless debugging. Then, enter the code again.', AceLocale.id: 'Kode tidak cocok. Periksa kode di Debugging nirkabel. Masukkan kembali kode.'},
    'pairing_screen_not_found': {AceLocale.en: 'The patcher could not find the pairing screen. Keep Pair device with pairing code open. Then, enter the code again.', AceLocale.id: 'Patcher tidak menemukan layar penyambungan. Biarkan layar Sambungkan perangkat dengan kode penyambungan tetap terbuka. Masukkan kembali kode.'},
    'pairing_did_not_finish': {AceLocale.en: 'Pairing did not finish. Keep Pair device with pairing code open. Then, enter the code again.', AceLocale.id: 'Penyambungan belum selesai. Biarkan layar Sambungkan perangkat dengan kode penyambungan tetap terbuka. Masukkan kembali kode.'},
    'forget_wireless_pairing': {AceLocale.en: 'Forget pairing', AceLocale.id: 'Lupakan penyambungan'},
    '02_working': {AceLocale.en: '02  /  IN PROGRESS', AceLocale.id: '02  /  SEDANG BERJALAN'},
    '02_done': {AceLocale.en: '02  /  DONE', AceLocale.id: '02  /  SELESAI'},
    '02_needs_attention': {AceLocale.en: '02  /  NEEDS ATTENTION', AceLocale.id: '02  /  PERLU PERHATIAN'},
    'game_wont_open': {AceLocale.en: 'Game does not open?', AceLocale.id: 'Game tidak bisa dibuka?'},
    'keep_the_game_closed_use_recovery_first': {AceLocale.en: 'Keep the game closed. Use recovery first.', AceLocale.id: 'Jangan buka game. Pulihkan terlebih dahulu.'},
    'show_recovery_options': {AceLocale.en: 'Show recovery options', AceLocale.id: 'Tampilkan pilihan pemulihan'},
    'hide_recovery_options': {AceLocale.en: 'Hide recovery options', AceLocale.id: 'Sembunyikan pilihan pemulihan'},
    'more_recovery_tools': {AceLocale.en: 'More recovery tools', AceLocale.id: 'Alat pemulihan lainnya'},
    'technical_tools': {AceLocale.en: 'Technical tools', AceLocale.id: 'Alat teknis'},
    'for_testing_or_support': {AceLocale.en: 'For testing or support', AceLocale.id: 'Untuk pengujian atau bantuan'},
    'community_patcher_hok_ace': {AceLocale.en: 'COMMUNITY PATCHER  /  HOK ACE', AceLocale.id: 'PATCHER KOMUNITAS  /  HOK ACE'},
    'keep_the_game_closed_any_unfinished': {AceLocale.en: 'Keep the game closed. Complete recovery before you open the game.', AceLocale.id: 'Jangan buka game. Semua perubahan yang belum selesai harus dipulihkan sebelum game dibuka.'},
    'access_was_not_allowed_tap_start_to_try': {AceLocale.en: 'Access was not allowed. Tap Start to try again.', AceLocale.id: 'Akses tidak diizinkan. Ketuk Mulai untuk mencoba lagi.'},
    'the_game_is_not_installed_install_it': {AceLocale.en: 'The game is not installed. Install it before preparing files.', AceLocale.id: 'Game belum terpasang. Pasang game sebelum menyiapkan file.'},
    'cannot_open_shizuku_or_google_play': {AceLocale.en: 'The patcher cannot open Shizuku or Google Play. Install Shizuku from play.google.com. Start Shizuku. Then, return to the patcher.', AceLocale.id: 'Patcher tidak bisa membuka Shizuku atau Google Play. Pasang Shizuku dari play.google.com. Jalankan Shizuku. Kembali ke patcher.'},
    'more_than_one_unfinished_run_was_found': {AceLocale.en: 'More than one unfinished run was found. Choose the correct run in recovery options.', AceLocale.id: 'Ada lebih dari satu proses yang belum selesai. Pilih proses yang sesuai di pilihan pemulihan.'},
    'saved_progress_cannot_be_read_keep_the': {AceLocale.en: 'The patcher cannot read the saved progress. Keep the game closed. Send the log.', AceLocale.id: 'Patcher tidak bisa membaca progres tersimpan. Jangan buka game. Kirim log.'},
    'work_could_not_start_check_provider': {AceLocale.en: 'The patcher could not start. Check {provider}. Then, tap Start again.', AceLocale.id: 'Patcher tidak bisa memulai proses. Periksa {provider}. Ketuk Mulai lagi.'},
    'work_was_interrupted_tap_start_to_check': {AceLocale.en: 'Work was interrupted. Tap Start to check and restore unfinished work.', AceLocale.id: 'Proses terhenti. Ketuk Mulai untuk memeriksa dan memulihkan proses yang belum selesai.'},
    'update_shizuku_before_starting': {AceLocale.en: 'Update Shizuku before starting.', AceLocale.id: 'Perbarui Shizuku sebelum memulai.'},
    'working_on_your_game': {AceLocale.en: 'Working on your game', AceLocale.id: 'Sedang memproses game'},
    'checking_and_preparing_files': {AceLocale.en: 'Checking and preparing files…', AceLocale.id: 'Memeriksa dan menyiapkan file…'},
    'please_wait': {AceLocale.en: 'Please wait', AceLocale.id: 'Mohon tunggu'},
    'checking_game_files': {AceLocale.en: 'Checking game files', AceLocale.id: 'Memeriksa file game'},
    'please_wait_we_are_checking_the_saved': {AceLocale.en: 'The patcher is checking the saved game app and recovery files.', AceLocale.id: 'Mohon tunggu. Aplikasi game tersimpan dan file pemulihan sedang diperiksa.'},
    'recovery_needs_attention': {AceLocale.en: 'Recovery needs attention', AceLocale.id: 'Pemulihan perlu ditangani'},
    'keep_the_game_closed_save_a_log_for_help': {AceLocale.en: 'Keep the game closed. Send the log.', AceLocale.id: 'Jangan buka game. Kirim log.'},
    'start_shizuku': {AceLocale.en: 'Start Shizuku', AceLocale.id: 'Jalankan Shizuku'},
    'shizuku_must_be_running_start_it_then': {AceLocale.en: 'Start Shizuku. Then, return to the patcher. The patcher continues automatically.', AceLocale.id: 'Jalankan Shizuku. Kembali ke patcher. Patcher akan melanjutkan proses secara otomatis.'},
    'open_shizuku': {AceLocale.en: 'Open Shizuku', AceLocale.id: 'Buka Shizuku'},
    'install_shizuku': {AceLocale.en: 'Install Shizuku', AceLocale.id: 'Pasang Shizuku'},
    'shizuku_is_required_install_it_from': {AceLocale.en: 'Install Shizuku from Google Play. Start Shizuku. Then, return to the patcher.', AceLocale.id: 'Pasang Shizuku dari Google Play. Jalankan Shizuku. Kembali ke patcher.'},
    'get_shizuku': {AceLocale.en: 'Get Shizuku', AceLocale.id: 'Unduh Shizuku'},
    'translation_added': {AceLocale.en: 'Translation added', AceLocale.id: 'Terjemahan diterapkan'},
    'start_another_patch': {AceLocale.en: 'Start another patch', AceLocale.id: 'Mulai patch lagi'},
    'notification_permission_reason': {AceLocale.en: 'Allow notifications to see progress and get a notification when the patcher stops.', AceLocale.id: 'Izinkan notifikasi untuk melihat kemajuan patch dan tahu saat patch selesai.'},
    'patch_results_channel': {AceLocale.en: 'Patch results', AceLocale.id: 'Hasil patch'},
    'work_stopped_notification': {AceLocale.en: 'Tap to see what happened and what to do next.', AceLocale.id: 'Ketuk untuk melihat apa yang terjadi dan langkah berikutnya.'},
    'work_stopped': {AceLocale.en: 'Work stopped', AceLocale.id: 'Proses terhenti'},
    'open_recovery_options': {AceLocale.en: 'Open recovery options', AceLocale.id: 'Buka pilihan pemulihan'},
    'try_again': {AceLocale.en: 'Try again', AceLocale.id: 'Coba lagi'},
    'finish_your_game_safely': {AceLocale.en: 'Finish your game safely', AceLocale.id: 'Selesaikan dengan aman'},
    'we_will_check_unfinished_work_and': {AceLocale.en: 'The patcher checks for unfinished work. It completes recovery before it starts a new patch.', AceLocale.id: 'Proses yang belum selesai akan diperiksa dan dipulihkan sebelum memasang patch.'},
    'continue': {AceLocale.en: 'Continue', AceLocale.id: 'Lanjutkan'},
    'ready_when_you_are': {AceLocale.en: 'Ready when you are', AceLocale.id: 'Siap dimulai'},
    'shizuku_is_running_but_the_patchers': {AceLocale.en: 'Shizuku is running, but the patcher helper did not start.\n\n1. Keep the game closed.\n2. Open Shizuku.\n3. Stop Shizuku.\n4. Start Shizuku again.\n5. Return to the patcher.\n6. Tap Try again.\n\nIf the problem continues, send the log.', AceLocale.id: 'Shizuku berjalan, tetapi layanan pendukung patcher tidak berjalan.\n\n1. Jangan buka game.\n2. Buka Shizuku.\n3. Hentikan Shizuku.\n4. Jalankan Shizuku lagi.\n5. Kembali ke patcher.\n6. Ketuk Coba lagi.\n\nJika masalah berlanjut, kirim log.'},
    'open_shizuku_start_it_and_allow_hok_ace': {AceLocale.en: '1. Keep the game closed.\n2. Open Shizuku.\n3. Start Shizuku.\n4. Allow access for HOK ACE.\n5. Return to the patcher.\n6. Tap Try again.', AceLocale.id: '1. Jangan buka game.\n2. Buka Shizuku.\n3. Jalankan Shizuku.\n4. Izinkan akses untuk HOK ACE.\n5. Kembali ke patcher.\n6. Ketuk Coba lagi.'},
    'the_game_is_also_installed_in_another': {AceLocale.en: 'The game is also installed in another Android profile, such as Dual App or a work profile.\n\n1. Keep the game closed.\n2. Remove the game from that profile.\n3. Tap Try again.', AceLocale.id: 'Game juga terpasang di profil Android lain, seperti Aplikasi Ganda (Dual App) atau profil kerja.\n\n1. Jangan buka game.\n2. Hapus game dari profil tersebut.\n3. Ketuk Coba lagi.'},
    'this_phone_has_another_android_profile': {AceLocale.en: 'The patcher could not check another Android profile for the game.\n\n1. Keep the game closed.\n2. Remove the game from Dual App.\n3. Tap Try again.\n\nIf the problem continues, send the log.', AceLocale.id: 'Patcher tidak bisa memeriksa apakah game terpasang di profil Android lain.\n\n1. Jangan buka game.\n2. Hapus game dari Aplikasi Ganda.\n3. Ketuk Coba lagi.\n\nJika masalah berlanjut, kirim log.'},
    'the_installed_game_app_is_not_the_saved': {AceLocale.en: 'The installed game app is different from the saved app. Keep the game closed.\n\n• If you did not start a patch, tap Try again.\n• If you started a patch, check the recovery options below. You can also send the log.', AceLocale.id: 'Aplikasi game yang terpasang berbeda dari salinan yang tersimpan. Jangan buka game.\n\n• Jika Anda belum mulai memasang terjemahan, ketuk Coba lagi.\n• Jika Anda sudah mulai memasang terjemahan, periksa pilihan pemulihan di bawah. Anda juga dapat mengirim log.'},
    'phone_refused_step_check_recovery': {AceLocale.en: 'The phone refused a step, although {provider} is working. Keep the game closed. Check recovery options below, or send the log.', AceLocale.id: 'Ponsel menolak satu langkah, meskipun {provider} berjalan. Jangan buka game. Periksa pilihan pemulihan di bawah atau kirim log.'},
    'phone_refused_step_try_again': {AceLocale.en: 'The phone refused a step, although {provider} is working. Keep the game closed. Tap Try again, or send the log.', AceLocale.id: 'Ponsel menolak satu langkah, meskipun {provider} berjalan. Jangan buka game. Ketuk Coba lagi atau kirim log.'},
    'work_stopped_keep_the_game_closed_try_again': {AceLocale.en: 'Work stopped. Keep the game closed. Tap Try again, or send the log.', AceLocale.id: 'Proses terhenti. Jangan buka game. Ketuk Coba lagi atau kirim log.'},
    'the_phone_blocked_installation_unlock_it': {AceLocale.en: 'The phone blocked installation. Unlock the phone. Accept the installation request. For details, open Technical tools.', AceLocale.id: 'Ponsel memblokir pemasangan. Buka kunci ponsel. Setujui permintaan pemasangan. Untuk melihat rinciannya, buka Alat teknis.'},
    'work_stopped_keep_the_game_closed_check': {AceLocale.en: 'Work stopped. Keep the game closed. Check recovery options below, or send the log.', AceLocale.id: 'Proses terhenti. Jangan buka game. Periksa pilihan pemulihan di bawah atau kirim log.'},
    'the_phone_did_not_report_how_much_more': {AceLocale.en: 'The phone did not report how much free space is necessary. Keep the saved recovery files. Make more space available elsewhere on the phone. Then, try again.', AceLocale.id: 'Ponsel tidak menampilkan jumlah ruang kosong yang diperlukan. Simpan file pemulihan. Kosongkan lebih banyak ruang di ponsel. Ketuk Coba lagi.'},
    'choose_prepared_game_files': {AceLocale.en: 'Choose prepared game files', AceLocale.id: 'Pilih file game yang sudah disiapkan'},
    'choose_game_files_for_first_setup': {AceLocale.en: 'Choose game files for first setup', AceLocale.id: 'Pilih file game untuk penyiapan awal'},
    'cancel': {AceLocale.en: 'Cancel', AceLocale.id: 'Batal'},
    'i_accept_deletion_of_the_games_local': {AceLocale.en: 'I accept deletion of the game\'s local data', AceLocale.id: 'Saya menyetujui penghapusan data lokal game'},
    'i_will_use_scan_to_login': {AceLocale.en: 'I will use Scan to login', AceLocale.id: 'Saya akan menggunakan Scan to login'},
    'first_setup_deletes_local_game_data': {AceLocale.en: 'First setup deletes local game data', AceLocale.id: 'Penyiapan awal menghapus data lokal game'},
    'delete_data_and_set_up': {AceLocale.en: 'Delete data and set up', AceLocale.id: 'Hapus data dan siapkan'},
    'recover_or_finish_game_setup': {AceLocale.en: 'Recover or finish game setup', AceLocale.id: 'Pulihkan atau selesaikan penyiapan game'},
    'recover_game_installation': {AceLocale.en: 'Recover game installation', AceLocale.id: 'Pulihkan pemasangan game'},
    'recover': {AceLocale.en: 'Recover', AceLocale.id: 'Pulihkan'},
    'check_the_installed_app_and_restore_the': {AceLocale.en: '1. Check the installed game app.\n2. If the normal APK is absent, restore it from the verified copy.\n\nRecovery does not delete the game again. Recovery cannot restore deleted local game data.', AceLocale.id: '1. Periksa aplikasi game yang terpasang.\n2. Jika APK normal tidak ada, pulihkan dari salinan yang sudah diperiksa.\n\nPemulihan tidak menghapus game lagi. Pemulihan tidak bisa mengembalikan data lokal yang sudah dihapus.'},
    'every_fresh_game_update_finished_and_i': {AceLocale.en: 'Every fresh game update finished, and I closed the game', AceLocale.id: 'Semua pembaruan game yang baru diunduh sudah selesai dan game sudah saya tutup'},
    'finish_game_setup': {AceLocale.en: 'Finish game setup', AceLocale.id: 'Selesaikan penyiapan game'},
    'open_game': {AceLocale.en: 'Open game', AceLocale.id: 'Buka game'},
    'the_game_cannot_be_opened_use_recovery': {AceLocale.en: 'The game cannot be opened. Use recovery.', AceLocale.id: 'Game tidak bisa dibuka. Gunakan pemulihan.'},
    'confirm_updates': {AceLocale.en: 'Confirm updates', AceLocale.id: 'Konfirmasi pembaruan'},
    'start_patch': {AceLocale.en: 'Start patch', AceLocale.id: 'Mulai patch'},
    'recover_interrupted_patch': {AceLocale.en: 'Recover interrupted patch', AceLocale.id: 'Pulihkan patch yang terhenti'},
    'choose_emergency_normal_apk': {AceLocale.en: 'Choose emergency normal APK', AceLocale.id: 'Pilih APK normal untuk pemulihan darurat'},
    'restore_normal_game_apk': {AceLocale.en: 'Restore normal game APK', AceLocale.id: 'Pulihkan APK game normal'},
    'open_installer': {AceLocale.en: 'Open installer', AceLocale.id: 'Buka pemasang'},
    'authorize_shizuku': {AceLocale.en: 'Authorize Shizuku', AceLocale.id: 'Izinkan Shizuku'},
    'check_python_and_codecs': {AceLocale.en: 'Check engine and codecs', AceLocale.id: 'Periksa mesin patch dan codec'},
    'prepare_game_files_no_installation': {AceLocale.en: 'Prepare game files (no installation)', AceLocale.id: 'Siapkan file game (tanpa pemasangan)'},
    'first_setup_tool': {AceLocale.en: 'First setup (deletes local game data)', AceLocale.id: 'Penyiapan awal (menghapus data lokal game)'},
    'patch_after_the_game_update_finishes': {AceLocale.en: 'Patch after the game update finishes', AceLocale.id: 'Pasang patch setelah pembaruan game selesai'},
    'check_shell_and_game_apk_path': {AceLocale.en: 'Check shell and game APK path', AceLocale.id: 'Periksa shell dan lokasi APK game'},
    'copy_and_verify_installed_apk_about_2_gb': {AceLocale.en: 'Copy and verify installed APK (about 2 GB)', AceLocale.id: 'Salin dan periksa APK terpasang (sekitar 2 GB)'},
    'round_trip_disposable_fixture': {AceLocale.en: 'Round-trip disposable fixture', AceLocale.id: 'Uji baca/tulis data uji sementara'},
    'force_stop_game': {AceLocale.en: 'Force-stop game', AceLocale.id: 'Paksa berhenti game'},
    'verify_retained_normal_recovery_apk': {AceLocale.en: 'Verify retained normal recovery APK', AceLocale.id: 'Periksa APK pemulihan normal tersimpan'},
    'emergency_normal_apk_installer': {AceLocale.en: 'Emergency normal APK installer', AceLocale.id: 'Pemasang APK normal darurat'},
    'verify_installed_normal_apk_with': {AceLocale.en: 'Verify installed normal APK with foreground worker', AceLocale.id: 'Periksa APK normal terpasang dengan proses latar depan'},
    'read_worker_result': {AceLocale.en: 'Read worker result', AceLocale.id: 'Baca hasil proses'},
    'export_diagnostic_logs': {AceLocale.en: 'Export diagnostic logs', AceLocale.id: 'Ekspor log diagnostik'},
    'prepare_game_files_first': {AceLocale.en: 'Prepare game files first', AceLocale.id: 'Siapkan file game terlebih dahulu'},
    'no_pending_game_setup': {AceLocale.en: 'No pending game setup', AceLocale.id: 'Tidak ada penyiapan game yang tertunda'},
    'no_interrupted_patch_to_recover': {AceLocale.en: 'No interrupted patch to recover', AceLocale.id: 'Tidak ada patch terhenti yang perlu dipulihkan'},
    'preparing_verified_recovery_material': {AceLocale.en: 'Preparing verified recovery material', AceLocale.id: 'Menyiapkan file pemulihan terverifikasi'},
    'checking_the_installed_normal_game_app': {AceLocale.en: 'Checking the installed normal game app', AceLocale.id: 'Memeriksa aplikasi game normal yang terpasang'},
    'game_patch_progress': {AceLocale.en: 'Game patch progress', AceLocale.id: 'Progres patch game'},
    'cancel_preparation': {AceLocale.en: 'Cancel preparation', AceLocale.id: 'Batalkan persiapan'},
    'stop_after_safe_installation': {AceLocale.en: 'Stop after safe installation', AceLocale.id: 'Hentikan setelah pemasangan aman'},
    'cancel_and_recover': {AceLocale.en: 'Cancel and recover', AceLocale.id: 'Batalkan dan pulihkan'},
    'checking_other_android_profiles_for_the': {AceLocale.en: 'Checking other Android profiles for the game', AceLocale.id: 'Memeriksa game di profil Android lain'},
    'error_details': {AceLocale.en: 'Error details', AceLocale.id: 'Rincian galat'},
    'copy_error_details': {AceLocale.en: 'Copy error details', AceLocale.id: 'Salin rincian galat'},
    'error_details_copied': {AceLocale.en: 'Error details copied', AceLocale.id: 'Rincian galat disalin'},
    'the_game_is_installed_but_hidden_or': {AceLocale.en: 'The game is hidden or disabled in the main profile.\n\n1. If the game is hidden, make the game visible.\n2. If the game is disabled, enable the game.\n3. Open the game.\n4. Close the game.\n5. Tap Try again.', AceLocale.id: 'Game tersembunyi atau nonaktif di profil utama.\n\n1. Jika game tersembunyi, tampilkan game.\n2. Jika game nonaktif, aktifkan game.\n3. Buka game.\n4. Tutup game.\n5. Ketuk Coba lagi.'},
    'the_game_is_installed_only_in_dual_app': {AceLocale.en: 'The game is installed only in Dual App.\n\n1. Install the game in the main profile.\n2. Open the game.\n3. Wait for all downloads to finish.\n4. Close the game.\n5. Tap Try again.', AceLocale.id: 'Game hanya terpasang di Aplikasi Ganda.\n\n1. Pasang game di profil utama.\n2. Buka game.\n3. Tunggu sampai semua unduhan selesai.\n4. Tutup game.\n5. Ketuk Coba lagi.'},
    'the_game_is_not_installed_in_this_phones': {AceLocale.en: 'The game is missing from the main profile.\n\n1. Install the game in the main profile.\n2. Open the game.\n3. Wait for all downloads to finish.\n4. Close the game.\n5. Tap Try again.', AceLocale.id: 'Game belum terpasang di profil utama.\n\n1. Pasang game di profil utama.\n2. Buka game.\n3. Tunggu sampai semua unduhan selesai.\n4. Tutup game.\n5. Ketuk Coba lagi.'},
    'storage_shortage': {AceLocale.en: 'This step needs {need} GB of free space. The phone has {free} GB free.\n\n1. Keep the saved recovery files.\n2. Make at least {more} GB more available.\n3. Tap Try again.', AceLocale.id: 'Langkah ini memerlukan {need} GB ruang kosong. Ponsel memiliki {free} GB ruang kosong.\n\n1. Simpan file pemulihan.\n2. Kosongkan setidaknya {more} GB lagi.\n3. Ketuk Coba lagi.'},
    'storage_enough': {AceLocale.en: 'The phone has sufficient space for this step. The required space is {need} GB (rounded up).\n\n1. Keep the saved recovery files.\n2. Tap Try again.', AceLocale.id: 'Ruang kosong cukup untuk langkah ini. Langkah ini memerlukan {need} GB (dibulatkan ke atas).\n\n1. Simpan file pemulihan.\n2. Ketuk Coba lagi.'},
    'progress_fallback': {AceLocale.en: 'Working on game files. See the log below for details.', AceLocale.id: 'Sedang memproses file game. Lihat rincian di log di bawah.'},
    'completed_counts': {AceLocale.en: 'Patch complete. Normal game app verified.\nText tables applied: {text_tables}\nImages applied: {applied_textures}\nText tables skipped: {skipped_tables}\nImages skipped: {skipped_textures}', AceLocale.id: 'Patch selesai. Aplikasi game normal terverifikasi.\nTabel teks diterapkan: {text_tables}\nGambar diterapkan: {applied_textures}\nTabel teks dilewati: {skipped_tables}\nGambar dilewati: {skipped_textures}'},
    'completed_counts_root': {AceLocale.en: 'Patch complete. The game app was not replaced.\nText tables applied: {text_tables}\nImages applied: {applied_textures}\nText tables skipped: {skipped_tables}\nImages skipped: {skipped_textures}', AceLocale.id: 'Patch selesai. Aplikasi game tidak diganti.\nTabel teks diterapkan: {text_tables}\nGambar diterapkan: {applied_textures}\nTabel teks dilewati: {skipped_tables}\nGambar dilewati: {skipped_textures}'},
    'completed_no_counts': {AceLocale.en: 'Patch complete. Normal game app verified; result counts are unavailable.', AceLocale.id: 'Pemasangan selesai. Patcher memverifikasi aplikasi game normal. Jumlah hasil tidak tersedia.'},
    'completed_no_counts_root': {AceLocale.en: 'Patch complete. The game app was not replaced; result counts are unavailable.', AceLocale.id: 'Pemasangan selesai. Aplikasi game yang terpasang tetap sama. Jumlah hasil tidak tersedia.'},
    'first_setup_consent': {AceLocale.en: 'First setup deletes local game data, downloads, and the saved login on this phone.\n\nAfter the patcher reinstalls the game, do these steps.\n1. Download all game updates again.\n2. Confirm in the patcher that the downloads are complete.\n\nThe patcher installs the translation after you confirm.\n\nDirect WeChat or QQ login stops working. When you log in, use Scan to login.\n\nFirst setup has not passed all phone tests.', AceLocale.id: 'Penyiapan awal menghapus data game, unduhan, dan informasi login yang tersimpan di ponsel ini.\n\nSetelah patcher memasang ulang game, lakukan langkah berikut.\n1. Unduh ulang semua pembaruan game.\n2. Konfirmasikan di patcher bahwa unduhan sudah selesai.\n\nPatcher memasang terjemahan setelah Anda mengonfirmasi bahwa unduhan sudah selesai.\n\nLogin langsung melalui WeChat atau QQ tidak akan berfungsi. Saat masuk ke game, gunakan Scan to login.\n\nPenyiapan awal belum lulus semua pengujian ponsel.'},
    'setup_update': {AceLocale.en: '1. Open the game.\n2. Wait for all downloads to finish.\n3. Close the game.\n4. Confirm in the patcher.\n\nThe patcher prepares the files and continues automatically.', AceLocale.id: '1. Buka game.\n2. Tunggu sampai semua unduhan selesai.\n3. Tutup game.\n4. Konfirmasikan di patcher bahwa unduhan sudah selesai.\n\nPatcher menyiapkan file dan melanjutkan pemasangan secara otomatis.'},
    'restore_apk_only': {AceLocale.en: 'The installer restores only the APK for version {version}. The installer keeps the game data.\n\nBefore you open the game, recover any unfinished changes to the package files. Opening the installer does not verify the restoration.', AceLocale.id: 'Pemasang hanya memulihkan APK versi {version}. Data game tetap ada.\n\nSebelum membuka game, pulihkan perubahan file paket yang belum selesai. Membuka pemasang tidak memastikan pemulihan berhasil.'},
    'progress_step': {AceLocale.en: 'Step {n} of {total} · {step}', AceLocale.id: 'Langkah {n} dari {total} · {step}'},
    'step_device': {AceLocale.en: 'Connect phone', AceLocale.id: 'Hubungkan ponsel'},
    'step_apk': {AceLocale.en: 'Prepare game APK', AceLocale.id: 'Siapkan APK game'},
    'step_access': {AceLocale.en: 'Unlock data access', AceLocale.id: 'Buka akses data'},
    'step_pull': {AceLocale.en: 'Read language data', AceLocale.id: 'Baca data bahasa'},
    'step_translate': {AceLocale.en: 'Build translation', AceLocale.id: 'Buat terjemahan'},
    'step_install': {AceLocale.en: 'Install translation', AceLocale.id: 'Pasang terjemahan'},
    'step_restore': {AceLocale.en: 'Restore game', AceLocale.id: 'Pulihkan game'},
    'android_step_check_game': {AceLocale.en: 'Check game', AceLocale.id: 'Periksa game'},
    'android_step_prepare_files': {AceLocale.en: 'Prepare files', AceLocale.id: 'Siapkan file'},
    'android_step_unlock_access': {AceLocale.en: 'Unlock access', AceLocale.id: 'Buka akses'},
    'android_step_write': {AceLocale.en: 'Write translation', AceLocale.id: 'Tulis terjemahan'},
    'android_step_restore_game_app': {AceLocale.en: 'Restore game app', AceLocale.id: 'Pulihkan aplikasi game'},
    'android_step_build_original': {AceLocale.en: 'Rebuild original files', AceLocale.id: 'Bangun ulang file asli'},
    'android_step_write_original': {AceLocale.en: 'Write original files', AceLocale.id: 'Tulis file asli'},
    'device_label': {AceLocale.en: 'DEVICE', AceLocale.id: 'PERANGKAT'},
    'device_not_connected': {AceLocale.en: 'Not connected', AceLocale.id: 'Belum terhubung'},
    'before_you_start': {AceLocale.en: 'Before you start', AceLocale.id: 'Sebelum mulai'},
    'before_you_start_tips': {AceLocale.en: '1. Enable USB debugging on the phone.\n2. Connect the USB cable.\n3. Tap Allow on the phone.\n4. Open the game.\n5. Wait for the downloads to finish and the login screen to appear.\n6. Close the game.\n\nIf Google Play Protect stops installation, do these steps.\n1. Tap More details.\n2. Tap Install anyway.', AceLocale.id: '1. Aktifkan Debugging USB di ponsel.\n2. Sambungkan kabel USB.\n3. Ketuk Izinkan di ponsel.\n4. Buka game.\n5. Tunggu sampai unduhan selesai dan layar login muncul.\n6. Tutup game.\n\nJika Google Play Protect memblokir pemasangan, lakukan langkah berikut.\n1. Ketuk Detail lainnya.\n2. Ketuk Tetap instal.'},
    'working_folder_label': {AceLocale.en: 'WORKING FOLDER  ·  temporary game data, about 8 GB', AceLocale.id: 'FOLDER KERJA  ·  data game sementara, sekitar 8 GB'},
    'change_folder': {AceLocale.en: 'Change…', AceLocale.id: 'Ubah…'},
    'choose_folder_title': {AceLocale.en: 'Choose a folder for the temporary game data', AceLocale.id: 'Pilih folder untuk data game sementara'},
    'drive_not_available': {AceLocale.en: 'Drive not available', AceLocale.id: 'Drive tidak tersedia'},
    'drive_free': {AceLocale.en: '{free} GB free on this drive', AceLocale.id: '{free} GB kosong di drive ini'},
    'ready_connect_phone': {AceLocale.en: 'Wait for all in-game downloads to finish. Close the game. Connect the phone. Click Start. Keep the game closed until the patcher stops.', AceLocale.id: 'Tunggu sampai semua unduhan dalam game selesai. Tutup game. Sambungkan ponsel. Klik Mulai. Jangan buka game sampai patcher selesai.'},
    'run_again': {AceLocale.en: 'Run again', AceLocale.id: 'Jalankan lagi'},
    'already_untranslated': {AceLocale.en: 'The game files were already untranslated.', AceLocale.id: 'File game memang belum diterjemahkan.'},
    'reads_chinese_again': {AceLocale.en: 'The game reads in Chinese again.', AceLocale.id: 'Game kembali berbahasa Tionghoa.'},
    'failed_status': {AceLocale.en: 'Read the error below. Correct the problem. Then, click Try again. If you need help, send the log.', AceLocale.id: 'Baca pesan kesalahan di bawah. Atasi masalahnya. Klik Coba lagi. Jika perlu bantuan, kirim log.'},
    'result_open_game': {AceLocale.en: '1. Open the game on the phone.\n2. Use Scan to login. Direct WeChat or QQ login does not work.\n\nIf you have one phone, do these steps.\n1. Take a screenshot of the QR code.\n2. Open WeChat in split screen.\n3. Scan the QR code from the gallery.', AceLocale.id: '1. Buka game di ponsel.\n2. Gunakan Scan to login. Login langsung melalui WeChat atau QQ tidak berfungsi.\n\nJika Anda hanya memiliki satu ponsel, lakukan langkah berikut.\n1. Ambil tangkapan layar kode QR.\n2. Buka WeChat dalam mode layar terbagi.\n3. Pindai kode QR dari galeri.'},
    'unexpected_error': {AceLocale.en: 'An unexpected error occurred. See the log in this window.', AceLocale.id: 'Terjadi galat tak terduga. Lihat log di jendela ini.'},
    'close_while_busy_title': {AceLocale.en: 'Patch in progress', AceLocale.id: 'Patch sedang berjalan'},
    'close_while_busy': {AceLocale.en: 'If you close this window now, the game can stop working. Run the patcher again to recover the game.\n\nClose the window?', AceLocale.id: 'Menutup sekarang dapat membuat game tidak bisa dibuka sampai patcher dijalankan lagi.\n\nTetap tutup?'},
    'reinstall_required_title': {AceLocale.en: 'Reinstall required', AceLocale.id: 'Perlu pasang ulang'},
    'reinstall_required': {AceLocale.en: 'The installed game app uses the official Tencent signature. The patcher must reinstall the game with the patcher signature.\n\nReinstallation deletes local game data. The game downloads approximately 1.7 GB again.\n\nAfter reinstallation, use Scan to login. Direct WeChat or QQ login stops working.', AceLocale.id: 'Aplikasi game yang terpasang memakai tanda tangan resmi Tencent. Patcher harus memasang ulang game dengan tanda tangan patcher.\n\nPemasangan ulang menghapus data game lokal. Game akan mengunduh ulang sekitar 1,7 GB data.\n\nLogin langsung melalui WeChat atau QQ tidak akan berfungsi. Setelah pemasangan ulang, gunakan Scan to login.'},
    'download_game_data_title': {AceLocale.en: 'Download game data', AceLocale.id: 'Unduh data game'},
    'download_game_data': {AceLocale.en: '1. Open the game on the phone.\n2. Accept the policies.\n3. Wait for the download to finish and the login screen to appear.\n4. Close the game.\n5. Click Downloads finished.', AceLocale.id: '1. Buka game di ponsel.\n2. Setujui kebijakan game.\n3. Tunggu sampai unduhan selesai dan layar login muncul.\n4. Tutup game.\n5. Klik Unduhan selesai.'},
    'retry_install_title': {AceLocale.en: 'Retry install?', AceLocale.id: 'Coba pasang lagi?'},
    'retry_install': {AceLocale.en: 'The patcher could not install the normal APK. Try again?', AceLocale.id: 'Pemasangan APK game normal gagal. Coba lagi?'},
    'ok': {AceLocale.en: 'OK', AceLocale.id: 'OK'},
    'the_game_update_is_stuck': {AceLocale.en: 'The game update is stuck', AceLocale.id: 'Pembaruan game macet'},
    'the_game_could_not_update_translated': {AceLocale.en: 'The game could not update the files that this patcher translated.\n\nTap Re-download damaged files. The patcher deletes only these files. The game downloads them again.', AceLocale.id: 'Game tidak bisa memperbarui file yang diterjemahkan patcher ini.\n\nKetuk Unduh ulang file rusak. Patcher hanya menghapus file tersebut. Game akan mengunduh ulang file itu.'},
    'some_game_files_are_still_translated': {AceLocale.en: 'Some game files are still translated', AceLocale.id: 'Beberapa file game masih diterjemahkan'},
    'a_game_update_kept_part_of_translation': {AceLocale.en: 'The game update kept some translated files. The patcher cannot restore these files.\n\nTap Re-download damaged files. The patcher deletes only these files. The game downloads them again.', AceLocale.id: 'Pembaruan game menyisakan beberapa file terjemahan. Patcher tidak bisa memulihkan file tersebut.\n\nKetuk Unduh ulang file rusak. Patcher hanya menghapus file tersebut. Game akan mengunduh ulang file itu.'},
    'the_patcher_cannot_restore_untranslated': {AceLocale.en: 'The patcher cannot restore the original game files. For details, open Technical tools.\n\n1. In Android Settings, clear the game data.\n2. Open the game.\n3. Wait for the downloads to finish and the login screen to appear.\n4. Close the game.\n5. Tap Start.', AceLocale.id: 'Patcher tidak bisa memulihkan file game asli. Untuk melihat rinciannya, buka Alat teknis.\n\n1. Hapus data game di Setelan Android.\n2. Buka game.\n3. Tunggu sampai unduhan selesai dan layar login muncul.\n4. Tutup game.\n5. Ketuk Mulai.'},
    'redownload_damaged_files': {AceLocale.en: 'Re-download damaged files', AceLocale.id: 'Unduh ulang file rusak'},
    'finish_the_game_update': {AceLocale.en: 'Finish the game update', AceLocale.id: 'Selesaikan pembaruan game'},
    'open_the_game_finish_update_then_start': {AceLocale.en: 'Open the game. Wait for the update to finish and the login screen to appear. Close the game. Then, tap Start to apply the translation.', AceLocale.id: 'Buka game. Tunggu sampai pembaruan selesai dan layar login muncul. Tutup game. Ketuk Mulai untuk memasang terjemahan.'},
    'i_closed_the_game': {AceLocale.en: 'I closed the game', AceLocale.id: 'Saya sudah menutup game'},
    'delete_and_redownload': {AceLocale.en: 'Delete and re-download', AceLocale.id: 'Hapus dan unduh ulang'},
    'damaged_files_deleted': {AceLocale.en: 'Damaged files deleted', AceLocale.id: 'File rusak dihapus'},
    'redownload_verified': {AceLocale.en: 'Damaged files deleted. Normal game app verified.', AceLocale.id: 'File rusak dihapus. Aplikasi game normal terverifikasi.'},
    'redownload_verified_root': {AceLocale.en: 'Damaged files deleted. The game app was not replaced.', AceLocale.id: 'File rusak dihapus. Aplikasi game tidak diganti.'},
    'redownload_files_deleted': {AceLocale.en: 'Package files deleted: {count}', AceLocale.id: 'File paket dihapus: {count}'},
    'redownload_next_step': {AceLocale.en: 'Open the game. Wait for the update to finish and the login screen to appear. Close the game. Then, tap Start.', AceLocale.id: 'Buka game. Tunggu sampai pembaruan selesai dan layar login muncul. Tutup game. Ketuk Mulai.'},
    'redownload_review_title': {AceLocale.en: 'Review Re-download', AceLocale.id: 'Tinjau unduh ulang'},
    'redownload_review_scope': {AceLocale.en: 'Files: {files} ({size})\nGame packages: {packages}', AceLocale.id: 'File: {files} ({size})\nPaket game: {packages}'},
    'redownload_review_consequences': {AceLocale.en: 'When you tap Delete and re-download, the patcher deletes the listed package files. It also resets the game update records. The patcher keeps the other game data.\n\nIf the files change before deletion, review the files again.\n\nAfter deletion, do these steps.\n1. Open the game.\n2. Wait for the downloads to finish and the login screen to appear.\n3. Close the game.\n4. Return to the patcher.\n5. Tap Downloads finished.', AceLocale.id: 'Saat Anda mengetuk Hapus dan unduh ulang, patcher menghapus file paket dalam daftar. Patcher juga mereset catatan pembaruan. Data game lain tetap ada.\n\nJika file berubah sebelum dihapus, periksa kembali daftar file.\n\nSetelah patcher menghapus file, lakukan langkah berikut.\n1. Buka game.\n2. Tunggu sampai unduhan selesai dan layar login muncul.\n3. Tutup game.\n4. Kembali ke patcher.\n5. Ketuk Unduhan selesai.'},
    'not_now': {AceLocale.en: 'Not now', AceLocale.id: 'Nanti saja'},
    'redownload_repeat_review': {AceLocale.en: 'The game downloaded these files again. The update still stops on these files. The patcher deletes the same files again only if you approve.', AceLocale.id: 'Game sudah mengunduh ulang file ini. Pembaruan masih terhenti pada file tersebut. Patcher hanya menghapus ulang file ini jika Anda setuju.'},
    'redownload_download_title': {AceLocale.en: 'Let the game download the files', AceLocale.id: 'Biarkan game mengunduh file'},
    'redownload_download_body': {AceLocale.en: 'The patcher deleted the damaged files.\n\n1. Open the game.\n2. Wait for the downloads to finish and the login screen to appear.\n3. Close the game.\n4. Tap Downloads finished.', AceLocale.id: 'Patcher telah menghapus file rusak.\n\n1. Buka game.\n2. Tunggu sampai unduhan selesai dan layar login muncul.\n3. Tutup game.\n4. Ketuk Unduhan selesai.'},
    'downloads_finished': {AceLocale.en: 'Downloads finished', AceLocale.id: 'Unduhan selesai'},
    'not_yet': {AceLocale.en: 'Not yet', AceLocale.id: 'Belum'},
    'redownload_plan_changed': {AceLocale.en: 'The files changed after your review. The patcher did not delete the files. Review the files again.', AceLocale.id: 'File berubah setelah Anda memeriksa daftar. Patcher tidak menghapus file. Periksa kembali daftar file.'},
    'android_step_find_damaged': {AceLocale.en: 'Find damaged files', AceLocale.id: 'Cari file rusak'},
    'android_step_delete_damaged': {AceLocale.en: 'Delete damaged files', AceLocale.id: 'Hapus file rusak'},
    'redownloading_damaged_game_files': {AceLocale.en: 'Re-downloading damaged game files', AceLocale.id: 'Mengunduh ulang file game yang rusak'},
    'finding_package_files_update_could_not_change': {AceLocale.en: 'Finding the package files the game update could not change', AceLocale.id: 'Mencari file paket yang tidak bisa diubah pembaruan game'},
    'drive_free_not_enough': {AceLocale.en: 'This drive has only {free} GB of free space. Choose a folder on a different drive.', AceLocale.id: '{free} GB kosong di drive ini: tidak cukup. Pilih folder di drive lain.'},
    'device_connected': {AceLocale.en: '{name}  ·  Android {release}', AceLocale.id: '{name}  ·  Android {release}'},
    'device_one_phone_only': {AceLocale.en: 'More than one phone or emulator is connected. Disconnect all devices except the one you want to use.', AceLocale.id: 'Lebih dari satu ponsel atau emulator terhubung. Sisakan satu saja.'},
    'device_allow_usb_debugging': {AceLocale.en: 'When the phone shows Allow USB debugging, tap Allow.', AceLocale.id: 'Di ponsel, ketuk \'Izinkan\' pada permintaan \'Izinkan debugging USB\'.'},
    'device_connect_usb': {AceLocale.en: 'Connect the phone with a USB cable. In Settings, open Developer options. Enable USB debugging.', AceLocale.id: 'Sambungkan ponsel dengan kabel USB. Di Setelan, buka Opsi pengembang. Aktifkan Debugging USB.'},
    'applied_counts': {AceLocale.en: 'Text tables applied: {text_tables}\nImages applied: {applied_textures}\nText tables skipped: {skipped_tables}\nImages skipped: {skipped_textures}', AceLocale.id: 'Tabel teks diterapkan: {text_tables}\nGambar diterapkan: {applied_textures}\nTabel teks dilewati: {skipped_tables}\nGambar dilewati: {skipped_textures}'},
    'clear_game_data': {AceLocale.en: '1. In Settings, go to Apps > the game > Storage.\n2. Tap Clear data.\n3. Open the game.\n4. Wait for the downloads to finish and the login screen to appear.\n5. Close the game.\n6. Run the patcher again.', AceLocale.id: '1. Di Setelan, buka Aplikasi > game > Penyimpanan.\n2. Ketuk Hapus data.\n3. Buka game.\n4. Tunggu sampai unduhan selesai dan layar login muncul.\n5. Tutup game.\n6. Jalankan patcher lagi.'},
    'use_other_patcher': {AceLocale.en: 'If you last used the Android patcher on this phone, use the Android patcher again.', AceLocale.id: 'Jika patcher Android yang terakhir mem-patch ponsel ini, gunakan patcher itu untuk mem-patch-nya.'},
    'error_work_dir_unusable': {AceLocale.en: 'The working folder cannot be used:\n{path}\n{error}\n\nChoose another folder.', AceLocale.id: 'Folder kerja tidak dapat digunakan:\n{path}\n{error}\n\nPilih folder lain.'},
    'error_work_dir_full': {AceLocale.en: 'The working folder needs at least 8 GB of free space. Only {free} GB is free at {path}. Choose a folder on a different drive.', AceLocale.id: 'Ruang disk di folder kerja tidak cukup ({path}). Diperlukan minimal 8 GB kosong (saat ini {free} GB). Pilih folder di drive lain.'},
    'error_adb_failed': {AceLocale.en: 'adb command failed: adb {command}\n{output}', AceLocale.id: 'Perintah adb gagal: adb {command}\n{output}'},
    'error_read_failed': {AceLocale.en: 'Could not read data from the phone:\n{output}', AceLocale.id: 'Tidak dapat membaca data dari ponsel:\n{output}'},
    'error_play_protect_blocked': {AceLocale.en: 'Google Play Protect blocked installation. Try again. On the phone, tap More details. Then, tap Install anyway.', AceLocale.id: 'Google Play Protect memblokir pemasangan. Coba lagi. Di ponsel, ketuk Detail lainnya. Ketuk Tetap instal.'},
    'error_install_failed': {AceLocale.en: 'APK install failed:\n{output}', AceLocale.id: 'Pemasangan APK gagal:\n{output}'},
    'error_game_not_installed': {AceLocale.en: 'HOK ACE (王者万象棋) is not installed on this phone. Install the game first.', AceLocale.id: 'HOK ACE (王者万象棋) belum terpasang di ponsel ini. Pasang game terlebih dahulu.'},
    'error_split_apks': {AceLocale.en: 'This game build is installed as split APKs, which the patcher does not support yet.', AceLocale.id: 'Build game ini terpasang sebagai split APK, yang belum didukung patcher.'},
    'error_official_nothing_to_remove': {AceLocale.en: 'The game on this phone is the official build, which this patcher never translated, so there is nothing to remove.', AceLocale.id: 'Game di ponsel ini adalah build resmi, yang tidak pernah diterjemahkan patcher ini, jadi tidak ada yang perlu dihapus.'},
    'error_cancelled': {AceLocale.en: 'Canceled by the user.', AceLocale.id: 'Dibatalkan oleh pengguna.'},
    'error_game_data_missing': {AceLocale.en: 'The game data is missing.\n\n1. Open the game.\n2. Wait for the download to finish and the login screen to appear.\n3. Close the game.\n4. Run the patcher again.', AceLocale.id: 'Data game belum diunduh.\n\n1. Buka game.\n2. Tunggu sampai unduhan selesai dan layar login muncul.\n3. Tutup game.\n4. Jalankan patcher lagi.'},
    'error_delta_damaged': {AceLocale.en: 'The patcher\'s record of the untranslated game files is damaged ({error}).', AceLocale.id: 'Catatan patcher tentang file game yang belum diterjemahkan rusak ({error}).'},
    'error_cannot_rebuild': {AceLocale.en: 'This phone is already translated, and the patcher cannot rebuild its untranslated game files.', AceLocale.id: 'Ponsel ini sudah diterjemahkan, dan patcher tidak dapat membangun ulang file game yang belum diterjemahkan.'},
    'error_files_changed': {AceLocale.en: 'A game update or repair changed the game files. The patcher cannot rebuild the original files.', AceLocale.id: 'File game berubah sejak patch terakhir (pembaruan atau perbaikan game), sehingga patcher tidak dapat membangun ulang file yang belum diterjemahkan.'},
    'error_uncovered_files': {AceLocale.en: 'Some translated game files are not covered by the patcher\'s record.', AceLocale.id: 'Sebagian file game yang diterjemahkan tidak tercakup dalam catatan patcher.'},
    'error_update_kept_translation': {AceLocale.en: 'The game update kept part of the translation. The patcher cannot rebuild the original files.', AceLocale.id: 'Pembaruan game menyisakan sebagian terjemahan. Patcher tidak bisa membangun ulang file game asli.'},
    'error_translated_elsewhere': {AceLocale.en: 'An older version or a different patcher installed the translation. This patcher needs the original files to switch languages or update the translation.', AceLocale.id: 'Patcher lain atau versi lama memasang terjemahan. Patcher ini memerlukan file game asli untuk mengganti bahasa atau memperbarui terjemahan.'},
    'error_no_record_to_remove': {AceLocale.en: 'This patcher has no record of a translation on this phone, so there is nothing to remove.', AceLocale.id: 'Patcher ini tidak punya catatan terjemahan di ponsel ini, jadi tidak ada yang perlu dihapus.'},
    'root_guide_root': {AceLocale.en: '1. Root this phone with a root manager, such as KernelSU, Magisk or APatch.', AceLocale.id: '1. Root ponsel ini dengan pengelola root, seperti KernelSU, Magisk, atau APatch.'},
    'root_guide_allow': {AceLocale.en: '2. In KernelSU, allow root access for HOK ACE in Superuser. Close HOK ACE Language Patcher. Open the patcher again. Magisk and APatch ask for permission when you tap Start.', AceLocale.id: '2. Di KernelSU, izinkan akses root untuk HOK ACE di Superuser. Tutup patcher. Buka patcher lagi. Magisk dan APatch meminta izin saat Anda mengetuk Mulai.'},
    'root_guide_start': {AceLocale.en: '3. Return to the patcher. Tap Start. The patcher changes the game files. It keeps the installed game app.', AceLocale.id: '3. Kembali ke patcher. Ketuk Mulai. Patcher mengubah file game. Aplikasi game yang terpasang tetap sama.'},
    'root_guide_hiding': {AceLocale.en: '4. The patcher does not hide root access from the game.', AceLocale.id: '4. Patcher tidak menyembunyikan akses root dari game.'},
    'root_no_access': {AceLocale.en: 'HOK ACE Language Patcher does not have root access. Allow root access in your root manager. Close the patcher. Open the patcher again. Then, tap Start.', AceLocale.id: 'HOK ACE Language Patcher tidak memiliki akses root.\n\n1. Izinkan akses root di pengelola root.\n2. Tutup patcher.\n3. Buka patcher lagi.\n4. Ketuk Mulai.'},
    'root_not_root': {AceLocale.en: 'HOK ACE Language Patcher did not get root access. Check HOK ACE in your root manager. Then, tap Start again.', AceLocale.id: 'HOK ACE Language Patcher tidak memperoleh akses root. Periksa HOK ACE di pengelola root. Ketuk Mulai lagi.'},
    'root_access_build_installed': {AceLocale.en: 'The phone has the temporary access APK. Use the previous shell provider to restore the normal APK. Then, try again.', AceLocale.id: 'Ponsel memakai APK akses sementara. Gunakan metode koneksi sebelumnya untuk memulihkan APK normal. Coba lagi.'},
    'recover_with_other_provider': {AceLocale.en: 'The previous run used a different shell provider. Select that shell provider for recovery.', AceLocale.id: 'Proses yang terhenti ini dimulai dengan penyedia shell lain. Pilih penyedia itu untuk memulihkannya.'},
    'root_disconnected_check_recovery': {AceLocale.en: 'Root access stopped. Keep the game closed. Check HOK ACE in your root manager. Then, check the recovery options below.', AceLocale.id: 'Akses root terputus. Jangan buka game. Periksa HOK ACE di pengelola root. Periksa pilihan pemulihan di bawah.'},
    'root_disconnected_try_again': {AceLocale.en: 'Root access stopped. Keep the game closed. Check HOK ACE in your root manager. Then, tap Try again.', AceLocale.id: 'Akses root terputus. Jangan buka game. Periksa HOK ACE di pengelola root. Ketuk Coba lagi.'},
    'progress_root_skips_access': {AceLocale.en: 'Skipped Unlock access: Root reads the game files directly, with no access app', AceLocale.id: 'Buka akses dilewati: Root membaca file game secara langsung, tanpa aplikasi akses'},
    'progress_root_skips_restore': {AceLocale.en: 'Skipped Restore game app: Root never replaced the game app', AceLocale.id: 'Pulihkan aplikasi game dilewati: Root tidak pernah mengganti aplikasi game'},
    'progress_root_check_copy': {AceLocale.en: 'Checking the saved copy of the game app', AceLocale.id: 'Memeriksa salinan tersimpan aplikasi game'},
    'progress_root_reuse_copy': {AceLocale.en: 'Reusing the verified saved copy of the game app', AceLocale.id: 'Memakai ulang salinan tersimpan aplikasi game yang sudah diverifikasi'},
    'progress_root_check_installed': {AceLocale.en: 'Checking the installed game app', AceLocale.id: 'Memeriksa aplikasi game yang terpasang'},
    'progress_root_recovered': {AceLocale.en: 'Game app verified; interrupted session recovered', AceLocale.id: 'Patcher memverifikasi aplikasi game dan memulihkan sesi yang terhenti.'},
    'progress_check_originals': {AceLocale.en: 'Checking the original game files', AceLocale.id: 'Memeriksa file game asli'},
    'progress_restore_originals': {AceLocale.en: 'Restoring the original game files', AceLocale.id: 'Memulihkan file game asli'},
    'remove_confirmation_root': {AceLocale.en: 'The patcher restores the original game files. The game shows Chinese text again. The patcher keeps the game data and the installed game app. No download is necessary.', AceLocale.id: 'Patcher memulihkan file game asli. Teks game kembali berbahasa Tionghoa. Patcher tidak menghapus data game atau mengganti aplikasi game. Anda tidak perlu mengunduh ulang.'},
    'error_run_state': {AceLocale.en: 'The patcher cannot read or save recovery information. Keep the working folder. Send the log. {detail}', AceLocale.id: 'Patcher tidak bisa membaca atau menyimpan informasi pemulihan. Simpan folder kerja. Kirim log. {detail}'},
    'error_run_busy': {AceLocale.en: 'Another patcher is using the phone or working folder. Close the other patcher safely. Then, try again. {detail}', AceLocale.id: 'Patcher lain sedang memakai ponsel atau folder kerja. Tutup patcher tersebut dengan aman. Coba lagi. {detail}'},
    'error_run_missing': {AceLocale.en: 'Reconnect the drive that contains the saved working folder. Then, try again. {detail}', AceLocale.id: 'Sambungkan kembali drive yang berisi folder kerja tersimpan. Coba lagi. {detail}'},
    'abort_saved_work': {AceLocale.en: 'Abort saved work', AceLocale.id: 'Batalkan proses tersimpan'},
    'abort_saved_work_question': {AceLocale.en: 'Abort the missing saved work?', AceLocale.id: 'Batalkan proses tersimpan yang hilang?'},
    'abort_saved_work_confirmation': {AceLocale.en: 'This removes the saved record for the missing working folder. The patcher will unlock. If the phone still has an unfinished patch, reconnect the original folder instead.', AceLocale.id: 'Tindakan ini menghapus catatan untuk folder kerja yang hilang. Patcher akan terbuka kembali. Jika ponsel masih memiliki patch yang belum selesai, sambungkan kembali folder aslinya.'},
    'error_run_ambiguous': {AceLocale.en: 'More than one saved action needs recovery. Keep all working folders. Send the log. {detail}', AceLocale.id: 'Lebih dari satu proses tersimpan memerlukan pemulihan. Simpan semua folder kerja. Kirim log. {detail}'},
    'error_run_target': {AceLocale.en: 'Reconnect the same phone and owner profile used for this action. {detail}', AceLocale.id: 'Sambungkan kembali ponsel dan profil pemilik yang dipakai untuk tindakan ini. {detail}'},
    'error_run_pending': {AceLocale.en: 'Finish recovery before you change the settings or start a new patch. Keep this working folder ({detail}).', AceLocale.id: 'Tindakan yang belum selesai harus dipulihkan sebelum mengubah pengaturan atau memulai lagi. Simpan folder kerja ini: {detail}'},
    'error_run_retry': {AceLocale.en: 'Automatic retry stopped. Correct the problem. Then, select Retry for this action. {detail}', AceLocale.id: 'Percobaan ulang otomatis berhenti. Atasi penyebabnya. Pilih Coba lagi untuk proses ini. {detail}'},
    'error_apk_identity': {AceLocale.en: 'The patcher could not verify the game app. Keep the working folder. Reconnect the same phone. {detail}', AceLocale.id: 'Aplikasi game tidak dapat diverifikasi. Simpan folder kerja dan sambungkan kembali ponsel yang sama. {detail}'},
    'error_normal_recovery': {AceLocale.en: 'The patcher could not verify the normal APK. The translation is incomplete. Keep this recovery APK. Reconnect the phone. {detail}', AceLocale.id: 'Patcher tidak bisa memverifikasi APK normal. Terjemahan belum selesai. Simpan APK pemulihan ini. Sambungkan kembali ponsel. {detail}'},
    'error_setup_consent': {AceLocale.en: 'The original game is still installed. Setup recovery will not delete it again. A new first setup needs fresh approval.', AceLocale.id: 'Game asli masih terpasang. Pemulihan penyiapan tidak akan menghapusnya lagi. Penyiapan awal baru memerlukan persetujuan baru.'},
    'error_setup_update': {AceLocale.en: 'The phone has the normal APK. Open the game. Wait for all downloads to finish. Close the game before you continue.', AceLocale.id: 'APK normal sudah terpasang. Buka game. Tunggu sampai semua unduhan selesai. Tutup game sebelum melanjutkan.'},
    'error_setup_space': {AceLocale.en: 'In this folder ({path}), make space for one saved APK plus 64 MB. Then, retry setup recovery.', AceLocale.id: 'Di folder {path}, kosongkan ruang untuk satu APK tersimpan ditambah 64 MB. Coba ulang pemulihan penyiapan.'},
    'stopping_safely': {AceLocale.en: 'Stopping safely', AceLocale.id: 'Menghentikan dengan aman'},
    'saving_stop_request': {AceLocale.en: 'Saving Stop request…', AceLocale.id: 'Menyimpan permintaan berhenti…'},
    'closing_safely': {AceLocale.en: 'Closing safely', AceLocale.id: 'Menutup dengan aman'},
    'close_continuation_note': {AceLocale.en: 'Finishing safe cleanup. Reopen the patcher and choose the saved work action.', AceLocale.id: 'Menyelesaikan pemulihan aman. Buka kembali patcher dan pilih tindakan untuk proses tersimpan.'},
    'continuing_saved_work': {AceLocale.en: 'Continuing saved work', AceLocale.id: 'Melanjutkan proses tersimpan'},
    'waiting_for_you': {AceLocale.en: 'Waiting for you', AceLocale.id: 'Menunggu Anda'},
    'stopped_safely_note': {AceLocale.en: 'Stopped safely. Start when you want to patch again.', AceLocale.id: 'Berhenti dengan aman. Mulai saat Anda ingin memasang terjemahan lagi.'},
    'progress_bytes': {AceLocale.en: '{done} of {total}', AceLocale.id: '{done} dari {total}'},
    'connect_saved_phone': {AceLocale.en: 'Reconnect the same phone. Allow USB debugging.', AceLocale.id: 'Hubungkan kembali ponsel yang sama dan izinkan debugging USB.'},
    'control_save_failed': {AceLocale.en: 'The patcher could not save the request. Keep this window open. Send the log.', AceLocale.id: 'Permintaan tidak dapat disimpan. Biarkan jendela ini terbuka dan kirim log.'},
    'waiting_operation_boundary': {AceLocale.en: 'Waiting for the current operation, then restoring the game safely.', AceLocale.id: 'Patcher menunggu proses saat ini selesai. Patcher akan memulihkan game dengan aman.'},
    'error_close_preserved': {AceLocale.en: 'Work saved. Reopen the patcher to continue.', AceLocale.id: 'Proses tersimpan. Buka kembali patcher untuk melanjutkan.'},
    'progress_items': {AceLocale.en: '{done} of {total} APK files prepared', AceLocale.id: '{done} dari {total} file APK disiapkan'},
    'progress_bytes_read': {AceLocale.en: '{done} received', AceLocale.id: '{done} diterima'},
    'progress_bytes_rate': {AceLocale.en: '{done} received · {rate} MiB/s', AceLocale.id: '{done} diterima · {rate} MiB/s'},
    'normal_install_progress': {AceLocale.en: 'Restoring the game app. Allow installation on the phone if asked.', AceLocale.id: 'Memulihkan aplikasi game. Izinkan pemasangan di ponsel jika diminta.'},
    'access_install_progress': {AceLocale.en: 'Installing temporary access. Allow installation on the phone if asked.', AceLocale.id: 'Memasang akses sementara. Izinkan pemasangan di ponsel jika diminta.'},
    'stop_not_saved': {AceLocale.en: 'The patcher could not save the stop request. The patcher will stop safely now.\n\nKeep the game closed. If the patcher continues when you open it again, tap Stop safely.', AceLocale.id: 'Patcher tidak bisa menyimpan permintaan untuk berhenti. Patcher akan berhenti dengan aman.\n\nJangan buka game. Jika proses berlanjut saat Anda membuka kembali patcher, ketuk Hentikan dengan aman.'},
    'retrying_saved_action': {AceLocale.en: 'Trying the saved action once more.', AceLocale.id: 'Mencoba tindakan tersimpan sekali lagi.'},
    'restoring_your_game': {AceLocale.en: 'Restoring your game', AceLocale.id: 'Memulihkan game Anda'},
    'continue_saved_work': {AceLocale.en: 'Continue saved work', AceLocale.id: 'Lanjutkan proses tersimpan'},
    'finish_stopping_safely': {AceLocale.en: 'Finish stopping safely', AceLocale.id: 'Selesaikan penghentian dengan aman'},
    'restore_game_app': {AceLocale.en: 'Restore the game app', AceLocale.id: 'Pulihkan aplikasi game'},
    'check_saved_work': {AceLocale.en: 'Check saved work', AceLocale.id: 'Periksa proses tersimpan'},
    'attention_saved_action': {AceLocale.en: 'Saved work is incomplete. Keep the game closed. Use the button below to complete the saved work safely.', AceLocale.id: 'Proses yang tersimpan belum selesai. Jangan buka game. Gunakan tombol di bawah untuk menyelesaikan proses dengan aman.'},
    'attention_stop_saved': {AceLocale.en: 'The patcher saved the stop request. Game recovery is incomplete. Keep the game closed. Use the button below to complete recovery. The saved action stays stopped.', AceLocale.id: 'Patcher sudah menyimpan permintaan untuk berhenti. Pemulihan game belum selesai. Jangan buka game. Gunakan tombol di bawah untuk menyelesaikan pemulihan. Proses yang dihentikan tidak akan berlanjut.'},
    'attention_restore_normal': {AceLocale.en: 'The patcher has not verified the normal APK. Keep the game closed. Reconnect the same phone. Then, click Restore the game app.', AceLocale.id: 'Patcher belum memverifikasi APK normal. Jangan buka game. Sambungkan kembali ponsel yang sama. Klik Pulihkan aplikasi game.'},
    'attention_check_saved_work': {AceLocale.en: 'The patcher cannot continue the saved work automatically. Keep the game closed. Keep the working folder. Click Check saved work or send the log.', AceLocale.id: 'Patcher tidak bisa melanjutkan proses tersimpan secara otomatis. Jangan buka game. Simpan folder kerja. Klik Periksa proses tersimpan. Jika perlu bantuan, kirim log.'},
    'choices_locked': {AceLocale.en: 'Locked while saved work is unfinished. Finish it, or stop it safely, to change these choices.', AceLocale.id: 'Terkunci selama proses tersimpan belum selesai. Selesaikan, atau hentikan dengan aman, untuk mengubah pilihan ini.'},
    'waiting_downloads_detail': {AceLocale.en: 'Wait for the game downloads to finish. Close the game. Then, click Downloads finished.', AceLocale.id: 'Tunggu sampai unduhan game selesai. Tutup game. Klik Unduhan selesai.'},
    'waiting_setup_consent': {AceLocale.en: 'Answer the first setup question. Nothing is deleted until you approve.', AceLocale.id: 'Jawab pertanyaan penyiapan awal. Tidak ada yang dihapus sebelum Anda menyetujui.'},
    'nothing_left_to_recover': {AceLocale.en: 'Nothing is left to recover. Tap Start when you want to patch.', AceLocale.id: 'Tidak ada lagi yang perlu dipulihkan. Ketuk Mulai saat Anda ingin memasang terjemahan.'},
    'nothing_left_to_recover_click': {AceLocale.en: 'Nothing is left to recover. Click Start when you want to patch.', AceLocale.id: 'Tidak ada lagi yang perlu dipulihkan. Klik Mulai saat Anda ingin memasang terjemahan.'},
    'ready_before_start': {AceLocale.en: '1. Wait for all in-game downloads to finish and the login screen to appear.\n2. Close the game.\n3. Tap Start patching.\n\nKeep the game closed until the patcher stops.\n\nThe patcher changes the game files and temporarily replaces the game app. The installation has not passed all phone tests.', AceLocale.id: '1. Tunggu sampai semua unduhan dalam game selesai dan layar login muncul.\n2. Tutup game.\n3. Ketuk Mulai terjemahkan.\n\nJangan buka game sampai patcher selesai.\n\nPatcher mengubah file game dan mengganti aplikasi game untuk sementara. Pemasangan terjemahan belum lulus semua pengujian ponsel.'},
    'ready_before_start_root': {AceLocale.en: '1. Wait for all in-game downloads to finish and the login screen to appear.\n2. Close the game.\n3. Tap Start patching.\n\nKeep the game closed until the patcher stops.\n\nThe patcher uses root access to change the game files. It keeps the installed game app. The installation has not passed all phone tests.', AceLocale.id: '1. Tunggu sampai semua unduhan dalam game selesai dan layar login muncul.\n2. Tutup game.\n3. Ketuk Mulai terjemahkan.\n\nJangan buka game sampai patcher selesai.\n\nPatcher memakai akses root untuk mengubah file game. Aplikasi game yang terpasang tetap sama. Pemasangan terjemahan belum lulus semua pengujian ponsel.'},
    'pc_game_folder_invalid': {AceLocale.en: 'The folder {path} does not contain the PC edition. Select the folder that contains WXQ.exe.', AceLocale.id: '{path} bukan folder game PC. Pilih folder yang berisi WXQ.exe.'},
    'pc_close_game': {AceLocale.en: 'Close the game and its launcher ({processes}). If the launcher is in the system tray, select Exit in its tray menu. If you cannot see it, open Task Manager, select it, and click End task. Then, try again.', AceLocale.id: 'Tutup game dan launcher ({processes}). Jika launcher ada di baki sistem, pilih Keluar di menu ikonnya. Jika tidak terlihat, buka Task Manager, pilih aplikasinya, lalu klik End task. Coba lagi.'},
    'pc_file_in_use': {AceLocale.en: 'Another program was using a file. Close the game. Close the launcher. Then, try again.\n\nFile: {file}', AceLocale.id: 'Program lain tadi memakai sebuah file. Tutup game. Tutup launcher. Coba lagi.\n\nFile: {file}'},
    'pc_file_in_use_by': {AceLocale.en: 'These apps are using a game file: {programs}\n\nClose them. If you cannot see an app, open Task Manager, select it, and click End task. Then, try again.\n\nFile: {file}', AceLocale.id: 'Aplikasi ini sedang memakai file game: {programs}\n\nTutup aplikasi tersebut. Jika tidak terlihat, buka Task Manager, pilih aplikasinya, lalu klik End task. Coba lagi.\n\nFile: {file}'},
    'pc_file_refused': {AceLocale.en: 'Windows does not let the patcher change a game file. The patcher could not find an app that is using it.\n\n1. Close the patcher. Right-click it, and select Run as administrator. Then, try again.\n2. If this continues, allow the patcher in your antivirus or in Windows Security > Ransomware protection.\n\nFile: {file}', AceLocale.id: 'Windows tidak mengizinkan patcher mengubah file game. Patcher tidak menemukan aplikasi yang memakainya.\n\n1. Tutup patcher. Klik kanan patcher, lalu pilih Run as administrator. Coba lagi.\n2. Jika masih gagal, izinkan patcher di antivirus atau di Windows Security > Ransomware protection.\n\nFile: {file}'},
    'pc_engine_failed': {AceLocale.en: 'The translation could not be written: {detail}', AceLocale.id: 'Terjemahan tidak dapat ditulis: {detail}'},
    'pc_job_exited': {AceLocale.en: 'The PC patching process stopped unexpectedly (code {code}).', AceLocale.id: 'Proses patch PC berhenti tiba-tiba (kode {code}).'},
    'pc_no_receipt': {AceLocale.en: 'The patcher has no saved originals for these game files.', AceLocale.id: 'Tidak ada file asli tersimpan untuk dikembalikan ke file game ini.'},
    'pc_receipts_mismatch': {AceLocale.en: 'The game files do not match the saved originals. The patcher cannot switch languages safely.', AceLocale.id: 'File game tidak lagi cocok dengan file asli yang disimpan patcher ini, jadi bahasa tidak dapat diganti dengan aman.'},
    'pc_foreign_install': {AceLocale.en: 'Another patcher installed the translation. This patcher has no saved originals for it.', AceLocale.id: 'Game ini diterjemahkan oleh patcher lain, dan patcher ini tidak punya file asli tersimpan untuknya.'},
    'pc_repair_advice': {AceLocale.en: 'Select Repair in the game launcher to restore the original files. Then, install the translation again.', AceLocale.id: 'Pilih Perbaiki di launcher game untuk memulihkan file asli. Pasang kembali terjemahan.'},
    'pc_catalog_missing': {AceLocale.en: 'The translation files for {language} are missing from this patcher. Download the patcher again.', AceLocale.id: 'File terjemahan untuk {language} tidak ada di patcher ini. Unduh ulang patcher.'},
    'pc_disk_full': {AceLocale.en: 'The drive for {folder} does not have enough free space.\n\nInstallation needs at least 4 GB free when both folders share a drive. If they are on different drives, keep 5 GB free for the working folder and 2 GB for the game.\n\nMake more space available on the drive. Then, try again.', AceLocale.id: 'Drive untuk {folder} tidak memiliki cukup ruang kosong.\n\nPemasangan memerlukan minimal 4 GB kosong jika kedua folder berada di drive yang sama. Jika berbeda drive, sediakan minimal 5 GB di drive folder kerja dan 2 GB di drive game.\n\nKosongkan lebih banyak ruang di drive. Coba lagi.'},
    'target_eyebrow': {AceLocale.en: 'YOUR GAME', AceLocale.id: 'GAME ANDA'},
    'target_title': {AceLocale.en: 'Where is the game?', AceLocale.id: 'Di mana game-nya?'},
    'target_phone': {AceLocale.en: 'Phone over USB', AceLocale.id: 'Ponsel lewat USB'},
    'target_pc': {AceLocale.en: 'PC game on this computer', AceLocale.id: 'Game PC di komputer ini'},
    'target_locked': {AceLocale.en: 'Finish the current operation before you select a different target.', AceLocale.id: 'Selesaikan pekerjaan saat ini sebelum mengganti tempat memasang.'},
    'pc_language_note': {AceLocale.en: 'To switch languages, click Install. The patcher restores the original files before it installs the new translation.', AceLocale.id: 'Untuk mengganti bahasa, klik Pasang. Patcher memulihkan file asli sebelum memasang terjemahan baru.'},
    'pc_before_you_start_tips': {AceLocale.en: '1. Wait for the launcher update to finish.\n2. Close the game.\n3. Close the launcher.\n4. Keep the game and the launcher closed until the patcher stops.\n\nInstallation takes approximately 10 minutes. Keep at least 4 GB free when both folders share a drive. On separate drives, keep 5 GB on the working folder drive and 2 GB on the game drive.', AceLocale.id: '1. Tunggu sampai pembaruan di launcher selesai.\n2. Tutup game.\n3. Tutup launcher.\n4. Jangan buka game atau launcher sampai patcher selesai.\n\nPemasangan memerlukan sekitar 10 menit. Sediakan minimal 4 GB kosong jika kedua folder berada di drive yang sama. Jika berbeda drive, sediakan 5 GB di drive folder kerja dan 2 GB di drive game.'},
    'pc_workspace': {AceLocale.en: 'PC edition', AceLocale.id: 'Edisi PC'},
    'pc_setup': {AceLocale.en: 'Setup', AceLocale.id: 'Pengaturan'},
    'pc_setup_tip': {AceLocale.en: 'Wait for the launcher update to finish.\n\nInstallation takes approximately 10 minutes. Keep at least 4 GB free when both folders share a drive. On separate drives, keep 5 GB on the working folder drive and 2 GB on the game drive.', AceLocale.id: 'Tunggu sampai pembaruan di launcher selesai.\n\nPemasangan memerlukan sekitar 10 menit. Sediakan minimal 4 GB kosong jika kedua folder berada di drive yang sama. Jika berbeda drive, sediakan 5 GB di drive folder kerja dan 2 GB di drive game.'},
    'pc_install_translation': {AceLocale.en: 'Install the translation', AceLocale.id: 'Pasang terjemahan'},
    'pc_reapply': {AceLocale.en: 'Reapply translation', AceLocale.id: 'Pasang ulang'},
    'pc_switch': {AceLocale.en: 'Switch language', AceLocale.id: 'Ganti bahasa'},
    'pc_switch_detail': {AceLocale.en: 'The patcher restores the saved game files. Then, it installs {language}.', AceLocale.id: 'Patcher memulihkan file game yang tersimpan. Patcher kemudian memasang {language}.'},
    'pc_update_available': {AceLocale.en: 'Translation update available', AceLocale.id: 'Pembaruan terjemahan tersedia'},
    'pc_update_translation': {AceLocale.en: 'Update translation', AceLocale.id: 'Perbarui terjemahan'},
    'pc_update_detail': {AceLocale.en: 'Close the game. Close the launcher. Then, install the translation that comes with this patcher.', AceLocale.id: 'Tutup game. Tutup launcher. Pasang terjemahan yang disertakan dengan patcher ini.'},
    'pc_state_installing': {AceLocale.en: 'Installing…', AceLocale.id: 'Memasang…'},
    'pc_state_removing': {AceLocale.en: 'Removing…', AceLocale.id: 'Menghapus…'},
    'pc_state_working': {AceLocale.en: 'Working…', AceLocale.id: 'Sedang bekerja…'},
    'pc_resume': {AceLocale.en: 'Recover and install', AceLocale.id: 'Pulihkan dan pasang'},
    'pc_resume_detail': {AceLocale.en: 'The previous operation did not finish. Restore the original files. Then, try the installation again.', AceLocale.id: 'Proses sebelumnya belum selesai. Pulihkan file asli. Coba pasang kembali.'},
    'pc_game_folder_label': {AceLocale.en: 'GAME FOLDER', AceLocale.id: 'FOLDER GAME'},
    'pc_choose_folder': {AceLocale.en: 'Choose folder', AceLocale.id: 'Pilih folder'},
    'pc_choose_folder_title': {AceLocale.en: 'Choose the folder that holds WXQ.exe', AceLocale.id: 'Pilih folder yang berisi WXQ.exe'},
    'pc_no_game_found': {AceLocale.en: 'No PC game found on this computer.', AceLocale.id: 'Game PC tidak ditemukan di komputer ini.'},
    'pc_status_label': {AceLocale.en: 'TRANSLATION', AceLocale.id: 'TERJEMAHAN'},
    'pc_working_folder_label': {AceLocale.en: 'WORKING FOLDER', AceLocale.id: 'FOLDER KERJA'},
    'pc_state_unknown': {AceLocale.en: 'Not checked yet', AceLocale.id: 'Belum diperiksa'},
    'pc_state_checking': {AceLocale.en: 'Checking…', AceLocale.id: 'Memeriksa…'},
    'pc_state_installed': {AceLocale.en: 'Installed: {language}', AceLocale.id: 'Terpasang: {language}'},
    'pc_state_not_installed': {AceLocale.en: 'Not installed', AceLocale.id: 'Belum terpasang'},
    'pc_state_replaced_by_update': {AceLocale.en: 'Replaced by an update', AceLocale.id: 'Diganti oleh pembaruan'},
    'pc_state_partly_installed': {AceLocale.en: 'Partly installed', AceLocale.id: 'Terpasang sebagian'},
    'pc_state_foreign': {AceLocale.en: 'Translated by another patcher', AceLocale.id: 'Diterjemahkan oleh patcher lain'},
    'pc_heading_installed': {AceLocale.en: 'Translation installed', AceLocale.id: 'Terjemahan terpasang'},
    'pc_heading_replaced': {AceLocale.en: 'An update replaced the translation', AceLocale.id: 'Pembaruan menggantikan terjemahan'},
    'pc_heading_partly': {AceLocale.en: 'The translation is partly installed', AceLocale.id: 'Terjemahan terpasang sebagian'},
    'pc_heading_foreign': {AceLocale.en: 'The game needs a repair first', AceLocale.id: 'Game perlu diperbaiki dulu'},
    'pc_heading_no_game': {AceLocale.en: 'Choose the game folder', AceLocale.id: 'Pilih folder game'},
    'pc_detail_no_game': {AceLocale.en: 'Click Choose folder. Select the folder that contains WXQ.exe.', AceLocale.id: 'Klik Pilih folder dan pilih folder yang berisi WXQ.exe.'},
    'pc_detail_unknown': {AceLocale.en: 'Click Check to see the translation status.', AceLocale.id: 'Klik Periksa untuk melihat apakah terjemahan terpasang.'},
    'pc_detail_not_installed': {AceLocale.en: 'Close the game. Close the launcher. Then, click Install.', AceLocale.id: 'Tutup game. Tutup launcher. Klik Pasang.'},
    'pc_detail_installed': {AceLocale.en: 'Start the game from the launcher. Some game text stays Chinese. After a launcher update, click Check.', AceLocale.id: 'Jalankan game dari launcher. Sebagian teks game tetap berbahasa Tionghoa. Setelah launcher selesai memperbarui game, klik Periksa.'},
    'pc_detail_replaced': {AceLocale.en: 'Close the game. Close the launcher. Then, click Reapply translation.', AceLocale.id: 'Tutup game. Tutup launcher. Klik Pasang ulang.'},
    'pc_detail_partly': {AceLocale.en: 'Select Repair in the game launcher. When the repair is complete, close the launcher. Then, click Check.', AceLocale.id: 'Pilih Repair di launcher game. Setelah perbaikan selesai, tutup launcher. Klik Periksa.'},
    'pc_outcome_success': {AceLocale.en: 'SUCCESS', AceLocale.id: 'SUKSES'},
    'pc_outcome_failed': {AceLocale.en: 'FAILED', AceLocale.id: 'GAGAL'},
    'pc_result_added': {AceLocale.en: 'Start the game from the launcher. Some game text stays Chinese.', AceLocale.id: 'Jalankan game dari launcher-nya. Sebagian teks game tetap berbahasa Tionghoa.'},
    'pc_installing': {AceLocale.en: 'Installing the translation', AceLocale.id: 'Memasang terjemahan'},
    'pc_removing': {AceLocale.en: 'Removing the translation', AceLocale.id: 'Menghapus terjemahan'},
    'pc_checking': {AceLocale.en: 'Checking the game', AceLocale.id: 'Memeriksa game'},
    'pc_busy_note': {AceLocale.en: 'Keep the game and the launcher closed until the operation is complete.\n\nThe patcher cannot stop this operation safely. If the operation stops, run the patcher again to restore the files.', AceLocale.id: 'Jangan buka game atau launcher sampai proses selesai.\n\nPatcher tidak bisa menghentikan proses ini dengan aman. Jika proses terhenti, jalankan patcher lagi untuk memulihkan file.'},
    'pc_elapsed': {AceLocale.en: '{elapsed} elapsed', AceLocale.id: '{elapsed} berlalu'},
    'pc_finished_in': {AceLocale.en: 'Finished in {elapsed}.', AceLocale.id: 'Selesai dalam {elapsed}.'},
    'pc_install': {AceLocale.en: 'Install', AceLocale.id: 'Pasang'},
    'pc_check': {AceLocale.en: 'Check', AceLocale.id: 'Periksa'},
    'pc_remove_confirmation': {AceLocale.en: 'The patcher restores the original game files. The game shows Chinese text again. The patcher keeps the game data. No download is necessary.', AceLocale.id: 'Patcher memulihkan file game asli. Teks game kembali berbahasa Tionghoa. Data game tetap ada. Anda tidak perlu mengunduh ulang.'},
    'pc_failed_status': {AceLocale.en: 'Read the error below. Correct the problem. Then, try again. If you need help, send the log.', AceLocale.id: 'Baca pesan kesalahan di bawah. Atasi masalahnya. Coba lagi. Jika perlu bantuan, kirim log.'},
    'pc_close_wait_title': {AceLocale.en: 'Please wait', AceLocale.id: 'Mohon tunggu'},
    'pc_close_wait': {AceLocale.en: 'The patcher is changing the game files. Wait for the operation to finish. Then, close the window.', AceLocale.id: 'Patcher sedang mengubah file game. Tunggu sampai proses selesai. Tutup jendela.'},
    'community_patcher': {AceLocale.en: 'Community patcher', AceLocale.id: 'Patcher komunitas'},
    'start_patching': {AceLocale.en: 'Start patching', AceLocale.id: 'Mulai terjemahkan'},
    'translation_language': {AceLocale.en: 'Translation language', AceLocale.id: 'Bahasa terjemahan'},
    'connection_method': {AceLocale.en: 'Connection method', AceLocale.id: 'Metode koneksi'},
    'connection_wireless_description': {AceLocale.en: 'Pair over Wi-Fi. You do not need another app.', AceLocale.id: 'Pasangkan lewat Wi-Fi. Tidak perlu aplikasi tambahan.'},
    'connection_shizuku_description': {AceLocale.en: 'Start Shizuku before you use this connection.', AceLocale.id: 'Aplikasi Shizuku harus berjalan.'},
    'connection_root_description': {AceLocale.en: 'This connection requires root access. Patches faster and you can log in directly with WeChat and QQ.', AceLocale.id: 'Perlu akses root. Patching lebih cepat dan Anda bisa login langsung dengan WeChat dan QQ.'},
    'show_connection_guide': {AceLocale.en: 'Show connection guide', AceLocale.id: 'Tampilkan panduan koneksi'},
    'hide_connection_guide': {AceLocale.en: 'Hide connection guide', AceLocale.id: 'Sembunyikan panduan koneksi'},
    'windows_edition': {AceLocale.en: 'Windows edition', AceLocale.id: 'Edisi Windows'},
    'target_android_short': {AceLocale.en: 'Android USB', AceLocale.id: 'Android USB'},
    'target_pc_short': {AceLocale.en: 'PC', AceLocale.id: 'PC'},
    'usb_waiting': {AceLocale.en: 'Waiting for phone', AceLocale.id: 'Menunggu ponsel'},
    'usb_connected': {AceLocale.en: 'USB debugging authorized', AceLocale.id: 'Debugging USB diizinkan'},
    'usb_driver_install': {AceLocale.en: 'Install Universal ADB Driver', AceLocale.id: 'Pasang Driver ADB Universal'},
    'usb_driver_running': {AceLocale.en: 'The patcher is preparing the installer. When the installer opens, follow its instructions.', AceLocale.id: 'Menyiapkan pemasangan driver. Ikuti petunjuk penginstal Windows saat terbuka.'},
    'usb_driver_installed': {AceLocale.en: 'Driver installed. If the patcher cannot find the phone, reconnect the phone.', AceLocale.id: 'Driver terpasang. Jika ponsel masih belum terdeteksi, sambungkan ulang.'},
    'usb_driver_restart': {AceLocale.en: 'Restart Windows to finish installing the driver.', AceLocale.id: 'Mulai ulang Windows untuk menyelesaikan pemasangan driver.'},
    'usb_driver_cancelled': {AceLocale.en: 'Driver installation canceled. You can try again.', AceLocale.id: 'Pemasangan driver dibatalkan. Anda bisa mencoba lagi.'},
    'usb_driver_failed': {AceLocale.en: 'The patcher could not install the driver. Check your internet connection. Then, try again. If the problem continues, send the log.', AceLocale.id: 'Patcher tidak bisa memasang driver. Periksa koneksi internet. Coba lagi. Jika masalah berlanjut, kirim log.'},
    'usb_waiting_hint': {AceLocale.en: 'Connect the phone with a USB cable. Enable USB debugging. Then, tap Allow on the phone.', AceLocale.id: 'Sambungkan ponsel dengan kabel USB. Aktifkan Debugging USB. Ketuk Izinkan di ponsel.'},
    'usb_ready_hint': {AceLocale.en: 'Wait for all in-game downloads to finish. Close the game before you start. Keep the USB cable connected.', AceLocale.id: 'Tunggu sampai semua unduhan dalam game selesai. Tutup game sebelum memulai. Biarkan kabel USB tetap tersambung.'},
    'usb_waiting_heading': {AceLocale.en: 'Connect your phone over USB', AceLocale.id: 'Sambungkan ponsel lewat USB'},
    'usb_ready_heading': {AceLocale.en: 'Ready to patch over USB', AceLocale.id: 'Siap menerjemahkan lewat USB'},
    'usb_running_hint': {AceLocale.en: 'Keep the phone unlocked. Keep the USB cable connected.', AceLocale.id: 'Jaga ponsel tetap terbuka dan kabel USB tetap terpasang.'},
    'status_ready': {AceLocale.en: 'Ready', AceLocale.id: 'Siap'},
    'status_needs_access': {AceLocale.en: 'Needs access', AceLocale.id: 'Perlu akses'},
    'status_working': {AceLocale.en: 'In progress', AceLocale.id: 'Sedang berjalan'},
    'status_done': {AceLocale.en: 'Done', AceLocale.id: 'Selesai'},
    'status_needs_attention': {AceLocale.en: 'Needs attention', AceLocale.id: 'Perlu perhatian'},
    'community_patcher_version': {AceLocale.en: 'COMMUNITY PATCHER · V{version}', AceLocale.id: 'PATCHER KOMUNITAS · V{version}'},
    'pc_foreign_warning_backup': {AceLocale.en: 'Another patcher translated this game and kept its originals. Select Install to restore them first.', AceLocale.id: 'Patcher lain sudah menerjemahkan game ini dan menyimpan file aslinya. Pilih Pasang untuk memulihkannya lebih dulu.'},
    'pc_foreign_warning_overpatch': {AceLocale.en: 'Another patcher translated this game. You can still select Install. Remove translation restores these files; use Repair in the game launcher for original Chinese.', AceLocale.id: 'Patcher lain sudah menerjemahkan game ini. Anda tetap bisa memilih Pasang. Hapus terjemahan mengembalikan file ini; gunakan Perbaiki di launcher game untuk bahasa Mandarin asli.'},
    'pc_foreign_installed_note': {AceLocale.en: 'Installed over files from another patcher. Remove translation restores those files. Use Repair in the game launcher for original Chinese.', AceLocale.id: 'Dipasang di atas file dari patcher lain. Hapus terjemahan mengembalikan file tersebut. Gunakan Perbaiki di launcher game untuk bahasa Mandarin asli.'},
    'pc_foreign_restored_backup_note': {AceLocale.en: 'Restored original files from the previous patcher backup before installing.', AceLocale.id: 'File asli dipulihkan dari cadangan patcher sebelumnya sebelum pemasangan.'},
    'pc_foreign_already_current': {AceLocale.en: 'The existing translation already matches this language pack. No files needed changes.', AceLocale.id: 'Terjemahan yang ada sudah cocok dengan paket bahasa ini. Tidak ada file yang perlu diubah.'},
    'pc_foreign_remove_note': {AceLocale.en: 'Restored the files saved before this patcher ran. Use Repair in the game launcher for original Chinese.', AceLocale.id: 'File sebelum patcher ini dijalankan telah dipulihkan. Gunakan Perbaiki di launcher game untuk bahasa Mandarin asli.'},
    'mobile_foreign_installed_note': {AceLocale.en: 'Installed over files from another patcher. Remove translation restores those files. Clear the game\'s data for original Chinese.', AceLocale.id: 'Dipasang di atas file dari patcher lain. Hapus terjemahan mengembalikan file tersebut. Hapus data game untuk bahasa Mandarin asli.'},
    'mobile_foreign_remove_note': {AceLocale.en: 'Restored the files saved before this patcher ran. Clear the game\'s data for original Chinese.', AceLocale.id: 'File sebelum patcher ini dijalankan telah dipulihkan. Hapus data game untuk bahasa Mandarin asli.'},
    'pc_foreign_warning_redownload': {AceLocale.en: 'Another patcher translated packages {packages} ({size}) with no saved originals. Select Install to delete them and re-download.', AceLocale.id: 'Patcher lain menerjemahkan paket {packages} ({size}) tanpa file asli. Pilih Pasang untuk menghapusnya dan unduh ulang.'},
    'pc_redownload_waiting_heading': {AceLocale.en: 'Re-download original files', AceLocale.id: 'Unduh ulang file asli'},
    'pc_redownload_waiting_body': {AceLocale.en: 'Conflicting packages were deleted ({packages}). Open the game launcher to download original files. Close it, then select Downloads finished.', AceLocale.id: 'Paket yang bentrok telah dihapus ({packages}). Buka launcher game untuk mengunduh file asli. Tutup launcher, lalu pilih Unduhan selesai.'},
    'pc_redownload_open_launcher': {AceLocale.en: 'Open game launcher', AceLocale.id: 'Buka launcher game'},
    'pc_redownload_downloads_finished': {AceLocale.en: 'Downloads finished', AceLocale.id: 'Unduhan selesai'},
    'pc_redownload_launcher_missing': {AceLocale.en: 'Open the game launcher manually to download the original files.', AceLocale.id: 'Buka launcher game secara manual untuk mengunduh file asli.'},
  };
}
