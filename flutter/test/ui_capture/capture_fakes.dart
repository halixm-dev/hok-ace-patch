import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:hokace_android/hokace_android.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import 'package:hokace_patcher/src/android/android_controller.dart';
import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';
import 'package:hokace_patcher/src/usb/adb_driver.dart';

class CaptureBridgeClient implements BridgeClient {
  // Shell status
  bool bridgeReady = true;
  String coreVersion = '0.1.0';
  String? statusErrorDetail;

  // PC fields
  List<String> discoveredGames = const [r'D:\Games\WXQ'];
  List<String> runningProcesses = const [];
  bool pendingRecovery = false;
  BridgeError? resolveError;
  String resolvedPath = r'D:\Picked\WXQ';
  String installedState = 'not_installed';
  String? installedLanguage;
  String? installedVersion;
  Completer<void>? holdJobCompleter;
  BridgeError? installError;
  final List<PcJobRequest> recordedJobs = [];

  // USB fields
  String? usbStatus = 'missing';
  String usbDetail = '';
  List<UsbPhone> usbPhones = const [];
  List<PendingRunSummary> pendingRuns = const [];
  BridgeError? discoverError;
  List<String> discardedRoots = const [];
  bool stopRequested = false;
  bool closeRequested = false;
  final List<(String, String, bool)> promptResponses = [];
  StreamController<JobEvent>? activeStream;
  Map<String, int> counts = const {
    'text_tables': 12,
    'applied_textures': 5,
    'skipped_tables': 2,
    'skipped_textures': 1,
  };
  String sha256Digest =
      'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';

  static PendingRunSummary authorizedRun({
    String root = r'D:\Work\HOK ACE Patcher Data',
    bool stopRequested = false,
  }) {
    return PendingRunSummary(
      kind: 'authorized',
      root: root,
      plan: 'continue',
      runId: 'run-1',
      action: 'translate',
      language: 'en',
      serial: 'fixture-phone',
      lifecycle: 'preparing',
      recordJson: jsonEncode({
        'kind': 'authorized',
        'root': root,
        'record': {
          'run_id': 'run-1',
          'action': 'translate',
          'language': 'en',
          'stop_requested': stopRequested,
        },
      }),
    );
  }

  Future<void> dispose() async {
    final hold = holdJobCompleter;
    if (hold != null && !hold.isCompleted) {
      hold.complete();
    }
    final stream = activeStream;
    if (stream != null && !stream.isClosed) {
      await stream.close();
    }
  }

  @override
  Future<BridgeStatus> loadStatus() async => BridgeStatus(
        coreVersion: coreVersion,
        runningGameProcesses: const [],
        discoveredGames: const [],
        bridgeReady: bridgeReady,
        errorDetail: statusErrorDetail,
      );

  @override
  Future<List<String>> discoverPcGames({
    String? rememberedDir,
    List<String> extraRoots = const [],
  }) async =>
      discoveredGames;

  @override
  Future<String> resolvePcGameRoot(String folder) async {
    if (resolveError != null) {
      throw resolveError!;
    }
    return resolvedPath;
  }

  @override
  Future<List<String>> runningPcProcesses() async => runningProcesses;

  @override
  Future<bool> hasPendingPcRecovery({
    required String workDir,
    required String gameDir,
  }) async =>
      pendingRecovery;

  @override
  Stream<JobEvent> runPcJob(PcJobRequest request) async* {
    recordedJobs.add(request);
    yield JobEvent.log(
      message: 'PC engine ${request.action.name} (${request.language.name})',
    );
    if (holdJobCompleter != null && request.action != PcAction.status) {
      await holdJobCompleter!.future;
    }
    if (request.action == PcAction.install && installError != null) {
      yield JobEvent.failed(error: installError!);
    } else if (request.action == PcAction.install) {
      installedState = 'installed';
      installedLanguage = request.language == BridgeLanguage.id ? 'id' : 'en';
      installedVersion = request.version;
      pendingRecovery = false;
      yield JobEvent.completed(
        reportJson: jsonEncode({
          'action': 'install',
          'state': installedState,
          'language': installedLanguage,
          'counts': {'translated': 10},
        }),
      );
    } else if (request.action == PcAction.restore) {
      installedState = 'not_installed';
      installedLanguage = null;
      installedVersion = null;
      pendingRecovery = false;
      yield JobEvent.completed(
        reportJson: jsonEncode({
          'action': 'restore',
          'state': installedState,
          'language': null,
        }),
      );
    } else {
      yield JobEvent.completed(
        reportJson: jsonEncode({
          'action': 'status',
          'state': installedState,
          'language': installedLanguage,
          'version': installedVersion,
          'recoverable': pendingRecovery,
        }),
      );
    }
  }

