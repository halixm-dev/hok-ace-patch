import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:hokace_android/hokace_android.dart';

import '../generated/strings.g.dart';
import '../support/patcher_log.dart';
import '../shared/activity_log.dart';
import '../update/update_message.dart';
import 'android_models.dart';

export '../shared/time_format.dart' show elapsedText;

const String discordSupportUrl = 'https://discord.gg/GczA2RfVg';
const String githubSourceUrl = 'https://github.com/halixm-dev/hok-ace-patch';

/// Injectable seam over [HokAceAndroid] for [AndroidController] unit tests.
abstract interface class AndroidHostClient {
  Stream<AndroidPlatformEvent> get events;

  Future<bool> initRustContext();
  Future<String?> getLanguage();
  Future<void> setLanguage(String language);
  Future<ShellProviderKind> getProvider();
  Future<void> setProvider(ShellProviderKind provider);
  Future<List<ShellProviderKind>> getAvailableProviders();
  Future<ProviderEnvironment> getProviderEnvironment();
  Future<bool> isPatchServiceWorking();
  Future<String> flow(String commandJson);
  Future<bool> startWorkerAction({
    required String requestJson,
    required ShellProviderKind provider,
    String title,
    String text,
    String cancelLabel,
    String channelName,
  });
  Future<void> requestWorkerCancel({String? text});
  Future<bool> askNotificationPermission();
  Future<void> postResultNotification({
    required String title,
    required String text,
    bool openGame,
    String channelName,
    String openGameLabel,
  });
  Future<String?> readWorkerState();
  Future<String> readDiagnosticTrace();
  Future<String> readDiagnosticReport();
  Future<int> getElapsedRealtimeMs();
  Future<String> getAppVersion();
  Future<bool> publishShortcuts({Map<String, String> labels});
  Future<String?> consumeLaunchShortcutAction();
  Future<bool> openShizuku();
  Future<bool> requestShizukuPermission();
  Future<bool> openWirelessSettings();
  Future<bool> askForPairingCode({String? text});
  Future<bool> pairWireless(String code);
  Future<void> forgetWirelessPairing();
  Future<bool> openRecoveryApkInstaller(String recoveryId);
  Future<bool> openUpdateApkInstaller(String fileName);
  Future<bool> canRequestPackageInstalls();
  Future<bool> openUnknownAppSourcesSettings();
  Future<AndroidUpdateDownloadResult> downloadAndVerifyUpdateApk({
    required String url,
    required String expectedVersion,
    required int expectedBytes,
    String? expectedSha256,
  });
  Future<bool> cancelUpdateDownload();
  Future<bool> deleteUpdateApk(String fileName);
  Future<bool> openGame();
  Future<bool> openUrl(String url);
  Future<String?> getDeviceId();
  Future<String> getFilesDir();
}

/// Default [AndroidHostClient] backed by the `hokace_android` Flutter plugin.
class PluginAndroidHostClient implements AndroidHostClient {
  PluginAndroidHostClient([HokAceAndroid? plugin])
      : _plugin = plugin ?? HokAceAndroid();

  final HokAceAndroid _plugin;

  @override
  Stream<AndroidPlatformEvent> get events => _plugin.events;

  @override
  Future<bool> initRustContext() => _plugin.initRustContext();

  @override
  Future<String?> getLanguage() => _plugin.getLanguage();

  @override
  Future<void> setLanguage(String language) => _plugin.setLanguage(language);

  @override
  Future<ShellProviderKind> getProvider() => _plugin.getProvider();

  @override
  Future<void> setProvider(ShellProviderKind provider) =>
      _plugin.setProvider(provider);

  @override
  Future<List<ShellProviderKind>> getAvailableProviders() =>
      _plugin.getAvailableProviders();

  @override
  Future<ProviderEnvironment> getProviderEnvironment() =>
      _plugin.getProviderEnvironment();

  @override
  Future<bool> isPatchServiceWorking() => _plugin.isPatchServiceWorking();

  @override
  Future<String> flow(String commandJson) => _plugin.flow(commandJson);

  @override
  Future<bool> startWorkerAction({
    required String requestJson,
    required ShellProviderKind provider,
    String title = 'HOK ACE Language Patcher',
    String text = 'Starting',
    String cancelLabel = 'Cancel and recover',
    String channelName = 'Game patch progress',
  }) =>
      _plugin.startWorkerAction(
        requestJson: requestJson,
        provider: provider,
        title: title,
        text: text,
        cancelLabel: cancelLabel,
        channelName: channelName,
      );

  @override
  Future<void> requestWorkerCancel({String? text}) =>
      _plugin.requestWorkerCancel(text: text);

  @override
  Future<bool> askNotificationPermission() =>
      _plugin.askNotificationPermission();

  @override
  Future<void> postResultNotification({
    required String title,
    required String text,
    bool openGame = false,
    String channelName = 'Patch results',
    String openGameLabel = 'Open game',
  }) =>
      _plugin.postResultNotification(
        title: title,
        text: text,
        openGame: openGame,
        channelName: channelName,
        openGameLabel: openGameLabel,
      );

  @override
  Future<String?> readWorkerState() => _plugin.readWorkerState();

  @override
  Future<String> readDiagnosticTrace() => _plugin.readDiagnosticTrace();

  @override
  Future<String> readDiagnosticReport() => _plugin.readDiagnosticReport();

  @override
  Future<int> getElapsedRealtimeMs() => _plugin.getElapsedRealtimeMs();

  @override
  Future<String> getAppVersion() => _plugin.getAppVersion();

  @override
  Future<bool> publishShortcuts({
    Map<String, String> labels = const <String, String>{},
  }) =>
      _plugin.publishShortcuts(labels: labels);

  @override
  Future<String?> consumeLaunchShortcutAction() =>
      _plugin.consumeLaunchShortcutAction();

  @override
  Future<bool> openShizuku() => _plugin.openShizuku();

  @override
  Future<bool> requestShizukuPermission() => _plugin.requestShizukuPermission();

  @override
  Future<bool> openWirelessSettings() => _plugin.openWirelessSettings();

  @override
  Future<bool> askForPairingCode({String? text}) =>
      _plugin.askForPairingCode(text: text);

  @override
  Future<bool> pairWireless(String code) => _plugin.pairWireless(code);

  @override
  Future<void> forgetWirelessPairing() => _plugin.forgetWirelessPairing();

  @override
  Future<bool> openRecoveryApkInstaller(String recoveryId) =>
      _plugin.openRecoveryApkInstaller(recoveryId);

  @override
  Future<bool> openUpdateApkInstaller(String fileName) =>
      _plugin.openUpdateApkInstaller(fileName);

  @override
  Future<bool> canRequestPackageInstalls() =>
      _plugin.canRequestPackageInstalls();

  @override
  Future<bool> openUnknownAppSourcesSettings() =>
      _plugin.openUnknownAppSourcesSettings();

  @override
  Future<AndroidUpdateDownloadResult> downloadAndVerifyUpdateApk({
    required String url,
    required String expectedVersion,
    required int expectedBytes,
    String? expectedSha256,
  }) =>
      _plugin.downloadAndVerifyUpdateApk(
        url: url,
        expectedVersion: expectedVersion,
        expectedBytes: expectedBytes,
        expectedSha256: expectedSha256,
      );

  @override
  Future<bool> cancelUpdateDownload() => _plugin.cancelUpdateDownload();

  @override
  Future<bool> deleteUpdateApk(String fileName) =>
      _plugin.deleteUpdateApk(fileName);

  @override
  Future<bool> openGame() => _plugin.openGame();

  @override
  Future<bool> openUrl(String url) => _plugin.openUrl(url);

  @override
  Future<String?> getDeviceId() => _plugin.getDeviceId();

  @override
  Future<String> getFilesDir() => _plugin.getFilesDir();
}

/// Manages Android patching state, Rust `AutomaticFlow` coordination, provider readiness,
/// startup reopen/resume routing, and launcher shortcuts.
class AndroidController extends ChangeNotifier {
  AndroidController({
    AndroidHostClient? host,
    ValueChanged<AceLocale>? onSyncLocale,
    Future<AndroidUpdateInfo> Function(AceLocale locale)? onCheckUpdate,
    LogRelay logRelay = const LogRelay(),
    DateTime Function()? now,
  })  : _host = host ?? PluginAndroidHostClient(),
        _onSyncLocale = onSyncLocale,
        _onCheckUpdate = onCheckUpdate,
        _logRelay = logRelay,
        _now = now ?? DateTime.now;

  final AndroidHostClient _host;
  final ValueChanged<AceLocale>? _onSyncLocale;
  final Future<AndroidUpdateInfo> Function(AceLocale locale)? _onCheckUpdate;
  final LogRelay _logRelay;
  final DateTime Function() _now;

