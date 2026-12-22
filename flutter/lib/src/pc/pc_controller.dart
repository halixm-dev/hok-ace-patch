import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import '../bridge/bridge_client.dart';
import '../generated/strings.g.dart';
import '../platform/windows_host.dart';
import '../settings/app_settings.dart';
import '../shared/time_format.dart';

export '../shared/time_format.dart' show elapsedText;

const String pcStateInstalled = 'installed';
const String pcStateNotInstalled = 'not_installed';
const String pcStateReplaced = 'replaced_by_update';
const String pcStatePartly = 'partly_installed';
const String pcStateForeign = 'foreign';
const String pcStateRedownloadWaiting = 'redownload_waiting';

const int minFreeBytes = 8 * 1024 * 1024 * 1024;
const int pcMinFreeSameDriveBytes = 4 * 1024 * 1024 * 1024;
const int pcMinFreeWorkCrossDriveBytes = 5 * 1024 * 1024 * 1024;
const int pcMinFreeGameCrossDriveBytes = 2 * 1024 * 1024 * 1024;

final RegExp _windowsDrivePrefix = RegExp(r'^([A-Za-z]):');

bool _sameWindowsDrive(String? a, String? b) {
  if (a == null || b == null) {
    return false;
  }
  final aMatch = _windowsDrivePrefix.firstMatch(a.trim());
  final bMatch = _windowsDrivePrefix.firstMatch(b.trim());
  if (aMatch == null || bMatch == null) {
    return false;
  }
  return aMatch.group(1)!.toUpperCase() == bMatch.group(1)!.toUpperCase();
}
const Set<String> pcNoFollowUpKeys = {
  'pc_close_game',
  'pc_game_folder_invalid',
  'pc_catalog_missing',
};

const Map<AceLocale, String> _languageNames = {
  AceLocale.en: 'English',
  AceLocale.id: 'Bahasa Indonesia',
};

enum PcStateTone { success, warning, muted, disabled }

enum PcResultKind { added, removed, failed }

@immutable
class PcErrorInfo {
  const PcErrorInfo({
    required this.keys,
    required this.values,
    required this.detail,
  });

  factory PcErrorInfo.fromBridgeError(BridgeError error) {
    return PcErrorInfo(
      keys: error.keys,
      values: {for (final pair in error.values) pair.key: pair.value},
      detail: error.detail,
    );
  }

  final List<String> keys;
  final Map<String, String> values;
  final String detail;

  String format(AceStrings strings) =>
      strings.formatError(keys, values, detail);
}

String _formatByteSize(int bytes) {
  if (bytes >= 1024 * 1024 * 1024) {
    return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(1)} GB';
  }
  if (bytes >= 1024 * 1024) {
    return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
  }
  if (bytes >= 1024) {
    return '${(bytes / 1024).toStringAsFixed(1)} KB';
  }
  return '$bytes B';
}

List<String> _parseStringList(dynamic raw) {
  if (raw is! List) {
    return const <String>[];
  }
  return raw
      .map((item) => item.toString())
      .where((item) => item.isNotEmpty)
      .toList(growable: false);
}

int _parseInt(dynamic raw) {
  if (raw is int) {
    return raw;
  }
  if (raw is num) {
    return raw.toInt();
  }
  if (raw is String) {
    return int.tryParse(raw) ?? 0;
  }
  return 0;
}

@immutable
class PcViewState {
  const PcViewState({
    required this.heading,
    required this.detail,
    this.notice = '',
    this.state,
    this.launcherLaunchNote = '',
    this.showRedownloadActions = false,
    required this.gameLabel,
    required this.stateText,
    required this.stateTone,
    required this.resultKind,
    required this.resultText,
    required this.attentionHeading,
    required this.showHeading,
    required this.showStateLabel,
    required this.showChecklist,
    required this.showActions,
    required this.showProgress,
    required this.installText,
    required this.installEnabled,
    required this.checkEnabled,
    required this.removeEnabled,
    required this.gameEnabled,
    required this.folderEnabled,
    required this.elapsedLine,
    required this.errorText,
    required this.showActivitySaveLog,
  });