  @override
  Future<UsbPollResult> pollUsbStatus({
    required String workDir,
    required String resourcesDir,
    String? adbPathOverride,
  }) async =>
      UsbPollResult(status: usbStatus, detail: usbDetail, phones: usbPhones);

  @override
  Future<List<PendingRunSummary>> discoverPendingRuns({
    required String stateDir,
    String? workDir,
  }) async {
    if (discoverError != null) {
      throw discoverError!;
    }
    return pendingRuns;
  }

  @override
  Future<List<String>> discardMissingRuns({required String stateDir}) async {
    pendingRuns = const [];
    discoverError = null;
    return discardedRoots;
  }

  @override
  Future<bool> requestWindowsStop(String jobId) async {
    stopRequested = true;
    return true;
  }

  @override
  Future<bool> requestWindowsClose(String jobId) async {
    closeRequested = true;
    return true;
  }

  @override
  Future<bool> respondWindowsPrompt({
    required String jobId,
    required String promptId,
    required bool approved,
  }) async {
    promptResponses.add((jobId, promptId, approved));
    return true;
  }

  @override
  Stream<JobEvent> runWindowsPhoneWorkflow({
    required String jobId,
    required WindowsPhoneRequest request,
  }) {
    activeStream = StreamController<JobEvent>();
    return activeStream!.stream;
  }

  @override
  Future<String> sha256File(String path) async => sha256Digest;

  @override
  Future<bool> launchGameLauncher(String gameDir) async => false;

  @override
  Future<Map<String, int>> resultCounts(String summaryJson) async => counts;

  @override
  Future<UpdateReleaseParse> parseWindowsUpdate({
    required String installed,
    required String body,
  }) async {
    return const UpdateReleaseParse(
      outcome: 'up_to_date',
      available: false,
      changelog: '',
    );
  }
}

class CaptureHostPlatform implements HostPlatform {
  String? nextPickedDir;
  int? freeBytes = 20 * 1024 * 1024 * 1024;
  bool preventClose = false;
  bool closed = false;
  VoidCallback? onCloseRequested;

  @override
  Future<int?> freeSpaceBytes(String path) async => freeBytes;

  @override
  Future<String?> pickDirectory({
    required String title,
    required String initialDir,
  }) async =>
      nextPickedDir;

  @override
  Future<SystemStatus?> systemStatus() async => null;

  @override
  Future<bool> openUrl(String url) async => true;

  @override
  void setOnCloseRequested(VoidCallback? callback) {
    onCloseRequested = callback;
  }

  @override
  Future<void> setPreventClose(bool prevent) async {
    preventClose = prevent;
  }

  @override
  Future<void> closeWindow() async {
    closed = true;
  }
}

class CaptureSettingsStore implements AppSettingsStore {
  CaptureSettingsStore({AppSettingsSnapshot? snapshot})
      : snapshot = snapshot ??
            const AppSettingsSnapshot(
              target: AppTarget.pc,
              language: AceLocale.en,
              workDir: r'D:\Work\HOK ACE Patcher Data',
            );

  AppSettingsSnapshot snapshot;

  @override
  Future<AppSettingsSnapshot> load() async => snapshot;

  @override
  Future<void> save({
    AppTarget? target,
    AceLocale? language,
    String? workDir,
    String? pcGame,
  }) async {
    snapshot = AppSettingsSnapshot(
      target: target ?? snapshot.target,
      language: language ?? snapshot.language,
      workDir: workDir ?? snapshot.workDir,
      pcGame: pcGame ?? snapshot.pcGame,
    );
  }
}

class CaptureDriverInstaller implements AdbDriverInstaller {
  int nextCode = 0;

  @override
  Future<int> install() async => nextCode;
}

class CaptureAndroidHost implements AndroidHostClient {
  final StreamController<AndroidPlatformEvent> eventController =
      StreamController<AndroidPlatformEvent>.broadcast();