  StreamSubscription<AndroidPlatformEvent>? _eventSub;
  bool _disposed = false;
  bool _initialized = false;
  bool _rustReady = false;
  bool _serviceWorking = false;
  bool _flowActive = false;
  bool _stopping = false;
  bool _logBusy = false;
  bool _updateChecking = false;
  bool _updateCheckSilent = false;
  bool _ticking = false;
  bool _dispatching = false;
  bool _stopInFlight = false;
  bool _appVisible = true;

  /// The worker request Android refused while the patcher was in the background.
  Map<String, dynamic>? _heldRequest;
  String _appVersion = '';

  AceLocale _locale = AceLocale.en;
  ShellProviderKind _provider = ShellProviderKind.shizuku;
  List<ShellProviderKind> _availableProviders = const <ShellProviderKind>[
    ShellProviderKind.wireless,
    ShellProviderKind.shizuku,
    ShellProviderKind.root,
  ];
  ProviderEnvironment? _environment;
  AndroidReopenState? _reopenState;
  AndroidWorkerRecord? _workerRecord;
  AndroidWorkerRecord? _runningRecord;
  AndroidFlowStep? _lastStep;
  AndroidScreenRoute _route = AndroidScreenRoute.idle;
  AndroidShortcutAction? _pendingShortcut;
  String? _lastError;
  AndroidUpdateInfo? _updateInfo;
  AndroidUpdatePhase _updatePhase = AndroidUpdatePhase.idle;
  double? _updateDownloadProgress;
  int? _updateDownloadPercent;
  String? _verifiedUpdateApkName;

  /// One update attempt owns the download and the installer from its first check until it ends.
  bool _updateAttempt = false;
  bool _updateCancelled = false;

  static const String _addText = 'add translation';
  static const String _removeText = 'remove translation';
  static const String _recoverText = 'recover saved work';
  static const String _freeSpaceText = 'free up space';

  /// As many lines as `worker_service.rs` keeps in `worker-state.json`.
  late final ActivityLog _log = ActivityLog(limit: 40, now: _now);
  String _runText = _addText;
  Duration _resultDuration = Duration.zero;
  Timer? _elapsedTimer;

  bool get initialized => _initialized;
  bool get rustReady => _rustReady;
  bool get serviceWorking => _serviceWorking;
  bool get flowActive => _flowActive;
  bool get stopping => _stopping;
  bool get logBusy => _logBusy;
  bool get updateChecking => _updateChecking && !_updateCheckSilent;
  bool get awaitingUserConfirmation =>
      _route == AndroidScreenRoute.confirmFirstSetup ||
      _route == AndroidScreenRoute.confirmSetupUpdate;
  bool get busy =>
      _serviceWorking ||
      _dispatching ||
      (_flowActive && !awaitingUserConfirmation);
  bool get pendingWork => _reopenState?.pendingWork ?? false;
  bool get pristineDeltaHeld => _reopenState?.pristineDeltaHeld ?? false;
  bool get choicesLocked => busy || pendingWork || _flowActive;
  bool get needsPolling =>
      _rustReady &&
      (_serviceWorking ||
          (_flowActive && !awaitingUserConfirmation) ||
          _route == AndroidScreenRoute.storageWait);

  AceLocale get locale => _locale;
  String get appVersion => _appVersion;
  String? get recoveryApkId => _reopenState?.recoveryApkId;
  AndroidSavedRun? get savedRun => _reopenState?.savedRun;
  ShellProviderKind get provider => _provider;
  List<ShellProviderKind> get availableProviders => _availableProviders;
  ProviderEnvironment? get environment => _environment;
  AndroidReopenState? get reopenState => _reopenState;
  AndroidWorkerRecord? get workerRecord => _workerRecord;

  /// The worker's last saved record while it runs, for the current step only.
  AndroidWorkerRecord? get runningRecord => _runningRecord;
  AndroidFlowStep? get lastStep => _lastStep;
  AndroidScreenRoute get route => _route;
  AndroidShortcutAction? get pendingShortcut => _pendingShortcut;
  String? get lastError => _lastError;

  /// Whether the saved run stopped because the phone refused to install the game app.
  bool get installBlocked => _workerRecord?.installBlocked ?? false;
  AndroidUpdateInfo? get updateInfo => _updateInfo;
  AndroidUpdatePhase get updatePhase => _updatePhase;
  double? get updateDownloadProgress =>
      _updatePhase == AndroidUpdatePhase.downloading
          ? _updateDownloadProgress
          : null;
  int? get updateDownloadPercent =>
      _updatePhase == AndroidUpdatePhase.downloading
          ? _updateDownloadPercent
          : null;
  bool get updateBusy =>
      _updatePhase == AndroidUpdatePhase.downloading ||
      _updatePhase == AndroidUpdatePhase.verifying;
  bool get updateInstalling => updateBusy || _verifiedUpdateApkName != null;
  /// Whether unfinished work must end before the patcher replaces itself. [pendingWork] covers a patch,
  /// a setup and an emergency restore. The saved normal game APK does not count: without root it stays
  /// for good after a patch, so `recoveryMaterial.any` would block every update.
  bool get updateBlockedByWork =>
      busy ||
      flowActive ||
      pendingWork ||
      (_reopenState?.recoveryMaterial.patch ?? false) ||
      (_reopenState?.recoveryMaterial.setup ?? false) ||
      route == AndroidScreenRoute.emergencyRestore ||
      route == AndroidScreenRoute.stopCard;
  String get logText => _log.text;

  /// Whether the last run failed, so its log is worth reading.
  bool get runFailed => _log.outcome == ActivityOutcome.failed;
  Duration get elapsed => _log.elapsed;
  Duration get resultDuration => _resultDuration;

  /// Compute the current [AndroidProviderState] from [provider] and [environment].
  AndroidProviderState get currentProviderState {
    final env = _environment;
    if (env == null) {
      return AndroidProviderState.unavailable;
    }
    switch (_provider) {
      case ShellProviderKind.shizuku:
        if (env.shizukuAlive && env.shizukuPermission) {
          return AndroidProviderState.ready;
        }
        if (env.shizukuInstalled) {
          return AndroidProviderState.starting;
        }
        return AndroidProviderState.unavailable;
      case ShellProviderKind.wireless:
        if (env.sdkInt >= 30 &&
            env.wifiConnected &&
            env.wirelessPaired &&
            env.wirelessSwitchedOn) {
          return AndroidProviderState.ready;
        }
        return AndroidProviderState.unavailable;
      case ShellProviderKind.root:
        return AndroidProviderState.ready;
    }
  }

  /// Initialize Rust context, restore saved Android language when omitted, subscribe to platform
  /// events, evaluate saved state, publish localized launcher shortcuts, and handle reopen actions.
  Future<void> initialize({
    AceLocale? language,
    bool autoResume = true,
  }) async {
    if (language != null) {
      _locale = language;
    }
    _eventSub ??= _host.events.listen(
      _handlePlatformEvent,
      onError: (Object _) {},
    );

    try {
      _rustReady = await _host.initRustContext();
      _appVersion = await _host.getAppVersion();
      if (language == null) {
        final savedLanguage = await _host.getLanguage();
        final restored = AceLocale.fromCode(
          (savedLanguage != null && savedLanguage.isNotEmpty)
              ? savedLanguage
              : 'en',
        );
        _locale = restored;
        _onSyncLocale?.call(restored);
      }
      _availableProviders = await _host.getAvailableProviders();
      _provider = await _host.getProvider();
      _environment = await _host.getProviderEnvironment();
      _serviceWorking = await _host.isPatchServiceWorking();

      if (_rustReady) {
        await _refreshReopenState();
        await _syncChoicesIfIdle();
      }

      await _publishLocalizedShortcuts(_locale);
      final rawShortcut = await _host.consumeLaunchShortcutAction();
      _pendingShortcut = AndroidShortcutAction.fromWire(rawShortcut);

      _initialized = true;
      _notify();

      if (autoResume && _rustReady) {
        await _runReopenLaunchAction();
      }
    } catch (error) {
      _lastError = error.toString();
      _initialized = true;
      _notify();
    }
  }

  /// Refresh provider environment, service working state, and Rust reopen state.
  Future<void> refreshState() async {
    try {
      _environment = await _host.getProviderEnvironment();
      _serviceWorking = await _host.isPatchServiceWorking();
      if (_rustReady) {
        await _refreshReopenState();
      }
      _notify();
      if (_updatePhase == AndroidUpdatePhase.awaitingInstallPermission &&
          _verifiedUpdateApkName != null) {
        var allowed = false;
        try {
          allowed = await _host.canRequestPackageInstalls();
        } catch (_) {
          allowed = false;
        }
        if (allowed) {
          await _runUpdateAttempt(_launchVerifiedUpdateInstaller);
        }
      }
    } catch (error) {
      _lastError = error.toString();
      _notify();
    }
  }

