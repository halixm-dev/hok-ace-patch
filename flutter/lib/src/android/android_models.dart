import 'dart:convert';

import 'package:hokace_android/hokace_android.dart';

import '../update/update_message.dart';

/// Deterministic route step returned by Rust `route::choose`.
enum AndroidRouteStep {
  verify('VERIFY'),
  recoverPatch('RECOVER_PATCH'),
  recoverSetup('RECOVER_SETUP'),
  waitForDownloads('WAIT_FOR_DOWNLOADS'),
  prepare('PREPARE'),
  continueRun('CONTINUE_RUN'),
  resolveStopped('RESOLVE_STOPPED'),
  manual('MANUAL');

  const AndroidRouteStep(this.wire);
  final String wire;

  static AndroidRouteStep fromWire(String? raw) {
    return AndroidRouteStep.values.firstWhere(
      (value) => value.wire == raw,
      orElse: () => AndroidRouteStep.prepare,
    );
  }
}

/// What a fresh app launch does automatically (`route::LaunchAction`).
enum AndroidLaunchAction {
  none('NONE'),
  continueRun('CONTINUE'),
  stop('STOP');

  const AndroidLaunchAction(this.wire);
  final String wire;

  static AndroidLaunchAction fromWire(String? raw) {
    return AndroidLaunchAction.values.firstWhere(
      (value) => value.wire == raw,
      orElse: () => AndroidLaunchAction.none,
    );
  }
}

/// A saved action's wait for the player (`stop_card::SavedWait`).
enum AndroidSavedWait {
  storage('STORAGE'),
  sourceDownloads('SOURCE_DOWNLOADS'),
  redownloadDownload('REDOWNLOAD_DOWNLOAD');

  const AndroidSavedWait(this.wire);
  final String wire;

  static AndroidSavedWait? fromWire(String? raw) {
    if (raw == null || raw.isEmpty) {
      return null;
    }
    for (final value in AndroidSavedWait.values) {
      if (value.wire == raw) {
        return value;
      }
    }
    return null;
  }
}

/// Readiness of the active shell provider (`automatic_flow::ProviderState`).
enum AndroidProviderState {
  ready('ready'),
  starting('starting'),
  unavailable('unavailable');

  const AndroidProviderState(this.wire);
  final String wire;

  static AndroidProviderState fromWire(String? raw) {
    return AndroidProviderState.values.firstWhere(
      (value) => value.wire == raw,
      orElse: () => AndroidProviderState.unavailable,
    );
  }
}

/// High-level screen route derived from Rust reopen evaluation + live service state.
enum AndroidScreenRoute {
  idle,
  running,
  confirmFirstSetup,
  confirmSetupUpdate,
  waitingForDownloads,
  sourceDownloadsWait,
  storageWait,
  redownloadWait,
  emergencyRestore,
  stopCard,
  completed,
}

/// Launcher long-press shortcut actions (`LauncherShortcuts.kt`).
enum AndroidShortcutAction {
  start('start'),
  sendLog('export'),
  checkUpdate('check_update');

  const AndroidShortcutAction(this.wire);
  final String wire;

  static AndroidShortcutAction? fromWire(String? raw) {
    if (raw == null || raw.isEmpty) {
      return null;
    }
    for (final value in AndroidShortcutAction.values) {
      if (value.wire == raw) {
        return value;
      }
    }
    return null;
  }
}

/// Recovery material available on disk (`route::RecoveryMaterial`).
class AndroidRecoveryMaterial {
  const AndroidRecoveryMaterial({
    this.patch = false,
    this.setup = false,
    this.savedApk = false,
    this.savedBytes = 0,
    this.prepareBytes = 0,
  });

  factory AndroidRecoveryMaterial.fromJson(Map<String, dynamic>? json) {
    if (json == null) {
      return const AndroidRecoveryMaterial();
    }
    return AndroidRecoveryMaterial(
      patch: (json['patch'] as bool?) ?? false,
      setup: (json['setup'] as bool?) ?? false,
      savedApk: (json['saved_apk'] as bool?) ?? false,
      savedBytes: _tryParseInt(json['saved_bytes']) ?? 0,
      prepareBytes: _tryParseInt(json['prepare_bytes']) ?? 0,
    );
  }

