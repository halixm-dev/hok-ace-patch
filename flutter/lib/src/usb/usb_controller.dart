import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import '../bridge/bridge_client.dart';
import '../generated/strings.g.dart';
import '../pc/pc_controller.dart';
import '../platform/windows_host.dart';
import '../settings/app_settings.dart';
import '../shared/activity_log.dart';
import 'adb_driver.dart';

const List<String> usbStepKeys = [
  'device',
  'apk',
  'access',
  'pull',
  'translate',
  'install',
  'restore',
];

String formatByteSize(int bytes) {
  if (bytes < 1024 * 1024 * 1024) {
    return '${(bytes / (1024 * 1024)).toStringAsFixed(0)} MB';
  }
  return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(1)} GB';
}

String usbStepName(AceStrings strings, String key) {
  return switch (key) {
    'device' => strings.stepDevice,
    'apk' => strings.stepApk,
    'access' => strings.stepAccess,
    'pull' => strings.stepPull,
    'translate' => strings.stepTranslate,
    'install' => strings.stepInstall,
    'restore' => strings.stepRestore,
    _ => key,
  };
}

bool holdsPristineDelta(String workDir) {
  final sep = Platform.pathSeparator;
  return File('$workDir${sep}pristine${sep}delta.bin').existsSync();
}

enum UsbStageTone { subtle, warning, success }

enum UsbResultKind { added, removed, cancelled, failed }

@immutable
class UsbAddedCounts {
  const UsbAddedCounts({
    required this.textTables,
    required this.appliedTextures,
    required this.skippedTables,
    required this.skippedTextures,
  });

  final int textTables;
  final int appliedTextures;
  final int skippedTables;
  final int skippedTextures;
}

@immutable
class UsbPromptRequest {
  const UsbPromptRequest({
    required this.jobId,
    required this.promptId,
    required this.kind,
    required this.planJson,
  });

  final String jobId;
  final String promptId;
  final BridgePromptKind kind;
  final String planJson;
}

@immutable
class UsbViewState {
  const UsbViewState({
    required this.tone,
    required this.heading,
    required this.detail,
    required this.items,
    required this.note,
    required this.errorText,
    required this.buttonText,
    required this.buttonEnabled,
    required this.showRecoverySendLog,
    required this.showActivitySendLog,
    required this.showActions,
    required this.showProgress,
    required this.showDiscardMissing,
  });

  final UsbStageTone tone;
  final String heading;
  final String detail;
  final List<String> items;
  final String note;
  final String? errorText;
  final String buttonText;
  final bool buttonEnabled;
  final bool showRecoverySendLog;
  final bool showActivitySendLog;
  final bool showActions;
  final bool showProgress;
  final bool showDiscardMissing;
}

(String, String) projectRecoveryAction({
  required AceStrings strings,
  required List<PendingRunSummary> pendingRuns,
  required bool pendingStop,
  required String? nextAction,
}) {
  final authorized =
      pendingRuns.length == 1 && pendingRuns[0].kind == 'authorized';
  if (!authorized) {
    return (strings.checkSavedWork, strings.attentionCheckSavedWork);
  }
  var recordStop = false;
  try {
    final decoded = jsonDecode(pendingRuns[0].recordJson);
    if (decoded is Map<String, dynamic>) {
      final record = decoded['record'];
      if (record is Map<String, dynamic>) {
        recordStop = record['stop_requested'] == true;
      }
    }
  } catch (_) {
    // Ignore malformed JSON and fall back to pendingStop.
  }
  if (pendingStop || recordStop) {
    return (strings.finishStoppingSafely, strings.attentionStopSaved);
  }
  if (nextAction == 'restore_normal') {
    return (strings.restoreGameApp, strings.attentionRestoreNormal);
  }
  return (strings.continueSavedWork, strings.attentionSavedAction);
}