  final String heading;
  final String detail;
  final String notice;
  final String? state;
  final String launcherLaunchNote;
  final bool showRedownloadActions;
  final String gameLabel;
  final String stateText;
  final PcStateTone stateTone;
  final PcResultKind? resultKind;
  final String resultText;
  final bool attentionHeading;
  final bool showHeading;
  final bool showStateLabel;
  final bool showChecklist;
  final bool showActions;
  final bool showProgress;
  final String installText;
  final bool installEnabled;
  final bool checkEnabled;
  final bool removeEnabled;
  final bool gameEnabled;
  final bool folderEnabled;
  final String elapsedLine;
  final String? errorText;
  final bool showActivitySaveLog;
}

PcViewState projectPcView({
  required AceStrings strings,
  required AceLocale language,
  required String appVersion,
  required bool busy,
  required PcAction? activeAction,
  required PcResultKind? resultKind,
  required Duration resultDuration,
  required String? gameDir,
  required String? state,
  required String? installedLanguage,
  required String? installedVersion,
  required bool recoverable,
  bool foreignBase = false,
  bool foreignBackupAvailable = false,
  bool? resultForeignBase,
  bool restoredFromForeignBackup = false,
  bool alreadyCurrent = false,
  List<String> foreignPackages = const <String>[],
  int foreignPackagesBytes = 0,
  List<String> missingPackages = const <String>[],
  List<String> deletedPackages = const <String>[],
  bool launcherLaunchFailed = false,
  required PcErrorInfo? error,
  required String blocker,
  required Duration elapsed,
}) {
  late String heading;
  late String detail;
  late String installText;
  late String stateText;
  late PcStateTone stateTone;
  var notice = '';

  if (state == pcStateInstalled) {
    if (installedLanguage != language.code) {
      final name = _languageNames[language]!;
      heading = strings.pcSwitch;
      detail = strings.pcSwitchDetail(language: name);
      installText = strings.pcSwitch;
    } else if (installedVersion != appVersion) {
      heading = strings.pcUpdateAvailable;
      detail = strings.pcUpdateDetail;
      installText = strings.pcUpdateTranslation;
    } else {
      heading = strings.pcHeadingInstalled;
      detail = strings.pcDetailInstalled;
      installText = strings.pcReapply;
    }
    final installedLocale = installedLanguage == 'id'
        ? AceLocale.id
        : installedLanguage == 'en'
        ? AceLocale.en
        : null;
    final installedName = installedLocale != null
        ? _languageNames[installedLocale]!
        : '';
    stateText = strings
        .pcStateInstalled(language: installedName)
        .replaceFirst(RegExp(r':\s*$'), '');
    stateTone = PcStateTone.success;
  } else if (state == pcStateReplaced) {
    heading = strings.pcHeadingReplaced;
    detail = strings.pcDetailReplaced;
    installText = strings.pcReapply;
    stateText = strings.pcStateReplacedByUpdate;
    stateTone = PcStateTone.warning;
  } else if (state == pcStatePartly) {
    heading = strings.pcHeadingPartly;
    detail = recoverable ? strings.pcResumeDetail : strings.pcDetailPartly;
    installText = recoverable ? strings.pcResume : strings.pcInstall;
    stateText = strings.pcStatePartlyInstalled;
    stateTone = PcStateTone.warning;
  } else if (state == pcStateForeign) {
    heading = strings.pcHeadingForeign;
    detail = '';
    installText = strings.pcInstall;
    stateText = strings.pcStateForeign;
    stateTone = PcStateTone.warning;
  } else if (state == pcStateRedownloadWaiting) {
    heading = strings.pcRedownloadWaitingHeading;
    detail = '';
    installText = strings.pcRedownloadDownloadsFinished;
    stateText = strings.pcRedownloadWaitingHeading;
    stateTone = PcStateTone.warning;
  } else if (state == pcStateNotInstalled) {
    heading = strings.pcInstallTranslation;
    detail = blocker.isNotEmpty ? blocker : strings.pcDetailNotInstalled;
    installText = strings.pcInstall;
    stateText = strings.pcStateNotInstalled;
    stateTone = PcStateTone.disabled;
  } else {
    heading = strings.pcInstallTranslation;
    detail = blocker.isNotEmpty ? blocker : strings.pcDetailUnknown;
    installText = strings.pcInstall;
    stateText = strings.pcStateUnknown;
    stateTone = PcStateTone.disabled;
  }

  if (busy) {
    heading = switch (activeAction) {
      PcAction.install || PcAction.cleanForeign => strings.pcInstalling,
      PcAction.restore => strings.pcRemoving,
      PcAction.status || null => strings.pcChecking,
    };
    detail = strings.pcBusyNote;
    stateText = switch (activeAction) {
      PcAction.install || PcAction.cleanForeign => strings.pcStateInstalling,
      PcAction.restore => strings.pcStateRemoving,
      PcAction.status => strings.pcStateChecking,
      null => strings.pcStateWorking,
    };
    stateTone = PcStateTone.muted;
  } else {
    final finished = strings.pcFinishedIn(elapsed: elapsedText(resultDuration));
    if (resultKind == PcResultKind.added) {
      heading = strings.translationAdded;
      detail = '${strings.pcResultAdded} $finished';
    } else if (resultKind == PcResultKind.removed) {
      heading = strings.translationRemoved;
      detail = '${strings.readsChineseAgain} $finished';
    } else if (resultKind == PcResultKind.failed) {
      heading = strings.workStopped;
      detail = strings.pcFailedStatus;
    } else if (gameDir == null) {
      heading = strings.pcHeadingNoGame;
      detail = strings.pcDetailNoGame;
    }
  }

  final visibleResult = busy ? null : resultKind;
  var resultText = '';
  if (visibleResult == PcResultKind.failed) {
    resultText = strings.pcOutcomeFailed;
  } else if (visibleResult == PcResultKind.added ||
      visibleResult == PcResultKind.removed) {
    resultText = strings.pcOutcomeSuccess;
  }

  final effectiveResultForeignBase = resultForeignBase ?? foreignBase;
  if (!busy) {
    if (visibleResult == PcResultKind.added) {
      if (alreadyCurrent) {
        notice = effectiveResultForeignBase
            ? '${strings.pcForeignAlreadyCurrent}\n${strings.pcForeignInstalledNote}'
            : strings.pcForeignAlreadyCurrent;
      } else if (effectiveResultForeignBase) {
        notice = strings.pcForeignInstalledNote;
      } else if (restoredFromForeignBackup) {
        notice = strings.pcForeignRestoredBackupNote;
      }
    } else if (visibleResult == PcResultKind.removed) {
      if (effectiveResultForeignBase) {
        notice = strings.pcForeignRemoveNote;
      }
    } else if (visibleResult == null) {
      if (state == pcStateForeign) {
        if (foreignBackupAvailable) {
          notice = strings.pcForeignWarningBackup;
        } else if (foreignPackages.isNotEmpty) {
          notice = strings.pcForeignWarningRedownload(
            packages: foreignPackages.join(', '),
            size: _formatByteSize(foreignPackagesBytes),
          );
        } else {
          notice = strings.pcForeignWarningOverpatch;
        }
      } else if (state == pcStateRedownloadWaiting) {
        final packages = deletedPackages.isNotEmpty
            ? deletedPackages
            : (missingPackages.isNotEmpty ? missingPackages : foreignPackages);
        notice = strings.pcRedownloadWaitingBody(
          packages: packages.join(', '),
        );
      } else if (state == pcStateInstalled && foreignBase) {
        notice = strings.pcForeignInstalledNote;
      }
    }
  }

  final attentionHeading =
      stateTone == PcStateTone.warning && visibleResult == null;
  final ready = !busy && gameDir != null;

  return PcViewState(
    heading: heading,
    detail: detail,
    notice: notice,
    state: state,
    launcherLaunchNote: launcherLaunchFailed
        ? strings.pcRedownloadLauncherMissing
        : '',
    showRedownloadActions:
        !busy && state == pcStateRedownloadWaiting && visibleResult == null,
    gameLabel: gameDir ?? strings.pcNoGameFound,
    stateText: stateText,
    stateTone: stateTone,
    resultKind: visibleResult,
    resultText: resultText,
    attentionHeading: attentionHeading,
    showHeading: true,
    showStateLabel: visibleResult == null && !attentionHeading,
    showChecklist:
        !busy &&
        (state == null ||
            state == pcStateNotInstalled ||
            state == pcStateReplaced) &&
        gameDir != null &&
        visibleResult == null,
    showActions: !busy,
    showProgress: busy,
    installText: installText,
    installEnabled:
        ready &&
        blocker.isEmpty &&
        (state != pcStatePartly || recoverable),
    checkEnabled: ready,
    removeEnabled:
        ready &&
        (state == pcStateInstalled || (state == pcStatePartly && recoverable)),
    gameEnabled: !busy,
    folderEnabled: !busy,
    elapsedLine: busy ? strings.pcElapsed(elapsed: elapsedText(elapsed)) : '',
    errorText: !busy && error != null ? error.format(strings) : null,
    showActivitySaveLog: busy || error == null,
  );
}