  /// Update the UI language, persist in Android SharedPreferences, push to Rust `AutomaticFlow`
  /// when idle, and republish shortcuts.
  Future<void> syncLocale(AceLocale next) async {
    if (_locale == next) {
      return;
    }
    _locale = next;
    _onSyncLocale?.call(next);
    try {
      await _host.setLanguage(next.code);
    } catch (_) {
      // Language persistence is best-effort in hostless widget tests.
    }
    if (_rustReady && !busy && !pendingWork) {
      await _syncChoicesIfIdle();
    }
    await _publishLocalizedShortcuts(next);
    _notify();
  }

  /// Switch the active shell provider when no run or pending work is active.
  Future<bool> selectProvider(ShellProviderKind next) async {
    if (busy || pendingWork) {
      return false;
    }
    if (!_availableProviders.contains(next)) {
      return false;
    }
    await _host.setProvider(next);
    _provider = next;
    _environment = await _host.getProviderEnvironment();
    if (_rustReady) {
      await _syncChoicesIfIdle();
      await _refreshReopenState();
    }
    _notify();
    return true;
  }

  /// Open Shizuku (or its store page when not installed) and refresh state.
  Future<bool> openShizuku() async {
    _lastError = null;
    final opened = await _host.openShizuku();
    if (!opened) {
      _lastError = AceStrings(_locale).cannotOpenShizukuOrGooglePlay;
    }
    await refreshState();
    return opened;
  }

  /// Request Shizuku permission from the running Shizuku service.
  Future<bool> requestShizukuPermission() async {
    _lastError = null;
    final requested = await _host.requestShizukuPermission();
    await refreshState();
    return requested;
  }

  /// Open Android's Wireless debugging settings screen.
  Future<bool> openWirelessSettings() async {
    _lastError = null;
    final opened = await _host.openWirelessSettings();
    await refreshState();
    return opened;
  }

  /// Post the notification that takes the pairing code, then open Wireless
  /// debugging for its code. After pairing finishes in the notification, the
  /// app refreshes provider state when it resumes.
  Future<bool> startWirelessPairing() async {
    _lastError = null;
    final strings = AceStrings(_locale);
    if (_environment != null && !_environment!.wifiConnected) {
      _lastError = strings.wirelessNoWifi;
      _notify();
      return false;
    }
    bool allowed = false;
    try {
      allowed = await _host.askNotificationPermission();
    } catch (_) {
      allowed = false;
    }
    if (!allowed) {
      _lastError = strings.pairAllowNotifications;
      _notify();
      return false;
    }
    final posted = await _host.askForPairingCode(
      text: strings.pairingNotificationText,
    );
    if (!posted) {
      _lastError = strings.pairNotificationsOff;
      _notify();
      return false;
    }
    final opened = await _host.openWirelessSettings();
    if (!opened) {
      _lastError = strings.openWirelessDebugging;
      _notify();
      return false;
    }
    await refreshState();
    return true;
  }

  /// Open the installed game; during First Setup download wait, records the
  /// player's action in Rust `AutomaticFlow` first.
  Future<bool> openGame() async {
    _lastError = null;
    if (_route == AndroidScreenRoute.confirmSetupUpdate ||
        _route == AndroidScreenRoute.waitingForDownloads) {
      await markOpenedGameForSetup();
    }
    final opened = await _host.openGame();
    if (!opened) {
      _lastError = AceStrings(_locale).theGameCannotBeOpenedUseRecovery;
      _notify();
    }
    return opened;
  }

  /// Clear the pending launcher shortcut after the UI handles it.
  void clearPendingShortcut() {
    if (_pendingShortcut == null) {
      return;
    }
    _pendingShortcut = null;
    _notify();
  }

  /// Consume and execute [pendingShortcut] (from cold launch or `onNewIntent`).
  Future<void> dispatchPendingShortcut() async {
    final shortcut = _pendingShortcut;
    if (shortcut == null) {
      return;
    }
    _pendingShortcut = null;
    _notify();
    switch (shortcut) {
      case AndroidShortcutAction.start:
        if (!busy) {
          await startTranslate();
        }
      case AndroidShortcutAction.sendLog:
        break; // The screen asks first; see `AndroidWorkspace`.
      case AndroidShortcutAction.checkUpdate:
        if (!_updateChecking) {
          await checkForUpdates();
        }
    }
  }

  /// Single guarded periodic tick while a flow is active, a worker is running,
  /// or a saved run is waiting on storage space.
  Future<void> tick() async {
    if (_ticking || _dispatching || !_rustReady || _disposed) {
      return;
    }
    _ticking = true;
    try {
      if (_heldRequest != null) {
        if (_appVisible) {
          await _startHeldRequest();
        }
        return;
      }
      _environment = await _host.getProviderEnvironment();
      final working = await _host.isPatchServiceWorking();
      if (_serviceWorking && !working) {
        _serviceWorking = false;
        await advanceFlow();
      } else if (_flowActive && !working && !awaitingUserConfirmation) {
        await advanceFlow();
      } else if (_route == AndroidScreenRoute.storageWait && !working) {
        await resumeStorageWait();
      } else if (working) {
        await _refreshRunningRecord();
      }
    } finally {
      _ticking = false;
    }
  }

  Future<void> _refreshRunningRecord() async {
    final next = AndroidWorkerRecord.tryParse(await _host.readWorkerState());
    // The worker replaces the file while it runs; keep the last step it reported.
    if (next == null || _disposed) {
      return;
    }
    final last = _runningRecord;
    _runningRecord = next;
    if (next.step != last?.step ||
        next.action != last?.action ||
        next.status != last?.status) {
      _notify();
    }
  }

  /// Start or resume a Translate run via `AutomaticFlow`.
  Future<AndroidFlowStep?> startTranslate() => _dispatchMomentOp('start');

  /// Start a Remove Translation run via `AutomaticFlow`.
  Future<AndroidFlowStep?> startRemove() => _dispatchMomentOp('remove');

  /// Start recovery of unfinished work via `AutomaticFlow`.
  Future<AndroidFlowStep?> startRecover() => _dispatchMomentOp('recover');

  /// Advance the active `AutomaticFlow` by one tick. A held step comes first: Rust is waiting for it.
  Future<AndroidFlowStep?> advanceFlow() async {
    if (_heldRequest != null) {
      return null;
    }
    return _dispatchMomentOp('advance');
  }

  /// Note whether the player can see the patcher, and start the step Android refused while they could not.
  ///
  /// Each step is its own foreground service, and Android 12 and later refuse to start one from the
  /// background.
  Future<void> setAppVisible(bool visible) async {
    _appVisible = visible;
    if (visible && !_dispatching) {
      await _startHeldRequest();
    }
  }

  /// Resume a run waiting on storage space via `AutomaticFlow`.
  Future<AndroidFlowStep?> resumeStorageWait() =>
      _dispatchMomentOp('resume_storage_wait');

  /// Request safe Stop on the active run/worker and record it in Rust.
  Future<AndroidFlowStep?> requestStop() async {
    if (_stopInFlight) {
      return null;
    }
    _stopInFlight = true;
    _stopping = true;
    _notify();
    try {
      try {
        await _host.requestWorkerCancel(
          text: AceStrings(_locale).stoppingSafely,
        );
      } catch (_) {
        // Best-effort worker signal; still persist Stop in Rust AutomaticFlow.
      }
      return await _dispatchMomentOp('stop');
    } finally {
      _stopInFlight = false;
    }
  }

  /// Confirm data-loss consent for First Setup.
  Future<AndroidFlowStep?> confirmFirstSetup({
    required String preparationId,
    required String runId,
  }) =>
      _dispatchMomentOp(
        'confirm_first_setup',
        extra: <String, Object?>{
          'preparation': preparationId,
          'run': runId,
        },
      );

  /// Confirm that the freshly installed game finished its own downloads.
  Future<AndroidFlowStep?> confirmSetupUpdate({required String setupId}) =>
      _dispatchMomentOp(
        'confirm_setup_update',
        extra: <String, Object?>{'setup': setupId},
      );

  /// Note that the player opened the game during first-setup download wait.
  Future<void> markOpenedGameForSetup() async {
    if (!_rustReady) {
      return;
    }
    await _host.flow(jsonEncode(<String, Object?>{
      'op': 'opened_game_for_setup',
    }));
    await _refreshReopenState();
    _notify();
  }

  /// Reset in-memory flow state after an ended run.
  Future<void> endFlow() async {
    if (!_rustReady) {
      return;
    }
    await _host.flow(jsonEncode(<String, Object?>{'op': 'end'}));
    _flowActive = false;
    _stopping = false;
    _heldRequest = null;
    _lastStep = null;
    _resultDuration = Duration.zero;
    _log.clear();
    await _refreshReopenState();
    _notify();
  }

  /// Launch a direct `free_space` worker action through `AutomaticFlow`.
  Future<AndroidFlowStep?> launchFreeSpace({
    bool removeSavedApks = false,
  }) =>
      _dispatchMomentOp(
        'launch',
        extra: <String, Object?>{
          'action': <String, Object?>{
            'action': 'free_space',
            'remove_saved_apks': removeSavedApks,
          },
        },
      );