UsbViewState projectUsbView({
  required AceStrings strings,
  required bool busy,
  required bool closing,
  required bool stopping,
  required bool stopSaved,
  required String? runState,
  required UsbResultKind? resultKind,
  required UsbAddedCounts? addedCounts,
  required int removedCount,
  required PcErrorInfo? error,
  required bool pendingWork,
  required List<PendingRunSummary> pendingRuns,
  required bool pendingStop,
  required String? nextAction,
  required bool connected,
  required String blocker,
  required String? usbStatus,
  required bool driverBusy,
  bool foreignBase = false,
}) {
  var tone = UsbStageTone.subtle;
  var heading = '';
  var detail = '';
  var items = const <String>[];
  var note = '';
  var action = '';
  String? errorText;

  if (busy) {
    if (closing) {
      heading = strings.closingSafely;
    } else if (stopping) {
      heading =
          stopSaved ? strings.stoppingSafely : strings.savingStopRequest;
    } else if (runState == 'restoring') {
      heading = strings.restoringYourGame;
    } else if (runState == 'waiting') {
      heading = strings.waitingForYou;
    } else if (runState == 'continuing') {
      heading = strings.continuingSavedWork;
    } else {
      heading = strings.workingOnYourGame;
    }
    detail = closing ? strings.closeContinuationNote : strings.usbRunningHint;
  } else if (pendingWork &&
      resultKind != UsbResultKind.added &&
      resultKind != UsbResultKind.removed) {
    tone = UsbStageTone.warning;
    heading = strings.recoveryNeedsAttention;
    final (recAction, recDetail) = projectRecoveryAction(
      strings: strings,
      pendingRuns: pendingRuns,
      pendingStop: pendingStop,
      nextAction: nextAction,
    );
    action = recAction;
    detail = recDetail;
    if (resultKind == UsbResultKind.failed) {
      errorText = error != null ? error.format(strings) : strings.unexpectedError;
      // Recovery installs the game app again, then continues the saved work. A saved stop keeps
      // its own button.
      if (error != null &&
          error.keys.contains('error_install_blocked') &&
          action != strings.finishStoppingSafely) {
        action = strings.tryInstallationAgain;
      }
    }
  } else if (resultKind == UsbResultKind.cancelled) {
    heading = strings.workStopped;
  } else if (resultKind == UsbResultKind.added) {
    tone = UsbStageTone.success;
    heading = strings.translationAdded;
    final counts = addedCounts ??
        const UsbAddedCounts(
          textTables: 0,
          appliedTextures: 0,
          skippedTables: 0,
          skippedTextures: 0,
        );
    items = strings
        .appliedCounts(
          textTables: '${counts.textTables}',
          appliedTextures: '${counts.appliedTextures}',
          skippedTables: '${counts.skippedTables}',
          skippedTextures: '${counts.skippedTextures}',
        )
        .split('\n');
    note = foreignBase
        ? '${strings.resultOpenGame}\n${strings.mobileForeignInstalledNote}'
        : strings.resultOpenGame;
  } else if (resultKind == UsbResultKind.removed) {
    tone = UsbStageTone.success;
    heading = strings.translationRemoved;
    items = [
      if (removedCount > 0)
        strings.originalFilesRestored(count: '$removedCount')
      else
        strings.alreadyUntranslated,
    ];
    note = foreignBase
        ? '${strings.removedLoginNote}\n${strings.mobileForeignRemoveNote}'
        : strings.removedLoginNote;
  } else if (resultKind == UsbResultKind.failed) {
    tone = UsbStageTone.warning;
    heading = strings.workStopped;
    errorText = error != null ? error.format(strings) : strings.unexpectedError;
  } else {
    final choosing = usbStatus == 'multiple';
    heading = connected
        ? strings.usbReadyHeading
        : choosing
        ? strings.deviceChooseHeading
        : strings.usbWaitingHeading;
    detail = blocker.isNotEmpty
        ? blocker
        : connected
        ? strings.usbReadyHint
        : choosing
        ? ''
        : strings.usbWaitingHint;
  }

  final againText = switch (resultKind) {
    UsbResultKind.added || UsbResultKind.removed => strings.runAgain,
    UsbResultKind.failed => strings.tryAgain,
    UsbResultKind.cancelled || null => null,
  };
  final buttonText =
      action.isNotEmpty ? action : (againText ?? strings.start);
  final ready = blocker.isEmpty && (usbStatus == null || connected);
  final recoveryExport = pendingWork && !busy;
  final showDiscardMissing = !busy &&
      pendingWork &&
      resultKind == UsbResultKind.failed &&
      error != null &&
      error.keys.length == 1 &&
      error.keys[0] == 'error_run_missing';

  return UsbViewState(
    tone: tone,
    heading: heading,
    detail: detail,
    items: items,
    note: note,
    errorText: errorText,
    buttonText: buttonText,
    buttonEnabled: !driverBusy && (pendingWork || ready),
    showRecoverySendLog: recoveryExport,
    showActivitySendLog: !recoveryExport && errorText == null,
    showActions: !busy,
    showProgress: busy,
    showDiscardMissing: showDiscardMissing,
  );
}

class UsbController extends ChangeNotifier {
  UsbController({
    required BridgeClient bridge,
    required HostPlatform host,
    required AppSettingsStore settings,
    required AppEnvironment environment,
    AdbDriverInstaller? driverInstaller,
    this.onForcePhone,
    this.onSyncWorkDir,
    this.onSyncLocale,
    this.onCheckExternalBusy,
    this.freeSpaceOverrideBytes,
    this.producerJsonOverride,
    this.adbPathOverride,
    ValueChanged<String>? onLog,
    DateTime Function()? now,
  })  : _bridge = bridge,
        _host = host,
        _settings = settings,
        _environment = environment,
        _driverInstaller =
            driverInstaller ?? WindowsAdbDriverInstaller(bridge: bridge),
        _workDir = environment.defaultWorkDir,
        _log = ActivityLog(onLine: onLog, now: now);