class PcController extends ChangeNotifier {
  PcController({
    required BridgeClient bridge,
    required HostPlatform host,
    required AppSettingsStore settings,
    required AppEnvironment environment,
    String? initialWorkDir,
    String? initialGameDir,
  }) : _bridge = bridge,
       _host = host,
       _settings = settings,
       _environment = environment,
       _workDir = initialWorkDir ?? environment.defaultWorkDir,
       _gameDir = initialGameDir;

  final BridgeClient _bridge;
  final HostPlatform _host;
  final AppSettingsStore _settings;
  final AppEnvironment _environment;

  String _workDir;
  String? _gameDir;
  int? _freeBytes;
  int? _gameFreeBytes;
  bool _spaceLoaded = false;

  String? _state;
  String? _installedLanguage;
  String? _installedVersion;
  bool _recoverable = false;
  bool _foreignBase = false;
  bool _foreignBackupAvailable = false;
  bool _resultForeignBase = false;
  bool _restoredFromForeignBackup = false;
  bool _alreadyCurrent = false;
  List<String> _foreignPackages = const <String>[];
  int _foreignPackagesBytes = 0;
  List<String> _missingPackages = const <String>[];
  List<String> _deletedPackages = const <String>[];
  String? _launcherExePath;
  bool _redownloadDialogPending = false;
  bool _launcherLaunchFailed = false;
  AceLocale _lastLanguage = AceLocale.en;