  final bool patch;
  final bool setup;
  final bool savedApk;
  final int savedBytes;
  final int prepareBytes;

  bool get any => patch || setup || savedApk;
}

/// Translation result counts written into `worker-state.json` under `counts`.
class AndroidWorkerCounts {
  const AndroidWorkerCounts({
    required this.textTables,
    required this.appliedTextures,
    required this.skippedTables,
    required this.skippedTextures,
  });

  /// Parses a `counts` JSON map only when all four fields are present numbers.
  static AndroidWorkerCounts? tryFromJson(Object? value) {
    if (value is! Map) {
      return null;
    }
    final textTables = _tryParseInt(value['text_tables']);
    final appliedTextures = _tryParseInt(value['applied_textures']);
    final skippedTables = _tryParseInt(value['skipped_tables']);
    final skippedTextures = _tryParseInt(value['skipped_textures']);
    if (textTables == null ||
        appliedTextures == null ||
        skippedTables == null ||
        skippedTextures == null) {
      return null;
    }
    return AndroidWorkerCounts(
      textTables: textTables,
      appliedTextures: appliedTextures,
      skippedTables: skippedTables,
      skippedTextures: skippedTextures,
    );
  }

  final int textTables;
  final int appliedTextures;
  final int skippedTables;
  final int skippedTextures;
}

int? _tryParseInt(Object? value) {
  if (value is int) {
    return value;
  }
  if (value is double && value.isFinite) {
    return value.toInt();
  }
  return null;
}

final RegExp _installerCode = RegExp(r'INSTALL_(?:FAILED|PARSE_FAILED)_[A-Z0-9_]+');
final RegExp _storageShortage = RegExp(r'\d+ bytes required, \d+ available');

/// Whether [error] ends in the phone's refusal to install, such as a missed MIUI install request.
///
/// A failed recovery appends its own error, so a storage shortage wins, then the last installer
/// code decides, as in Rust's `InstallerFailure::explain`.
bool isInstallBlocked(String? error) {
  if (error == null || _storageShortage.hasMatch(error)) return false;
  final codes = _installerCode.allMatches(error);
  return codes.isNotEmpty &&
      codes.last.group(0) == 'INSTALL_FAILED_USER_RESTRICTED';
}

/// Snapshot of `worker-state.json`.
class AndroidWorkerRecord {
  const AndroidWorkerRecord({
    required this.status,
    required this.action,
    this.flow,
    this.run,
    this.progress,
    this.step,
    this.stopping = false,
    this.error,
    this.errorType,
    this.launchAllowed,
    this.root,
    this.counts,
    this.removed,
    this.redownloaded,
    this.messages = const <String>[],
    this.raw = const <String, dynamic>{},
  });

  factory AndroidWorkerRecord.fromJson(Map<String, dynamic> json) {
    final rawMessages = json['messages'];
    final messages = rawMessages is List
        ? rawMessages.whereType<String>().toList(growable: false)
        : const <String>[];
    return AndroidWorkerRecord(
      status: (json['status'] as String?) ?? '',
      action: (json['action'] as String?) ?? '',
      flow: json['flow'] as String?,
      run: json['run'] as String?,
      progress: json['progress'] as String?,
      step: json['step'] as String?,
      stopping: (json['stopping'] as bool?) ?? false,
      error: json['error'] as String?,
      errorType: json['error_type'] as String?,
      launchAllowed: json['launch_allowed'] as bool?,
      root: json['root'] as bool?,
      counts: AndroidWorkerCounts.tryFromJson(json['counts']),
      removed: _tryParseInt(json['removed']),
      redownloaded: _tryParseInt(json['redownloaded']),
      messages: messages,
      raw: json,
    );
  }