  final BridgeClient _bridge;
  final HostPlatform _host;
  final AppSettingsStore _settings;
  final AppEnvironment _environment;
  final AdbDriverInstaller _driverInstaller;

  final VoidCallback? onForcePhone;
  final ValueChanged<String>? onSyncWorkDir;
  final ValueChanged<AceLocale>? onSyncLocale;
  final bool Function()? onCheckExternalBusy;
  final int? freeSpaceOverrideBytes;
  final String? producerJsonOverride;
  final String? adbPathOverride;

  String _workDir;
  AceLocale _language = AceLocale.en;
  bool _busy = false;
  bool _closing = false;
  bool _stopping = false;
  bool _stopSaved = false;
  bool _pendingStop = false;
  bool _pendingWork = false;
  List<PendingRunSummary> _pendingRuns = const [];
  String? _runState;
  String? _nextAction;
  int _stepIndex = 0;
  String _operationLine = '';
  double? _progressFraction;
  UsbResultKind? _resultKind;
  UsbAddedCounts? _addedCounts;
  int _removedCount = 0;
  bool _foreignBase = false;
  PcErrorInfo? _error;
  bool _connected = false;
  String? _usbStatus;
  bool _adbFailed = false;
  String? _loggedPhone;
  List<UsbPhone> _phones = const [];
  String? _chosenSerial;
  bool _usbPolling = false;
  bool _driverBusy = false;
  int? _driverResultCode;
  int? _freeBytes;
  bool _holdsDelta = false;
  String? _activeJobId;
  int _jobCounter = 0;
  UsbPromptRequest? _activePrompt;
  String _runText = '';
  static const String _stopText = 'stop safely';
  Timer? _pollTimer;
  final ActivityLog _log;

  String get workDir => _workDir;
  AceLocale get language => _language;
  bool get busy => _busy;
  bool get closing => _closing;
  bool get stopping => _stopping;
  bool get stopSaved => _stopSaved;
  bool get pendingStop => _pendingStop;
  bool get pendingWork => _pendingWork;
  List<PendingRunSummary> get pendingRuns => _pendingRuns;
  String? get runState => _runState;
  String? get nextAction => _nextAction;
  int get stepIndex => _stepIndex;
  String get operationLine => _operationLine;
  double? get progressFraction => _progressFraction;
  UsbResultKind? get resultKind => _resultKind;
  UsbAddedCounts? get addedCounts => _addedCounts;
  int get removedCount => _removedCount;
  bool get foreignBase => _foreignBase;
  PcErrorInfo? get error => _error;
  bool get connected => _connected;
  String? get usbStatus => _usbStatus;
  bool get driverBusy => _driverBusy;
  int? get driverResultCode => _driverResultCode;
  int? get freeBytes => _freeBytes;
  bool get holdsDelta => _holdsDelta;
  UsbPromptRequest? get activePrompt => _activePrompt;
  String get logText => _log.text;

  bool get _externalBusy => onCheckExternalBusy?.call() ?? false;

  String get _effectiveAdbPath =>
      adbPathOverride ?? _environment.adbPathOverride ?? '';

  String stepLineText(AceStrings strings) {
    final index = _stepIndex.clamp(0, usbStepKeys.length - 1);
    return usbStepName(strings, usbStepKeys[index]);
  }

  String deviceStatusText(AceStrings strings) {
    if (_usbStatus == 'device') {
      return strings.usbConnected;
    }
    if (_usbStatus == 'unauthorized') {
      return strings.deviceAllowUsbDebugging;
    }
    if (_usbStatus == 'multiple') {
      return strings.deviceNotChosen;
    }
    if (_usbStatus == 'offline') {
      return strings.deviceOffline;
    }
    if (_adbFailed) {
      return strings.deviceAdbFailed;
    }
    return strings.deviceNotConnected;
  }

  /// The phones to choose from, or none while there is nothing to choose. A chosen phone that is gone does
  /// not pass its place to the one that is left: the player chooses again.
  List<UsbPhone> get phoneChoices =>
      !_pendingWork && (_phones.length > 1 || _usbStatus == 'multiple')
      ? _phones
      : const [];
  String? get chosenSerial => _chosenSerial;

  /// A run started now would wait for a phone that the player cannot choose until it stops.
  bool get needsPhoneChoice => _usbStatus == 'multiple';