  bool _busy = false;
  bool _discovering = false;
  bool _opened = false;
  PcAction? _activeAction;
  bool _followUp = false;

  PcResultKind? _resultKind;
  Duration _resultDuration = Duration.zero;
  PcErrorInfo? _error;

  DateTime? _startedAt;
  Duration _elapsed = Duration.zero;
  Timer? _clockTimer;
  String _lastOperationLine = '';

  final List<String> _logs = <String>[];
  List<String> _lastEngineLogs = <String>[];
  Map<String, dynamic>? _lastReport;

  String get workDir => _workDir;
  String? get gameDir => _gameDir;
  int? get freeBytes => _freeBytes;
  int? get gameFreeBytes => _gameFreeBytes;
  bool get spaceLoaded => _spaceLoaded;
  String? get state => _state;
  String? get installedLanguage => _installedLanguage;
  String? get installedVersion => _installedVersion;
  bool get recoverable => _recoverable;
  bool get foreignBase => _foreignBase;
  bool get foreignBackupAvailable => _foreignBackupAvailable;
  bool get restoredFromForeignBackup => _restoredFromForeignBackup;
  bool get alreadyCurrent => _alreadyCurrent;
  List<String> get foreignPackages => _foreignPackages;
  int get foreignPackagesBytes => _foreignPackagesBytes;
  List<String> get missingPackages => _missingPackages;
  List<String> get deletedPackages => _deletedPackages;
  String? get launcherExePath => _launcherExePath;
  bool get redownloadDialogPending => _redownloadDialogPending;
  bool get launcherLaunchFailed => _launcherLaunchFailed;
  bool get busy => _busy;
  bool get discovering => _discovering;
  PcAction? get activeAction => _activeAction;
  PcResultKind? get resultKind => _resultKind;
  Duration get resultDuration => _resultDuration;
  PcErrorInfo? get error => _error;
  Duration get elapsed => _elapsed;
  String get lastOperationLine => _lastOperationLine;
  List<String> get logs => List.unmodifiable(_logs);
  List<String> get lastEngineLogs => List.unmodifiable(_lastEngineLogs);
  Map<String, dynamic>? get lastReport => _lastReport;
  AppEnvironment get environment => _environment;