  static AndroidWorkerRecord? tryParse(String? jsonText) {
    if (jsonText == null || jsonText.trim().isEmpty) {
      return null;
    }
    try {
      final decoded = jsonDecode(jsonText);
      if (decoded is Map<String, dynamic>) {
        return AndroidWorkerRecord.fromJson(decoded);
      }
    } catch (_) {
      return null;
    }
    return null;
  }

  final String status;
  final String action;
  final String? flow;
  final String? run;
  final String? progress;
  final String? step;
  final bool stopping;
  final String? error;
  final String? errorType;
  final bool? launchAllowed;
  final bool? root;
  final AndroidWorkerCounts? counts;
  final int? removed;
  final int? redownloaded;
  final List<String> messages;
  final Map<String, dynamic> raw;

  bool get isRunning => status == 'running';
  bool get isDone =>
      status == 'complete' ||
      status == 'recovered_unconfirmed' ||
      status == 'stopped_consistent' ||
      status == 'space_freed' ||
      status == 'done' ||
      status == 'ok' ||
      status == 'success';

  /// Whether this run stopped because the phone refused to install the game app.
  bool get installBlocked =>
      (status == 'error' || status == 'recovery_required') &&
      isInstallBlocked(error);

  int get freedBytes => _intValue('freed_bytes');
  int get freeBytes => _intValue('free_bytes');
  bool get removedSavedApks => raw['removed_saved_apks'] == true;
  bool get storageWait => raw['storage_wait'] == true;

  /// The run that waited for free space while this record's Free up space ran.
  String? get pausedRun => raw['paused_run'] as String?;

  /// Whether the run failed, as `failure_class` in Rust: a lost connection cancels a preparation.
  bool get failed =>
      status == 'error' ||
      status == 'recovery_required' ||
      (status == 'cancelled' &&
          (error ?? '').toLowerCase().contains('disconnected'));

  /// Whether the run goes on from this record: `WorkerStep::GOES_ON` in Rust.
  bool get goesOn => pausedRun != null || const <String>{
    'running',
    'waiting',
    'prepared',
    'verified',
    'recovered',
    'setup_ready',
    'setup_waiting',
    'setup_cancelled',
  }.contains(status);

  /// How long the run had worked, without its waits for the player, when this record was saved.
  Duration get worked => Duration(milliseconds: _intValue('worked_ms'));
  DateTime? get savedAt => switch (_intValue('updated_ms')) {
    > 0 && final ms => DateTime.fromMillisecondsSinceEpoch(ms),
    _ => null,
  };
  bool get foreignBase => raw['foreign_base'] == true;

  int _intValue(String key) {
    final value = raw[key];
    return value is num ? value.toInt() : 0;
  }
}

/// Scoped Re-download plan metadata surfaced from `RunStore` via `flow({"op": "reopen"})`.
class AndroidRedownloadPlan {
  const AndroidRedownloadPlan({
    required this.planId,
    required this.planSha256,
    required this.files,
    required this.packages,
    required this.bytes,
    required this.state,
    required this.needsAnswer,
  });

  factory AndroidRedownloadPlan.fromJson(Map<String, dynamic> json) {
    final rawPackages = json['packages'];
    final packages = rawPackages is List
        ? rawPackages.whereType<String>().toList(growable: false)
        : const <String>[];
    return AndroidRedownloadPlan(
      planId: (json['plan_id'] as String?) ?? '',
      planSha256: (json['plan_sha256'] as String?) ?? '',
      files: (json['files'] as num?)?.toInt() ?? 0,
      packages: packages,
      bytes: (json['bytes'] as num?)?.toInt() ?? 0,
      state: (json['state'] as String?) ?? '',
      needsAnswer: (json['needs_answer'] as bool?) ?? false,
    );
  }

  final String planId;
  final String planSha256;
  final int files;
  final List<String> packages;
  final int bytes;
  final String state;
  final bool needsAnswer;
}