  /// Open the system APK installer for a retained emergency normal APK.
  Future<bool> openRecoveryApkInstaller([String? recoveryId]) async {
    _lastError = null;
    final resolved = (recoveryId != null && recoveryId.isNotEmpty)
        ? recoveryId
        : (_reopenState?.recoveryApkId ?? '');
    if (resolved.isEmpty) {
      _lastError = AceStrings(_locale).theGameCannotBeOpenedUseRecovery;
      _notify();
      return false;
    }
    final opened = await _host.openRecoveryApkInstaller(resolved);
    if (!opened) {
      _lastError = AceStrings(_locale).theGameCannotBeOpenedUseRecovery;
      _notify();
    }
    return opened;
  }

  /// Verify the installed normal game APK after emergency reinstall.
  Future<AndroidFlowStep?> verifyRestoredGameApp() => startRecover();

  /// Confirm that the game finished re-downloading damaged files, then continue the run.
  Future<AndroidFlowStep?> confirmRedownloadDownloads() async {
    if (!_rustReady) {
      return null;
    }
    _lastError = null;
    final runId = _reopenState?.savedRun?.id ?? _reopenState?.decisionId ?? '';
    if (runId.isEmpty) {
      _lastError = AceStrings(_locale).savedProgressCannotBeReadKeepThe;
      _notify();
      return null;
    }
    try {
      await _host.flow(jsonEncode(<String, Object?>{
        'op': 'confirm_redownload_downloads',
        'run': runId,
      }));
    } catch (error) {
      _lastError = error.toString();
      _notify();
      return null;
    }
    return startTranslate();
  }

  /// Confirm that the game finished its required source downloads, then continue the run.
  Future<AndroidFlowStep?> confirmSourceDownloads() async {
    if (!_rustReady) {
      return null;
    }
    _lastError = null;
    final runId = _reopenState?.savedRun?.id ?? _reopenState?.decisionId ?? '';
    if (runId.isEmpty) {
      _lastError = AceStrings(_locale).savedProgressCannotBeReadKeepThe;
      _notify();
      return null;
    }
    try {
      await _host.flow(jsonEncode(<String, Object?>{
        'op': 'confirm_source_downloads',
        'run': runId,
      }));
    } catch (error) {
      _lastError = error.toString();
      _notify();
      return null;
    }
    return startTranslate();
  }

  /// Whether this build knows the log relay (`tools/log_relay`).
  bool get canSendLog => _logRelay.available;

  /// Send the log. Returns the code that names it, or null when it was not sent.
  Future<String?> sendDiagnosticLog(PlayerReport player) async {
    if (_logBusy || !canSendLog) {
      return null;
    }
    _logBusy = true;
    _notify();
    try {
      return await _logRelay.send(await _buildLog(player));
    } catch (error) {
      debugPrint('Log not sent: $error'); // Reaches this app's logcat, which the next log holds.
      return null;
    } finally {
      _logBusy = false;
      _notify();
    }
  }

  /// What Android knows about the phone and the app, then the latest runs, the trace and the worker state.
  Future<String> _buildLog(PlayerReport player) async {
    final report = LogReport();
    try {
      report.write(await _host.readDiagnosticReport());
    } catch (error) {
      report.write('Diagnostic report unavailable: $error');
    }
    await report.section('Latest runs (unvalidated records)', () async {
      final files = await _host.getFilesDir();
      report.records(
        LogReport.latestRuns([
          Directory('$files/sessions'),
          Directory('$files/first-setups'),
        ]),
        const ['journal.json', 'resource-metrics.json'],
      );
    });
    await report.section(
      'Trace',
      () async => report.write(await _host.readDiagnosticTrace()),
    );
    await report.section(
      'Worker state',
      () async => report.write(await _host.readWorkerState() ?? 'none'),
    );
    // Other members of the Discord server can read a sent log, and run records name the phone by this ID.
    final deviceId = await _host.getDeviceId() ?? '';
    // First, so a neighbour's serial number that is part of the ID cannot leave the rest of it.
    final text = '$player$report';
    final log = deviceId.isEmpty
        ? text
        : text.replaceAll(deviceId, '[device id]');
    return maskPhones(log);
  }

  /// Check GitHub Releases (or injected callback in tests) for a newer patcher APK.
  ///
  /// When [silent] is true (startup check), failures and up-to-date results stay
  /// quiet and only an available update populates [updateInfo]. Calling this
  /// manually while a silent check is in flight promotes it so its result is shown.
  Future<AndroidUpdateInfo?> checkForUpdates({bool silent = false}) async {
    if (updateInstalling) {
      return _updateInfo;
    }
    if (silent && (_updateInfo?.available ?? false)) {
      return _updateInfo;
    }
    if (_updateChecking) {
      if (!silent && _updateCheckSilent) {
        _updateCheckSilent = false;
        _notify();
      }
      return _updateInfo;
    }
    _updateChecking = true;
    _updateCheckSilent = silent;
    _updatePhase = AndroidUpdatePhase.checking;
    _notify();
    try {
      final info = _onCheckUpdate != null
          ? await _onCheckUpdate(_locale)
          : await _defaultCheckForUpdates();
      if (!_updateCheckSilent || info.available) {
        _updateInfo = info;
      }
      return info;
    } catch (error) {
      final fallback = AndroidUpdateInfo(
        available: false,
        message: (strings) => strings.cannotReachGithubCheckYourInternet,
        isError: true,
      );
      if (!_updateCheckSilent) {
        _updateInfo = fallback;
      }
      return fallback;
    } finally {
      _updateChecking = false;
      _updateCheckSilent = false;
      if (_updatePhase == AndroidUpdatePhase.checking) {
        _updatePhase = AndroidUpdatePhase.idle;
      }
      _notify();
    }
  }

  Future<bool> _isWorkBlockingUpdate() async {
    if (updateBlockedByWork) {
      return true;
    }
    try {
      if (await _host.isPatchServiceWorking()) {
        _serviceWorking = true;
        return true;
      }
      await _refreshReopenState();
      return updateBlockedByWork;
    } catch (_) {
      return true;
    }
  }

  AndroidUpdateInfo _availableNonErrorInfo(
    AndroidUpdateInfo info, {
    String? apkFileName,
  }) {
    return AndroidUpdateInfo(
      available: true,
      latestVersion: info.latestVersion,
      changelog: info.changelog,
      downloadUrl: info.downloadUrl,
      bytes: info.bytes,
      sha256: info.sha256,
      apkFileName: apkFileName,
      message: (strings) => strings.aNewerPatcherVersionIsAvailable,
      isError: false,
    );
  }

  Future<void> _clearVerifiedUpdateApk() async {
    final fileName = _verifiedUpdateApkName;
    _verifiedUpdateApkName = null;
    if (fileName == null || fileName.isEmpty) {
      return;
    }
    try {
      await _host.deleteUpdateApk(fileName);
    } catch (_) {
      // Best-effort cleanup of cached update APK.
    }
  }

  /// Run [attempt] unless another update attempt is still active.
  Future<bool> _runUpdateAttempt(Future<bool> Function() attempt) async {
    if (_updateAttempt) {
      return false;
    }
    _updateAttempt = true;
    _updateCancelled = false;
    try {
      return await attempt();
    } finally {
      _updateAttempt = false;
    }
  }

  /// End a cancelled attempt before the installer opens. The update stays available.
  Future<bool> _endCancelledUpdate() async {
    await _clearVerifiedUpdateApk();
    _updatePhase = AndroidUpdatePhase.idle;
    _updateDownloadPercent = null;
    _updateDownloadProgress = null;
    final info = _updateInfo;
    if (info != null && info.available) {
      _updateInfo = _availableNonErrorInfo(info);
    }
    _notify();
    return false;
  }

  /// End an attempt that unfinished work blocks, and delete its verified file.
  Future<bool> _endBlockedUpdate() async {
    await _clearVerifiedUpdateApk();
    _updatePhase = AndroidUpdatePhase.idle;
    _updateDownloadPercent = null;
    _updateDownloadProgress = null;
    _updateInfo = _updateInfo?.withError((strings) => strings.finishPatchingOrRecoveryBefore);
    _notify();
    return false;
  }

  /// Download, verify, and launch the system installer for [updateInfo] in-app.
  Future<bool> downloadAndInstallUpdate() =>
      _runUpdateAttempt(_downloadAndInstallUpdate);

