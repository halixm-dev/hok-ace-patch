import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_android/hokace_android.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import 'package:hokace_patcher/src/android/android_controller.dart';
import 'package:hokace_patcher/src/android/android_models.dart';
import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/generated/tokens.g.dart';
import 'package:hokace_patcher/src/support/patcher_log.dart';
import 'package:hokace_patcher/src/ui/shared/ace_widgets.dart';
import 'package:hokace_patcher/src/ui/status_shell_screen.dart';

class _FakeAndroidHost implements AndroidHostClient {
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
  bool askNotificationResult = true;
  bool openWirelessSettingsResult = true;
  bool openUrlResult = true;
  bool canRequestPackageInstallsResult = true;
  bool openUnknownAppSourcesResult = true;
  bool openUpdateApkInstallerResult = true;
  AndroidUpdateDownloadResult nextDownloadResult =
      const AndroidUpdateDownloadResult(ok: true, fileName: 'update.apk');
  Future<AndroidUpdateDownloadResult> Function({
    required String url,
    required String expectedVersion,
    required int expectedBytes,
    String? expectedSha256,
  })? onDownloadUpdateApk;
  int openUnknownAppSourcesCalls = 0;
  int cancelUpdateDownloadCalls = 0;
  final List<String> updateInstallerFiles = <String>[];
  final List<String> deletedUpdateApks = <String>[];
  final List<Map<String, Object?>> downloadRequests = <Map<String, Object?>>[];

  Map<String, dynamic> reopenPayload = _reopenJson();
  bool refuseWorkerStart = false;
  int workerStarts = 0;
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
  int askNotificationPermissionCalls = 0;
  int openWirelessSettingsCalls = 0;
  int askForPairingCodeCalls = 0;
  int forgetWirelessPairingCalls = 0;
  int openGameCalls = 0;
  int cancelCalls = 0;
  String appVersion = '2.1.4.1';

  static Map<String, dynamic> _reopenJson({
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
      final canned = flowResponses[op]!;
      if (op == 'launch' && canned['step'] == 'start') {
        reopenPayload['active'] = true;
      }
      if ((op == 'advance' || op == 'stop') && canned['step'] == 'end') {
        reopenPayload['active'] = false;
        reopenPayload['stopping'] = false;
      }
      if (op == 'remove') {
        reopenPayload['pristine_delta_held'] = false;
      }
      return jsonEncode(canned);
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
    if (refuseWorkerStart) {
      throw const WorkerStartRefusedException();
    }
    workerStarts += 1;
    serviceWorking = true;
    return true;
  }

  @override
  Future<void> requestWorkerCancel({String? text}) async {
    cancelCalls += 1;
  }

  @override
  Future<bool> askNotificationPermission() async {
    askNotificationPermissionCalls += 1;
    return askNotificationResult;
  }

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
    return openWirelessSettingsResult;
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
  Future<bool> openUpdateApkInstaller(String fileName) async {
    updateInstallerFiles.add(fileName);
    return openUpdateApkInstallerResult;
  }

  @override
  Future<bool> canRequestPackageInstalls() async =>
      canRequestPackageInstallsResult;

  @override
  Future<bool> openUnknownAppSourcesSettings() async {
    openUnknownAppSourcesCalls += 1;
    return openUnknownAppSourcesResult;
  }

  @override
  Future<AndroidUpdateDownloadResult> downloadAndVerifyUpdateApk({
    required String url,
    required String expectedVersion,
    required int expectedBytes,
    String? expectedSha256,
  }) async {
    downloadRequests.add(<String, Object?>{
      'url': url,
      'expectedVersion': expectedVersion,
      'expectedBytes': expectedBytes,
      'expectedSha256': expectedSha256,
    });
    if (onDownloadUpdateApk != null) {
      return onDownloadUpdateApk!(
        url: url,
        expectedVersion: expectedVersion,
        expectedBytes: expectedBytes,
        expectedSha256: expectedSha256,
      );
    }
    return nextDownloadResult;
  }

  @override
  Future<bool> cancelUpdateDownload() async {
    cancelUpdateDownloadCalls += 1;
    return true;
  }

  @override
  Future<bool> deleteUpdateApk(String fileName) async {
    deletedUpdateApks.add(fileName);
    return true;
  }

  @override
  Future<bool> openGame() async {
    openGameCalls += 1;
    return openGameResult;
  }

  @override
  Future<bool> openUrl(String url) async {
    openedUrls.add(url);
    if (!openUrlResult) {
      return false;
    }
    return true;
  }

  String filesDir = '/none';

  @override
  Future<String?> getDeviceId() async => 'abc123';

  @override
  Future<String> getFilesDir() async => filesDir;

  Future<void> dispose() => eventController.close();
}

class _FakeBridgeClient implements BridgeClient {
  @override
  Future<BridgeStatus> loadStatus() async {
    return const BridgeStatus(
      coreVersion: '0.1.0',
      runningGameProcesses: [],
      discoveredGames: [],
      bridgeReady: true,
    );
  }

  @override
  Future<List<String>> discoverPcGames({
    String? rememberedDir,
    List<String> extraRoots = const [],
  }) async =>
      const [];

  @override
  Future<String> resolvePcGameRoot(String folder) async => folder;

  @override
  Future<List<String>> runningPcProcesses() async => const [];

  @override
  Future<bool> hasPendingPcRecovery({
    required String workDir,
    required String gameDir,
  }) async =>
      false;

  @override
  Stream<JobEvent> runPcJob(PcJobRequest request) => const Stream.empty();

  @override
  Future<UsbPollResult> pollUsbStatus({
    required String workDir,
    required String resourcesDir,
    String? adbPathOverride,
  }) async =>
      const UsbPollResult(status: 'missing', detail: '', phones: []);

  @override
  Future<List<PendingRunSummary>> discoverPendingRuns({
    required String stateDir,
    String? workDir,
  }) async =>
      const [];

  @override
  Future<List<String>> discardMissingRuns({required String stateDir}) async =>
      const [];

  @override
  Future<bool> requestWindowsStop(String jobId) async => false;

  @override
  Future<bool> requestWindowsClose(String jobId) async => false;

  @override
  Future<bool> respondWindowsPrompt({
    required String jobId,
    required String promptId,
    required bool approved,
  }) async =>
      false;

  @override
  Stream<JobEvent> runWindowsPhoneWorkflow({
    required String jobId,
    required WindowsPhoneRequest request,
  }) =>
      const Stream.empty();

  @override
  Future<String> sha256File(String path) async => '';

  @override
  Future<bool> launchGameLauncher(String gameDir) async => false;

  @override
  Future<Map<String, int>> resultCounts(String summaryJson) async => const {};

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

class _Harness extends StatefulWidget {
  const _Harness({
    super.key,
    required this.controller,
    this.initialLocale = AceLocale.en,
  });

  final AndroidController controller;
  final AceLocale initialLocale;

  @override
  State<_Harness> createState() => _HarnessState();
}

class _HarnessState extends State<_Harness> {
  late AceLocale _locale = widget.initialLocale;
  final _FakeBridgeClient _bridge = _FakeBridgeClient();

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      theme: aceTheme(),
      home: StatusShellScreen(
        bridge: _bridge,
        strings: AceStrings(_locale),
        locale: _locale,
        onLocaleChanged: (next) async {
          setState(() => _locale = next);
          await widget.controller.syncLocale(next);
        },
        androidController: widget.controller,
      ),
    );
  }
}

Future<void> _openOverflowMenu(WidgetTester tester) async {
  final trigger = find.byKey(
    const ValueKey<String>('android-overflow-menu-button'),
  );
  await tester.ensureVisible(trigger);
  await tester.tap(trigger);
  await tester.pumpAndSettle();
}

void _testAndroidWidgets(
  String description,
  WidgetTesterCallback callback,
) {
  testWidgets(description, (tester) async {
    final previous = debugDefaultTargetPlatformOverride;
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      await callback(tester);
    } finally {
      debugDefaultTargetPlatformOverride = previous;
    }
  });
}

Future<void> _answerReport(WidgetTester tester) async {
  await tester.enterText(
    find.byKey(const ValueKey<String>('log-dialog-problem')),
    'It closed',
  );
  await tester.enterText(
    find.byKey(const ValueKey<String>('log-dialog-before')),
    'Tapped Start',
  );
  await tester.pumpAndSettle();
}