/// Summary of the single pending `RunStore` record surfaced by `flow({"op": "reopen"})`.
class AndroidSavedRun {
  const AndroidSavedRun({
    required this.id,
    required this.action,
    required this.lifecycle,
    this.sourceDownloads,
    this.redownloadedPackages = const <String>[],
    this.redownload,
  });

  factory AndroidSavedRun.fromJson(Map<String, dynamic> json) {
    final rawRedownload = json['redownload'];
    final rawRedownloaded = json['redownloaded_packages'];
    final redownloadedPackages = rawRedownloaded is List
        ? rawRedownloaded.whereType<String>().toList(growable: false)
        : const <String>[];
    return AndroidSavedRun(
      id: (json['id'] as String?) ?? '',
      action: (json['action'] as String?) ?? '',
      lifecycle: (json['lifecycle'] as String?) ?? '',
      sourceDownloads: json['source_downloads'] as String?,
      redownloadedPackages: redownloadedPackages,
      redownload: rawRedownload is Map<String, dynamic>
          ? AndroidRedownloadPlan.fromJson(rawRedownload)
          : null,
    );
  }

  final String id;
  final String action;
  final String lifecycle;
  final String? sourceDownloads;
  final List<String> redownloadedPackages;
  final AndroidRedownloadPlan? redownload;
}

/// Combined response from `flow({"op": "reopen"})`.
class AndroidReopenState {
  const AndroidReopenState({
    required this.active,
    required this.stopping,
    required this.language,
    required this.provider,
    required this.launch,
    required this.decisionStep,
    this.decisionId,
    required this.pendingWork,
    this.wait,
    this.pristineDeltaHeld = false,
    this.recoveryMaterial = const AndroidRecoveryMaterial(),
    this.recoveryApkId,
    this.savedRun,
    this.workerState,
  });

  factory AndroidReopenState.fromJson(Map<String, dynamic> json) {
    final decision = json['decision'];
    final decisionMap = decision is Map<String, dynamic>
        ? decision
        : const <String, dynamic>{};
    final recovery = json['recovery_material'];
    final savedRunRaw = json['saved_run'];
    final workerRaw = json['worker_state'];
    return AndroidReopenState(
      active: (json['active'] as bool?) ?? false,
      stopping: (json['stopping'] as bool?) ?? false,
      language: (json['language'] as String?) ?? 'en',
      provider: ShellProviderKind.fromKey(
        (json['provider'] as String?) ?? 'shizuku',
      ),
      launch: AndroidLaunchAction.fromWire(json['launch'] as String?),
      decisionStep: AndroidRouteStep.fromWire(decisionMap['step'] as String?),
      decisionId: decisionMap['id'] as String?,
      pendingWork: (json['pending_work'] as bool?) ?? false,
      wait: AndroidSavedWait.fromWire(json['wait'] as String?),
      pristineDeltaHeld: (json['pristine_delta_held'] as bool?) ?? false,
      recoveryMaterial: AndroidRecoveryMaterial.fromJson(
        recovery is Map<String, dynamic> ? recovery : null,
      ),
      recoveryApkId: json['recovery_apk_id'] as String?,
      savedRun: savedRunRaw is Map<String, dynamic>
          ? AndroidSavedRun.fromJson(savedRunRaw)
          : null,
      workerState: workerRaw is Map<String, dynamic>
          ? AndroidWorkerRecord.fromJson(workerRaw)
          : null,
    );
  }

  final bool active;
  final bool stopping;
  final String language;
  final ShellProviderKind provider;
  final AndroidLaunchAction launch;
  final AndroidRouteStep decisionStep;
  final String? decisionId;
  final bool pendingWork;
  final AndroidSavedWait? wait;
  final bool pristineDeltaHeld;
  final AndroidRecoveryMaterial recoveryMaterial;
  final String? recoveryApkId;
  final AndroidSavedRun? savedRun;
  final AndroidWorkerRecord? workerState;
}