  String blocker(AceStrings strings) {
    if (!_spaceLoaded) {
      return '';
    }
    final free = _freeBytes;
    if (free == null) {
      return strings.driveNotAvailable;
    }
    final gb = (free / (1024 * 1024 * 1024)).toStringAsFixed(1);
    final game = _gameDir;
    final sameDrive = game != null && _sameWindowsDrive(_workDir, game);
    final workShort =
        free <
        (sameDrive ? pcMinFreeSameDriveBytes : pcMinFreeWorkCrossDriveBytes);
    final gameFree = _gameFreeBytes;
    final gameShort =
        !sameDrive &&
        game != null &&
        gameFree != null &&
        gameFree < pcMinFreeGameCrossDriveBytes;
    if (workShort || gameShort) {
      return workShort
          ? strings.driveFreeNotEnough(free: gb)
          : strings.pcDiskFull(folder: game!);
    }
    return '';
  }

  PcViewState buildView(AceStrings strings, AceLocale language) {
    return projectPcView(
      strings: strings,
      language: language,
      appVersion: _environment.appVersion,
      busy: _busy,
      activeAction: _activeAction,
      resultKind: _resultKind,
      resultDuration: _resultDuration,
      gameDir: _gameDir,
      state: _state,
      installedLanguage: _installedLanguage,
      installedVersion: _installedVersion,
      recoverable: _recoverable,
      foreignBase: _foreignBase,
      foreignBackupAvailable: _foreignBackupAvailable,
      resultForeignBase: _resultForeignBase,
      restoredFromForeignBackup: _restoredFromForeignBackup,
      alreadyCurrent: _alreadyCurrent,
      foreignPackages: _foreignPackages,
      foreignPackagesBytes: _foreignPackagesBytes,
      missingPackages: _missingPackages,
      deletedPackages: _deletedPackages,
      launcherLaunchFailed: _launcherLaunchFailed,
      error: _error,
      blocker: blocker(strings),
      elapsed: _elapsed,
    );
  }

  String spaceLabel(AceStrings strings) {
    if (!_spaceLoaded) {
      return '';
    }
    final b = blocker(strings);
    if (b.isNotEmpty) {
      return b;
    }
    final gb = ((_freeBytes ?? 0) / (1024 * 1024 * 1024)).toStringAsFixed(1);
    return strings.driveFree(free: gb);
  }

  Future<void> open({String? rememberedGame}) async {
    if (_opened) {
      await refreshSpace();
      return;
    }
    _opened = true;
    await refreshSpace();
    if (_gameDir == null) {
      await discoverGame(rememberedGame: rememberedGame);
    } else {
      await checkPendingRecovery();
    }
  }

  Future<void> refreshSpace() async {
    _freeBytes = await _host.freeSpaceBytes(_workDir);
    _gameFreeBytes = _gameDir == null
        ? null
        : await _host.freeSpaceBytes(_gameDir!);
    _spaceLoaded = true;
    notifyListeners();
  }

  Future<void> discoverGame({String? rememberedGame}) async {
    if (_busy || _discovering) {
      return;
    }
    _discovering = true;
    notifyListeners();
    try {
      final candidates = await _bridge.discoverPcGames(
        rememberedDir: rememberedGame,
      );
      if (candidates.isNotEmpty) {
        _gameDir = candidates.first;
        _resetMeasuredState();
        await _settings.save(pcGame: _gameDir);
        await refreshSpace();
        await checkPendingRecovery();
      }
    } catch (error) {
      _appendLog('PC edition: finding the game failed: $error');
    } finally {
      _discovering = false;
      notifyListeners();
    }
  }

  Future<void> pickGameFolder(AceStrings strings) async {
    if (_busy || _discovering) {
      return;
    }
    final initial =
        _gameDir ??
        Platform.environment['USERPROFILE'] ??
        Directory.current.path;
    final picked = await _host.pickDirectory(
      title: strings.pcChooseFolderTitle,
      initialDir: initial,
    );
    if (picked == null || picked.isEmpty) {
      return;
    }
    await selectGameFolder(picked);
  }

  Future<void> selectGameFolder(String folder) async {
    if (_busy || _discovering) {
      return;
    }
    _discovering = true;
    notifyListeners();
    try {
      final resolved = await _bridge.resolvePcGameRoot(folder);
      _gameDir = resolved;
      _resetMeasuredState();
      await _settings.save(pcGame: resolved);
      await refreshSpace();
      await checkPendingRecovery();
    } on BridgeError catch (err) {
      _resultKind = PcResultKind.failed;
      _resultDuration = Duration.zero;
      _error = PcErrorInfo.fromBridgeError(err);
      _appendLog('PC edition: finding the game failed: ${err.detail}');
    } catch (err) {
      _resultKind = PcResultKind.failed;
      _resultDuration = Duration.zero;
      _error = PcErrorInfo(
        keys: const ['pc_engine_failed'],
        values: {'detail': err.toString()},
        detail: err.toString(),
      );
      _appendLog('PC edition: finding the game failed: $err');
    } finally {
      _discovering = false;
      notifyListeners();
    }
  }