  Future<bool> _downloadAndInstallUpdate() async {
    final info = _updateInfo;
    if (info == null || !info.available || updateBusy) {
      return false;
    }
    final blocked = await _isWorkBlockingUpdate();
    // Close stays available during this check, so the player can dismiss the update.
    if (_updateCancelled) {
      return _endCancelledUpdate();
    }
    if (blocked) {
      _updateInfo = info.withError((strings) => strings.finishPatchingOrRecoveryBefore);
      _updatePhase = AndroidUpdatePhase.idle;
      _updateDownloadPercent = null;
      _updateDownloadProgress = null;
      _notify();
      return false;
    }
    if (_verifiedUpdateApkName != null ||
        (info.apkFileName != null && info.apkFileName!.isNotEmpty)) {
      _verifiedUpdateApkName ??= info.apkFileName;
      return await _launchVerifiedUpdateInstaller();
    }
    final downloadUrl = info.downloadUrl;
    final latestVersion = info.latestVersion;
    final bytes = info.bytes;
    if (downloadUrl == null ||
        downloadUrl.isEmpty ||
        latestVersion == null ||
        latestVersion.isEmpty ||
        bytes == null ||
        bytes <= 0) {
      _updateInfo = info.withError((strings) => strings.theReleaseInformationCouldNotBe);
      _notify();
      return false;
    }

    _updatePhase = AndroidUpdatePhase.downloading;
    _updateDownloadPercent = 0;
    _updateDownloadProgress = 0.0;
    _updateInfo = _availableNonErrorInfo(info);
    _notify();

    AndroidUpdateDownloadResult result;
    try {
      result = await _host.downloadAndVerifyUpdateApk(
        url: downloadUrl,
        expectedVersion: latestVersion,
        expectedBytes: bytes,
        expectedSha256: info.sha256,
      );
    } catch (_) {
      result = const AndroidUpdateDownloadResult(
        ok: false,
        errorCode: 'download_failed',
      );
    }

    if (_disposed) {
      if (result.ok && result.fileName != null && result.fileName!.isNotEmpty) {
        unawaited(_host.deleteUpdateApk(result.fileName!));
      }
      return false;
    }

    if (!result.ok || result.fileName == null || result.fileName!.isEmpty) {
      _updatePhase = AndroidUpdatePhase.idle;
      _updateDownloadPercent = null;
      _updateDownloadProgress = null;
      final current = _updateInfo ?? info;
      if (result.errorCode == 'cancelled') {
        _updateInfo = _availableNonErrorInfo(current);
        _notify();
        return false;
      }
      final UpdateMessage msg = switch (result.errorCode) {
        'storage' => (strings) => strings.selfUpdateStorage,
        'incompatible' => (strings) => strings.selfUpdateIncompatible,
        _ => (strings) => strings.selfUpdateDownloadFailed,
      };
      _updateInfo = current.withError(msg);
      _notify();
      return false;
    }

    _verifiedUpdateApkName = result.fileName!;
    _updateInfo = _availableNonErrorInfo(
      _updateInfo ?? info,
      apkFileName: result.fileName!,
    );
    return await _launchVerifiedUpdateInstaller();
  }

  Future<bool> _launchVerifiedUpdateInstaller() async {
    final fileName = _verifiedUpdateApkName;
    if (fileName == null || fileName.isEmpty) {
      _updatePhase = AndroidUpdatePhase.idle;
      _updateDownloadPercent = null;
      _updateDownloadProgress = null;
      _notify();
      return false;
    }
    if (await _isWorkBlockingUpdate()) {
      return _endBlockedUpdate();
    }
    var allowed = false;
    try {
      allowed = await _host.canRequestPackageInstalls();
    } catch (_) {
      allowed = false;
    }
    // Cancel can arrive after the download ends, when the host has nothing left to stop.
    if (_updateCancelled) {
      return _endCancelledUpdate();
    }
    // Start stays available during the permission check. The installer would end a patch that began there.
    if (updateBlockedByWork) {
      return _endBlockedUpdate();
    }
    if (!allowed) {
      _updatePhase = AndroidUpdatePhase.awaitingInstallPermission;
      _updateDownloadPercent = null;
      _updateDownloadProgress = null;
      _notify();
      return false;
    }
    var opened = false;
    try {
      opened = await _host.openUpdateApkInstaller(fileName);
    } catch (_) {
      opened = false;
    }
    _updatePhase = AndroidUpdatePhase.idle;
    _updateDownloadPercent = null;
    _updateDownloadProgress = null;
    if (!opened) {
      await _clearVerifiedUpdateApk();
      _updateInfo = _updateInfo?.withError((strings) => strings.selfUpdateInstallerUnavailable);
      _notify();
      return false;
    }
    _verifiedUpdateApkName = null;
    _updateInfo = _updateInfo?.copyWith(clearApkFileName: true);
    _notify();
    return true;
  }

  /// Open Android's Install unknown apps settings screen for the patcher.
  Future<bool> openUnknownAppSourcesForUpdate() async {
    var opened = false;
    try {
      opened = await _host.openUnknownAppSourcesSettings();
    } catch (_) {
      opened = false;
    }
    if (!opened) {
      await _clearVerifiedUpdateApk();
      _updatePhase = AndroidUpdatePhase.idle;
      _updateDownloadPercent = null;
      _updateDownloadProgress = null;
      _updateInfo = _updateInfo?.withError((strings) => strings.selfUpdateInstallerUnavailable);
      _notify();
      return false;
    }
    return true;
  }

  /// Cancel an in-flight update download or dismiss the install-permission wait.
  Future<void> cancelUpdateDownload() async {
    _updateCancelled = true;
    if (updateBusy) {
      try {
        await _host.cancelUpdateDownload();
      } catch (_) {
        // Best-effort cancellation signal.
      }
      return;
    }
    if (_updatePhase == AndroidUpdatePhase.awaitingInstallPermission) {
      await _clearVerifiedUpdateApk();
      _updatePhase = AndroidUpdatePhase.idle;
      _updateDownloadPercent = null;
      _updateDownloadProgress = null;
      if (_updateInfo != null && _updateInfo!.available) {
        _updateInfo = _availableNonErrorInfo(_updateInfo!);
      }
      _notify();
    }
  }

  /// Launch the in-app update download and installer flow for [updateInfo].
  Future<bool> openUpdateDownload() => downloadAndInstallUpdate();

  /// Open the release APK in a browser, for when the in-app download or installer fails.
  Future<bool> openUpdateInBrowser() async {
    final url = _updateInfo?.downloadUrl;
    if (url == null || url.isEmpty) {
      return false;
    }
    try {
      return await _host.openUrl(url);
    } catch (_) {
      return false;
    }
  }

  /// Open the community Discord support invite in a browser or Discord app.
  Future<bool> openDiscordSupport() async {
    _lastError = null;
    var opened = false;
    try {
      opened = await _host.openUrl(discordSupportUrl);
    } catch (_) {
      opened = false;
    }
    if (!opened) {
      _lastError = AceStrings(_locale).helpLinkUnavailable;
    }
    _notify();
    return opened;
  }

  /// Open the patcher GitHub source repository in a browser.
  Future<bool> openGitHubSource() async {
    _lastError = null;
    var opened = false;
    try {
      opened = await _host.openUrl(githubSourceUrl);
    } catch (_) {
      opened = false;
    }
    if (!opened) {
      _lastError = AceStrings(_locale).sourceLinkUnavailable;
    }
    _notify();
    return opened;
  }

  /// Dismiss the update prompt card.
  void clearUpdateInfo() {
    if (updateBusy) {
      return;
    }
    _updateCancelled = true;
    if (_verifiedUpdateApkName != null) {
      unawaited(_clearVerifiedUpdateApk());
    }
    if (_updateInfo == null &&
        _updatePhase == AndroidUpdatePhase.idle &&
        _updateDownloadPercent == null &&
        _updateDownloadProgress == null) {
      return;
    }
    _updatePhase = AndroidUpdatePhase.idle;
    _updateDownloadPercent = null;
    _updateDownloadProgress = null;
    _updateInfo = null;
    _notify();
  }

  /// Parse a GitHub latest-release JSON payload using Rust `update_checker::parse`.
  @visibleForTesting
  Future<AndroidUpdateInfo> parseUpdateReleaseBody(String body) async {
    final installed = _appVersion.isNotEmpty ? _appVersion : '0.0.0.0';
    if (!_rustReady) {
      return AndroidUpdateInfo(
        available: false,
        message: (strings) => strings.theReleaseInformationCouldNotBe,
        isError: true,
      );
    }
    final raw = await _host.flow(jsonEncode(<String, Object?>{
      'op': 'parse_update',
      'installed': installed,
      'body': body,
    }));
    final decoded = jsonDecode(raw);
    if (decoded is! Map<String, dynamic>) {
      return AndroidUpdateInfo(
        available: false,
        message: (strings) => strings.theReleaseInformationCouldNotBe,
        isError: true,
      );
    }
    final outcome = (decoded['outcome'] as String?) ?? 'invalid';
    final available = (decoded['available'] as bool?) ?? false;
    final latestVersion = decoded['latest_version'] as String?;
    final downloadUrl = decoded['download_url'] as String?;
    final changelog = (decoded['changelog'] as String?) ?? '';
    final bytes = (decoded['bytes'] as num?)?.toInt();
    final sha256 = decoded['sha256'] as String?;
    return switch (outcome) {
      'available'
          when available &&
              downloadUrl != null &&
              latestVersion != null &&
              latestVersion.isNotEmpty &&
              bytes != null &&
              bytes > 0 =>
        AndroidUpdateInfo(
          available: true,
          latestVersion: latestVersion,
          changelog: changelog,
          downloadUrl: downloadUrl,
          bytes: bytes,
          sha256: sha256,
          message: (strings) => strings.aNewerPatcherVersionIsAvailable,
        ),
      'up_to_date' => AndroidUpdateInfo(
          available: false,
          message: (strings) => strings.youHaveTheLatestPatcherVersion,
        ),
      'newer_installed' => AndroidUpdateInfo(
          available: false,
          message: (strings) => strings.yourPatcherVersionIsNewerThanThe,
        ),
      'no_apk' => AndroidUpdateInfo(
          available: false,
          message: (strings) => strings.aNewerReleaseHasNoDownloadable,
        ),
      _ => AndroidUpdateInfo(
          available: false,
          message: (strings) => strings.theReleaseInformationCouldNotBe,
          isError: true,
        ),
    };
  }