  bool rustReady = true;
  String savedLanguage = 'en';
  ShellProviderKind provider = ShellProviderKind.shizuku;
  List<ShellProviderKind> availableProviders = const <ShellProviderKind>[
    ShellProviderKind.wireless,
    ShellProviderKind.shizuku,
    ShellProviderKind.root,
  ];
  ProviderEnvironment environment = const ProviderEnvironment(
    sdkInt: 35,
    release: '15',
    manufacturer: 'Xiaomi',
    model: 'Redmi Note 9 Pro',
    shizukuInstalled: true,
    shizukuAlive: true,
    shizukuPermission: true,
    shizukuUid: 2000,
    wifiConnected: true,
    wirelessPaired: false,
    wirelessSwitchedOn: false,
  );
  bool serviceWorking = false;
  bool pairResult = true;
  bool openGameResult = true;
  bool askForPairingCodeResult = true;

  Map<String, dynamic> reopenPayload = reopenJson();
  final Map<String, Map<String, dynamic>> flowResponses =
      <String, Map<String, dynamic>>{};

  final List<Map<String, dynamic>> flowCalls = <Map<String, dynamic>>[];
  final List<String> pairedCodes = <String>[];
  final List<String> recoveryInstallerIds = <String>[];
  final List<String> openedUrls = <String>[];
  String diagnosticTrace = '2026-12-17 trace line';
  String? workerStateJson = '{"status":"ok","action":"patch"}';
  int openShizukuCalls = 0;
  int requestShizukuCalls = 0;
  int openWirelessSettingsCalls = 0;
  int askForPairingCodeCalls = 0;
  int forgetWirelessPairingCalls = 0;
  int openGameCalls = 0;
  int cancelCalls = 0;
  String appVersion = '2.1.4.2';

  static Map<String, dynamic> reopenJson({
    bool active = false,
    bool stopping = false,
    String language = 'en',
    String provider = 'shizuku',
    String launch = 'NONE',
    String step = 'PREPARE',
    String? id,
    bool pendingWork = false,
    String? wait,
    bool pristineDeltaHeld = false,
    bool recoveryPatch = false,
    bool recoverySetup = false,
    bool recoveryApk = false,
    int savedBytes = 0,
    int prepareBytes = 0,
    String? recoveryApkId,
    Map<String, dynamic>? savedRun,
    Map<String, dynamic>? workerState,
  }) {
    return <String, dynamic>{
      'active': active,
      'stopping': stopping,
      'language': language,
      'provider': provider,
      'launch': launch,
      'decision': <String, dynamic>{'step': step, 'id': id},
      'pending_work': pendingWork,
      'wait': wait,
      'pristine_delta_held': pristineDeltaHeld,
      'recovery_material': <String, dynamic>{
        'patch': recoveryPatch,
        'setup': recoverySetup,
        'saved_apk': recoveryApk,
        'saved_bytes': savedBytes,
        'prepare_bytes': prepareBytes,
        'any': recoveryPatch || recoverySetup || recoveryApk,
      },
      'recovery_apk_id': recoveryApkId,
      'saved_run': savedRun,
      'worker_state': workerState,
    };
  }

  @override
  Stream<AndroidPlatformEvent> get events => eventController.stream;

  @override
  Future<bool> initRustContext() async => rustReady;

  @override
  Future<String?> getLanguage() async => savedLanguage;

  @override
  Future<void> setLanguage(String language) async {
    savedLanguage = language;
  }

  @override
  Future<ShellProviderKind> getProvider() async => provider;

  @override
  Future<void> setProvider(ShellProviderKind next) async {
    provider = next;
  }

  @override
  Future<List<ShellProviderKind>> getAvailableProviders() async =>
      availableProviders;

  @override
  Future<ProviderEnvironment> getProviderEnvironment() async => environment;

  @override
  Future<bool> isPatchServiceWorking() async => serviceWorking;

  @override
  Future<String> flow(String commandJson) async {
    final decoded = jsonDecode(commandJson) as Map<String, dynamic>;
    flowCalls.add(decoded);
    final op = decoded['op'] as String? ?? '';
    if (op == 'reopen') {
      return jsonEncode(reopenPayload);
    }
    if (flowResponses.containsKey(op)) {
      return jsonEncode(flowResponses[op]);
    }
    return jsonEncode(<String, dynamic>{'step': 'wait'});
  }