  Future<void> pickWorkDir(AceStrings strings) async {
    if (_busy) {
      return;
    }
    final current = Directory(_workDir);
    final initial = current.existsSync() ? current.path : current.parent.path;
    final picked = await _host.pickDirectory(
      title: strings.chooseFolderTitle,
      initialDir: initial,
    );
    if (picked == null || picked.isEmpty) {
      return;
    }
    await selectWorkDir(picked);
  }

  Future<void> selectWorkDir(String folder) async {
    if (_busy) {
      return;
    }
    final sep = Platform.pathSeparator;
    var normalized = folder.trim();
    while (normalized.length > 3 &&
        (normalized.endsWith('\\') || normalized.endsWith('/'))) {
      normalized = normalized.substring(0, normalized.length - 1);
    }
    final leaf = normalized.split(RegExp(r'[\\/]')).last;
    final target = leaf == 'HOK ACE Patcher Data'
        ? normalized
        : '$normalized${sep}HOK ACE Patcher Data';
    _workDir = target;
    await _settings.save(workDir: target);
    _resetMeasuredState();
    await refreshSpace();
    await checkPendingRecovery();
    notifyListeners();
  }

  void clearCompletedResultOnLanguageChange() {
    if (_resultKind == PcResultKind.added ||
        _resultKind == PcResultKind.removed) {
      _resultKind = null;
      _resultForeignBase = false;
      _restoredFromForeignBackup = false;
      _alreadyCurrent = false;
      notifyListeners();
    }
  }

  Future<void> checkPendingRecovery() async {
    final game = _gameDir;
    if (game == null) {
      return;
    }
    try {
      final pending = await _bridge.hasPendingPcRecovery(
        workDir: _workDir,
        gameDir: game,
      );
      if (pending) {
        _state = pcStatePartly;
        _recoverable = true;
        _appendLog(
          'PC edition: found pending recovery files from an interrupted job',
        );
        notifyListeners();
      }
    } catch (_) {
      // Non-fatal pre-check; Check will still surface any receipt issue.
    }
  }

  void acknowledgeRedownloadDialog() {
    if (_redownloadDialogPending) {
      _redownloadDialogPending = false;
      notifyListeners();
    }
  }

  Future<bool> openGameLauncher() async {
    final game = _gameDir;
    if (game == null) {
      _launcherLaunchFailed = true;
      notifyListeners();
      return false;
    }
    var launched = false;
    try {
      launched = await _bridge.launchGameLauncher(game);
    } catch (err) {
      _appendLog('PC edition: opening game launcher failed: $err');
      launched = false;
    }
    _launcherLaunchFailed = !launched;
    notifyListeners();
    return launched;
  }

  Future<void> downloadsFinished({AceLocale? language}) async {
    final targetLanguage = language ?? _lastLanguage;
    _launcherLaunchFailed = false;
    _redownloadDialogPending = false;
    await runAction(PcAction.install, language: targetLanguage);
  }