  Future<AndroidUpdateInfo> _defaultCheckForUpdates() async {
    final client = HttpClient()..connectionTimeout = const Duration(seconds: 10);
    try {
      final request = await client.getUrl(
        Uri.parse(
          'https://api.github.com/repos/halixm-dev/hok-ace-patch/releases/latest',
        ),
      );
      request.headers.set(HttpHeaders.acceptHeader, 'application/vnd.github+json');
      request.headers.set(HttpHeaders.userAgentHeader, 'hok-ace-patcher');
      request.headers.set('X-GitHub-Api-Version', '2022-11-28');
      final response = await request.close().timeout(const Duration(seconds: 10));
      if (response.statusCode == 403 || response.statusCode == 429) {
        return AndroidUpdateInfo(
          available: false,
          message: (strings) => strings.githubIsLimitingUpdateChecksTry,
          isError: true,
        );
      }
      if (response.statusCode == 404) {
        return AndroidUpdateInfo(
          available: false,
          message: (strings) => strings.noPublishedPatcherReleaseWasFound,
        );
      }
      if (response.statusCode < 200 || response.statusCode >= 300) {
        return AndroidUpdateInfo(
          available: false,
          message: (strings) => strings.githubCouldNotCheckForUpdatesTry,
          isError: true,
        );
      }
      const maxResponseBytes = 1048576;
      final chunks = <int>[];
      await for (final chunk in response.timeout(const Duration(seconds: 10))) {
        chunks.addAll(chunk);
        if (chunks.length > maxResponseBytes) {
          return AndroidUpdateInfo(
            available: false,
            message: (strings) => strings.theReleaseInformationCouldNotBe,
            isError: true,
          );
        }
      }
      final body = utf8.decode(chunks);
      return await parseUpdateReleaseBody(body);
    } on TimeoutException {
      return AndroidUpdateInfo(
        available: false,
        message: (strings) => strings.updateCheckTimedOutTryAgain,
        isError: true,
      );
    } catch (_) {
      return AndroidUpdateInfo(
        available: false,
        message: (strings) => strings.cannotReachGithubCheckYourInternet,
        isError: true,
      );
    } finally {
      client.close(force: true);
    }
  }

  Future<void> _syncChoicesIfIdle() async {
    if (busy || pendingWork) {
      return;
    }
    await _host.flow(jsonEncode(<String, Object?>{
      'op': 'choose',
      'language': _locale.code,
      'provider': _provider.key,
    }));
  }

  Future<void> _publishLocalizedShortcuts(AceLocale locale) async {
    final strings = AceStrings(locale);
    try {
      await _host.publishShortcuts(
        labels: <String, String>{
          AndroidShortcutAction.start.wire: strings.start,
          if (canSendLog)
            AndroidShortcutAction.sendLog.wire: strings.sendLog,
          AndroidShortcutAction.checkUpdate.wire: strings.checkForUpdates,
        },
      );
    } catch (_) {
      // Launcher shortcuts are best-effort and may be unavailable in hostless tests.
    }
  }

  Future<void> _refreshReopenState() async {
    final raw = await _host.flow(jsonEncode(<String, Object?>{'op': 'reopen'}));
    if (raw.trim().isEmpty) {
      return;
    }
    final decoded = jsonDecode(raw);
    if (decoded is! Map<String, dynamic>) {
      return;
    }
    final reopen = AndroidReopenState.fromJson(decoded);
    _reopenState = reopen;
    _runningRecord = reopen.workerState;
    _flowActive = reopen.active;
    _stopping = reopen.stopping;
    if (reopen.workerState != null) {
      _workerRecord = reopen.workerState;
    }
    _route = deriveScreenRoute(
      reopen: reopen,
      serviceWorking: _serviceWorking,
      lastStep: _lastStep,
    );
    _syncRun();
  }

  /// Keep the clock and the log of the run with the screen. While the player downloads or answers, the
  /// run is paused, not over. A run that this app process did not start goes on from its saved record.
  void _syncRun() {
    final record = _reopenState?.workerState;
    switch (_route) {
      case AndroidScreenRoute.running:
        if (!_log.active) {
          if (_serviceWorking && record != null && record.isRunning) {
            _restoreRun(record, since: record.savedAt ?? _now());
          } else {
            _log.start(_runText);
          }
        }
        _startTicker();
        return;
      case AndroidScreenRoute.idle:
        _log.close();
        // Only when the app opens: later an empty log is a new start.
        if (!_initialized && record != null) {
          _showSavedLog(record);
        }
      case AndroidScreenRoute.completed:
        _log.close();
      case AndroidScreenRoute.storageWait:
      case AndroidScreenRoute.sourceDownloadsWait:
      case AndroidScreenRoute.redownloadWait:
      case AndroidScreenRoute.confirmFirstSetup:
      case AndroidScreenRoute.confirmSetupUpdate:
      case AndroidScreenRoute.waitingForDownloads:
      case AndroidScreenRoute.emergencyRestore:
      case AndroidScreenRoute.stopCard:
        // The app was closed when the run paused or ended.
        if (_log.lines.isEmpty && record != null) {
          _refillLog(record);
        }
    }
    _stopTicker();
  }

  void _refillLog(AndroidWorkerRecord record) {
    final savedRunId = savedRun?.id;
    final sameRun =
        savedRunId == null ||
        (record.pausedRun ?? record.run) == savedRunId;
    if (record.goesOn && sameRun) {
      _restoreRun(record);
    } else {
      _showSavedLog(record);
    }
  }

  void _showSavedLog(AndroidWorkerRecord record) {
    if (record.messages.isNotEmpty) {
      _log.show(
        record.messages,
        outcome: record.failed ? ActivityOutcome.failed : null,
      );
    }
  }

  void _restoreRun(AndroidWorkerRecord record, {DateTime? since}) {
    _runText = switch (record.action) {
      'free_space' when record.pausedRun == null => _freeSpaceText,
      'recover' || 'setup_recover' || 'verify' => _recoverText,
      'remove' => _removeText,
      _ when savedRun?.action == 'remove' => _removeText,
      _ => _addText,
    };
    _log.restore(record.messages, worked: record.worked, since: since);
  }

  /// What the log calls the run that [op] starts, or null when [op] only goes on with one.
  String? _runTextOf(String op) => switch (op) {
    'start' =>
      pendingWork && savedRun?.action == 'remove' ? _removeText : _addText,
    'remove' => _removeText,
    'recover' => _recoverText,
    'launch' => _freeSpaceText,
    _ => null,
  };

  /// Say in the log how the run ended, or what it now waits for.
  void _logEnd(AndroidFlowStep step) {
    final record = step.record ?? _workerRecord;
    final reason = step.endReason ?? '';
    final error = record?.error ?? '';
    switch (reason) {
      case 'waiting' || 'needs_own_confirmation':
        _log.pause(switch (record?.raw['reason']) {
          'storage' => 'the phone needs more free space',
          'source_download_required' => 'the game must finish its update',
          'redownload_download_required' =>
            'the game must download its deleted files again',
          _ => 'the player must confirm the next step',
        });
      case 'provider_unavailable' || 'could_not_start' when _log.paused:
        _log.add('Still waiting: ${reason.replaceAll('_', ' ')}');
      // The run still waits for space, also when freeing it failed.
      case 'result' || 'failed'
          when (record?.storageWait ?? false) || record?.pausedRun != null:
        if (error.isNotEmpty) {
          _log.add(error);
        }
        _log.pause('the phone needs more free space');
      case 'result' when record?.status == 'space_freed':
        _log.end(ActivityOutcome.finished, 'space freed');
      case 'result' when record?.status == 'cancelled':
      case 'stopped_safely':
      case 'result' when record?.status == 'stopped_consistent':
        _log.end(ActivityOutcome.stopped, stoppedSafelyDetail);
      case 'result' when record?.status == 'recovered_unconfirmed':
        _log.end(
          ActivityOutcome.finished,
          'saved work recovered; open the game to check it',
        );
      case 'result' when record?.action == 'remove':
        _log.end(
          ActivityOutcome.finished,
          translationRemovedDetail(record?.removed ?? 0),
        );
      case 'result':
        final counts = record?.counts;
        _log.end(
          ActivityOutcome.finished,
          counts == null
              ? 'translation added'
              : translationAddedDetail(
                  textTables: counts.textTables,
                  appliedTextures: counts.appliedTextures,
                  skippedTables: counts.skippedTables,
                  skippedTextures: counts.skippedTextures,
                ),
        );
      case 'nothing_to_remove' || 'nothing_left_to_recover':
        _log.end(ActivityOutcome.finished, reason.replaceAll('_', ' '));
      default:
        _log.end(
          ActivityOutcome.failed,
          error.isEmpty ? reason.replaceAll('_', ' ') : error,
        );
    }
  }