  @override
  Future<bool> startWorkerAction({
    required String requestJson,
    required ShellProviderKind provider,
    String title = '',
    String text = '',
    String cancelLabel = '',
    String channelName = '',
  }) async {
    serviceWorking = true;
    return true;
  }

  @override
  Future<void> requestWorkerCancel({String? text}) async {
    cancelCalls += 1;
  }

  @override
  Future<bool> askNotificationPermission() async => true;

  @override
  Future<void> postResultNotification({
    required String title,
    required String text,
    bool openGame = false,
    String channelName = 'Patch results',
    String openGameLabel = 'Open game',
  }) async {}

  @override
  Future<String?> readWorkerState() async => workerStateJson;

  @override
  Future<String> readDiagnosticTrace() async => diagnosticTrace;

  @override
  Future<String> readDiagnosticReport() async => '';

  @override
  Future<int> getElapsedRealtimeMs() async => 1000;

  @override
  Future<String> getAppVersion() async => appVersion;

  @override
  Future<bool> publishShortcuts({
    Map<String, String> labels = const <String, String>{},
  }) async =>
      true;

  @override
  Future<String?> consumeLaunchShortcutAction() async => null;

  @override
  Future<bool> openShizuku() async {
    openShizukuCalls += 1;
    return true;
  }

  @override
  Future<bool> requestShizukuPermission() async {
    requestShizukuCalls += 1;
    return true;
  }

  @override
  Future<bool> openWirelessSettings() async {
    openWirelessSettingsCalls += 1;
    return true;
  }

  @override
  Future<bool> askForPairingCode({String? text}) async {
    askForPairingCodeCalls += 1;
    return askForPairingCodeResult;
  }

  @override
  Future<bool> pairWireless(String code) async {
    pairedCodes.add(code);
    if (pairResult) {
      environment = ProviderEnvironment(
        sdkInt: environment.sdkInt,
        release: environment.release,
        manufacturer: environment.manufacturer,
        model: environment.model,
        shizukuInstalled: environment.shizukuInstalled,
        shizukuAlive: environment.shizukuAlive,
        shizukuPermission: environment.shizukuPermission,
        shizukuUid: environment.shizukuUid,
        wifiConnected: environment.wifiConnected,
        wirelessPaired: true,
        wirelessSwitchedOn: true,
      );
    }
    return pairResult;
  }

  @override
  Future<void> forgetWirelessPairing() async {
    forgetWirelessPairingCalls += 1;
    environment = ProviderEnvironment(
      sdkInt: environment.sdkInt,
      release: environment.release,
      manufacturer: environment.manufacturer,
      model: environment.model,
      shizukuInstalled: environment.shizukuInstalled,
      shizukuAlive: environment.shizukuAlive,
      shizukuPermission: environment.shizukuPermission,
      shizukuUid: environment.shizukuUid,
      wifiConnected: environment.wifiConnected,
      wirelessPaired: false,
      wirelessSwitchedOn: environment.wirelessSwitchedOn,
    );
  }

  @override
  Future<bool> openRecoveryApkInstaller(String recoveryId) async {
    recoveryInstallerIds.add(recoveryId);
    return true;
  }

  @override
  Future<bool> openUpdateApkInstaller(String fileName) async => true;

  @override
  Future<bool> canRequestPackageInstalls() async => true;

  @override
  Future<bool> openUnknownAppSourcesSettings() async => true;

  @override
  Future<AndroidUpdateDownloadResult> downloadAndVerifyUpdateApk({
    required String url,
    required String expectedVersion,
    required int expectedBytes,
    String? expectedSha256,
  }) async =>
      const AndroidUpdateDownloadResult(ok: true, fileName: 'update.apk');

  @override
  Future<bool> cancelUpdateDownload() async => true;

  @override
  Future<bool> deleteUpdateApk(String fileName) async => true;

  @override
  Future<bool> openGame() async {
    openGameCalls += 1;
    return openGameResult;
  }

  @override
  Future<bool> openUrl(String url) async {
    openedUrls.add(url);
    return true;
  }

  String filesDir = '/none';

  @override
  Future<String?> getDeviceId() async => 'abc123';

  @override
  Future<String> getFilesDir() async => filesDir;

  Future<void> dispose() async {
    if (!eventController.isClosed) {
      await eventController.close();
    }
  }
}