void main() {
  _testAndroidWidgets('renders provider picker in EN and ID and toggles guides', (
    tester,
  ) async {
    final host = _FakeAndroidHost();
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    const id = AceStrings(AceLocale.id);

    expect(find.text(en.connectionMethod), findsOneWidget);
    expect(find.text(en.providerWireless), findsOneWidget);
    expect(find.text(en.providerShizuku), findsOneWidget);
    expect(find.text(en.providerRoot), findsOneWidget);
    expect(find.text(en.start), findsOneWidget);

    // Toggle Shizuku guide on.
    await tester.ensureVisible(find.byKey(const ValueKey<String>('android-guide-toggle')));
    await tester.tap(find.byKey(const ValueKey<String>('android-guide-toggle')));
    await tester.pumpAndSettle();
    expect(find.text(en.shizukuGuideInstall), findsOneWidget);

    // Switch to Root and verify Root guide updates.
    await tester.ensureVisible(find.byKey(const ValueKey<String>('android-provider-root')));
    await tester.tap(find.byKey(const ValueKey<String>('android-provider-root')));
    await tester.pumpAndSettle();
    expect(controller.provider, ShellProviderKind.root);
    expect(find.text(en.rootGuideRoot), findsOneWidget);

    // Switch locale to Bahasa Indonesia.
    await tester.ensureVisible(find.byKey(const ValueKey<String>('android-language-id')));
    await tester.tap(find.byKey(const ValueKey<String>('android-language-id')));
    await tester.pumpAndSettle();
    expect(find.text(id.connectionMethod), findsOneWidget);
    expect(find.text(id.providerRoot), findsOneWidget);
    expect(find.text(id.rootGuideRoot), findsOneWidget);
  });

  _testAndroidWidgets('shows Shizuku readiness actions for missing, stopped, and unauthorized states', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..provider = ShellProviderKind.shizuku
      ..environment = const ProviderEnvironment(
        sdkInt: 35,
        release: '15',
        manufacturer: 'Xiaomi',
        model: 'Redmi Note 9 Pro',
        shizukuInstalled: false,
        shizukuAlive: false,
        shizukuPermission: false,
        shizukuUid: -1,
        wifiConnected: true,
        wirelessPaired: false,
        wirelessSwitchedOn: false,
      );
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    expect(find.text(en.installShizuku), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey<String>('android-primary-action-button')));
    await tester.pumpAndSettle();
    expect(host.openShizukuCalls, 1);

    // Installed + alive, but permission not granted yet.
    host.environment = const ProviderEnvironment(
      sdkInt: 35,
      release: '15',
      manufacturer: 'Xiaomi',
      model: 'Redmi Note 9 Pro',
      shizukuInstalled: true,
      shizukuAlive: true,
      shizukuPermission: false,
      shizukuUid: 2000,
      wifiConnected: true,
      wirelessPaired: false,
      wirelessSwitchedOn: false,
    );
    await controller.refreshState();
    await tester.pumpAndSettle();

    expect(find.text(en.authorizeShizuku), findsNWidgets(2));
    await tester.tap(find.byKey(const ValueKey<String>('android-primary-action-button')));
    await tester.pumpAndSettle();
    expect(host.requestShizukuCalls, 1);
  });

  _testAndroidWidgets('Wireless Pair posts the code notification and opens settings', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..provider = ShellProviderKind.wireless;
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    expect(find.text(en.pairWirelessDebugging), findsOneWidget);
    expect(find.text(en.pair), findsOneWidget);
    expect(find.byKey(const ValueKey<String>('wireless-pairing-panel')), findsNothing);
    expect(
      find.byKey(const ValueKey<String>('wireless-pairing-code-field')),
      findsNothing,
    );

    await tester.tap(find.byKey(const ValueKey<String>('android-primary-action-button')));
    await tester.pumpAndSettle();

    expect(host.askNotificationPermissionCalls, 1);
    expect(host.askForPairingCodeCalls, 1);
    expect(host.openWirelessSettingsCalls, 1);
    expect(host.pairedCodes, isEmpty);

    // Pairing finishes in the notification; returning to the patcher refreshes state.
    host.environment = const ProviderEnvironment(
      sdkInt: 35,
      release: '15',
      manufacturer: 'Xiaomi',
      model: 'Redmi Note 9 Pro',
      shizukuInstalled: true,
      shizukuAlive: true,
      shizukuPermission: true,
      shizukuUid: 2000,
      wifiConnected: true,
      wirelessPaired: true,
      wirelessSwitchedOn: true,
    );
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();

    expect(find.text(en.start), findsOneWidget);
    expect(find.byKey(const ValueKey<String>('wireless-pairing-panel')), findsNothing);
  });

  _testAndroidWidgets('Wireless Pair reports notification permission and silent notifications', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..provider = ShellProviderKind.wireless
      ..askNotificationResult = false;
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    await tester.tap(find.byKey(const ValueKey<String>('android-primary-action-button')));
    await tester.pumpAndSettle();
    expect(find.text(en.pairAllowNotifications), findsOneWidget);
    expect(host.askForPairingCodeCalls, 0);
    expect(host.openWirelessSettingsCalls, 0);

    host.askNotificationResult = true;
    host.askForPairingCodeResult = false;
    await tester.tap(find.byKey(const ValueKey<String>('android-primary-action-button')));
    await tester.pumpAndSettle();
    expect(find.text(en.pairNotificationsOff), findsOneWidget);
    expect(host.askForPairingCodeCalls, 1);
    expect(host.openWirelessSettingsCalls, 0);
  });

  _testAndroidWidgets('locks language and provider choices while saved work is pending', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        pendingWork: true,
        step: 'RECOVER_PATCH',
      );
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    expect(find.text(en.choicesLocked), findsOneWidget);

    await tester.ensureVisible(find.byKey(const ValueKey<String>('android-provider-root')));
    await tester.tap(find.byKey(const ValueKey<String>('android-provider-root')));
    await tester.pumpAndSettle();
    expect(controller.provider, ShellProviderKind.shizuku);
  });

  _testAndroidWidgets('gates First Setup consent behind both checkboxes in EN and ID', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        active: true,
        pendingWork: true,
      );
    host.flowResponses['start'] = <String, dynamic>{
      'step': 'confirm_first_setup',
      'preparation': 'prep-42',
      'run': 'run-99',
    };
    host.flowResponses['confirm_first_setup'] = <String, dynamic>{
      'step': 'wait',
    };
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.id);
    await controller.startTranslate();

    await tester.pumpWidget(
      _Harness(controller: controller, initialLocale: AceLocale.id),
    );
    await tester.pumpAndSettle();

    const id = AceStrings(AceLocale.id);
    expect(find.text(id.firstSetupDeletesLocalGameData), findsOneWidget);

    FilledButton confirmButton() => tester.widget<FilledButton>(
          find.byKey(const ValueKey<String>('setup-confirm-button')),
        );

    expect(confirmButton().onPressed, isNull);

    await tester.ensureVisible(
      find.byKey(const ValueKey<String>('setup-data-loss-checkbox')),
    );
    await tester.tap(
      find.byKey(const ValueKey<String>('setup-data-loss-checkbox')),
    );
    await tester.pumpAndSettle();
    expect(confirmButton().onPressed, isNull);

    await tester.ensureVisible(
      find.byKey(const ValueKey<String>('setup-scan-login-checkbox')),
    );
    await tester.tap(
      find.byKey(const ValueKey<String>('setup-scan-login-checkbox')),
    );
    await tester.pumpAndSettle();
    expect(confirmButton().onPressed, isNotNull);

    await tester.ensureVisible(find.byKey(const ValueKey<String>('setup-confirm-button')));
    await tester.tap(find.byKey(const ValueKey<String>('setup-confirm-button')));
    // Transitioning to the running card shows an indeterminate LinearProgressIndicator.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));

    final confirmCall = host.flowCalls.lastWhere(
      (call) => call['op'] == 'confirm_first_setup',
    );
    expect(confirmCall['preparation'], 'prep-42');
    expect(confirmCall['run'], 'run-99');
    expect(controller.route, AndroidScreenRoute.running);
  });

  _testAndroidWidgets('handles First Setup download wait Open game and Confirm updates', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        active: true,
        pendingWork: true,
      );
    host.flowResponses['start'] = <String, dynamic>{
      'step': 'confirm_setup_update',
      'setup': 'setup-77',
    };
    host.flowResponses['confirm_setup_update'] = <String, dynamic>{
      'step': 'wait',
    };
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en);
    await controller.startTranslate();

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    expect(find.text(en.finishGameSetup), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey<String>('setup-open-game-button')));
    await tester.pumpAndSettle();
    expect(host.openGameCalls, 1);
    expect(
      host.flowCalls.any((call) => call['op'] == 'opened_game_for_setup'),
      isTrue,
    );

    FilledButton updateButton() => tester.widget<FilledButton>(
          find.byKey(const ValueKey<String>('setup-update-confirm-button')),
        );
    expect(updateButton().onPressed, isNull);

    await tester.tap(find.byKey(const ValueKey<String>('setup-update-checkbox')));
    await tester.pumpAndSettle();
    expect(updateButton().onPressed, isNotNull);

    await tester.ensureVisible(
      find.byKey(const ValueKey<String>('setup-update-confirm-button')),
    );
    await tester.tap(
      find.byKey(const ValueKey<String>('setup-update-confirm-button')),
    );
    // Transitioning to the running card shows an indeterminate LinearProgressIndicator.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));

    final updateCall = host.flowCalls.lastWhere(
      (call) => call['op'] == 'confirm_setup_update',
    );
    expect(updateCall['setup'], 'setup-77');
    expect(controller.route, AndroidScreenRoute.running);
  });

  _testAndroidWidgets('confirms Remove translation dialog and renders completed result card', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(pristineDeltaHeld: true);
    host.flowResponses['remove'] = <String, dynamic>{
      'step': 'end',
      'end': 'result',
      'record': <String, dynamic>{
        'status': 'done',
        'action': 'remove',
        'launch_allowed': true,
      },
    };
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    await _openOverflowMenu(tester);
    await tester.tap(find.byKey(const ValueKey<String>('android-remove-button')));
    await tester.pumpAndSettle();

    expect(find.text(en.removeConfirmation), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey<String>('remove-dialog-confirm')));
    await tester.pumpAndSettle();

    expect(host.flowCalls.any((c) => c['op'] == 'remove'), isTrue);
    expect(find.byKey(const ValueKey<String>('android-result-card')), findsOneWidget);
    expect(find.text(en.translationRemoved), findsOneWidget);
    expect(controller.pristineDeltaHeld, isFalse);

    await _openOverflowMenu(tester);
    expect(find.byKey(const ValueKey<String>('android-remove-button')), findsNothing);
    expect(find.text(en.removeTranslation), findsNothing);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey<String>('android-result-open-game-button')),
    );
    await tester.pumpAndSettle();
    expect(host.openGameCalls, 1);

    await tester.tap(
      find.byKey(const ValueKey<String>('android-result-start-another-button')),
    );
    await tester.pumpAndSettle();
    expect(host.flowCalls.any((c) => c['op'] == 'end'), isTrue);
  });

  _testAndroidWidgets('renders Space freed result card and cleared loading state after free up space', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..flowResponses['launch'] = <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{
          'action': 'free_space',
          'remove_saved_apks': false,
          'flow': 'flow-free',
        },
      }
      ..flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
      };
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await controller.launchFreeSpace();
    expect(controller.route, AndroidScreenRoute.running);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pump();
    host.serviceWorking = false;
    host.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerFinished,
        record:
            '{"status":"space_freed","action":"free_space","flow":"flow-free",'
            '"freed_bytes":2500000000,"free_bytes":5000000000,'
            '"removed_saved_apks":false}',
      ),
    );
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    expect(controller.route, AndroidScreenRoute.completed);
    expect(controller.busy, isFalse);
    expect(controller.needsPolling, isFalse);
    expect(find.byKey(const ValueKey<String>('android-result-card')), findsOneWidget);
    expect(find.text(en.spaceFreed), findsOneWidget);
    expect(find.text('Freed'), findsOneWidget);
    expect(find.text('2.5 GB'), findsOneWidget);
    expect(find.text('Free now'), findsOneWidget);
    expect(find.text('5.0 GB'), findsOneWidget);
    expect(find.text(en.translationAdded), findsNothing);
    expect(
      find.byKey(const ValueKey<String>('android-result-open-game-button')),
      findsNothing,
    );

    await tester.tap(
      find.byKey(const ValueKey<String>('android-result-start-button')),
    );
    await tester.pumpAndSettle();
    expect(host.flowCalls.any((c) => c['op'] == 'start'), isTrue);
  });

  _testAndroidWidgets('shows freed amount on storage wait card after Free up space', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        pendingWork: true,
        wait: 'STORAGE',
        workerState: <String, dynamic>{
          'status': 'space_freed',
          'action': 'free_space',
          'freed_bytes': 2500000000,
          'free_bytes': 5000000000,
          'removed_saved_apks': false,
          'storage_wait': true,
        },
      );
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    expect(
      find.byKey(const ValueKey<String>('android-storage-wait-card')),
      findsOneWidget,
    );
    expect(find.text(en.storageWaitFreed(size: '2.5 GB')), findsOneWidget);
  });

  test('a blocked install gives way to a later storage shortage', () {
    const refusal =
        'Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]';
    expect(isInstallBlocked(null), isFalse);
    expect(isInstallBlocked(refusal), isTrue);
    expect(isInstallBlocked('$refusal; recovery stopped: $refusal'), isTrue);
    expect(
      isInstallBlocked(
        '$refusal; recovery stopped: Insufficient storage for First setup '
        'recovery installer: 2000000000 bytes required, 1000000000 available; '
        'keep recovery material',
      ),
      isFalse,
    );
  });

  _testAndroidWidgets('a blocked install names the cause and offers to install again', (
    tester,
  ) async {
    const en = AceStrings(AceLocale.en);
    const refusal =
        'Device command failed (1):\n'
        'Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]';
    Map<String, dynamic> stopped(String error) => _FakeAndroidHost._reopenJson(
      pendingWork: true,
      step: 'RECOVER_PATCH',
      id: 'session-1',
      workerState: <String, dynamic>{
        'status': 'recovery_required',
        'action': 'patch',
        'error': error,
      },
    );
    // Reopened: only the saved record still names the refusal.
    final host = _FakeAndroidHost()..reopenPayload = stopped(refusal);
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    final button = find.byKey(
      const ValueKey<String>('android-stop-card-recover-button'),
    );
    expect(find.text(en.errorInstallBlocked), findsOneWidget);
    expect(find.textContaining('INSTALL_FAILED'), findsNothing);
    expect(
      find.descendant(
        of: button,
        matching: find.text(en.tryInstallationAgain),
      ),
      findsOneWidget,
    );
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(host.flowCalls.any((call) => call['op'] == 'recover'), isTrue);

    // A later error of another kind keeps the general recovery label.
    host.reopenPayload = stopped(
      '$refusal; recovery: INSTALL_FAILED_INSUFFICIENT_STORAGE',
    );
    await controller.refreshState();
    await tester.pumpAndSettle();
    expect(find.text(en.errorInstallBlocked), findsNothing);
    expect(
      find.descendant(
        of: button,
        matching: find.text(en.restoreInterruptedPatch),
      ),
      findsOneWidget,
    );
  });

  _testAndroidWidgets('renders StopCard, storage wait, and re-download consent/wait routes', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        pendingWork: true,
        wait: 'STORAGE',
        recoveryPatch: true,
      );
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey<String>('android-storage-wait-card')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey<String>('android-recovery-card')),
      findsOneWidget,
    );

    await tester.tap(
      find.byKey(const ValueKey<String>('android-storage-free-button')),
    );
    await tester.pumpAndSettle();
    final launchCall = host.flowCalls.lastWhere((c) => c['op'] == 'launch');
    expect((launchCall['action'] as Map<String, dynamic>)['action'], 'free_space');

    await tester.tap(
      find.byKey(const ValueKey<String>('android-storage-retry-button')),
    );
    await tester.pumpAndSettle();
    expect(
      host.flowCalls.any((c) => c['op'] == 'resume_storage_wait'),
      isTrue,
    );

    // Switch to re-download download-wait route.
    host.reopenPayload = _FakeAndroidHost._reopenJson(
      pendingWork: true,
      wait: 'REDOWNLOAD_DOWNLOAD',
      savedRun: <String, dynamic>{
        'id': 'run-1',
        'action': 'translate',
        'lifecycle': 'claimed',
      },
    );
    await controller.refreshState();
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey<String>('android-redownload-wait-card')),
      findsOneWidget,
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey<String>('android-redownload-open-game-button')),
    );
    await tester.tap(
      find.byKey(const ValueKey<String>('android-redownload-open-game-button')),
    );
    await tester.pumpAndSettle();
    expect(host.openGameCalls, 1);

    // Switch to source-downloads wait route (distinct from First Setup update).
    host.reopenPayload = _FakeAndroidHost._reopenJson(
      pendingWork: true,
      wait: 'SOURCE_DOWNLOADS',
      savedRun: <String, dynamic>{
        'id': 'run-1',
        'action': 'translate',
        'lifecycle': 'authorized',
        'source_downloads': 'required',
      },
    );
    await controller.refreshState();
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey<String>('android-source-downloads-card')),
      findsOneWidget,
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey<String>('android-source-downloads-confirm-button')),
    );
    await tester.tap(
      find.byKey(const ValueKey<String>('android-source-downloads-confirm-button')),
    );
    await tester.pumpAndSettle();
    expect(
      host.flowCalls.any((c) => c['op'] == 'confirm_source_downloads'),
      isTrue,
    );
  });

  _testAndroidWidgets('handles emergency restore, Send log, free space dialog, and update prompt', (
    tester,
  ) async {
    final recoverySha = 'a' * 64;
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        pendingWork: true,
        step: 'VERIFY',
        id: 'emerg-uuid-1',
        recoveryApk: true,
        savedBytes: 4200000000,
        prepareBytes: 8500000000,
        recoveryApkId: recoverySha,
      );
    addTearDown(host.dispose);
    final sentLogs = <String>[];
    final controller = AndroidController(
      host: host,
      logRelay: LogRelay(
        address: 'https://relay.test/',
        post: (_, content) async {
          sentLogs.add(content);
          return 'K7Q2MX';
        },
      ),
      onCheckUpdate: (_) async => AndroidUpdateInfo(
        available: true,
        latestVersion: '1.12.0.0',
        changelog: '- Faster Android patching',
        downloadUrl: 'https://github.com/halixm-dev/hok-ace-patch/releases/download/v1.12.0.0/app.apk',
        bytes: 1024,
        message: (_) => 'A newer patcher version is available.',
      ),
    );
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey<String>('android-emergency-restore-card')),
      findsOneWidget,
    );

    await tester.tap(
      find.byKey(const ValueKey<String>('android-emergency-reinstall-button')),
    );
    await tester.pumpAndSettle();
    expect(host.recoveryInstallerIds, <String>[recoverySha]);

    // Overflow menu Free up space shows confirmation dialog with saved APK opt-in.
    await _openOverflowMenu(tester);
    await tester.tap(
      find.byKey(const ValueKey<String>('android-free-space-button')),
    );
    await tester.pumpAndSettle();
    const en = AceStrings(AceLocale.en);
    expect(
      find.text(
        en.removeSavedApks(
          saved: '4.2\u00A0GB',
          prepare: '8.5\u00A0GB',
        ),
      ),
      findsOneWidget,
    );
    final checkbox = find.byKey(
      const ValueKey<String>('free-space-remove-apks-checkbox'),
    );
    await tester.ensureVisible(checkbox);
    await tester.pumpAndSettle();
    await tester.tap(checkbox);
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey<String>('free-space-dialog-confirm')),
    );
    await tester.pumpAndSettle();
    final freeSpaceCall = host.flowCalls.lastWhere((c) => c['op'] == 'launch');
    expect(
      (freeSpaceCall['action'] as Map<String, dynamic>)['remove_saved_apks'],
      isTrue,
    );

    await tester.tap(
      find.byKey(const ValueKey<String>('android-emergency-verify-button')),
    );
    await tester.pumpAndSettle();
    expect(host.flowCalls.any((c) => c['op'] == 'recover'), isTrue);

    // Send the log from the contextual emergency card.
    await tester.tap(
      find.byKey(const ValueKey<String>('android-emergency-log-button')),
    );
    await tester.pumpAndSettle();
    expect(find.text(en.sendLogDetail), findsOneWidget);
    await _answerReport(tester);
    await tester.tap(find.byKey(const ValueKey<String>('log-dialog-send')));
    await tester.pumpAndSettle();
    expect(find.text('K7Q2MX'), findsOneWidget);
    expect(sentLogs.single, contains('2026-12-17 trace line'));
    expect(sentLogs.single, contains('== Worker state =='));
    await tester.tap(find.text(en.close));
    await tester.pumpAndSettle();

    // Check for updates via overflow menu and trigger download URL.
    await _openOverflowMenu(tester);
    await tester.tap(
      find.byKey(const ValueKey<String>('android-check-updates-button')),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey<String>('android-update-card')), findsOneWidget);
    expect(find.textContaining('1.12.0.0'), findsOneWidget);
    expect(find.text('- Faster Android patching'), findsOneWidget);
    expect(
      find.byKey(const ValueKey<String>('android-overflow-menu-badge')),
      findsOneWidget,
    );
    expect(
      find.byTooltip(const AceStrings(AceLocale.en).overflowMenuUpdateAvailable),
      findsOneWidget,
    );
    await _openOverflowMenu(tester);
    expect(find.text(const AceStrings(AceLocale.en).updateAvailable), findsOneWidget);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();

    // Clear pending recovery work so the in-app update button is enabled.
    host.reopenPayload = _FakeAndroidHost._reopenJson();
    await controller.refreshState();
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey<String>('android-download-update-button')),
    );
    await tester.pumpAndSettle();
    expect(host.downloadRequests, hasLength(1));
    expect(host.updateInstallerFiles, <String>['update.apk']);
    expect(host.openedUrls, isEmpty);

    await tester.tap(
      find.byKey(const ValueKey<String>('android-dismiss-update-button')),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey<String>('android-update-card')), findsNothing);
  });

  _testAndroidWidgets('replaces tools row with masthead overflow menu in EN and ID and reflects live states', (
    tester,
  ) async {
    final updateCompleter = Completer<AndroidUpdateInfo>();
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(pristineDeltaHeld: true);
    addTearDown(host.dispose);
    final controller = AndroidController(
      logRelay: const LogRelay(address: 'https://relay.test/'),
      host: host,
      onCheckUpdate: (_) => updateCompleter.future,
    );
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    const id = AceStrings(AceLocale.id);

    // Old visible tools row and inline action buttons are gone.
    expect(find.byKey(const ValueKey<String>('android-tools-row')), findsNothing);
    expect(find.byKey(const ValueKey<String>('android-free-space-button')), findsNothing);
    expect(find.byKey(const ValueKey<String>('android-check-updates-button')), findsNothing);
    expect(find.byKey(const ValueKey<String>('android-remove-button')), findsNothing);
    expect(find.byKey(const ValueKey<String>('android-export-log-button')), findsNothing);
    expect(find.byKey(const ValueKey<String>('android-overflow-menu-badge')), findsNothing);
    expect(find.byTooltip(en.overflowMenu), findsOneWidget);
    expect(
      find.byKey(const ValueKey<String>('android-language-note')),
      findsNothing,
    );

    // Open menu and verify EN labels (6 entries, normal update color).
    await _openOverflowMenu(tester);
    expect(find.text(en.freeUpSpace), findsOneWidget);
    expect(find.text(en.checkForUpdates), findsOneWidget);
    expect(find.text(en.removeTranslation), findsOneWidget);
    expect(find.text(en.sendLog), findsOneWidget);
    expect(find.text(en.reportToDiscord), findsOneWidget);
    expect(find.text(en.githubSource), findsOneWidget);
    expect(find.text('Save log for help'), findsNothing);
    expect(find.byKey(const ValueKey<String>('android-export-log-button')), findsNothing);

    // Check normal update text color, then tap Report to Discord and GitHub source.
    final normalUpdateText = tester.widget<Text>(find.text(en.checkForUpdates));
    expect(normalUpdateText.style?.color, isNot(AceColors.warning));
    await tester.tap(find.byKey(const ValueKey<String>('android-report-discord-button')));
    await tester.pumpAndSettle();
    await _openOverflowMenu(tester);
    await tester.tap(find.byKey(const ValueKey<String>('android-github-source-button')));
    await tester.pumpAndSettle();
    expect(host.openedUrls, <String>[discordSupportUrl, githubSourceUrl]);

    // Trigger update check and verify checking state disables item, updates label, and avoids warning color.
    await _openOverflowMenu(tester);
    await tester.tap(find.byKey(const ValueKey<String>('android-check-updates-button')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    await _openOverflowMenu(tester);
    final checkingItem = tester.widget<PopupMenuItem<Object?>>(
      find.byKey(const ValueKey<String>('android-check-updates-button')),
    );
    expect(checkingItem.enabled, isFalse);
    expect(find.text(en.checkingForUpdates), findsOneWidget);
    final checkingText = tester.widget<Text>(find.text(en.checkingForUpdates));
    expect(checkingText.style?.color, isNot(AceColors.warning));
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();

    // Complete update check with available update; verify badge & tooltip.
    updateCompleter.complete(
      AndroidUpdateInfo(
        available: true,
        latestVersion: '2.9.0.0',
        changelog: '- Test update',
        downloadUrl: 'https://example.invalid/app.apk',
        message: (_) => 'Update ready.',
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey<String>('android-overflow-menu-badge')), findsOneWidget);
    expect(find.byTooltip(en.overflowMenuUpdateAvailable), findsOneWidget);

    // Verify EN available update menu text uses warning color.
    await _openOverflowMenu(tester);
    final availableEnText = tester.widget<Text>(find.text(en.updateAvailable));
    expect(availableEnText.style?.color, AceColors.warning);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();

    // Switch locale to ID and verify localized menu labels.
    await tester.ensureVisible(find.byKey(const ValueKey<String>('android-language-id')));
    await tester.tap(find.byKey(const ValueKey<String>('android-language-id')));
    await tester.pumpAndSettle();
    expect(find.byTooltip(id.overflowMenuUpdateAvailable), findsOneWidget);
    await _openOverflowMenu(tester);
    expect(find.text(id.freeUpSpace), findsOneWidget);
    expect(find.text(id.updateAvailable), findsOneWidget);
    expect(find.text(id.removeTranslation), findsOneWidget);
    expect(find.text(id.sendLog), findsOneWidget);
    expect(find.text(id.reportToDiscord), findsOneWidget);
    expect(find.text(id.githubSource), findsOneWidget);
    final availableIdText = tester.widget<Text>(find.text(id.updateAvailable));
    expect(availableIdText.style?.color, AceColors.warning);
    expect(find.text('Simpan log untuk bantuan'), findsNothing);
    // Keep failure assertions below after closing the menu.
    expect(find.byKey(const ValueKey<String>('android-export-log-button')), findsNothing);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
  });

  _testAndroidWidgets('update card follows a language change', (tester) async {
    const en = AceStrings(AceLocale.en);
    const id = AceStrings(AceLocale.id);
    final host = _FakeAndroidHost();
    addTearDown(host.dispose);
    final controller = AndroidController(
      host: host,
      onCheckUpdate: (_) async => AndroidUpdateInfo(
        available: false,
        message: (strings) => strings.youHaveTheLatestPatcherVersion,
      ),
    );
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await controller.checkForUpdates();
    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();
    expect(find.text(en.youHaveTheLatestPatcherVersion), findsOneWidget);

    final indonesian = find.text('Bahasa Indonesia');
    await tester.ensureVisible(indonesian);
    await tester.tap(indonesian);
    await tester.pumpAndSettle();
    expect(find.text(id.youHaveTheLatestPatcherVersion), findsOneWidget);
    expect(find.text(en.youHaveTheLatestPatcherVersion), findsNothing);
  });

  _testAndroidWidgets(
    'lays out primary and setup cards side by side on wide Android view and stacks when narrow',
    (tester) async {
      final host = _FakeAndroidHost();
      addTearDown(host.dispose);
      final controller = AndroidController(host: host);
      addTearDown(controller.dispose);
      await controller.initialize(language: AceLocale.en, autoResume: false);

      tester.view.physicalSize = const Size(960, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(_Harness(controller: controller));
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(find.byKey(const ValueKey<String>('ace-shell-backdrop')), findsOneWidget);
      expect(find.byKey(const ValueKey<String>('ace-backdrop-watermark')), findsOneWidget);
      expect(find.byKey(const ValueKey<String>('ace-masthead-wordmark')), findsOneWidget);

      final statusRect = tester.getRect(
        find.byKey(const ValueKey<String>('android-status-card')),
      );
      final setupRect = tester.getRect(
        find.byKey(const ValueKey<String>('android-setup-card')),
      );
      expect(setupRect.left, greaterThan(statusRect.left));
      expect(statusRect.left, closeTo(16, 0.1));
      expect(setupRect.right, closeTo(960 - 16, 0.1));
      expect(statusRect.top, closeTo(setupRect.top, 0.1));
      expect(statusRect.height, closeTo(setupRect.height, 0.1));

      // Language selector keeps Android keys and switches locale.
      expect(find.byKey(const ValueKey<String>('android-language-en')), findsOneWidget);
      expect(find.byKey(const ValueKey<String>('android-language-id')), findsOneWidget);
      await tester.ensureVisible(find.byKey(const ValueKey<String>('android-language-id')));
      await tester.tap(find.byKey(const ValueKey<String>('android-language-id')));
      await tester.pumpAndSettle();
      expect(find.text(const AceStrings(AceLocale.id).translationLanguage), findsOneWidget);

      // Narrow screen with large text scale stacks cards without overflow.
      tester.view.physicalSize = const Size(320, 640);
      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(textScaler: TextScaler.linear(2.0)),
          child: _Harness(controller: controller),
        ),
      );
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(find.byKey(const ValueKey<String>('ace-masthead-wordmark')), findsOneWidget);
      final narrowStatus = tester.getRect(
        find.byKey(const ValueKey<String>('android-status-card')),
      );
      final narrowSetup = tester.getRect(
        find.byKey(const ValueKey<String>('android-setup-card')),
      );
      expect(narrowSetup.top, greaterThan(narrowStatus.bottom - 0.1));
      expect(narrowSetup.left, closeTo(narrowStatus.left, 0.1));
    },
  );

  _testAndroidWidgets(
    'keeps primary card single-column full width while running on wide Android view',
    (tester) async {
      final host = _FakeAndroidHost()
        ..flowResponses['launch'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{
            'action': 'free_space',
            'remove_saved_apks': false,
            'flow': 'flow-free',
          },
        }
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'end',
          'end': 'result',
        };
      addTearDown(host.dispose);
      final controller = AndroidController(host: host);
      addTearDown(controller.dispose);
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.launchFreeSpace();
      expect(controller.route, AndroidScreenRoute.running);

      tester.view.physicalSize = const Size(960, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(_Harness(controller: controller));
      await tester.pump();

      expect(tester.takeException(), isNull);
      expect(
        find.byKey(const ValueKey<String>('android-setup-card')),
        findsNothing,
      );
      final runningRect = tester.getRect(
        find.byKey(const ValueKey<String>('android-status-card')),
      );
      expect(runningRect.left, closeTo(16, 0.1));
      expect(runningRect.right, closeTo(960 - 16, 0.1));
    },
  );

  _testAndroidWidgets('ready, access, and working cards state their status in the heading', (
    tester,
  ) async {
    const en = AceStrings(AceLocale.en);
    final host = _FakeAndroidHost();
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    // Ready.
    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();
    expect(find.text(en.readyWhenYouAre), findsOneWidget);

    // Needs access: amber heading.
    host.environment = const ProviderEnvironment(
      sdkInt: 35,
      release: '15',
      manufacturer: 'Xiaomi',
      model: 'Redmi Note 9 Pro',
      shizukuInstalled: false,
      shizukuAlive: false,
      shizukuPermission: false,
      shizukuUid: 0,
      wifiConnected: true,
      wirelessPaired: false,
      wirelessSwitchedOn: false,
    );
    await controller.refreshState();
    await tester.pumpAndSettle();
    final accessHeading = tester.widget<Text>(find.text(en.installShizuku));
    expect(accessHeading.style?.color, AceColors.warning);

    // Working.
    host.environment = const ProviderEnvironment(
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
    host.flowResponses['launch'] = <String, dynamic>{
      'step': 'start',
      'request': <String, dynamic>{
        'action': 'free_space',
        'remove_saved_apks': false,
        'flow': 'flow-free',
      },
    };
    await controller.refreshState();
    await controller.launchFreeSpace();
    await tester.pump();
    expect(find.text(en.workingOnYourGame), findsOneWidget);
    expect(find.byType(AceStatusPill), findsNothing);
  });

  _testAndroidWidgets('verified results use a green heading and saved work an amber card', (
    tester,
  ) async {
    const en = AceStrings(AceLocale.en);
    final host = _FakeAndroidHost();
    host.flowResponses['remove'] = <String, dynamic>{
      'step': 'end',
      'end': 'result',
      'record': <String, dynamic>{
        'status': 'done',
        'action': 'remove',
        'launch_allowed': true,
      },
    };
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await controller.startRemove();
    expect(controller.route, AndroidScreenRoute.completed);
    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();
    final doneHeading = tester.widget<Text>(find.text(en.translationRemoved));
    expect(doneHeading.style?.color, AceColors.success);

    final stopHost = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(pendingWork: true);
    addTearDown(stopHost.dispose);
    final stopController = AndroidController(host: stopHost);
    addTearDown(stopController.dispose);
    await stopController.initialize(language: AceLocale.en, autoResume: false);
    expect(stopController.route, AndroidScreenRoute.stopCard);
    await tester.pumpWidget(_Harness(controller: stopController));
    await tester.pumpAndSettle();
    final stopCard = tester.widget<AceSurfaceCard>(
      find.byKey(const ValueKey<String>('android-stop-card')),
    );
    expect(stopCard.background, AceColors.warningSurface);
    expect(find.byType(AceStatusPill), findsNothing);
  });

  _testAndroidWidgets('overflow menu surfaces localized link-unavailable errors', (
    tester,
  ) async {
    const id = AceStrings(AceLocale.id);
    final host = _FakeAndroidHost()..openUrlResult = false;
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.id, autoResume: false);
    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    await _openOverflowMenu(tester);
    await tester.tap(find.byKey(const ValueKey<String>('android-report-discord-button')));
    await tester.pumpAndSettle();
    expect(find.text(id.helpLinkUnavailable), findsOneWidget);
    await _openOverflowMenu(tester);
    await tester.tap(find.byKey(const ValueKey<String>('android-github-source-button')));
    await tester.pumpAndSettle();
    expect(find.text(id.sourceLinkUnavailable), findsOneWidget);
  });

  _testAndroidWidgets('sends the log to the relay and shows its code, or says it was not sent', (
    tester,
  ) async {
    const en = AceStrings(AceLocale.en);
    final host = _FakeAndroidHost();
    addTearDown(host.dispose);
    Completer<String>? sending;
    String? sentLog;
    final controller = AndroidController(
      host: host,
      logRelay: LogRelay(
        address: 'https://relay.test/',
        post: (_, content) {
          sentLog = content;
          return (sending = Completer<String>()).future;
        },
      ),
    );
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    Future<void> openDialog() async {
      await _openOverflowMenu(tester);
      await tester.tap(find.byKey(const ValueKey<String>('android-log-button')));
      await tester.pumpAndSettle();
      expect(find.text(en.sendLogDetail), findsOneWidget);
    }

    await openDialog();
    await tester.tap(find.byKey(const ValueKey<String>('log-dialog-cancel')));
    await tester.pumpAndSettle();
    expect(sentLog, isNull);

    Future<void> send() async {
      await openDialog();
      expect(sentLog, isNull);
      await _answerReport(tester);
      await tester.tap(find.byKey(const ValueKey<String>('log-dialog-send')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.text(en.sendingLog), findsOneWidget);
      expect(controller.logBusy, isTrue);
    }

    await send();
    expect(sentLog, contains('2026-12-17 trace line'));
    sending!.complete('K7Q2MX');
    await tester.pumpAndSettle();
    expect(find.text(en.logSent), findsOneWidget);
    expect(find.text('K7Q2MX'), findsOneWidget);
    await tester.tap(find.text(en.close));
    await tester.pumpAndSettle();

    sentLog = null;
    await send();
    sending!.completeError(StateError('offline'));
    await tester.pumpAndSettle();
    expect(find.text(en.logNotSent), findsOneWidget);
    expect(controller.logBusy, isFalse);
  });

  _testAndroidWidgets('the Send log launcher shortcut asks before it sends', (tester) async {
    const en = AceStrings(AceLocale.en);
    final host = _FakeAndroidHost();
    addTearDown(host.dispose);
    var sent = 0;
    final controller = AndroidController(
      host: host,
      logRelay: LogRelay(
        address: 'https://relay.test/',
        post: (_, _) async {
          sent++;
          return 'K7Q2MX';
        },
      ),
    );
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();
    host.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.launchShortcut,
        action: 'export',
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text(en.sendLogDetail), findsOneWidget);
    expect(sent, 0);
    await tester.tap(find.byKey(const ValueKey<String>('log-dialog-cancel')));
    await tester.pumpAndSettle();
    expect((sent, controller.pendingShortcut), (0, null));
  });

  _testAndroidWidgets('hides Remove translation in overflow menu when no pristine delta is held', (
    tester,
  ) async {
    final host = _FakeAndroidHost();
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    const en = AceStrings(AceLocale.en);
    expect(
      find.byKey(const ValueKey<String>('android-language-note')),
      findsNothing,
    );
    await _openOverflowMenu(tester);
    expect(find.text(en.removeTranslation), findsNothing);
    expect(find.byKey(const ValueKey<String>('android-remove-button')), findsNothing);
    expect(find.text(en.freeUpSpace), findsOneWidget);
  });

  _testAndroidWidgets('returning to the screen starts the step Android refused in the background', (
    tester,
  ) async {
    final host = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(active: true)
      ..flowResponses['advance'] = <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{'action': 'patch', 'request': 'run-1', 'flow': 'flow-2'},
      };
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pump();

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    host.refuseWorkerStart = true;
    await controller.advanceFlow();
    await tester.pump(const Duration(seconds: 5));
    expect(host.workerStarts, 0);

    host.refuseWorkerStart = false;
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pump();
    await tester.pump();
    expect(host.workerStarts, 1);
    expect(controller.serviceWorking, isTrue);

    await tester.pumpWidget(const SizedBox.shrink());
  });

  _testAndroidWidgets('hides overflow menu on fallback shell when rust is not ready', (
    tester,
  ) async {
    final host = _FakeAndroidHost()..rustReady = false;
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey<String>('android-overflow-menu-button')),
      findsNothing,
    );
  });

  _testAndroidWidgets(
    'renders foreign-base warning banner on completed Android patch and remove',
    (tester) async {
      const en = AceStrings(AceLocale.en);

      // 1. Completed Android patch with foreign_base: true
      final patchHost = _FakeAndroidHost()
        ..flowResponses['start'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{
            'action': 'patch',
            'run': 'run-foreign-1',
            'flow': 'flow-foreign-1',
          },
        }
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'end',
          'end': 'result',
          'record': <String, dynamic>{
            'status': 'done',
            'action': 'patch',
            'launch_allowed': true,
            'foreign_base': true,
          },
        };
      addTearDown(patchHost.dispose);
      final patchController = AndroidController(host: patchHost);
      addTearDown(patchController.dispose);
      await patchController.initialize(
        language: AceLocale.en,
        autoResume: false,
      );
      await patchController.startTranslate();

      await tester.pumpWidget(
        _Harness(
          key: const ValueKey<String>('foreign-patch-harness'),
          controller: patchController,
        ),
      );
      await tester.pump();

      patchHost.serviceWorking = false;
      patchHost.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.workerFinished,
          record:
              '{"status":"done","action":"patch","launch_allowed":true,"foreign_base":true}',
        ),
      );
      await tester.pumpAndSettle();

      var banner = tester.widget<AceNoticeBanner>(find.byType(AceNoticeBanner));
      expect(banner.tone, AceTone.warning);
      expect(
        banner.text,
        '${en.addedLoginNote}\n${en.mobileForeignInstalledNote}',
      );

      // 2. Completed Android remove with foreign_base: true
      final removeHost = _FakeAndroidHost()
        ..flowResponses['start'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{
            'action': 'remove',
            'run': 'run-foreign-2',
            'flow': 'flow-foreign-2',
          },
        }
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'end',
          'end': 'result',
          'record': <String, dynamic>{
            'status': 'done',
            'action': 'remove',
            'launch_allowed': true,
            'foreign_base': true,
          },
        };
      addTearDown(removeHost.dispose);
      final removeController = AndroidController(host: removeHost);
      addTearDown(removeController.dispose);
      await removeController.initialize(
        language: AceLocale.en,
        autoResume: false,
      );
      await removeController.startRemove();

      await tester.pumpWidget(
        _Harness(
          key: const ValueKey<String>('foreign-remove-harness'),
          controller: removeController,
        ),
      );
      await tester.pump();

      removeHost.serviceWorking = false;
      removeHost.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.workerFinished,
          record:
              '{"status":"done","action":"remove","launch_allowed":true,"foreign_base":true}',
        ),
      );
      await tester.pumpAndSettle();

      banner = tester.widget<AceNoticeBanner>(find.byType(AceNoticeBanner));
      expect(banner.tone, AceTone.warning);
      expect(
        banner.text,
        '${en.removedLoginNote}\n${en.mobileForeignRemoveNote}',
      );
    },
  );

  _testAndroidWidgets('renders live elapsed line, timestamped live logs, and completed patch duration in EN and ID', (
    tester,
  ) async {
    const en = AceStrings(AceLocale.en);
    const id = AceStrings(AceLocale.id);
    final host = _FakeAndroidHost()
      ..flowResponses['start'] = <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{
          'action': 'patch',
          'run': 'run-1',
          'flow': 'flow-1',
        },
      }
      ..flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'done',
          'action': 'patch',
          'launch_allowed': true,
        },
      };
    addTearDown(host.dispose);
    var clock = DateTime(2026, 12, 18, 7, 8, 9);
    final controller = AndroidController(host: host, now: () => clock);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await controller.startTranslate();

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pump();
    expect(find.byKey(const ValueKey<String>('android-elapsed')), findsOneWidget);
    expect(find.text(en.pcElapsed(elapsed: '0:00')), findsOneWidget);

    clock = clock.add(const Duration(seconds: 12));
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text(en.pcElapsed(elapsed: '0:12')), findsOneWidget);

    host.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerProgress,
        line: 'Connecting to shell provider...',
      ),
    );
    host.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerProgress,
        line: '07:08:20  Applying text tables',
      ),
    );
    await tester.pump();
    expect(
      find.text(
        '07:08:09  Started: add translation\n'
        '07:08:21  Connecting to shell provider...\n'
        '07:08:20  Applying text tables',
      ),
      findsOneWidget,
    );

    // Indonesian running elapsed label.
    await tester.pumpWidget(
      _Harness(
        key: const ValueKey<String>('id-running-harness'),
        controller: controller,
        initialLocale: AceLocale.id,
      ),
    );
    await tester.pump();
    expect(find.text(id.pcElapsed(elapsed: '0:12')), findsOneWidget);

    // Complete the patch run and check completed detail in EN and ID.
    host.serviceWorking = false;
    host.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerFinished,
        record: '{"status":"done","action":"patch","launch_allowed":true}',
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey<String>('android-result-card')), findsOneWidget);
    expect(
      find.text('${id.completedNoCounts} ${id.pcFinishedIn(elapsed: '0:12')}'),
      findsOneWidget,
    );

    await tester.pumpWidget(
      _Harness(
        key: const ValueKey<String>('en-completed-harness'),
        controller: controller,
        initialLocale: AceLocale.en,
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.text('${en.completedNoCounts} ${en.pcFinishedIn(elapsed: '0:12')}'),
      findsOneWidget,
    );

    // The log stays, closed, on the result card.
    final toggle = find.byKey(
      const ValueKey<String>('android-activity-toggle-button'),
    );
    final log = find.byKey(const ValueKey<String>('android-activity-log'));
    expect(
      find.descendant(of: toggle, matching: find.text(en.patchingActivity)),
      findsOneWidget,
    );
    expect(log, findsNothing);
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(
      tester.widget<AceLogBox>(log).text,
      endsWith('07:08:21  Finished in 0:12: translation added'),
    );
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(log, findsNothing);

    // A failed run shows it open.
    await controller.endFlow();
    await tester.pumpAndSettle();
    expect(toggle, findsNothing);
    host.flowResponses['advance'] = <String, dynamic>{
      'step': 'end',
      'end': 'failed',
      'record': <String, dynamic>{
        'status': 'error',
        'action': 'patch',
        'error': 'The game has an unknown version',
      },
    };
    await controller.startTranslate();
    host.serviceWorking = false;
    host.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerFinished,
        record: '{"status":"error","action":"patch"}',
      ),
    );
    await tester.pumpAndSettle();
    expect(controller.route, AndroidScreenRoute.idle);
    expect(
      tester.widget<AceLogBox>(log).text,
      endsWith('Failed after 0:00: The game has an unknown version'),
    );
  });

  _testAndroidWidgets('shows finished duration on completed remove card and omits it on non-patch/remove cards', (
    tester,
  ) async {
    const en = AceStrings(AceLocale.en);
    final host = _FakeAndroidHost()
      ..flowResponses['remove'] = <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{
          'action': 'remove',
          'run': 'run-rm',
          'flow': 'flow-rm',
        },
      }
      ..flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'done',
          'action': 'remove',
          'launch_allowed': true,
        },
      };
    addTearDown(host.dispose);
    var clock = DateTime(2026, 12, 18, 11, 0, 0);
    final controller = AndroidController(host: host, now: () => clock);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await controller.startRemove();

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pump();
    clock = clock.add(const Duration(minutes: 1, seconds: 15));
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text(en.pcElapsed(elapsed: '1:15')), findsOneWidget);

    host.serviceWorking = false;
    host.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerFinished,
        record: '{"status":"done","action":"remove","launch_allowed":true}',
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.text(en.pcFinishedIn(elapsed: '1:15')),
      findsOneWidget,
    );

    // Space-freed card must not include Finished in.
    final freeHost = _FakeAndroidHost()
      ..flowResponses['launch'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'space_freed',
          'action': 'free_space',
          'freed_bytes': 1000000000,
          'free_bytes': 4000000000,
          'removed_saved_apks': false,
        },
      };
    addTearDown(freeHost.dispose);
    final freeController = AndroidController(host: freeHost);
    addTearDown(freeController.dispose);
    await freeController.initialize(language: AceLocale.en, autoResume: false);
    await freeController.launchFreeSpace();
    await tester.pumpWidget(
      _Harness(
        key: const ValueKey<String>('free-card-harness'),
        controller: freeController,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Finished in'), findsNothing);

    // Storage-wait card must not include Finished in.
    final storageHost = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        pendingWork: true,
        wait: 'STORAGE',
      );
    addTearDown(storageHost.dispose);
    final storageController = AndroidController(host: storageHost);
    addTearDown(storageController.dispose);
    await storageController.initialize(language: AceLocale.en, autoResume: false);
    await tester.pumpWidget(
      _Harness(
        key: const ValueKey<String>('storage-card-harness'),
        controller: storageController,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Finished in'), findsNothing);

    // Stop and recovery cards must not include Finished in.
    final stopHost = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        pendingWork: true,
        recoveryPatch: true,
      );
    addTearDown(stopHost.dispose);
    final stopController = AndroidController(host: stopHost);
    addTearDown(stopController.dispose);
    await stopController.initialize(language: AceLocale.en, autoResume: false);
    await tester.pumpWidget(
      _Harness(
        key: const ValueKey<String>('stop-card-harness'),
        controller: stopController,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey<String>('android-stop-card')), findsOneWidget);
    expect(find.byKey(const ValueKey<String>('android-recovery-card')), findsOneWidget);
    expect(find.textContaining('Finished in'), findsNothing);
  });

  _testAndroidWidgets('shows patch result counts and finished duration on completed card in EN and ID', (
    tester,
  ) async {
    const en = AceStrings(AceLocale.en);
    const id = AceStrings(AceLocale.id);
    final countsRecord = <String, dynamic>{
      'status': 'complete',
      'action': 'patch',
      'launch_allowed': true,
      'counts': <String, dynamic>{
        'text_tables': 120,
        'applied_textures': 34,
        'skipped_tables': 5,
        'skipped_textures': 2,
      },
    };
    final host = _FakeAndroidHost()
      ..flowResponses['start'] = <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{
          'action': 'patch',
          'run': 'run-counts',
          'flow': 'flow-counts',
        },
      }
      ..flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': countsRecord,
      };
    addTearDown(host.dispose);
    var clock = DateTime(2026, 12, 19, 12, 0, 0);
    final controller = AndroidController(host: host, now: () => clock);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await controller.startTranslate();

    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pump();
    clock = clock.add(const Duration(seconds: 45));
    await tester.pump(const Duration(milliseconds: 500));

    host.serviceWorking = false;
    host.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerFinished,
        record:
            '{"status":"complete","action":"patch","launch_allowed":true,'
            '"counts":{"text_tables":120,"applied_textures":34,'
            '"skipped_tables":5,"skipped_textures":2}}',
      ),
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey<String>('android-result-card')), findsOneWidget);
    expect(
      find.text(en.pcFinishedIn(elapsed: '0:45')),
      findsOneWidget,
    );
    expect(find.textContaining(en.completedNoCounts), findsNothing);
    expect(find.text('Text tables applied'), findsOneWidget);
    expect(find.text('120'), findsOneWidget);
    expect(find.text('Images applied'), findsOneWidget);
    expect(find.text('34'), findsOneWidget);
    expect(find.text('Text tables skipped'), findsOneWidget);
    expect(find.text('5'), findsOneWidget);
    expect(find.text('Images skipped'), findsOneWidget);
    expect(find.text('2'), findsOneWidget);

    await tester.pumpWidget(
      _Harness(
        key: const ValueKey<String>('id-counts-harness'),
        controller: controller,
        initialLocale: AceLocale.id,
      ),
    );
    await tester.pumpAndSettle();

    expect(
      find.text(id.pcFinishedIn(elapsed: '0:45')),
      findsOneWidget,
    );
    expect(find.text('Tabel teks diterapkan'), findsOneWidget);
    expect(find.text('Gambar diterapkan'), findsOneWidget);
    expect(find.text('Tabel teks dilewati'), findsOneWidget);
    expect(find.text('Gambar dilewati'), findsOneWidget);
  });

  _testAndroidWidgets('shows root patch counts and falls back to no-counts when counts are invalid', (
    tester,
  ) async {
    const en = AceStrings(AceLocale.en);
    final rootHost = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(provider: 'root')
      ..flowResponses['start'] = <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{
          'action': 'patch',
          'run': 'run-root',
          'flow': 'flow-root',
        },
      }
      ..flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'complete',
          'action': 'patch',
          'root': true,
          'launch_allowed': true,
          'counts': <String, dynamic>{
            'text_tables': 88,
            'applied_textures': 19,
            'skipped_tables': 0,
            'skipped_textures': 1,
          },
        },
      };
    addTearDown(rootHost.dispose);
    var clock = DateTime(2026, 12, 19, 13, 0, 0);
    final rootController = AndroidController(host: rootHost, now: () => clock);
    addTearDown(rootController.dispose);
    await rootController.initialize(language: AceLocale.en, autoResume: false);
    await rootController.startTranslate();

    await tester.pumpWidget(_Harness(controller: rootController));
    await tester.pump();
    clock = clock.add(const Duration(seconds: 18));
    await tester.pump(const Duration(milliseconds: 500));

    rootHost.serviceWorking = false;
    rootHost.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerFinished,
        record:
            '{"status":"complete","action":"patch","root":true,"launch_allowed":true,'
            '"counts":{"text_tables":88,"applied_textures":19,'
            '"skipped_tables":0,"skipped_textures":1}}',
      ),
    );
    await tester.pumpAndSettle();

    expect(
      find.text(en.pcFinishedIn(elapsed: '0:18')),
      findsOneWidget,
    );
    expect(find.text('Text tables applied'), findsOneWidget);
    expect(find.text('88'), findsOneWidget);
    expect(find.text('Images applied'), findsOneWidget);
    expect(find.text('19'), findsOneWidget);

    // Partial/invalid counts must fall back to completedNoCountsRoot.
    final invalidHost = _FakeAndroidHost()
      ..reopenPayload = _FakeAndroidHost._reopenJson(provider: 'root')
      ..flowResponses['start'] = <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{
          'action': 'patch',
          'run': 'run-root-invalid',
          'flow': 'flow-root-invalid',
        },
      }
      ..flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'complete',
          'action': 'patch',
          'root': true,
          'launch_allowed': true,
          'counts': <String, dynamic>{
            'text_tables': 88,
            'applied_textures': 'bad',
            'skipped_tables': 0,
          },
        },
      };
    addTearDown(invalidHost.dispose);
    final invalidController = AndroidController(host: invalidHost, now: () => clock);
    addTearDown(invalidController.dispose);
    await invalidController.initialize(language: AceLocale.en, autoResume: false);
    await invalidController.startTranslate();
    await tester.pumpWidget(
      _Harness(
        key: const ValueKey<String>('root-invalid-counts-harness'),
        controller: invalidController,
      ),
    );
    await tester.pump();
    clock = clock.add(const Duration(seconds: 7));
    await tester.pump(const Duration(milliseconds: 500));

    invalidHost.serviceWorking = false;
    invalidHost.eventController.add(
      const AndroidPlatformEvent(
        type: AndroidEventType.workerFinished,
        record:
            '{"status":"complete","action":"patch","root":true,"launch_allowed":true,'
            '"counts":{"text_tables":88,"applied_textures":"bad","skipped_tables":0}}',
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.text('${en.completedNoCountsRoot} ${en.pcFinishedIn(elapsed: '0:07')}'),
      findsOneWidget,
    );
    expect(find.text('Text tables applied'), findsNothing);
  });

  _testAndroidWidgets(
    'free up space dialog shows localized sizes, hides checkbox without prepareBytes or during storage wait, works under root, and blocks during flowActive',
    (tester) async {
      const idStrings = AceStrings(AceLocale.id);
      const enStrings = AceStrings(AceLocale.en);

      // 1. Indonesian copy with non-breaking spaces and visible under Root when byte counts are non-zero.
      final rootHost = _FakeAndroidHost()
        ..reopenPayload = _FakeAndroidHost._reopenJson(
          provider: 'root',
          savedBytes: 2499999999,
          prepareBytes: 8500000000,
        );
      addTearDown(rootHost.dispose);
      final rootController = AndroidController(host: rootHost);
      addTearDown(rootController.dispose);
      await rootController.initialize(language: AceLocale.id, autoResume: false);
      await tester.pumpWidget(
        _Harness(
          key: const ValueKey<String>('free-space-root-id'),
          controller: rootController,
          initialLocale: AceLocale.id,
        ),
      );
      await tester.pumpAndSettle();
      await _openOverflowMenu(tester);
      await tester.tap(
        find.byKey(const ValueKey<String>('android-free-space-button')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('free-space-remove-apks-checkbox')),
        findsOneWidget,
      );
      expect(
        find.text(
          idStrings.removeSavedApks(
            saved: '2.4\u00A0GB',
            prepare: '8.5\u00A0GB',
          ),
        ),
        findsOneWidget,
      );
      await tester.tap(
        find.byKey(const ValueKey<String>('free-space-dialog-cancel')),
      );
      await tester.pumpAndSettle();

      // 2. Checkbox hidden when prepareBytes == 0 even if savedApk == true and savedBytes > 0.
      final noPrepareHost = _FakeAndroidHost()
        ..reopenPayload = _FakeAndroidHost._reopenJson(
          recoveryApk: true,
          savedBytes: 1024000,
          prepareBytes: 0,
        );
      addTearDown(noPrepareHost.dispose);
      final noPrepareController = AndroidController(host: noPrepareHost);
      addTearDown(noPrepareController.dispose);
      await noPrepareController.initialize(
        language: AceLocale.en,
        autoResume: false,
      );
      await tester.pumpWidget(
        _Harness(
          key: const ValueKey<String>('free-space-no-prepare'),
          controller: noPrepareController,
        ),
      );
      await tester.pumpAndSettle();
      await _openOverflowMenu(tester);
      await tester.tap(
        find.byKey(const ValueKey<String>('android-free-space-button')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('free-space-remove-apks-checkbox')),
        findsNothing,
      );
      expect(find.text(enStrings.freeUpSpaceConfirmation), findsOneWidget);
      await tester.tap(
        find.byKey(const ValueKey<String>('free-space-dialog-cancel')),
      );
      await tester.pumpAndSettle();

      // 3. Checkbox hidden when wait == STORAGE.
      final waitHost = _FakeAndroidHost()
        ..reopenPayload = _FakeAndroidHost._reopenJson(
          pendingWork: true,
          wait: 'STORAGE',
          recoveryApk: true,
          savedBytes: 4200000000,
          prepareBytes: 8500000000,
        );
      addTearDown(waitHost.dispose);
      final waitController = AndroidController(host: waitHost);
      addTearDown(waitController.dispose);
      await waitController.initialize(language: AceLocale.en, autoResume: false);
      await tester.pumpWidget(
        _Harness(
          key: const ValueKey<String>('free-space-storage-wait'),
          controller: waitController,
        ),
      );
      await tester.pumpAndSettle();
      await _openOverflowMenu(tester);
      await tester.tap(
        find.byKey(const ValueKey<String>('android-free-space-button')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('free-space-remove-apks-checkbox')),
        findsNothing,
      );
      await tester.tap(
        find.byKey(const ValueKey<String>('free-space-dialog-cancel')),
      );
      await tester.pumpAndSettle();

      // 4. Overflow menu item disabled when awaitingUserConfirmation (busy == false, flowActive == true).
      final setupHost = _FakeAndroidHost()
        ..reopenPayload = _FakeAndroidHost._reopenJson(
          active: true,
          pendingWork: true,
        );
      setupHost.flowResponses['start'] = <String, dynamic>{
        'step': 'confirm_first_setup',
        'preparation': 'prep-42',
        'run': 'run-99',
      };
      addTearDown(setupHost.dispose);
      final setupController = AndroidController(host: setupHost);
      addTearDown(setupController.dispose);
      await setupController.initialize(language: AceLocale.en, autoResume: false);
      await setupController.startTranslate();
      expect(setupController.awaitingUserConfirmation, isTrue);
      expect(setupController.busy, isFalse);
      expect(setupController.flowActive, isTrue);
      await tester.pumpWidget(
        _Harness(
          key: const ValueKey<String>('free-space-setup-confirm'),
          controller: setupController,
        ),
      );
      await tester.pumpAndSettle();
      await _openOverflowMenu(tester);
      final menuItem = tester.widget<PopupMenuItem<dynamic>>(
        find.byKey(const ValueKey<String>('android-free-space-button')),
      );
      expect(menuItem.enabled, isFalse);

      // 5. Confirm callback ignores stale dialog if flowActive flips true while dialog is open.
      await tester.pumpWidget(
        _Harness(
          key: const ValueKey<String>('free-space-stale-confirm'),
          controller: rootController,
        ),
      );
      await tester.pumpAndSettle();
      await _openOverflowMenu(tester);
      await tester.tap(
        find.byKey(const ValueKey<String>('android-free-space-button')),
      );
      await tester.pumpAndSettle();
      rootHost.reopenPayload = _FakeAndroidHost._reopenJson(
        active: true,
        provider: 'root',
        savedBytes: 2499999999,
        prepareBytes: 8500000000,
      );
      await rootController.refreshState();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 250));
      final launchesBefore = rootHost.flowCalls
          .where((c) => c['op'] == 'launch')
          .length;
      await tester.tap(
        find.byKey(const ValueKey<String>('free-space-dialog-confirm')),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 250));
      final launchesAfter = rootHost.flowCalls
          .where((c) => c['op'] == 'launch')
          .length;
      expect(launchesAfter, launchesBefore);
    },
  );

  _testAndroidWidgets(
    'update card renders empty changelog fallback, download/verifying progress, install permission, error retry, and work-blocked states',
    (tester) async {
      const en = AceStrings(AceLocale.en);
      final downloadCompleter = Completer<AndroidUpdateDownloadResult>();
      final host = _FakeAndroidHost()
        ..onDownloadUpdateApk = ({
          required String url,
          required String expectedVersion,
          required int expectedBytes,
          String? expectedSha256,
        }) =>
            downloadCompleter.future;
      addTearDown(host.dispose);
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.3.0.0',
          changelog: '',
          downloadUrl: 'https://example.com/hok-ace-2.3.0.0.apk',
          bytes: 4096,
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      addTearDown(controller.dispose);
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.checkForUpdates();

      await tester.pumpWidget(_Harness(controller: controller));
      await tester.pumpAndSettle();

      // 1. Empty changelog shows releaseHasNoChangelog.
      expect(find.text(en.whatsNew), findsOneWidget);
      expect(find.text(en.releaseHasNoChangelog), findsOneWidget);

      // 2. Downloading & verifying states show progress text, LinearProgressIndicator, and Cancel button.
      await tester.tap(
        find.byKey(const ValueKey<String>('android-download-update-button')),
      );
      await tester.pump();
      await tester.pump();
      expect(
        find.text(en.downloadingUpdateProgress(percent: '0')),
        findsOneWidget,
      );
      expect(find.byType(LinearProgressIndicator), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('android-cancel-update-button')),
        findsOneWidget,
      );

      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.updateDownloadProgress,
          phase: 'downloading',
          percent: 62,
        ),
      );
      await tester.pump(Duration.zero);
      await tester.pump();
      expect(
        find.text(en.downloadingUpdateProgress(percent: '62')),
        findsOneWidget,
      );

      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.updateDownloadProgress,
          phase: 'verifying',
        ),
      );
      await tester.pump(Duration.zero);
      await tester.pump();
      expect(controller.updatePhase, AndroidUpdatePhase.verifying);
      expect(find.text(en.verifyingUpdate), findsOneWidget);
      expect(find.byType(LinearProgressIndicator), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('android-cancel-update-button')),
        findsOneWidget,
      );

      // 3. awaitingInstallPermission shows selfUpdateAllowInstall and Open settings button.
      host.canRequestPackageInstallsResult = false;
      downloadCompleter.complete(
        const AndroidUpdateDownloadResult(
          ok: true,
          fileName: 'update-2.3.0.0.apk',
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text(en.selfUpdateAllowInstall), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('android-open-install-settings-button')),
        findsOneWidget,
      );
      expect(find.text(en.selfUpdateOpenSettings), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey<String>('android-open-install-settings-button')),
      );
      await tester.pumpAndSettle();
      expect(host.openUnknownAppSourcesCalls, 1);

      // Cancel permission wait -> back to available card.
      await tester.tap(
        find.byKey(const ValueKey<String>('android-cancel-update-button')),
      );
      await tester.pumpAndSettle();
      expect(host.deletedUpdateApks, contains('update-2.3.0.0.apk'));

      // 4. Failed download error displays error message + Try again button alongside version/changelog.
      host.onDownloadUpdateApk = null;
      host.nextDownloadResult = const AndroidUpdateDownloadResult(
        ok: false,
        errorCode: 'storage',
      );
      await tester.tap(
        find.byKey(const ValueKey<String>('android-download-update-button')),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('2.3.0.0'), findsOneWidget);
      expect(find.text(en.releaseHasNoChangelog), findsOneWidget);
      expect(find.text(en.selfUpdateStorage), findsOneWidget);
      expect(find.text(en.tryAgain), findsOneWidget);
      expect(
        tester.getSemantics(find.text(en.selfUpdateStorage)),
        isSemantics(label: en.selfUpdateStorage, isLiveRegion: true),
      );
      await tester.tap(
        find.byKey(const ValueKey<String>('android-browser-update-button')),
      );
      await tester.pump();
      expect(host.openedUrls, <String?>[controller.updateInfo?.downloadUrl]);

      // 5. Busy/pending work shows finishPatchingOrRecoveryBefore and disables download button.
      host.reopenPayload = _FakeAndroidHost._reopenJson(
        pendingWork: true,
        step: 'RECOVER_PATCH',
      );
      await controller.refreshState();
      await tester.pumpAndSettle();
      expect(find.text(en.finishPatchingOrRecoveryBefore), findsOneWidget);
      final downloadButton = tester.widget<OutlinedButton>(
        find.byKey(const ValueKey<String>('android-download-update-button')),
      );
      expect(downloadButton.onPressed, isNull);
    },
  );

  _testAndroidWidgets(
    'shows a failed action on the storage, re-download, and result cards',
    (tester) async {
      const en = AceStrings(AceLocale.en);
      final savedRun = <String, dynamic>{
        'id': 'run-1',
        'action': 'translate',
        'lifecycle': 'claimed',
      };

      // Re-download wait: the game does not open.
      final redownloadHost = _FakeAndroidHost()
        ..openGameResult = false
        ..reopenPayload = _FakeAndroidHost._reopenJson(
          pendingWork: true,
          wait: 'REDOWNLOAD_DOWNLOAD',
          savedRun: savedRun,
        );
      addTearDown(redownloadHost.dispose);
      final redownload = AndroidController(host: redownloadHost);
      addTearDown(redownload.dispose);
      await redownload.initialize(language: AceLocale.en, autoResume: false);
      await tester.pumpWidget(
        _Harness(key: const ValueKey('redownload'), controller: redownload),
      );
      await tester.pump();
      final redownloadOpen = find.byKey(
        const ValueKey<String>('android-redownload-open-game-button'),
      );
      await tester.ensureVisible(redownloadOpen);
      await tester.tap(redownloadOpen);
      await tester.pump();
      expect(redownload.route, AndroidScreenRoute.redownloadWait);
      expect(
        find.descendant(
          of: find.byKey(const ValueKey<String>('android-redownload-wait-card')),
          matching: find.text(en.theGameCannotBeOpenedUseRecovery),
        ),
        findsOneWidget,
      );

      // Storage wait: Try again fails.
      final storageHost = _FakeAndroidHost()
        ..reopenPayload = _FakeAndroidHost._reopenJson(
          pendingWork: true,
          wait: 'STORAGE',
          savedRun: savedRun,
        );
      storageHost.flowResponses['resume_storage_wait'] = <String, dynamic>{
        'step': 'end',
        'end': 'could_not_start',
      };
      addTearDown(storageHost.dispose);
      final storage = AndroidController(host: storageHost);
      addTearDown(storage.dispose);
      await storage.initialize(language: AceLocale.en, autoResume: false);
      await tester.pumpWidget(
        _Harness(key: const ValueKey('storage'), controller: storage),
      );
      await tester.pump();
      final retry = find.byKey(
        const ValueKey<String>('android-storage-retry-button'),
      );
      await tester.ensureVisible(retry);
      await tester.tap(retry);
      await tester.pump();
      expect(storage.route, AndroidScreenRoute.storageWait);
      expect(
        find.descendant(
          of: find.byKey(const ValueKey<String>('android-storage-wait-card')),
          matching: find.text(
            en.workCouldNotStartCheckProvider(provider: en.providerShizuku),
          ),
        ),
        findsOneWidget,
      );

      // Result: the game does not open.
      final resultHost = _FakeAndroidHost()..openGameResult = false;
      resultHost.flowResponses['remove'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'done',
          'action': 'remove',
          'launch_allowed': true,
        },
      };
      addTearDown(resultHost.dispose);
      final result = AndroidController(host: resultHost);
      addTearDown(result.dispose);
      await result.initialize(language: AceLocale.en, autoResume: false);
      await result.startRemove();
      await tester.pumpWidget(
        _Harness(key: const ValueKey('result'), controller: result),
      );
      await tester.pump();
      final resultOpen = find.byKey(
        const ValueKey<String>('android-result-open-game-button'),
      );
      await tester.ensureVisible(resultOpen);
      await tester.tap(resultOpen);
      await tester.pump();
      expect(
        find.descendant(
          of: find.byKey(const ValueKey<String>('android-result-card')),
          matching: find.text(en.theGameCannotBeOpenedUseRecovery),
        ),
        findsOneWidget,
      );
    },
  );

  _testAndroidWidgets(
    'running log follows new lines but stays put while the player reads back',
    (tester) async {
      final host = _FakeAndroidHost()
        ..serviceWorking = true
        ..reopenPayload = _FakeAndroidHost._reopenJson(
          active: true,
          pendingWork: true,
          workerState: <String, dynamic>{'status': 'running', 'action': 'patch'},
        );
      addTearDown(host.dispose);
      final controller = AndroidController(host: host);
      addTearDown(controller.dispose);
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await tester.pumpWidget(_Harness(controller: controller));

      Future<void> addLine(String line) async {
        host.eventController.add(
          AndroidPlatformEvent(type: AndroidEventType.workerProgress, line: line),
        );
        await tester.pump();
        await tester.pump();
      }

      for (var i = 0; i < 30; i++) {
        await addLine('Line $i');
      }
      final box = find.byType(AceLogBox);
      await tester.ensureVisible(box);
      await tester.pump();
      ScrollPosition logPosition() => tester
          .state<ScrollableState>(
            find.descendant(of: box, matching: find.byType(Scrollable)).first,
          )
          .position;
      final position = logPosition();
      expect(position.maxScrollExtent, greaterThan(100));
      expect(position.pixels, position.maxScrollExtent);

      // Scrolled back: neither a new line nor the elapsed clock moves the log.
      await tester.drag(box, const Offset(0, 120));
      final readingAt = position.pixels;
      expect(readingAt, lessThan(position.maxScrollExtent - 50));
      await addLine('While reading');
      controller.notifyListeners();
      await tester.pump();
      await tester.pump();
      expect(position.pixels, readingAt);

      // Back at the end, the log follows again.
      await tester.drag(box, const Offset(0, -600));
      await tester.pump(const Duration(seconds: 1));
      expect(position.pixels, position.maxScrollExtent);
      final before = position.maxScrollExtent;
      await addLine('Following again');
      expect(position.maxScrollExtent, greaterThan(before));
      expect(position.pixels, position.maxScrollExtent);

      // A narrower screen wraps the lines; the log still follows.
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(240, 800);
      addTearDown(tester.view.reset);
      await tester.pump();
      await addLine('A longer line that wraps after the phone rotates');
      // The one-column layout builds a new scroll view.
      final narrow = logPosition();
      expect(narrow.maxScrollExtent, greaterThan(before + 100));
      expect(narrow.pixels, narrow.maxScrollExtent);
      await tester.pumpWidget(const SizedBox());
    },
  );

  _testAndroidWidgets('shows and announces the step the worker reports', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final host = _FakeAndroidHost()
      ..serviceWorking = true
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        active: true,
        pendingWork: true,
        workerState: <String, dynamic>{'status': 'running', 'action': 'patch'},
      );
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await tester.pumpWidget(_Harness(controller: controller));
    await tester.pump();

    const en = AceStrings(AceLocale.en);
    const id = AceStrings(AceLocale.id);
    final step = find.byKey(const ValueKey<String>('android-step'));
    // A new action has no step until its first line.
    expect(step, findsNothing);
    expect(
      tester.getSemantics(find.text(en.workingOnYourGame)),
      isSemantics(
        label: en.workingOnYourGame,
        isHeader: true,
        isLiveRegion: true,
      ),
    );

    Future<void> report(String action, String key) async {
      host.workerStateJson = jsonEncode(<String, dynamic>{
        'status': 'running',
        'action': action,
        'step': key,
        'steps': 6,
      });
      await tester.pump(const Duration(seconds: 2));
      await tester.pump();
    }

    await report('patch', 'build');
    expect(find.text(en.stepTranslate), findsOneWidget);
    expect(
      tester.getSemantics(step),
      isSemantics(
        label: en.stepTranslate,
        isLiveRegion: true,
      ),
    );
    await report('remove', 'write');
    expect(
      find.text(en.androidStepWriteOriginal),
      findsOneWidget,
    );
    await report('redownload', 'build');
    expect(
      find.text(en.androidStepFindDamaged),
      findsOneWidget,
    );

    await tester.pumpWidget(
      _Harness(
        key: const ValueKey<String>('id-step'),
        controller: controller,
        initialLocale: AceLocale.id,
      ),
    );
    await tester.pump();
    expect(
      find.text(id.androidStepFindDamaged),
      findsOneWidget,
    );

    // Recovery has no steps.
    await report('recover', 'build');
    expect(step, findsNothing);
    await tester.pumpWidget(const SizedBox());
    semantics.dispose();
  });

  _testAndroidWidgets('card titles are headings and errors are announced', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final host = _FakeAndroidHost()
      ..openGameResult = false
      ..reopenPayload = _FakeAndroidHost._reopenJson(
        pendingWork: true,
        wait: 'REDOWNLOAD_DOWNLOAD',
        savedRun: <String, dynamic>{
          'id': 'run-1',
          'action': 'translate',
          'lifecycle': 'claimed',
        },
      );
    addTearDown(host.dispose);
    final controller = AndroidController(host: host);
    addTearDown(controller.dispose);
    await controller.initialize(language: AceLocale.en, autoResume: false);
    await tester.pumpWidget(_Harness(controller: controller));
    await controller.openGame();
    await tester.pump();

    const en = AceStrings(AceLocale.en);
    expect(
      tester.getSemantics(find.text(en.redownloadDownloadTitle)),
      isSemantics(
        label: en.redownloadDownloadTitle,
        isHeader: true,
        isLiveRegion: true,
      ),
    );
    expect(
      tester.getSemantics(find.text(en.connectionMethod)),
      isSemantics(
        label: en.connectionMethod,
        isHeader: true,
        isLiveRegion: false,
      ),
    );
    expect(
      tester.getSemantics(find.text(en.theGameCannotBeOpenedUseRecovery)),
      isSemantics(
        label: en.theGameCannotBeOpenedUseRecovery,
        isLiveRegion: true,
      ),
    );
    await tester.pumpWidget(const SizedBox());
    semantics.dispose();
  });
}
