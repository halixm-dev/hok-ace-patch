import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import '../bridge/bridge_client.dart';
import '../generated/strings.g.dart';
import '../platform/windows_host.dart';
import '../settings/app_settings.dart';
import '../shared/activity_log.dart';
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

enum PcStateTone { success, warning, disabled }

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
    required this.attentionHeading,
    required this.showHeading,
    required this.showStateLabel,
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
    required this.showActivitySendLog,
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
  final bool attentionHeading;
  final bool showHeading;
  final bool showStateLabel;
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
  final bool showActivitySendLog;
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
      heading = strings.pcSwitch;
      detail = strings.closeGameAndLauncher;
      installText = strings.pcSwitch;
    } else if (installedVersion != appVersion) {
      heading = strings.pcUpdateAvailable;
      detail = strings.closeGameAndLauncher;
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
    detail = strings.closeGameAndLauncher;
    installText = strings.pcReapply;
    stateText = strings.pcStateReplacedByUpdate;
    stateTone = PcStateTone.warning;
  } else if (state == pcStatePartly) {
    heading = strings.pcHeadingPartly;
    detail = recoverable ? strings.closeGameAndLauncher : strings.pcDetailPartly;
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
    detail = blocker.isNotEmpty ? blocker : strings.pcDetailNotInstalled;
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
  } else {
    final finished = strings.pcFinishedIn(elapsed: elapsedText(resultDuration));
    if (resultKind == PcResultKind.added) {
      heading = strings.translationAdded;
      detail = '${strings.pcResultAdded} $finished';
    } else if (resultKind == PcResultKind.removed) {
      heading = strings.translationRemoved;
      detail = finished;
    } else if (resultKind == PcResultKind.failed) {
      heading = strings.workStopped;
      detail = '';
    } else if (gameDir == null) {
      heading = strings.pcHeadingNoGame;
      detail = strings.pcDetailNoGame;
    }
  }

  final visibleResult = busy ? null : resultKind;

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
      !busy && stateTone == PcStateTone.warning && visibleResult == null;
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
    attentionHeading: attentionHeading,
    showHeading: true,
    showStateLabel: ready && visibleResult == null && !attentionHeading,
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
    showActivitySendLog: busy || error == null,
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
    ValueChanged<String>? onLog,
    DateTime Function()? now,
  }) : _bridge = bridge,
       _host = host,
       _settings = settings,
       _environment = environment,
       _workDir = initialWorkDir ?? environment.defaultWorkDir,
       _gameDir = initialGameDir,
       _log = ActivityLog(onLine: onLog, now: now);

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

  Timer? _clockTimer;

  final ActivityLog _log;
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
  Duration get elapsed => _log.elapsed;
  String get logText => _log.text;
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
    final workNeed = sameDrive
        ? pcMinFreeSameDriveBytes
        : pcMinFreeWorkCrossDriveBytes;
    final workShort = free < workNeed;
    final gameFree = _gameFreeBytes;
    final gameShort =
        !sameDrive &&
        game != null &&
        gameFree != null &&
        gameFree < pcMinFreeGameCrossDriveBytes;
    if (workShort || gameShort) {
      return workShort
          ? strings.driveFreeNotEnough(
              free: gb,
              need: '${workNeed ~/ (1024 * 1024 * 1024)}',
            )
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
      elapsed: _log.elapsed,
    );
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
      _log.add('Finding the game failed: $error');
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
      _log.add('Finding the game failed: ${err.detail}');
    } catch (err) {
      _resultKind = PcResultKind.failed;
      _resultDuration = Duration.zero;
      _error = PcErrorInfo(
        keys: const ['pc_engine_failed'],
        values: {'detail': err.toString()},
        detail: err.toString(),
      );
      _log.add('Finding the game failed: $err');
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
        _log.add('Found pending recovery files from an interrupted job');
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
      _log.add('Opening the game launcher failed: $err');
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

  /// An install goes on with the one that waits for the launcher's downloads, and with its clock. A
  /// check leaves that one waiting.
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
    _lastEngineLogs = <String>[];
    _lastReport = null;

    // Before anything waits, so the clock already shows this run's time.
    final resumed = action == PcAction.install && _log.paused;
    if (resumed) {
      _log.resume(_actionText(action));
    } else {
      _log.start(_actionText(action), aside: action == PcAction.status);
    }

    await _host.setPreventClose(true);
    _clockTimer?.cancel();
    _clockTimer = Timer.periodic(const Duration(milliseconds: 500), (_) {
      notifyListeners();
    });

    _log
      ..add('Game folder: $game')
      ..add('Working folder: $_workDir');
    if (action == PcAction.install) {
      _log.add(
        'Language: ${language == AceLocale.id ? 'Bahasa Indonesia' : 'English'}',
      );
    }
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
                _log.add(trimmed);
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
        // A panic in the Rust job closes the stream with no result event.
        if (completedReport == null) {
          jobError ??= const PcErrorInfo(
            keys: ['unexpected_error'],
            values: {},
            detail: 'PC job stream ended without a result',
          );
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

    final duration = _log.elapsed;
    _lastReport = completedReport;

    if (jobError != null) {
      // Close the game and try again: the run still waits.
      if (resumed && pcNoFollowUpKeys.contains(jobError.keys.firstOrNull)) {
        _log.pause(jobError.detail);
      } else {
        _log.end(ActivityOutcome.failed, jobError.detail);
      }
      _log.note('failed with ${jobError.keys.join(', ')}');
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
        _log.end(ActivityOutcome.finished, '$_state$suffix');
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
        _log.pause(
          'deleted conflicting packages (${waitingPackages.join(', ')})',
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
        _log.end(
          ActivityOutcome.finished,
          action == PcAction.install
              ? 'translation added'
              : 'translation removed',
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

  void _resetMeasuredState() {
    _log.close();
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

  static String _actionText(PcAction action) => switch (action) {
    PcAction.status => 'check',
    PcAction.install => 'add translation',
    PcAction.restore => 'remove translation',
    PcAction.cleanForeign => 'delete conflicting files',
  };

  @override
  void dispose() {
    _clockTimer?.cancel();
    super.dispose();
  }
}