  void choosePhone(UsbPhone phone) {
    if (_busy || _driverBusy || _closing || _chosenSerial == phone.serial) {
      return;
    }
    _chosenSerial = phone.serial;
    _log.note('phone chosen: ${phone.model}, ${phone.state}');
    _usbStatus = phone.state;
    _connected = phone.state == 'device';
    notifyListeners();
  }

  String? _statusOf(UsbPollResult poll) {
    if (_chosenSerial == null || poll.phones.isEmpty) {
      return poll.status;
    }
    for (final phone in poll.phones) {
      if (phone.serial == _chosenSerial) {
        return phone.state;
      }
    }
    return 'multiple';
  }

  /// A driver helps only while adb runs and sees no phone at all.
  bool get offersDriver => _usbStatus == 'missing';

  String blockerText(AceStrings strings) {
    if (_freeBytes == null) {
      return strings.driveNotAvailable;
    }
    if (_freeBytes! < minFreeBytes) {
      final gb = (_freeBytes! / (1024 * 1024 * 1024)).toStringAsFixed(1);
      return strings.driveFreeNotEnough(
        free: gb,
        need: '${minFreeBytes ~/ (1024 * 1024 * 1024)}',
      );
    }
    return '';
  }

  String? driverStatusText(AceStrings strings) {
    if (_driverBusy) {
      return strings.usbDriverRunning;
    }
    final code = _driverResultCode;
    if (code == null) {
      return null;
    }
    return switch (adbDriverOutcomeForCode(code)) {
      AdbDriverOutcome.installed => strings.usbDriverInstalled,
      AdbDriverOutcome.restart => strings.usbDriverRestart,
      AdbDriverOutcome.cancelled => strings.usbDriverCancelled,
      AdbDriverOutcome.failed => strings.usbDriverFailed,
    };
  }

  bool get driverFailed =>
      !_driverBusy &&
      _driverResultCode != null &&
      adbDriverOutcomeForCode(_driverResultCode!) == AdbDriverOutcome.failed;

  UsbViewState buildView(AceStrings strings) {
    return projectUsbView(
      strings: strings,
      busy: _busy,
      closing: _closing,
      stopping: _stopping,
      stopSaved: _stopSaved,
      runState: _runState,
      resultKind: _resultKind,
      addedCounts: _addedCounts,
      removedCount: _removedCount,
      error: _error,
      pendingWork: _pendingWork,
      pendingRuns: _pendingRuns,
      pendingStop: _pendingStop,
      nextAction: _nextAction,
      connected: _connected,
      blocker: blockerText(strings),
      usbStatus: _usbStatus,
      driverBusy: _driverBusy,
      foreignBase: _foreignBase,
    );
  }

  /// The log on disk also says which step ran, which the screen shows in other ways.
  void _logStep(JobEvent event) {
    final step = switch (event) {
      JobEvent_Step(:final key, :final state, :final detail) =>
        'step $key $state $detail',
      JobEvent_Phase(:final state, :final nextAction) =>
        'phase $state, next $nextAction',
      JobEvent_Device(:final name, :final release, :final connected) =>
        'phone $name, Android $release, connected $connected',
      JobEvent_Prompt(:final kind) => 'asked $kind',
      JobEvent_Status(:final status) => 'status $status',
      _ => null,
    };
    if (step != null) {
      _log.note(step);
    }
  }

  Future<void> initialize({
    String? workDir,
    AceLocale? language,
  }) async {
    if (workDir != null && workDir.isNotEmpty) {
      _workDir = workDir;
    }
    if (language != null) {
      _language = language;
    }
    await refreshWorkDir();
  }

  void syncLocale(AceLocale locale) {
    if (_language == locale) {
      return;
    }
    _language = locale;
    notifyListeners();
  }

  Future<void> syncWorkDir(String path) async {
    if (_workDir == path) {
      return;
    }
    _workDir = path;
    await refreshWorkDir();
  }

  Future<void> refreshWorkDir() async {
    _freeBytes =
        freeSpaceOverrideBytes ?? await _host.freeSpaceBytes(_workDir);
    _holdsDelta = holdsPristineDelta(_workDir);
    notifyListeners();
  }