/// Tagged next-step response from `AutomaticFlow` commands (`start`, `advance`, `stop`, etc.).
enum AndroidFlowStepKind {
  wait('wait'),
  start('start'),
  awaitProvider('await_provider'),
  confirmSetupUpdate('confirm_setup_update'),
  confirmFirstSetup('confirm_first_setup'),
  end('end'),
  unknown('unknown');

  const AndroidFlowStepKind(this.wire);
  final String wire;

  static AndroidFlowStepKind fromWire(String? raw) {
    return AndroidFlowStepKind.values.firstWhere(
      (value) => value.wire == raw,
      orElse: () => AndroidFlowStepKind.unknown,
    );
  }
}

/// Parsed response from `RustWorkerBridge.flow(...)` step commands.
class AndroidFlowStep {
  const AndroidFlowStep({
    required this.kind,
    this.request,
    this.providerState,
    this.setupId,
    this.preparationId,
    this.runId,
    this.endReason,
    this.record,
    this.stopSaved,
  });

  factory AndroidFlowStep.fromJson(Map<String, dynamic> json) {
    final kind = AndroidFlowStepKind.fromWire(json['step'] as String?);
    final req = json['request'];
    final rec = json['record'];
    return AndroidFlowStep(
      kind: kind,
      request: req is Map<String, dynamic> ? req : null,
      providerState: json['provider_state'] != null
          ? AndroidProviderState.fromWire(json['provider_state'] as String?)
          : null,
      setupId: json['setup'] as String?,
      preparationId: json['preparation'] as String?,
      runId: json['run'] as String?,
      endReason: json['end'] as String?,
      record: rec is Map<String, dynamic>
          ? AndroidWorkerRecord.fromJson(rec)
          : null,
      stopSaved: json['stop_saved'] as bool?,
    );
  }

  final AndroidFlowStepKind kind;
  final Map<String, dynamic>? request;
  final AndroidProviderState? providerState;
  final String? setupId;
  final String? preparationId;
  final String? runId;
  final String? endReason;
  final AndroidWorkerRecord? record;
  final bool? stopSaved;
}

/// Lifecycle phase of the Android in-app patcher updater.
enum AndroidUpdatePhase {
  idle,
  checking,
  downloading,
  verifying,
  awaitingInstallPermission,
}

/// Outcome of checking for a newer Android patcher release.
class AndroidUpdateInfo {
  const AndroidUpdateInfo({
    required this.available,
    required this.message,
    this.latestVersion,
    this.changelog = '',
    this.downloadUrl,
    this.bytes,
    this.sha256,
    this.apkFileName,
    this.isError = false,
  });

  final bool available;
  final UpdateMessage message;
  final String? latestVersion;
  final String changelog;
  final String? downloadUrl;
  final int? bytes;
  final String? sha256;
  final String? apkFileName;
  final bool isError;

  AndroidUpdateInfo copyWith({
    bool? available,
    UpdateMessage? message,
    String? latestVersion,
    String? changelog,
    String? downloadUrl,
    int? bytes,
    String? sha256,
    String? apkFileName,
    bool clearApkFileName = false,
    bool? isError,
  }) {
    return AndroidUpdateInfo(
      available: available ?? this.available,
      message: message ?? this.message,
      latestVersion: latestVersion ?? this.latestVersion,
      changelog: changelog ?? this.changelog,
      downloadUrl: downloadUrl ?? this.downloadUrl,
      bytes: bytes ?? this.bytes,
      sha256: sha256 ?? this.sha256,
      apkFileName: clearApkFileName ? null : (apkFileName ?? this.apkFileName),
      isError: isError ?? this.isError,
    );
  }

  AndroidUpdateInfo withError(UpdateMessage nextMessage) {
    return AndroidUpdateInfo(
      available: available,
      message: nextMessage,
      latestVersion: latestVersion,
      changelog: changelog,
      downloadUrl: downloadUrl,
      bytes: bytes,
      sha256: sha256,
      apkFileName: null,
      isError: true,
    );
  }
}