  Future<void> _runReopenLaunchAction() async {
    final reopen = _reopenState;
    if (reopen == null || _serviceWorking) {
      return;
    }
    switch (reopen.launch) {
      case AndroidLaunchAction.none:
        return;
      case AndroidLaunchAction.continueRun:
        if (currentProviderState == AndroidProviderState.ready) {
          await startTranslate();
        }
        return;
      case AndroidLaunchAction.stop:
        await _dispatchMomentOp('stop');
        return;
    }
  }

  Future<AndroidFlowStep?> _dispatchMomentOp(
    String op, {
    Map<String, Object?> extra = const <String, Object?>{},
  }) async {
    if (!_rustReady) {
      return null;
    }
    _lastError = null;
    _dispatching = true;
    // A paused run goes on under its own name.
    if (_runTextOf(op) case final text? when !_log.active) {
      _runText = text;
      _log.clear();
    }
    try {
      final elapsedMs = await _host.getElapsedRealtimeMs();
      _serviceWorking = await _host.isPatchServiceWorking();
      final payload = <String, Object?>{
        'op': op,
        'moment': <String, Object?>{
          'provider': currentProviderState.wire,
          'worker_running': _serviceWorking,
          'elapsed_ms': elapsedMs,
        },
        ...extra,
      };
      final raw = await _host.flow(jsonEncode(payload));
      final decoded = jsonDecode(raw);
      if (decoded is! Map<String, dynamic>) {
        return null;
      }
      final step = AndroidFlowStep.fromJson(decoded);
      _lastStep = step;
      await _handleFlowStep(step);
      await _refreshReopenState();
      return step;
    } catch (error) {
      _lastError = error.toString();
      return null;
    } finally {
      _dispatching = false;
      _notify();
    }
  }

  Future<void> _handleFlowStep(AndroidFlowStep step) async {
    switch (step.kind) {
      case AndroidFlowStepKind.start:
        final request = step.request;
        if (request == null) {
          return;
        }
        // A hidden screen cannot show the question, and its answer would never come.
        if (_appVisible) {
          try {
            await _host.askNotificationPermission();
          } catch (_) {
            // Best-effort on Android 13+; foreground service still runs if permission is denied.
          }
        }
        await _startWorker(request);
      case AndroidFlowStepKind.confirmFirstSetup:
        _route = AndroidScreenRoute.confirmFirstSetup;
        _log.pause('the player must agree to the first setup');
      case AndroidFlowStepKind.confirmSetupUpdate:
        _route = AndroidScreenRoute.confirmSetupUpdate;
        _log.pause('the game must finish its update');
      case AndroidFlowStepKind.awaitProvider:
        final strings = AceStrings(_locale);
        if (_provider == ShellProviderKind.shizuku &&
            step.providerState == AndroidProviderState.starting) {
          unawaited(_host.openShizuku());
        } else {
          _lastError = _providerUnavailableMessage(strings);
        }
      case AndroidFlowStepKind.end:
        _resultDuration = _log.elapsed;
        _stopTicker();
        _flowActive = false;
        _stopping = false;
        if (step.record != null) {
          _workerRecord = step.record;
        }
        // Nothing ran when the tap itself was refused; the card says why.
        if (_log.active) {
          _logEnd(step);
        }
        final strings = AceStrings(_locale);
        final recordError = step.record?.error;
        switch (step.endReason) {
          case 'result':
          case 'waiting':
          case 'stopped_safely':
          case 'needs_own_confirmation':
            break;
          case 'failed':
            _lastError = (recordError != null && recordError.isNotEmpty)
                ? _failureText(recordError, strings)
                : strings.workStoppedKeepTheGameClosedTryAgain;
          case 'provider_lost':
            _lastError = (recordError != null && recordError.isNotEmpty)
                ? recordError
                : (_provider == ShellProviderKind.root
                    ? strings.rootDisconnectedTryAgain
                    : strings.wirelessDisconnectedTryAgain);
          case 'provider_unavailable':
            _lastError = _providerUnavailableMessage(strings);
          case 'nothing_to_remove':
            _lastError = strings.nothingToRemoveOfficial;
          case 'nothing_left_to_recover':
            _lastError = strings.nothingLeftToRecover;
          case 'could_not_start':
            _lastError = strings.workCouldNotStartCheckProvider(
              provider: _providerName(strings),
            );
          case 'interrupted':
            _lastError = strings.workWasInterruptedTapStartToCheck;
          case 'several_runs':
            _lastError = strings.moreThanOneUnfinishedRunWasFound;
          case 'unreadable_progress':
            _lastError = strings.savedProgressCannotBeReadKeepThe;
          case 'stop_not_closed':
            _lastError = strings.recoveryNeedsAttention;
          default:
            if (recordError != null && recordError.isNotEmpty) {
              _lastError = _failureText(recordError, strings);
            }
        }
        await _postCompletionNotification(step, strings);
      case AndroidFlowStepKind.wait:
      case AndroidFlowStepKind.unknown:
        break;
    }
  }

  /// Start [request] in the patch service, or hold it when Android refuses the start.
  Future<void> _startWorker(Map<String, dynamic> request) async {
    final strings = AceStrings(_locale);
    // One run starts several workers: prepare, then patch. Its log and clock continue across them, and
    // across a wait for the player. Open the run here, before Android can refuse the start, because a
    // held start already runs the clock.
    final waited = _log.paused;
    if (waited) {
      _log.resume(_runText);
    } else if (!_log.active) {
      _log
        ..clear()
        ..start(_runText);
    }
    final bool started;
    try {
      started = await _host.startWorkerAction(
        requestJson: jsonEncode(request),
        provider: _provider,
        title: strings.communityPatcherHokAce,
        text: strings.statusWorking,
        cancelLabel: strings.stopSafely,
      );
    } on WorkerStartRefusedException {
      final alreadyHeld = _heldRequest != null;
      _heldRequest = request;
      if (!alreadyHeld && !_appVisible) {
        await _postHeldNotification(strings);
      }
      return;
    } catch (_) {
      _heldRequest = null;
      _logNotStarted(waited: waited);
      rethrow;
    }
    _heldRequest = null;
    if (started) {
      _runningRecord = null;
      _serviceWorking = true;
      _flowActive = true;
      _route = AndroidScreenRoute.running;
      _resultDuration = Duration.zero;
      _startTicker();
    } else {
      _logNotStarted(waited: waited);
      _lastError = strings.workCouldNotStartCheckProvider(
        provider: _providerName(strings),
      );
    }
  }

  void _logNotStarted({required bool waited}) {
    const detail = 'the work could not start';
    if (waited) {
      _log.pause(detail);
    } else {
      _log.end(ActivityOutcome.failed, detail);
    }
  }

  Future<void> _startHeldRequest() async {
    final request = _heldRequest;
    if (request == null || _disposed) {
      return;
    }
    _dispatching = true;
    try {
      await _startWorker(request);
      await _refreshReopenState();
    } catch (error) {
      _lastError = error.toString();
    } finally {
      _dispatching = false;
      _notify();
    }
  }

  /// Nothing else tells the player that the patch waits for them.
  Future<void> _postHeldNotification(AceStrings strings) async {
    try {
      await _host.postResultNotification(
        title: strings.communityPatcherHokAce,
        text: strings.errorClosePreserved,
        openGame: false,
        channelName: strings.patchResultsChannel,
        openGameLabel: strings.openGame,
      );
    } catch (_) {
      // Best-effort: the held step still starts when the patcher opens.
    }
  }