  Future<bool> discoverSavedWork() async {
    if (_busy || _closing || _driverBusy) {
      return false;
    }
    try {
      final pending = await _bridge.discoverPendingRuns(
        stateDir: _environment.effectiveStateDir,
        workDir: _workDir,
      );
      _pendingRuns = pending;
      _pendingWork = pending.isNotEmpty;
      if (pending.isNotEmpty) {
        onForcePhone?.call();
      }
      if (pending.length == 1 && pending[0].kind == 'authorized') {
        final saved = pending[0];
        if (saved.root.isNotEmpty) {
          _workDir = saved.root;
          onSyncWorkDir?.call(saved.root);
        }
        final savedLanguage = saved.language;
        if (savedLanguage != null && savedLanguage.isNotEmpty) {
          final locale = AceLocale.fromCode(savedLanguage);
          _language = locale;
          onSyncLocale?.call(locale);
        }
        await refreshWorkDir();
      } else if (pending.isNotEmpty) {
        _resultKind = UsbResultKind.failed;
        _error = PcErrorInfo(
          keys: const ['error_run_pending'],
          values: {'detail': pending[0].root},
          detail: pending[0].root,
        );
        _log.end(ActivityOutcome.failed, pending[0].root);
        notifyListeners();
      } else {
        notifyListeners();
      }
      return _pendingWork;
    } on BridgeError catch (err) {
      _pendingWork = true;
      _pendingRuns = const [];
      onForcePhone?.call();
      _resultKind = UsbResultKind.failed;
      _error = PcErrorInfo.fromBridgeError(err);
      _log.end(ActivityOutcome.failed, err.detail);
      notifyListeners();
      return true;
    }
  }

  Future<bool> settingsAvailable() async {
    try {
      final pending = await _bridge.discoverPendingRuns(
        stateDir: _environment.effectiveStateDir,
        workDir: _workDir,
      );
      if (pending.isNotEmpty) {
        _pendingRuns = pending;
        _pendingWork = true;
        onForcePhone?.call();
        _resultKind = UsbResultKind.failed;
        _error = PcErrorInfo(
          keys: const ['error_run_pending'],
          values: {'detail': pending[0].root},
          detail: pending[0].root,
        );
        notifyListeners();
        return false;
      }
      return true;
    } on BridgeError catch (err) {
      _pendingWork = true;
      onForcePhone?.call();
      _resultKind = UsbResultKind.failed;
      _error = PcErrorInfo.fromBridgeError(err);
      notifyListeners();
      return false;
    }
  }

  Future<void> pollUsbOnce() async {
    if (_closing || _busy || _driverBusy || _usbPolling) {
      return;
    }
    _usbPolling = true;
    final probedWork = _workDir;
    try {
      final poll = await _bridge.pollUsbStatus(
        workDir: probedWork,
        resourcesDir: _environment.resourcesDir,
        adbPathOverride: _effectiveAdbPath.isEmpty ? null : _effectiveAdbPath,
      );
      if (_busy || _driverBusy || probedWork != _workDir) {
        return;
      }
      _logPhone(poll);
      final status = _statusOf(poll);
      final adbFailed = status == null;
      if (status != _usbStatus ||
          adbFailed != _adbFailed ||
          !listEquals(poll.phones, _phones) ||
          _connected != (status == 'device')) {
        _usbStatus = status;
        _adbFailed = adbFailed;
        _phones = poll.phones;
        _connected = status == 'device';
        notifyListeners();
      }
    } finally {
      _usbPolling = false;
    }
  }

  /// The log on disk says what adb sees each time that changes, so a log sent before any run can still
  /// tell why no phone was found.
  void _logPhone(UsbPollResult poll) {
    final line = switch (poll) {
      UsbPollResult(status: null, :final detail) => 'adb cannot run: $detail',
      UsbPollResult(:final status, detail: '') => 'phone $status',
      UsbPollResult(:final status, :final detail) => 'phone $status ($detail)',
    };
    if (line != _loggedPhone) {
      _loggedPhone = line;
      _log.note(line);
    }
  }

  void startUsbPolling({Duration interval = const Duration(seconds: 2)}) {
    _pollTimer?.cancel();
    pollUsbOnce();
    _pollTimer = Timer.periodic(interval, (_) {
      pollUsbOnce();
    });
  }

  void stopUsbPolling() {
    _pollTimer?.cancel();
    _pollTimer = null;
  }

  Future<void> chooseWorkDir(AceStrings strings) async {
    if (_busy || _externalBusy || _driverBusy || _closing) {
      return;
    }
    if (!await settingsAvailable()) {
      return;
    }
    final dir = Directory(_workDir);
    final initialDir = dir.existsSync() ? dir.path : dir.parent.path;
    final chosen = await _host.pickDirectory(
      title: strings.chooseFolderTitle,
      initialDir: initialDir,
    );
    if (chosen == null || chosen.isEmpty) {
      return;
    }
    final sep = Platform.pathSeparator;
    final normalized = chosen.endsWith(sep) && chosen.length > 3
        ? chosen.substring(0, chosen.length - 1)
        : chosen;
    final leaf = normalized.split(RegExp(r'[/\\]')).last;
    final nextWork = leaf == 'HOK ACE Patcher Data'
        ? normalized
        : '$normalized${sep}HOK ACE Patcher Data';
    await selectWorkDir(nextWork);
  }