  Future<void> runAction(
    PcAction action, {
    required AceLocale language,
    bool followUp = false,
    bool quickStatus = true,
    bool autoFollowUp = true,
  }) async {
    final game = _gameDir;
    if (_busy || game == null) {
      return;
    }

    _lastLanguage = language;
    if (!followUp) {
      _launcherLaunchFailed = false;
      _redownloadDialogPending = false;
      _resultKind = null;
      _error = null;
      _resultForeignBase = false;
      _restoredFromForeignBackup = false;
      _alreadyCurrent = false;
    }
    _activeAction = action;
    _followUp = followUp;
    _busy = true;
    _startedAt = DateTime.now();
    _elapsed = Duration.zero;
    _lastOperationLine = '';
    _lastEngineLogs = <String>[];
    _lastReport = null;

    await _host.setPreventClose(true);
    _clockTimer?.cancel();
    _clockTimer = Timer.periodic(const Duration(milliseconds: 500), (_) {
      if (_startedAt != null) {
        _elapsed = DateTime.now().difference(_startedAt!);
        notifyListeners();
      }
    });

    _appendLog(
      '\nPC edition: ${action.name} on $game (working folder $_workDir)',
    );
    notifyListeners();

    Map<String, dynamic>? completedReport;
    PcErrorInfo? jobError;

    try {
      final running = await _bridge.runningPcProcesses();
      if (running.isNotEmpty) {
        final joined = running.join(', ');
        jobError = PcErrorInfo(
          keys: const ['pc_close_game'],
          values: {'processes': joined},
          detail: 'Close the game before patching: $joined',
        );
      } else {
        final request = PcJobRequest(
          action: action,
          gameDir: game,
          workDir: _workDir,
          resourcesDir: _environment.resourcesDir,
          supplementDir: _environment.supplementDir,
          version: _environment.appVersion,
          language: language == AceLocale.id
              ? BridgeLanguage.id
              : BridgeLanguage.en,
          quick: action == PcAction.status && quickStatus,
          followBtree: false,
        );

        await for (final event in _bridge.runPcJob(request)) {
          switch (event) {
            case JobEvent_Log(:final message):
              final trimmed = message.trimRight();
              if (trimmed.isNotEmpty) {
                _lastEngineLogs.add(trimmed);
                _appendLog('  $trimmed');
                _lastOperationLine = trimmed.length <= 110
                    ? trimmed
                    : '${trimmed.substring(0, 109)}…';
                notifyListeners();
              }
            case JobEvent_Completed(:final reportJson):
              final decoded = jsonDecode(reportJson);
              if (decoded is Map<String, dynamic>) {
                completedReport = decoded;
              }
            case JobEvent_Failed(:final error):
              jobError = PcErrorInfo.fromBridgeError(error);
            case JobEvent_Status() ||
                JobEvent_Progress() ||
                JobEvent_Phase() ||
                JobEvent_Step() ||
                JobEvent_Device() ||
                JobEvent_PullProgress() ||
                JobEvent_Prompt():
              break;
          }
        }
      }
    } on BridgeError catch (err) {
      jobError = PcErrorInfo.fromBridgeError(err);
    } catch (err) {
      jobError = PcErrorInfo(
        keys: const ['pc_engine_failed'],
        values: {'detail': err.toString()},
        detail: err.toString(),
      );
    } finally {
      _clockTimer?.cancel();
      _clockTimer = null;
      _busy = false;
      await _host.setPreventClose(false);
    }

    final duration = _startedAt != null
        ? DateTime.now().difference(_startedAt!)
        : Duration.zero;
    _lastReport = completedReport;

    if (jobError != null) {
      _appendLog('\nFAILED: ${jobError.detail}');
    }

    var shouldRunFollowUp = false;
    if (action == PcAction.status) {
      if (jobError == null && completedReport != null) {
        _state = completedReport['state'] as String?;
        _installedLanguage = completedReport['language'] as String?;
        _installedVersion = completedReport['version'] as String?;
        _recoverable = completedReport['recoverable'] == true;
        if (completedReport.containsKey('foreign_base') || !_followUp) {
          _foreignBase = completedReport['foreign_base'] == true;
        }
        _foreignBackupAvailable =
            completedReport['foreign_backup_available'] == true;
        _foreignPackages = _parseStringList(
          completedReport['foreign_packages'],
        );
        _foreignPackagesBytes = _parseInt(
          completedReport['foreign_packages_bytes'],
        );
        _missingPackages = _parseStringList(
          completedReport['missing_packages'],
        );
        _deletedPackages = _parseStringList(
          completedReport['deleted_packages'],
        );
        _launcherExePath = completedReport['launcher_exe_path'] as String?;
        final suffix = _installedLanguage != null
            ? ' ($_installedLanguage)'
            : '';
        _appendLog('\nCHECKED: $_state$suffix');
      } else {
        _state = null;
        _installedLanguage = null;
        _installedVersion = null;
        _recoverable = false;
        _foreignBase = false;
        _foreignBackupAvailable = false;
        _foreignPackages = const <String>[];
        _foreignPackagesBytes = 0;
        _missingPackages = const <String>[];
        _deletedPackages = const <String>[];
        _launcherExePath = null;
        _redownloadDialogPending = false;
        _launcherLaunchFailed = false;
        if (!(_followUp && _error != null)) {
          _error = jobError;
        }
        if (!_followUp || _resultKind != PcResultKind.failed) {
          _resultKind = PcResultKind.failed;
          _resultDuration = duration;
        }
      }
    } else {
      final isRedownloadWaiting =
          jobError == null &&
          completedReport?['state'] == pcStateRedownloadWaiting;
      if (isRedownloadWaiting) {
        _state = pcStateRedownloadWaiting;
        _installedLanguage = null;
        _installedVersion = null;
        _recoverable = false;
        _foreignBase = false;
        _foreignBackupAvailable = false;
        _resultForeignBase = false;
        _restoredFromForeignBackup = false;
        _alreadyCurrent = false;
        _deletedPackages = _parseStringList(
          completedReport!['deleted_packages'],
        );
        _missingPackages = _parseStringList(
          completedReport['missing_packages'],
        );
        _foreignPackages = _parseStringList(
          completedReport['foreign_packages'],
        );
        _launcherExePath = completedReport['launcher_exe_path'] as String?;
        _resultKind = null;
        _resultDuration = duration;
        _redownloadDialogPending = true;
        _launcherLaunchFailed = false;
        final waitingPackages = _deletedPackages.isNotEmpty
            ? _deletedPackages
            : _missingPackages;
        _appendLog(
          '\nWAITING: deleted conflicting packages (${waitingPackages.join(', ')})',
        );
      } else if (jobError == null) {
        _resultKind = action == PcAction.install
            ? PcResultKind.added
            : PcResultKind.removed;
        _resultDuration = duration;
        _resultForeignBase = completedReport?['foreign_base'] == true;
        if (action == PcAction.install) {
          _foreignBase = _resultForeignBase;
          _restoredFromForeignBackup =
              completedReport?['restored_from_foreign_backup'] == true;
          _alreadyCurrent = completedReport?['already_current'] == true;
        } else {
          _foreignBase = false;
          _restoredFromForeignBackup = false;
          _alreadyCurrent = false;
        }
        _foreignBackupAvailable = false;
        _foreignPackages = const <String>[];
        _foreignPackagesBytes = 0;
        _missingPackages = const <String>[];
        _deletedPackages = const <String>[];
        _redownloadDialogPending = false;
        _launcherLaunchFailed = false;
        _appendLog(
          '\nSUCCESS: ${action.name} finished in ${elapsedText(duration)}',
        );
      } else {
        _resultKind = PcResultKind.failed;
        _resultDuration = duration;
        _error = jobError;
      }
      final firstKey = jobError?.keys.firstOrNull;
      final canFollowUp =
          !isRedownloadWaiting &&
          (jobError == null ||
              (firstKey != null && !pcNoFollowUpKeys.contains(firstKey)));
      if (autoFollowUp && canFollowUp) {
        _state = null;
        shouldRunFollowUp = true;
      }
    }

    await refreshSpace();
    notifyListeners();

    if (shouldRunFollowUp) {
      await runAction(
        PcAction.status,
        language: language,
        followUp: true,
        quickStatus: true,
        autoFollowUp: false,
      );
    }
  }