  Future<void> _postCompletionNotification(
    AndroidFlowStep step,
    AceStrings strings,
  ) async {
    try {
      if (step.endReason == 'result') {
        final record = step.record ?? _workerRecord;
        // Space freed leaves the game closed and is shown on the result card only.
        if (record?.status == 'space_freed') {
          return;
        }
        final isRemove = record?.action == 'remove';
        final title =
            isRemove ? strings.translationRemoved : strings.translationAdded;
        final text = formatAndroidCompletionText(
          record: record,
          provider: _provider,
          strings: strings,
        );
        await _host.postResultNotification(
          title: title,
          text: text,
          openGame: record?.launchAllowed ?? true,
          channelName: strings.patchResultsChannel,
          openGameLabel: strings.openGame,
        );
      } else if (step.endReason == 'failed' ||
          step.endReason == 'provider_lost' ||
          step.endReason == 'interrupted' ||
          step.endReason == 'stop_not_closed' ||
          step.endReason == 'unreadable_progress') {
        await _host.postResultNotification(
          title: strings.workStopped,
          text: strings.workStoppedNotification,
          openGame: false,
          channelName: strings.patchResultsChannel,
          openGameLabel: strings.openGame,
        );
      }
    } catch (_) {
      // Best-effort completion notification.
    }
  }

  /// What the player reads for a worker's [error]. The log keeps the original wording.
  String _failureText(String error, AceStrings strings) =>
      isInstallBlocked(error)
      ? strings.errorInstallBlocked
      : error;

  String _providerName(AceStrings strings) {
    return switch (_provider) {
      ShellProviderKind.wireless => strings.providerWireless,
      ShellProviderKind.shizuku => strings.providerShizuku,
      ShellProviderKind.root => strings.providerRoot,
    };
  }

  String _providerUnavailableMessage(AceStrings strings) {
    final env = _environment;
    return switch (_provider) {
      ShellProviderKind.wireless => (env != null && !env.wifiConnected)
          ? strings.wirelessNoWifi
          : (env != null && !env.wirelessPaired)
              ? strings.wirelessNotPaired
              : strings.wirelessSwitchedOff,
      ShellProviderKind.shizuku => strings.shizukuMustBeRunningStartItThen,
      ShellProviderKind.root => strings.rootNotRoot,
    };
  }

  void _handlePlatformEvent(AndroidPlatformEvent event) {
    switch (event.type) {
      case AndroidEventType.shizukuPermission:
      case AndroidEventType.shizukuBinder:
        unawaited(refreshState());
      case AndroidEventType.serviceCancel:
        if (_stopInFlight) {
          return;
        }
        _stopping = true;
        _notify();
        if (_rustReady) {
          _stopInFlight = true;
          unawaited(
            _dispatchMomentOp('stop').whenComplete(() {
              _stopInFlight = false;
            }),
          );
        }
      case AndroidEventType.serviceTimeout:
      case AndroidEventType.workerLost:
        _serviceWorking = false;
        _notify();
        if (_rustReady) {
          unawaited(advanceFlow());
        }
      case AndroidEventType.workerProgress:
        final line = event.line;
        if (line != null && line.isNotEmpty) {
          _log.add(line);
          _notify();
        }
      case AndroidEventType.workerFinished:
        _serviceWorking = false;
        final parsed = AndroidWorkerRecord.tryParse(event.record);
        if (parsed != null) {
          _workerRecord = parsed;
        }
        if (event.error != null && event.error!.isNotEmpty) {
          _lastError = _failureText(event.error!, AceStrings(_locale));
        }
        _notify();
        if (_rustReady) {
          unawaited(advanceFlow());
        }
      case AndroidEventType.launchShortcut:
        final shortcut = AndroidShortcutAction.fromWire(event.action);
        if (shortcut != null) {
          _pendingShortcut = shortcut;
          _notify();
        }
      case AndroidEventType.updateDownloadProgress:
        if (!updateBusy) {
          return;
        }
        if (event.phase == 'verifying') {
          _updatePhase = AndroidUpdatePhase.verifying;
          _updateDownloadPercent = 100;
          _updateDownloadProgress = null;
          _notify();
          return;
        }
        _updatePhase = AndroidUpdatePhase.downloading;
        int? percent = event.percent;
        if (percent == null &&
            event.received != null &&
            event.total != null &&
            event.total! > 0) {
          percent = ((event.received! * 100) / event.total!).round();
        }
        if (percent != null) {
          final clamped = percent.clamp(0, 100);
          _updateDownloadPercent = clamped;
          _updateDownloadProgress = clamped / 100.0;
        } else {
          _updateDownloadPercent = null;
          _updateDownloadProgress = null;
        }
        _notify();
      case AndroidEventType.updateInstallResult:
        _verifiedUpdateApkName = null;
        if (event.failed == true && _updateInfo != null) {
          _updateInfo = _updateInfo!.withError((strings) => strings.selfUpdateInstallFailed);
          _notify();
        }
      case AndroidEventType.unknown:
        break;
    }
  }

  /// Pure route mapping from Rust reopen state + foreground-service state + last step.
  @visibleForTesting
  static AndroidScreenRoute deriveScreenRoute({
    required AndroidReopenState reopen,
    required bool serviceWorking,
    AndroidFlowStep? lastStep,
  }) {
    if (lastStep?.kind == AndroidFlowStepKind.confirmFirstSetup) {
      return AndroidScreenRoute.confirmFirstSetup;
    }
    if (lastStep?.kind == AndroidFlowStepKind.confirmSetupUpdate) {
      return AndroidScreenRoute.confirmSetupUpdate;
    }
    if (serviceWorking || (reopen.active && lastStep?.kind != AndroidFlowStepKind.end)) {
      return AndroidScreenRoute.running;
    }
    switch (reopen.wait) {
      case AndroidSavedWait.storage:
        return AndroidScreenRoute.storageWait;
      case AndroidSavedWait.sourceDownloads:
        return AndroidScreenRoute.sourceDownloadsWait;
      case AndroidSavedWait.redownloadDownload:
        return AndroidScreenRoute.redownloadWait;
      case null:
        break;
    }
    switch (reopen.decisionStep) {
      case AndroidRouteStep.verify:
        return AndroidScreenRoute.emergencyRestore;
      case AndroidRouteStep.waitForDownloads:
        return AndroidScreenRoute.waitingForDownloads;
      case AndroidRouteStep.recoverPatch:
      case AndroidRouteStep.recoverSetup:
      case AndroidRouteStep.resolveStopped:
      case AndroidRouteStep.manual:
        return AndroidScreenRoute.stopCard;
      case AndroidRouteStep.continueRun:
        return AndroidScreenRoute.stopCard;
      case AndroidRouteStep.prepare:
        if (lastStep?.kind == AndroidFlowStepKind.end &&
            lastStep?.endReason == 'result') {
          return AndroidScreenRoute.completed;
        }
        if (reopen.pendingWork) {
          return AndroidScreenRoute.stopCard;
        }
        return AndroidScreenRoute.idle;
    }
  }

  /// Show the clock of the run while it works. A paused one stands still.
  void _startTicker() {
    if (_disposed) {
      return;
    }
    _elapsedTimer ??= Timer.periodic(const Duration(milliseconds: 500), (_) {
      if (_log.active && !_log.paused) {
        _notify();
      }
    });
  }

  void _stopTicker() {
    _elapsedTimer?.cancel();
    _elapsedTimer = null;
  }

  void _notify() {
    if (!_disposed) {
      notifyListeners();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    if (updateBusy) {
      unawaited(_host.cancelUpdateDownload());
    }
    if (_verifiedUpdateApkName != null) {
      final fileName = _verifiedUpdateApkName!;
      _verifiedUpdateApkName = null;
      unawaited(_host.deleteUpdateApk(fileName));
    }
    _stopTicker();
    unawaited(_eventSub?.cancel());
    _eventSub = null;
    super.dispose();
  }
}

/// Formats the localized completion text for an Android patch or remove result.
///
/// For patch runs with valid [AndroidWorkerRecord.counts], returns the
/// multi-line `completedCounts` / `completedCountsRoot` string (line 0 is the
/// verification summary; lines 1..4 are `"Label: Value"` count lines). When
/// counts are unavailable, falls back to `completedNoCounts` /
/// `completedNoCountsRoot`. Remove runs keep `removalVerified` /
/// `removalVerifiedRoot`.
String formatAndroidCompletionText({
  required AndroidWorkerRecord? record,
  required ShellProviderKind provider,
  required AceStrings strings,
}) {
  final isRemove = record?.action == 'remove';
  final isRoot = record?.root ?? (provider == ShellProviderKind.root);
  if (isRemove) {
    return isRoot ? strings.removalVerifiedRoot : strings.removalVerified;
  }
  final counts = record?.counts;
  if (counts != null) {
    return isRoot
        ? strings.completedCountsRoot(
            textTables: '${counts.textTables}',
            appliedTextures: '${counts.appliedTextures}',
            skippedTables: '${counts.skippedTables}',
            skippedTextures: '${counts.skippedTextures}',
          )
        : strings.completedCounts(
            textTables: '${counts.textTables}',
            appliedTextures: '${counts.appliedTextures}',
            skippedTables: '${counts.skippedTables}',
            skippedTextures: '${counts.skippedTextures}',
          );
  }
  return isRoot ? strings.completedNoCountsRoot : strings.completedNoCounts;
}