  Future<void> selectWorkDir(String path) async {
    _workDir = path;
    onSyncWorkDir?.call(path);
    await _settings.save(workDir: path);
    await refreshWorkDir();
  }

  Future<void> installDriver() async {
    if (_busy || _driverBusy || _closing || _externalBusy) {
      return;
    }
    _driverBusy = true;
    // Say what adb sees after the installer too, also when that is the same.
    _loggedPhone = null;
    _log.note('Universal ADB Driver installer started');
    notifyListeners();
    try {
      final code = await _driverInstaller.install();
      _driverResultCode = code;
      _log.add('Universal ADB Driver installer exited with code $code.');
    } catch (err) {
      _driverResultCode = -1;
      _log.add(err.toString());
    } finally {
      _driverBusy = false;
      notifyListeners();
      if (_closing && !_busy) {
        await _host.closeWindow();
      }
    }
  }

  Future<void> mainAction(AceStrings strings) async {
    if (_pendingWork) {
      await recover(strings);
    } else {
      await start(strings: strings, remove: false);
    }
  }

  Future<void> recover(AceStrings strings) async {
    if (_busy || _closing || _driverBusy || _externalBusy) {
      return;
    }
    List<PendingRunSummary> pending;
    try {
      pending = await _bridge.discoverPendingRuns(
        stateDir: _environment.effectiveStateDir,
        workDir: _workDir,
      );
    } on BridgeError catch (err) {
      _pendingRuns = const [];
      _pendingWork = true;
      _resultKind = UsbResultKind.failed;
      _error = PcErrorInfo.fromBridgeError(err);
      _log.end(ActivityOutcome.failed, err.detail);
      notifyListeners();
      return;
    }
    _pendingRuns = pending;
    _pendingWork = pending.isNotEmpty;
    if (pending.isEmpty) {
      _resultKind = null;
      _error = null;
      notifyListeners();
      return;
    }
    final isRemove = pending[0].action == 'remove';
    await start(strings: strings, remove: isRemove, recoveryOnly: true);
  }

  Future<void> discardMissingRuns() async {
    if (_busy || _closing || _driverBusy) {
      return;
    }
    try {
      final removed = await _bridge.discardMissingRuns(
        stateDir: _environment.effectiveStateDir,
      );
      for (final root in removed) {
        _log.add('Aborted missing saved work record: $root');
      }
      _resultKind = null;
      _error = null;
      _pendingStop = false;
      await discoverSavedWork();
      await refreshWorkDir();
    } on BridgeError catch (err) {
      _pendingRuns = const [];
      _pendingWork = true;
      _resultKind = UsbResultKind.failed;
      _error = PcErrorInfo.fromBridgeError(err);
      _log.end(ActivityOutcome.failed, err.detail);
      notifyListeners();
    }
  }