  Future<void> saveLog(AceStrings strings) async {
    final chosen = await _host.saveFile(
      title: strings.saveLogForHelp,
      initialFile: 'hok-ace-patcher-log.txt',
      defaultExt: 'txt',
    );
    if (chosen == null || chosen.isEmpty) {
      return;
    }
    try {
      await File(chosen).writeAsString('${_logs.join('\n')}\n');
      _appendLog(strings.logSaved(path: chosen));
    } catch (err) {
      _appendLog(err.toString());
    }
    notifyListeners();
  }

  void _resetMeasuredState() {
    _state = null;
    _installedLanguage = null;
    _installedVersion = null;
    _recoverable = false;
    _foreignBase = false;
    _foreignBackupAvailable = false;
    _resultForeignBase = false;
    _restoredFromForeignBackup = false;
    _alreadyCurrent = false;
    _foreignPackages = const <String>[];
    _foreignPackagesBytes = 0;
    _missingPackages = const <String>[];
    _deletedPackages = const <String>[];
    _launcherExePath = null;
    _redownloadDialogPending = false;
    _launcherLaunchFailed = false;
    _resultKind = null;
    _error = null;
  }

  void _appendLog(String line) {
    _logs.add(line);
  }

  @override
  void dispose() {
    _clockTimer?.cancel();
    super.dispose();
  }
}