  Future<void> start({
    required AceStrings strings,
    required bool remove,
    bool recoveryOnly = false,
  }) async {
    if (_busy || _driverBusy || _closing || _externalBusy) {
      return;
    }
    // The chosen phone can go while the player confirms. Saved work knows its own phone.
    if (needsPhoneChoice && !recoveryOnly) {
      return;
    }
    final jobId = 'usb-${++_jobCounter}';
    _activeJobId = jobId;
    _busy = true;
    _stopping = _pendingStop;
    _stopSaved = false;
    _runState = null;
    _nextAction = null;
    _resultKind = null;
    _addedCounts = null;
    _removedCount = 0;
    _foreignBase = false;
    _error = null;
    _stepIndex = 0;
    _operationLine = '';
    _progressFraction = 0.0;
    _activePrompt = null;
    _runText = recoveryOnly
        ? 'recover saved work'
        : remove
        ? 'remove translation'
        : 'add translation';
    _log.start(_runText);
    notifyListeners();

    final request = WindowsPhoneRequest(
      stateDir: _environment.effectiveStateDir,
      adbPath: _effectiveAdbPath,
      workDir: _workDir,
      resourcesDir: _environment.resourcesDir,
      language: _language == AceLocale.id
          ? BridgeLanguage.id
          : BridgeLanguage.en,
      remove: remove,
      recoveryOnly: recoveryOnly,
      explicitRetry: _pendingWork,
      // The phone on screen, so that one connected a moment later cannot take its place or hold up the run.
      selectedSerial:
          _chosenSerial ?? (_phones.length == 1 ? _phones[0].serial : null),
      producerJson: producerJsonOverride,
      freeSpaceOverrideBytes: freeSpaceOverrideBytes != null
          ? BigInt.from(freeSpaceOverrideBytes!)
          : null,
      initialStopRequested: _pendingStop,
    );

    var completed = false;
    try {
      await for (final event in _bridge.runWindowsPhoneWorkflow(
        jobId: jobId,
        request: request,
      )) {
        _logStep(event);
        switch (event) {
          case JobEvent_Log(:final message):
            _log.add(message);
            notifyListeners();
          case JobEvent_Status(:final status):
            _operationLine = status;
            notifyListeners();
          case JobEvent_Step(:final key, :final state, :final detail):
            _operationLine = detail;
            final idx = usbStepKeys.indexOf(key);
            if (idx >= 0) {
              if (state == 'active') {
                _stepIndex = idx;
                _progressFraction = null;
              } else if (state == 'done' || state == 'skipped') {
                _progressFraction = (idx + 1) / usbStepKeys.length;
              }
            }
            notifyListeners();
          case JobEvent_Progress(:final done, :final total):
            if (total > BigInt.zero) {
              _progressFraction =
                  (done.toDouble() / total.toDouble()).clamp(0.0, 1.0);
              _operationLine = strings.progressItems(
                done: '$done',
                total: '$total',
              );
            } else {
              _progressFraction = null;
            }
            notifyListeners();
          case JobEvent_PullProgress(
              :final bytesDone,
              :final bytesPerSecond,
            ):
            _progressFraction = null;
            final formattedDone = formatByteSize(bytesDone.toInt());
            if (bytesPerSecond > 0) {
              final rateMb =
                  (bytesPerSecond / (1024 * 1024)).toStringAsFixed(1);
              _operationLine = strings.progressBytesRate(
                done: formattedDone,
                rate: rateMb,
              );
            } else {
              _operationLine = strings.progressBytesRead(done: formattedDone);
            }
            notifyListeners();
          case JobEvent_Device(:final name, :final release, :final connected):
            _connected = connected;
            _usbStatus = connected ? 'device' : _usbStatus;
            if (connected) {
              _operationLine = strings.deviceConnected(
                name: name,
                release: release,
              );
            }
            notifyListeners();
          case JobEvent_Phase(:final state, :final nextAction):
            _runState = state;
            _nextAction = nextAction;
            if (nextAction == 'connect_saved_phone') {
              _operationLine = strings.connectSavedPhone;
              // A Stop already goes on without the phone.
              if (!_stopping && !_closing) {
                _log.pause('the saved phone must be connected');
              }
            } else if (nextAction == 'setup_consent') {
              _operationLine = strings.waitingSetupConsent;
            } else if (nextAction == 'downloads_finished') {
              _operationLine = strings.waitingDownloadsDetail;
            } else if (state == 'continuing') {
              _log.resume(_runText);
            }
            notifyListeners();
          case JobEvent_Prompt(:final promptId, :final kind, :final planJson):
            _activePrompt = UsbPromptRequest(
              jobId: jobId,
              promptId: promptId,
              kind: kind,
              planJson: planJson,
            );
            _log.pause(switch (kind) {
              BridgePromptKind.setupConsent =>
                'the player must agree to the first setup',
              BridgePromptKind.downloadsWait => 'the game must finish its update',
            });
            notifyListeners();
          case JobEvent_Completed(:final reportJson):
            completed = true;
            _activePrompt = null;
            await _handleCompleted(
              strings: strings,
              remove: remove,
              reportJson: reportJson,
            );
          case JobEvent_Failed(:final error):
            completed = true;
            _activePrompt = null;
            _handleFailed(error);
        }
      }
      if (!completed) {
        const detail = 'Workflow stream ended unexpectedly';
        _resultKind = UsbResultKind.failed;
        _error = const PcErrorInfo(
          keys: ['unexpected_error'],
          values: {},
          detail: detail,
        );
        _log.end(ActivityOutcome.failed, detail);
      }
    } on BridgeError catch (err) {
      _activePrompt = null;
      _handleFailed(err);
    } catch (err) {
      _activePrompt = null;
      _resultKind = UsbResultKind.failed;
      _error = PcErrorInfo(
        keys: const ['unexpected_error'],
        values: {'detail': err.toString()},
        detail: err.toString(),
      );
      _log.end(ActivityOutcome.failed, '$err');
    } finally {
      _busy = false;
      _activeJobId = null;
      _activePrompt = null;
      await _reconcileAfterRun();
      await refreshWorkDir();
      notifyListeners();
      if (_closing && !_driverBusy) {
        await _host.closeWindow();
      }
    }
  }

  Future<void> _handleCompleted({
    required AceStrings strings,
    required bool remove,
    required String reportJson,
  }) async {
    final decoded = jsonDecode(reportJson);
    if (decoded is Map<String, dynamic> &&
        decoded['nothing_to_recover'] == true) {
      _resultKind = null;
      _foreignBase = false;
      _error = null;
      _log.end(ActivityOutcome.finished, 'nothing left to recover');
      return;
    }
    _pendingStop = false;
    _foreignBase =
        decoded is Map<String, dynamic> && decoded['foreign_base'] == true;
    final removedList =
        decoded is Map<String, dynamic> ? decoded['removed'] : null;
    final packagesList =
        decoded is Map<String, dynamic> ? decoded['packages'] : null;
    final inferredRemove = remove ||
        (removedList is List &&
            (packagesList == null ||
                (packagesList is List && packagesList.isEmpty)));
    if (inferredRemove) {
      final count = removedList is List ? removedList.length : 0;
      _resultKind = UsbResultKind.removed;
      _removedCount = count;
      _log.end(
        ActivityOutcome.finished,
        translationRemovedDetail(count),
      );
      return;
    }
    final counts = await _bridge.resultCounts(reportJson);
    final textTables = counts['text_tables'] ?? 0;
    final appliedTextures = counts['applied_textures'] ?? 0;
    final skippedTables = counts['skipped_tables'] ?? 0;
    final skippedTextures = counts['skipped_textures'] ?? 0;
    _resultKind = UsbResultKind.added;
    _addedCounts = UsbAddedCounts(
      textTables: textTables,
      appliedTextures: appliedTextures,
      skippedTables: skippedTables,
      skippedTextures: skippedTextures,
    );
    _log.end(
      ActivityOutcome.finished,
      translationAddedDetail(
        textTables: textTables,
        appliedTextures: appliedTextures,
        skippedTables: skippedTables,
        skippedTextures: skippedTextures,
      ),
    );
  }

  void _handleFailed(BridgeError error) {
    _foreignBase = false;
    final isCancelled =
        error.keys.length == 1 && error.keys[0] == 'error_cancelled';
    if (isCancelled) {
      _resultKind = UsbResultKind.cancelled;
      _pendingStop = false;
      _error = null;
      _log.end(ActivityOutcome.stopped, stoppedSafelyDetail);
      return;
    }
    _resultKind = UsbResultKind.failed;
    _error = PcErrorInfo.fromBridgeError(error);
    _log
      ..end(ActivityOutcome.failed, error.detail)
      ..note('failed with ${error.keys.join(', ')}');
  }

  Future<void> _reconcileAfterRun() async {
    try {
      _pendingRuns = await _bridge.discoverPendingRuns(
        stateDir: _environment.effectiveStateDir,
        workDir: _workDir,
      );
      _pendingWork = _pendingRuns.isNotEmpty;
    } on BridgeError {
      _pendingRuns = const [];
      _pendingWork = true;
    }
    if (!_pendingWork && _runState == null) {
      _pendingStop = false;
    }
  }

  Future<void> respondPrompt(bool approved) async {
    final prompt = _activePrompt;
    if (prompt == null) {
      return;
    }
    _activePrompt = null;
    _log.resume(approved ? _runText : _stopText);
    notifyListeners();
    await _bridge.respondWindowsPrompt(
      jobId: prompt.jobId,
      promptId: prompt.promptId,
      approved: approved,
    );
  }

  Future<void> stopSafely(AceStrings strings) async {
    if (!_busy || _stopping || _closing) {
      return;
    }
    _stopping = true;
    _pendingStop = true;
    _activePrompt = null;
    _log.resume(_stopText);
    notifyListeners();
    final jobId = _activeJobId;
    if (jobId == null) {
      return;
    }
    try {
      final durable = await _bridge.requestWindowsStop(jobId);
      if (durable) {
        _stopSaved = true;
        _operationLine = strings.waitingOperationBoundary;
      }
    } catch (err) {
      _log.add(err.toString());
      _operationLine = strings.controlSaveFailed;
    }
    notifyListeners();
  }

  Future<void> requestClose(AceStrings strings) async {
    if (_closing) {
      return;
    }
    _closing = true;
    _activePrompt = null;
    _log.resume(_stopText);
    notifyListeners();
    if (_busy) {
      final jobId = _activeJobId;
      if (jobId != null) {
        try {
          final durable = await _bridge.requestWindowsClose(jobId);
          if (durable) {
            _operationLine = strings.waitingOperationBoundary;
          }
        } catch (err) {
          _closing = false;
          _log.add(err.toString());
          _operationLine = strings.controlSaveFailed;
        }
      }
      notifyListeners();
      return;
    }
    if (!_driverBusy) {
      await _host.closeWindow();
    }
  }

  @override
  void dispose() {
    stopUsbPolling();
    super.dispose();
  }
}
