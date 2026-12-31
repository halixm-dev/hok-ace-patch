import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_android/hokace_android.dart';

import 'package:hokace_patcher/src/android/android_controller.dart';
import 'package:hokace_patcher/src/android/android_models.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/support/patcher_log.dart';

class _FakeAndroidHostClient implements AndroidHostClient {
  final StreamController<AndroidPlatformEvent> eventController =
      StreamController<AndroidPlatformEvent>.broadcast();

  bool rustReady = true;
  String savedLanguage = 'en';
  final List<String> savedLanguageWrites = <String>[];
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
  int elapsedRealtimeMs = 1000;
  String appVersion = '2.1.4.1';
  String? launchShortcut;

  Map<String, dynamic> reopenPayload = _reopenJson();
  final Map<String, Map<String, dynamic>> flowResponses =
      <String, Map<String, dynamic>>{};

  final List<Map<String, dynamic>> flowCalls = <Map<String, dynamic>>[];
  final List<Map<String, Object?>> startedWorkerActions =
      <Map<String, Object?>>[];
  final List<Map<String, String>> publishedShortcuts =
      <Map<String, String>>[];
  final List<String> recoveryInstallerIds = <String>[];
  final List<String> openedUrls = <String>[];
  final List<String?> cancelTexts = <String?>[];
  final List<Map<String, Object?>> resultNotifications =
      <Map<String, Object?>>[];
  int cancelCalls = 0;
  int askNotificationPermissionCalls = 0;
  int openShizukuCalls = 0;
  bool startWorkerResult = true;

  /// Android refuses a foreground service start, as version 12 and later do in the background.
  bool refuseWorkerStart = false;
  int refusedStarts = 0;
  String diagnosticTrace = '';
  String diagnosticReport = '';
  Object? diagnosticReportError;
  bool openUrlResult = true;
  Object? openUrlError;
  Object? flowError;
  bool canRequestPackageInstallsResult = true;
  void Function()? onCanRequestPackageInstalls;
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
      'decision': <String, dynamic>{
        'step': step,
        'id': id,
      },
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
    savedLanguageWrites.add(language);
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
    if (flowError != null) {
      throw flowError!;
    }
    final decoded = jsonDecode(commandJson) as Map<String, dynamic>;
    flowCalls.add(decoded);
    final op = decoded['op'] as String? ?? '';
    if (op == 'reopen') {
      return jsonEncode(reopenPayload);
    }
    if (op == 'choose' || op == 'status' || op == 'end' || op == 'reset') {
      return jsonEncode(<String, dynamic>{
        'active': reopenPayload['active'],
        'stopping': reopenPayload['stopping'],
        'language': decoded['language'] ?? reopenPayload['language'],
        'provider': decoded['provider'] ?? reopenPayload['provider'],
      });
    }
    final canned = flowResponses[op];
    if (canned != null) {
      if (op == 'launch' && canned['step'] == 'start') {
        reopenPayload['active'] = true;
      }
      if ((op == 'advance' || op == 'stop') && canned['step'] == 'end') {
        reopenPayload['active'] = false;
        reopenPayload['stopping'] = false;
      }
      return jsonEncode(canned);
    }
    return jsonEncode(const <String, dynamic>{'step': 'wait'});
  }

  @override
  Future<bool> startWorkerAction({
    required String requestJson,
    required ShellProviderKind provider,
    String title = 'HOK ACE Language Patcher',
    String text = 'Starting',
    String cancelLabel = 'Cancel and recover',
    String channelName = 'Game patch progress',
  }) async {
    if (refuseWorkerStart) {
      refusedStarts += 1;
      throw const WorkerStartRefusedException();
    }
    startedWorkerActions.add(<String, Object?>{
      'request': requestJson,
      'provider': provider,
      'title': title,
      'text': text,
      'cancelLabel': cancelLabel,
    });
    if (startWorkerResult) {
      serviceWorking = true;
    }
    return startWorkerResult;
  }

  @override
  Future<void> requestWorkerCancel({String? text}) async {
    cancelCalls += 1;
    cancelTexts.add(text);
  }

  @override
  Future<bool> askNotificationPermission() async {
    askNotificationPermissionCalls += 1;
    return true;
  }

  @override
  Future<void> postResultNotification({
    required String title,
    required String text,
    bool openGame = false,
    String channelName = 'Patch results',
    String openGameLabel = 'Open game',
  }) async {
    resultNotifications.add(<String, Object?>{
      'title': title,
      'text': text,
      'openGame': openGame,
      'channelName': channelName,
      'openGameLabel': openGameLabel,
    });
  }

  @override
  Future<String?> readWorkerState() async => null;

  @override
  Future<String> readDiagnosticTrace() async => diagnosticTrace;

  @override
  Future<String> readDiagnosticReport() async {
    if (diagnosticReportError != null) {
      throw diagnosticReportError!;
    }
    return diagnosticReport;
  }

  @override
  Future<int> getElapsedRealtimeMs() async => elapsedRealtimeMs;

  @override
  Future<String> getAppVersion() async => appVersion;

  @override
  Future<bool> publishShortcuts({
    Map<String, String> labels = const <String, String>{},
  }) async {
    publishedShortcuts.add(Map<String, String>.from(labels));
    return true;
  }

  @override
  Future<String?> consumeLaunchShortcutAction() async {
    final action = launchShortcut;
    launchShortcut = null;
    return action;
  }

  @override
  Future<bool> openShizuku() async {
    openShizukuCalls += 1;
    return true;
  }

  @override
  Future<bool> requestShizukuPermission() async => true;

  @override
  Future<bool> openWirelessSettings() async => true;

  @override
  Future<bool> askForPairingCode({String? text}) async => true;

  @override
  Future<bool> pairWireless(String code) async => true;

  @override
  Future<void> forgetWirelessPairing() async {}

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
  Future<bool> canRequestPackageInstalls() async {
    onCanRequestPackageInstalls?.call();
    return canRequestPackageInstallsResult;
  }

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
  Future<bool> openGame() async => true;

  @override
  Future<bool> openUrl(String url) async {
    openedUrls.add(url);
    if (openUrlError != null) {
      throw openUrlError!;
    }
    return openUrlResult;
  }

  String filesDir = '/none';

  @override
  Future<String?> getDeviceId() async => 'abc123';

  @override
  Future<String> getFilesDir() async => filesDir;

  Future<void> close() => eventController.close();
}

const _player = PlayerReport(problem: 'It closed', before: 'Tapped Start');

void main() {
  group('AndroidController startup & reopen routing', () {
    test('initializes idle state, publishes localized shortcuts, and consumes launch shortcut', () async {
      final host = _FakeAndroidHostClient()..launchShortcut = 'export';
      final controller = AndroidController(
        host: host,
        logRelay: const LogRelay(address: 'https://relay.test/'),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.id);

      expect(controller.initialized, isTrue);
      expect(controller.rustReady, isTrue);
      expect(controller.route, AndroidScreenRoute.idle);
      expect(controller.pendingWork, isFalse);
      expect(controller.pendingShortcut, AndroidShortcutAction.sendLog);
      expect(controller.currentProviderState, AndroidProviderState.ready);

      // Initialized with Indonesian shortcuts.
      expect(host.publishedShortcuts, hasLength(1));
      const idStrings = AceStrings(AceLocale.id);
      expect(host.publishedShortcuts.single['start'], idStrings.start);
      expect(host.publishedShortcuts.single['export'], idStrings.sendLog);
      expect(
        host.publishedShortcuts.single['check_update'],
        idStrings.checkForUpdates,
      );

      // Should have queried reopen first, then synced choices when idle, and never auto-started on NONE.
      expect(host.flowCalls.map((c) => c['op']).toList(), <String>[
        'reopen',
        'choose',
      ]);
      expect(controller.appVersion, '2.1.4.1');

      controller.clearPendingShortcut();
      expect(controller.pendingShortcut, isNull);
    });

    test('restores persisted Android SharedPreferences language on startup when omitted', () async {
      final host = _FakeAndroidHostClient()..savedLanguage = 'id';
      AceLocale? syncedLocale;
      final controller = AndroidController(
        host: host,
        onSyncLocale: (locale) => syncedLocale = locale,
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize();

      expect(controller.locale, AceLocale.id);
      expect(syncedLocale, AceLocale.id);
      final choose = host.flowCalls.lastWhere((c) => c['op'] == 'choose');
      expect(choose['language'], 'id');
      const idStrings = AceStrings(AceLocale.id);
      expect(host.publishedShortcuts.single['start'], idStrings.start);
    });

    test('auto-resumes on CONTINUE when provider is ready and starts worker action', () async {
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(
          launch: 'CONTINUE',
          step: 'CONTINUE_RUN',
          id: 'run-1',
          pendingWork: true,
        )
        ..flowResponses['start'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{
            'action': 'prepare',
            'run': 'run-1',
            'flow': 'flow-1',
          },
        };
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en);

      expect(host.flowCalls.any((c) => c['op'] == 'start'), isTrue);
      expect(host.startedWorkerActions, hasLength(1));
      expect(host.startedWorkerActions.single['provider'], ShellProviderKind.shizuku);
      expect(host.startedWorkerActions.single['text'], 'In progress');
      expect(controller.serviceWorking, isTrue);
      expect(controller.route, AndroidScreenRoute.running);
    });

    test('openDiscordSupport and openGitHubSource open URLs and surface localized failures', () async {
      final host = _FakeAndroidHostClient();
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);
      expect(await controller.openDiscordSupport(), isTrue);
      expect(await controller.openGitHubSource(), isTrue);
      expect(host.openedUrls, <String>[discordSupportUrl, githubSourceUrl]);
      expect(controller.lastError, isNull);

      host.openUrlResult = false;
      expect(await controller.openDiscordSupport(), isFalse);
      expect(controller.lastError, const AceStrings(AceLocale.en).helpLinkUnavailable);
      expect(await controller.openGitHubSource(), isFalse);
      expect(controller.lastError, const AceStrings(AceLocale.en).sourceLinkUnavailable);

      await controller.syncLocale(AceLocale.id);
      host.openUrlError = StateError('no browser');
      expect(await controller.openDiscordSupport(), isFalse);
      expect(controller.lastError, const AceStrings(AceLocale.id).helpLinkUnavailable);
      expect(await controller.openGitHubSource(), isFalse);
      expect(controller.lastError, const AceStrings(AceLocale.id).sourceLinkUnavailable);
    });

    test('auto-stops on STOP launch action', () async {
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(
          launch: 'STOP',
          step: 'RESOLVE_STOPPED',
          id: 'run-2',
          pendingWork: true,
        )
        ..flowResponses['stop'] = <String, dynamic>{
          'step': 'wait',
          'stop_saved': true,
        };
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en);

      expect(host.flowCalls.any((c) => c['op'] == 'stop'), isTrue);
      expect(host.startedWorkerActions, isEmpty);
      expect(controller.route, AndroidScreenRoute.stopCard);
    });

    test('deriveScreenRoute covers all reopen decisions, saved waits, and modal steps', () {
      AndroidReopenState makeReopen({
        bool active = false,
        AndroidRouteStep step = AndroidRouteStep.prepare,
        bool pendingWork = false,
        AndroidSavedWait? wait,
      }) {
        return AndroidReopenState(
          active: active,
          stopping: false,
          language: 'en',
          provider: ShellProviderKind.shizuku,
          launch: AndroidLaunchAction.none,
          decisionStep: step,
          pendingWork: pendingWork,
          wait: wait,
        );
      }

      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(),
          serviceWorking: false,
        ),
        AndroidScreenRoute.idle,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(),
          serviceWorking: true,
        ),
        AndroidScreenRoute.running,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(wait: AndroidSavedWait.storage),
          serviceWorking: false,
        ),
        AndroidScreenRoute.storageWait,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(wait: AndroidSavedWait.sourceDownloads),
          serviceWorking: false,
        ),
        AndroidScreenRoute.sourceDownloadsWait,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(wait: AndroidSavedWait.redownloadDownload),
          serviceWorking: false,
        ),
        AndroidScreenRoute.redownloadWait,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(step: AndroidRouteStep.verify),
          serviceWorking: false,
        ),
        AndroidScreenRoute.emergencyRestore,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(step: AndroidRouteStep.recoverPatch),
          serviceWorking: false,
        ),
        AndroidScreenRoute.stopCard,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(),
          serviceWorking: false,
          lastStep: const AndroidFlowStep(
            kind: AndroidFlowStepKind.confirmFirstSetup,
            preparationId: 'p1',
            runId: 'r1',
          ),
        ),
        AndroidScreenRoute.confirmFirstSetup,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(),
          serviceWorking: false,
          lastStep: const AndroidFlowStep(
            kind: AndroidFlowStepKind.confirmSetupUpdate,
            setupId: 's1',
          ),
        ),
        AndroidScreenRoute.confirmSetupUpdate,
      );
      expect(
        AndroidController.deriveScreenRoute(
          reopen: makeReopen(),
          serviceWorking: false,
          lastStep: const AndroidFlowStep(
            kind: AndroidFlowStepKind.end,
            endReason: 'result',
          ),
        ),
        AndroidScreenRoute.completed,
      );
    });

    test('tracks pristineDeltaHeld from reopen state across refreshes', () async {
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(
          pristineDeltaHeld: true,
        );
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);
      expect(controller.pristineDeltaHeld, isTrue);

      host.reopenPayload = _FakeAndroidHostClient._reopenJson(
        pristineDeltaHeld: false,
      );
      await controller.refreshState();
      expect(controller.pristineDeltaHeld, isFalse);
    });
  });

  group('AndroidController events, provider switching & guards', () {
    test('handles workerProgress, workerFinished, serviceCancel, and requestStop', () async {
      final host = _FakeAndroidHostClient()
        ..flowResponses['stop'] = <String, dynamic>{
          'step': 'wait',
          'stop_saved': true,
        }
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'end',
          'end': 'result',
        };
      final controller = AndroidController(
        host: host,
        now: () => DateTime(2026, 12, 18, 9, 5, 7),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en);

      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.workerProgress,
          line: 'Preparing verified recovery material',
        ),
      );
      await Future<void>.delayed(Duration.zero);
      expect(controller.logText.split('\n'), <String>[
        '09:05:07  Preparing verified recovery material',
      ]);

      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.workerFinished,
          record: '{"status":"done","action":"prepare"}',
        ),
      );
      await Future<void>.delayed(const Duration(milliseconds: 10));
      expect(controller.workerRecord?.status, 'done');
      expect(controller.workerRecord?.action, 'prepare');
      expect(host.flowCalls.any((c) => c['op'] == 'advance'), isTrue);
      expect(controller.route, AndroidScreenRoute.completed);

      await controller.requestStop();
      expect(host.cancelCalls, 1);
      expect(host.flowCalls.any((c) => c['op'] == 'stop'), isTrue);

      await controller.endFlow();
      expect(controller.logText, isEmpty);
    });

    test('holds a step Android refuses in the background and starts it when the player returns', () async {
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(active: true)
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{'action': 'patch', 'request': 'run-1', 'flow': 'flow-2'},
        };
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      host.flowCalls.clear();

      // Prepare finishes while the player is in another app.
      await controller.setAppVisible(false);
      host.refuseWorkerStart = true;
      host.eventController.add(
        const AndroidPlatformEvent(type: AndroidEventType.workerFinished, record: '{"status":"prepared"}'),
      );
      await pumpEventQueue();

      expect(host.refusedStarts, 1);
      expect(host.startedWorkerActions, isEmpty);
      expect(controller.lastError, isNull);
      expect(controller.busy, isTrue);
      expect(controller.needsPolling, isTrue);
      expect(host.askNotificationPermissionCalls, 0);
      const en = AceStrings(AceLocale.en);
      expect(host.resultNotifications.single['text'], en.errorClosePreserved);

      // Polling neither retries nor lets Rust give up on the step while it is held.
      await controller.tick();
      await controller.advanceFlow();
      expect(host.refusedStarts, 1);
      expect(host.flowCalls.where((c) => c['op'] == 'advance'), hasLength(1));

      // Still refused on the way back: kept, with no second notification.
      await controller.setAppVisible(true);
      expect(host.refusedStarts, 2);
      expect(host.resultNotifications, hasLength(1));

      host.refuseWorkerStart = false;
      await controller.tick();
      expect(host.startedWorkerActions, hasLength(1));
      expect(
        jsonDecode(host.startedWorkerActions.single['request']! as String),
        <String, dynamic>{'action': 'patch', 'request': 'run-1', 'flow': 'flow-2'},
      );
      expect(controller.serviceWorking, isTrue);
      expect(controller.lastError, isNull);

      // It starts once.
      await controller.setAppVisible(true);
      expect(host.startedWorkerActions, hasLength(1));
    });

    test('a step Android allows in the background starts at once', () async {
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(active: true)
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{'action': 'patch', 'request': 'run-1', 'flow': 'flow-2'},
        };
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.setAppVisible(false);
      await controller.advanceFlow();
      expect(host.startedWorkerActions, hasLength(1));
      expect(host.resultNotifications, isEmpty);
    });

    test('sent log leads with the crash report, adds the latest runs, and survives parts that fail', () async {
      final files = Directory.systemTemp.createTempSync('hokace_files_');
      addTearDown(() => files.deleteSync(recursive: true));
      File('${files.path}/sessions/run-1/journal.json')
        ..createSync(recursive: true)
        ..writeAsStringSync('{"serial":"phone-77","android_id":"abc123"}');
      final host = _FakeAndroidHostClient()
        ..filesDir = files.path
        ..diagnosticTrace = 'mDNS names adb-FAKE1111-aB3xY9 at 192.168.77.5, another device; ignored\n'
            // A neighbour's serial number that starts the device ID must not break its mask.
            'mDNS names adb-abc1-aB3xY9 at 192.168.77.6, another device; ignored\ntrace line'
        ..diagnosticReport = '== Previous app process exits ==\nLOW_MEMORY';
      final sent = <String>[];
      final controller = AndroidController(
        host: host,
        logRelay: LogRelay(
          address: 'https://relay.test/',
          post: (_, content) async {
            sent.add(content);
            return 'K7Q2MX';
          },
        ),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);

      expect(await controller.sendDiagnosticLog(_player), 'K7Q2MX');
      expect(sent.single, startsWith('== Player report ==\nwhat went wrong: It closed\nbefore that: Tapped Start\n\n'
          '== Previous app process exits ==\nLOW_MEMORY\n'));
      expect(sent.single, contains('{"serial":"phone-1","android_id":"[device id]"}'));
      expect(sent.single, contains('== Trace ==\nmDNS names phone-2 at address-1, another device; ignored\n'
          'mDNS names phone-3 at address-2, another device; ignored\ntrace line\n'));

      host
        ..filesDir = '/none'
        ..diagnosticReportError = StateError('refused');
      expect(await controller.sendDiagnosticLog(_player), 'K7Q2MX');
      expect(sent.last, contains('Diagnostic report unavailable'));
      expect(sent.last, contains('none kept'));
      expect(sent.last, contains('trace line'));
    });

    test('a build without the relay offers no way to send a log', () async {
      final host = _FakeAndroidHostClient();
      final controller = AndroidController(
        host: host,
        logRelay: const LogRelay(address: ''),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      expect(controller.canSendLog, isFalse);
      expect(await controller.sendDiagnosticLog(_player), isNull);
      expect(host.publishedShortcuts.single.keys, isNot(contains('export')));
    });

    test('free up space result and Stop safely both clear running and polling state', () async {
      final host = _FakeAndroidHostClient()
        ..flowResponses['launch'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{
            'action': 'free_space',
            'flow': 'flow-free',
          },
        }
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'end',
          'end': 'result',
        }
        ..flowResponses['stop'] = <String, dynamic>{
          'step': 'end',
          'end': 'result',
          'stop_saved': true,
        };
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.launchFreeSpace(removeSavedApks: true);
      expect(controller.route, AndroidScreenRoute.running);
      expect(controller.busy, isTrue);
      expect(controller.needsPolling, isTrue);

      host.serviceWorking = false;
      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.workerFinished,
          record:
              '{"status":"space_freed","action":"free_space","flow":"flow-free",'
              '"freed_bytes":2500000000,"free_bytes":5000000000,'
              '"removed_saved_apks":true}',
        ),
      );
      await Future<void>.delayed(const Duration(milliseconds: 10));

      expect(controller.route, AndroidScreenRoute.completed);
      expect(controller.busy, isFalse);
      expect(controller.needsPolling, isFalse);
      expect(controller.flowActive, isFalse);
      expect(controller.workerRecord?.status, 'space_freed');
      expect(controller.workerRecord?.freedBytes, 2500000000);
      expect(controller.workerRecord?.freeBytes, 5000000000);
      expect(controller.workerRecord?.removedSavedApks, isTrue);
      expect(host.resultNotifications, isEmpty);

      // Stop safely on a second free-space run also ends the flow cleanly.
      await controller.launchFreeSpace();
      expect(controller.route, AndroidScreenRoute.running);
      host.serviceWorking = false;
      await controller.requestStop();
      expect(controller.route, AndroidScreenRoute.completed);
      expect(controller.stopping, isFalse);
      expect(controller.busy, isFalse);
      expect(controller.needsPolling, isFalse);
      expect(host.cancelCalls, 1);
    });

    test('switches provider when idle, blocks when pendingWork is true, and syncs locale', () async {
      final host = _FakeAndroidHostClient();
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en);
      expect(await controller.selectProvider(ShellProviderKind.root), isTrue);
      expect(controller.provider, ShellProviderKind.root);

      await controller.syncLocale(AceLocale.id);
      expect(controller.locale, AceLocale.id);
      expect(host.savedLanguage, 'id');
      expect(host.savedLanguageWrites, <String>['id']);
      expect(host.publishedShortcuts.length, 2);

      // Simulate pending work blocking provider switches.
      host.reopenPayload = _FakeAndroidHostClient._reopenJson(
        pendingWork: true,
        step: 'RECOVER_PATCH',
        id: 'sess-1',
      );
      await controller.refreshState();
      expect(controller.pendingWork, isTrue);
      expect(await controller.selectProvider(ShellProviderKind.shizuku), isFalse);
      expect(controller.provider, ShellProviderKind.root);
    });

    test('records redownload downloads, source downloads, update parse, tick, shortcut, and terminal errors', () async {
      final sha = 'a' * 64;
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(
          pendingWork: false,
          wait: 'REDOWNLOAD_DOWNLOAD',
          recoveryApk: true,
          recoveryApkId: sha,
          savedRun: <String, dynamic>{
            'id': 'run-rd',
            'action': 'translate',
            'lifecycle': 'claimed',
            'source_downloads': 'required',
          },
        )
        ..flowResponses['parse_update'] = <String, dynamic>{
          'available': false,
          'outcome': 'up_to_date',
          'message': 'You have the latest patcher version.',
          'changelog': '',
        }
        ..flowResponses['remove'] = <String, dynamic>{
          'step': 'end',
          'end': 'nothing_to_remove',
        };
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);
      expect(controller.recoveryApkId, sha);
      expect(await controller.openRecoveryApkInstaller(), isTrue);
      expect(host.recoveryInstallerIds, <String>[sha]);

      await controller.confirmRedownloadDownloads();
      expect(
        host.flowCalls.any((c) => c['op'] == 'confirm_redownload_downloads' && c['run'] == 'run-rd'),
        isTrue,
      );

      await controller.confirmSourceDownloads();
      expect(
        host.flowCalls.any((c) => c['op'] == 'confirm_source_downloads' && c['run'] == 'run-rd'),
        isTrue,
      );

      final update = await controller.parseUpdateReleaseBody('{}');
      expect(update.available, isFalse);
      expect(update.isError, isFalse);
      final parseCall = host.flowCalls.lastWhere((c) => c['op'] == 'parse_update');
      expect(parseCall['installed'], '2.1.4.1');

      await controller.startRemove();
      expect(controller.lastError, const AceStrings(AceLocale.en).nothingToRemoveOfficial);

      // Tick advances an active flow once the foreground service finishes.
      host.reopenPayload = _FakeAndroidHostClient._reopenJson(active: true);
      host.serviceWorking = false;
      await controller.refreshState();
      await controller.tick();
      expect(host.flowCalls.any((c) => c['op'] == 'advance'), isTrue);

      // Runtime shortcut event dispatches via dispatchPendingShortcut.
      host.reopenPayload = _FakeAndroidHostClient._reopenJson(active: false);
      await controller.refreshState();
      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.launchShortcut,
          action: 'export',
        ),
      );
      await Future<void>.delayed(Duration.zero);
      expect(controller.pendingShortcut, AndroidShortcutAction.sendLog);
      await controller.dispatchPendingShortcut();
      expect(controller.pendingShortcut, isNull);
    });

    test('First Setup and Setup Update stay interactive while Rust flow is active and pause polling', () async {
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(
          active: true,
          pendingWork: true,
        )
        ..flowResponses['start'] = <String, dynamic>{
          'step': 'confirm_first_setup',
          'preparation': 'prep-1',
          'run': 'run-1',
        };
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.startTranslate();

      expect(controller.route, AndroidScreenRoute.confirmFirstSetup);
      expect(controller.awaitingUserConfirmation, isTrue);
      expect(controller.busy, isFalse);
      expect(controller.choicesLocked, isTrue);
      expect(controller.needsPolling, isFalse);

      final beforeTicks = host.flowCalls.where((c) => c['op'] == 'advance').length;
      await controller.tick();
      expect(host.flowCalls.where((c) => c['op'] == 'advance').length, beforeTicks);
    });

    test('deduplicates Stop, always syncs restored EN locale, posts result notifications, handles awaitProvider, and guards missing redownload IDs', () async {
      final host = _FakeAndroidHostClient()
        ..savedLanguage = 'en'
        ..flowResponses['stop'] = <String, dynamic>{
          'step': 'wait',
          'stop_saved': true,
        }
        ..flowResponses['start'] = <String, dynamic>{
          'step': 'await_provider',
          'provider_state': 'starting',
        };
      AceLocale? syncedLocale;
      final controller = AndroidController(
        host: host,
        onSyncLocale: (locale) => syncedLocale = locale,
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(autoResume: false);
      expect(syncedLocale, AceLocale.en);

      // AwaitProvider(starting) opens Shizuku.
      await controller.startTranslate();
      expect(host.openShizukuCalls, 1);

      // startWorkerAction requests notification permission and surfaces error when false.
      host.startWorkerResult = false;
      host.flowResponses['start'] = <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{'action': 'prepare', 'run': 'r1', 'flow': 'f1'},
      };
      await controller.startTranslate();
      expect(host.askNotificationPermissionCalls, 1);
      expect(controller.lastError, isNotNull);

      // FlowEnd::Result posts localized completion notification.
      host.flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'complete',
          'action': 'patch',
          'launch_allowed': true,
        },
      };
      await controller.advanceFlow();
      expect(host.resultNotifications, hasLength(1));
      expect(
        host.resultNotifications.single['title'],
        const AceStrings(AceLocale.en).translationAdded,
      );
      expect(host.resultNotifications.single['openGame'], isTrue);

      // requestStop passes localized text and suppresses concurrent serviceCancel duplicate.
      final stopFuture = controller.requestStop();
      host.eventController.add(
        const AndroidPlatformEvent(type: AndroidEventType.serviceCancel),
      );
      await stopFuture;
      await Future<void>.delayed(Duration.zero);
      expect(host.cancelCalls, 1);
      expect(host.cancelTexts.single, const AceStrings(AceLocale.en).stoppingSafely);
      expect(host.flowCalls.where((c) => c['op'] == 'stop').length, 1);
    });

    test('prefixes live log lines with local HH:MM:SS without double-prefixing', () async {
      final host = _FakeAndroidHostClient();
      var clock = DateTime(2026, 12, 18, 8, 4, 9);
      final controller = AndroidController(host: host, now: () => clock);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);

      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.workerProgress,
          line: 'Connecting to shell provider...',
        ),
      );
      await Future<void>.delayed(Duration.zero);

      clock = DateTime(2026, 12, 18, 8, 4, 15);
      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.workerProgress,
          line: '14:23:05  Already timestamped worker line',
        ),
      );
      await Future<void>.delayed(Duration.zero);

      expect(controller.logText.split('\n'), <String>[
        '08:04:09  Connecting to shell provider...',
        '14:23:05  Already timestamped worker line',
      ]);
      expect(elapsedText(Duration.zero), '0:00');
      expect(elapsedText(const Duration(seconds: 12)), '0:12');
      expect(elapsedText(const Duration(minutes: 2, seconds: 5)), '2:05');
      expect(elapsedText(const Duration(hours: 1, minutes: 3, seconds: 4)), '1:03:04');
    });

    testWidgets('keeps the log between the two jobs of one patch and clears it for a new patch', (tester) async {
      Map<String, dynamic> start(String action) => <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{'action': action, 'flow': 'flow-1'},
      };
      final host = _FakeAndroidHostClient()
        ..flowResponses['start'] = start('prepare')
        ..flowResponses['advance'] = start('patch');
      final controller = AndroidController(
        host: host,
        now: () => DateTime(2026, 12, 30, 21, 21, 33),
      );
      addTearDown(host.close);

      Future<void> report(String line) async {
        host.eventController.add(
          AndroidPlatformEvent(type: AndroidEventType.workerProgress, line: line),
        );
        await tester.pump();
      }

      Future<void> finish(String record) async {
        host.serviceWorking = false;
        host.eventController.add(
          AndroidPlatformEvent(
            type: AndroidEventType.workerFinished,
            record: record,
          ),
        );
        await tester.pump();
      }

      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.startTranslate();
      await report('Checking saved normal and access APKs');
      await finish('{"status":"prepared","action":"prepare"}');
      expect(host.startedWorkerActions, hasLength(2));
      await report('Opening game data access');
      expect(controller.logText.split('\n'), <String>[
        '21:21:33  Started: add translation',
        '21:21:33  Checking saved normal and access APKs',
        '21:21:33  Opening game data access',
      ]);

      host.flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{'status': 'complete', 'action': 'patch'},
      };
      await finish('{"status":"complete","action":"patch"}');
      expect(controller.route, AndroidScreenRoute.completed);

      // Android can refuse the first worker of the new run; its log must not show the old run.
      host
        ..refuseWorkerStart = true
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(active: true);
      await controller.startTranslate();
      expect(controller.logText, '21:21:33  Started: add translation');
      host.refuseWorkerStart = false;
      await controller.startTranslate();
      expect(controller.route, AndroidScreenRoute.running);
      expect(controller.logText, '21:21:33  Started: add translation');
      controller.dispose();
    });

    testWidgets('a re-download pauses the clock and keeps the log, also after the app restarts', (tester) async {
      Map<String, dynamic> start(String action) => <String, dynamic>{
        'step': 'start',
        'request': <String, dynamic>{'action': action, 'flow': 'flow-1'},
      };
      const waiting = <String, dynamic>{
        'status': 'waiting',
        'action': 'patch',
        'reason': 'redownload_download_required',
        'run': 'run-1',
        'worked_ms': 40000,
        'messages': <String>['10:00:30  Damaged game files found'],
      };
      final waitPayload = _FakeAndroidHostClient._reopenJson(
        pendingWork: true,
        wait: 'REDOWNLOAD_DOWNLOAD',
        savedRun: <String, dynamic>{
          'id': 'run-1',
          'action': 'translate',
          'lifecycle': 'claimed',
        },
        workerState: waiting,
      );
      final host = _FakeAndroidHostClient()
        ..flowResponses['start'] = start('patch')
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'end',
          'end': 'waiting',
        };
      addTearDown(host.close);
      var clock = DateTime(2026, 12, 31, 10);
      final controller = AndroidController(host: host, now: () => clock);

      Future<void> finish(String record) async {
        host.serviceWorking = false;
        host.eventController.add(
          AndroidPlatformEvent(
            type: AndroidEventType.workerFinished,
            record: record,
          ),
        );
        await tester.pump();
      }

      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.startTranslate();
      clock = clock.add(const Duration(seconds: 40));
      host.reopenPayload = waitPayload;
      await finish(jsonEncode(waiting));
      expect(controller.route, AndroidScreenRoute.redownloadWait);
      expect(controller.elapsed, const Duration(seconds: 40));

      // The player downloads for 20 minutes, and comes back to the patcher in between.
      clock = clock.add(const Duration(minutes: 20));
      await controller.refreshState();
      expect(controller.elapsed, const Duration(seconds: 40));

      host.flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{'status': 'complete', 'action': 'patch'},
      };
      await controller.confirmRedownloadDownloads();
      expect(controller.route, AndroidScreenRoute.running);
      clock = clock.add(const Duration(seconds: 25));
      expect(controller.elapsed, const Duration(seconds: 65));
      host.reopenPayload = _FakeAndroidHostClient._reopenJson();
      await finish('{"status":"complete","action":"patch"}');
      expect(controller.route, AndroidScreenRoute.completed);
      expect(controller.resultDuration, const Duration(seconds: 65));
      expect(controller.runFailed, isFalse);
      expect(controller.logText.split('\n'), <String>[
        '10:00:00  Started: add translation',
        '10:00:40  Waiting after 0:40: the game must download its deleted files again',
        '10:20:40  Continued: add translation',
        '10:21:05  Finished in 1:05: translation added',
      ]);
      controller.dispose();

      // Android can end the patcher while the game downloads: the saved record goes on.
      host.reopenPayload = waitPayload;
      final reopened = AndroidController(host: host, now: () => clock);
      await reopened.initialize(language: AceLocale.en, autoResume: false);
      expect(reopened.route, AndroidScreenRoute.redownloadWait);
      expect(reopened.elapsed, const Duration(seconds: 40));
      await reopened.confirmRedownloadDownloads();
      clock = clock.add(const Duration(seconds: 5));
      expect(reopened.elapsed, const Duration(seconds: 45));
      expect(reopened.logText.split('\n'), <String>[
        '10:00:30  Damaged game files found',
        '10:21:05  Continued: add translation',
      ]);
      reopened.dispose();
    });

    group('refills the log and time when the app is reopened', () {
      final now = DateTime(2026, 12, 31, 10, 1);
      const savedRun = <String, dynamic>{
        'id': 'run-1',
        'action': 'translate',
        'lifecycle': 'claimed',
      };
      Map<String, dynamic> record(String status, {String action = 'patch'}) =>
          <String, dynamic>{
            'status': status,
            'action': action,
            'run': 'run-1',
            'worked_ms': 40000,
            'updated_ms': now
                .subtract(const Duration(seconds: 5))
                .millisecondsSinceEpoch,
            'messages': <String>['10:00:55  Applying package files'],
          };
      late _FakeAndroidHostClient host;
      late DateTime clock;

      Future<AndroidController> reopen(
        Map<String, dynamic> payload, {
        bool working = false,
        bool autoResume = false,
      }) async {
        clock = now;
        host = _FakeAndroidHostClient()
          ..reopenPayload = payload
          ..serviceWorking = working
          ..flowResponses['start'] = <String, dynamic>{
            'step': 'start',
            'request': <String, dynamic>{'action': 'recover', 'flow': 'flow-2'},
          };
        addTearDown(host.close);
        final controller = AndroidController(host: host, now: () => clock);
        await controller.initialize(
          language: AceLocale.en,
          autoResume: autoResume,
        );
        return controller;
      }

      testWidgets('while the worker runs, and the clock keeps ticking', (tester) async {
        final controller = await reopen(
          _FakeAndroidHostClient._reopenJson(
            active: true,
            pendingWork: true,
            savedRun: savedRun,
            workerState: record('running'),
          ),
          working: true,
        );
        expect(controller.route, AndroidScreenRoute.running);
        expect(controller.logText, '10:00:55  Applying package files');
        expect(controller.elapsed, const Duration(seconds: 45));
        var ticks = 0;
        controller.addListener(() => ticks++);
        clock = clock.add(const Duration(seconds: 3));
        await tester.pump(const Duration(milliseconds: 500));
        expect(ticks, 1);
        expect(controller.elapsed, const Duration(seconds: 48));
        controller.dispose();
      });

      testWidgets('while it waits, also from a record without the time', (tester) async {
        final controller = await reopen(
          _FakeAndroidHostClient._reopenJson(
            pendingWork: true,
            wait: 'REDOWNLOAD_DOWNLOAD',
            savedRun: savedRun,
            workerState: record('waiting')..remove('worked_ms'),
          ),
        );
        expect(controller.route, AndroidScreenRoute.redownloadWait);
        expect(controller.logText, '10:00:55  Applying package files');
        clock = clock.add(const Duration(minutes: 5));
        expect(controller.elapsed, Duration.zero);
        controller.dispose();
      });

      testWidgets('after it failed, as a failed run', (tester) async {
        for (final (step, route) in [
          ('RECOVER_PATCH', AndroidScreenRoute.stopCard),
          ('VERIFY', AndroidScreenRoute.emergencyRestore),
        ]) {
          final controller = await reopen(
            _FakeAndroidHostClient._reopenJson(
              pendingWork: true,
              step: step,
              savedRun: savedRun,
              workerState: record('recovery_required'),
            ),
          );
          expect(controller.route, route);
          expect(controller.logText, '10:00:55  Applying package files');
          expect(controller.runFailed, isTrue);
          expect(controller.elapsed, Duration.zero);
          controller.dispose();
        }
      });

      testWidgets('on the ready card, closed or open as the run ended', (tester) async {
        for (final (saved, failed) in [
          (record('complete'), false),
          (record('error', action: 'free_space'), true),
          (record('cancelled')..['error'] = 'Stopped before work started', false),
          (record('cancelled')..['error'] = 'Shizuku disconnected', true),
        ]) {
          final controller = await reopen(
            _FakeAndroidHostClient._reopenJson(workerState: saved),
          );
          expect(controller.route, AndroidScreenRoute.idle);
          expect(controller.logText, '10:00:55  Applying package files');
          expect(controller.runFailed, failed);
          // An ended flow starts over; the saved record does not return.
          await controller.endFlow();
          expect(controller.logText, isEmpty);
          controller.dispose();
        }
      });

      testWidgets('after Free up space, as the run that still waits', (tester) async {
        for (final status in ['space_freed', 'error']) {
          final controller = await reopen(
            _FakeAndroidHostClient._reopenJson(
              pendingWork: true,
              wait: 'STORAGE',
              savedRun: savedRun,
              workerState: record(status, action: 'free_space')
                ..remove('run')
                ..['paused_run'] = 'run-1',
            ),
          );
          expect(controller.route, AndroidScreenRoute.storageWait);
          expect(controller.elapsed, const Duration(seconds: 40));
          await controller.startTranslate();
          expect(controller.logText, endsWith('Continued: add translation'));
          expect(controller.elapsed, const Duration(seconds: 40));
          controller.dispose();
        }
      });

      testWidgets('and goes on with a run whose process died', (tester) async {
        final controller = await reopen(
          _FakeAndroidHostClient._reopenJson(
            pendingWork: true,
            launch: 'CONTINUE',
            step: 'RECOVER_PATCH',
            savedRun: savedRun,
            workerState: record('running'),
          ),
          autoResume: true,
        );
        expect(controller.route, AndroidScreenRoute.running);
        expect(controller.logText.split('\n'), <String>[
          '10:00:55  Applying package files',
          '10:01:00  Continued: add translation',
        ]);
        clock = clock.add(const Duration(seconds: 5));
        expect(controller.elapsed, const Duration(seconds: 45));
        controller.dispose();
      });
    });

    testWidgets('tracks live elapsed timer, captures resultDuration, and resets on endFlow, new flow, and dispose', (tester) async {
      final host = _FakeAndroidHostClient()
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
      var clock = DateTime(2026, 12, 18, 10, 0, 0);
      final controller = AndroidController(host: host, now: () => clock);
      addTearDown(() async {
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.startTranslate();
      expect(controller.route, AndroidScreenRoute.running);
      expect(controller.elapsed, Duration.zero);

      clock = clock.add(const Duration(seconds: 12));
      await tester.pump(const Duration(milliseconds: 500));
      expect(controller.elapsed, const Duration(seconds: 12));

      clock = clock.add(const Duration(seconds: 3));
      host.serviceWorking = false;
      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.workerFinished,
          record: '{"status":"done","action":"patch","launch_allowed":true}',
        ),
      );
      await tester.pump();
      expect(controller.route, AndroidScreenRoute.completed);
      expect(controller.resultDuration, const Duration(seconds: 15));
      expect(controller.elapsed, Duration.zero);

      // Timer must be stopped after completion.
      clock = clock.add(const Duration(seconds: 30));
      await tester.pump(const Duration(seconds: 1));
      expect(controller.elapsed, Duration.zero);
      expect(controller.resultDuration, const Duration(seconds: 15));

      // endFlow clears captured resultDuration.
      await controller.endFlow();
      expect(controller.resultDuration, Duration.zero);
      expect(controller.elapsed, Duration.zero);

      // Starting a new flow resets and ticks again, and dispose cancels the timer.
      await controller.startTranslate();
      expect(controller.route, AndroidScreenRoute.running);
      expect(controller.elapsed, Duration.zero);
      clock = clock.add(const Duration(seconds: 4));
      await tester.pump(const Duration(milliseconds: 500));
      expect(controller.elapsed, const Duration(seconds: 4));

      controller.dispose();
      clock = clock.add(const Duration(seconds: 10));
      await tester.pump(const Duration(seconds: 1));
    });

    test('parses typed counts/removed/redownloaded and posts completion notification with counts', () async {
      const en = AceStrings(AceLocale.en);
      final host = _FakeAndroidHostClient();
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);

      // Patch completion with valid counts posts completedCounts.
      host.flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'complete',
          'action': 'patch',
          'launch_allowed': true,
          'counts': <String, dynamic>{
            'text_tables': 120,
            'applied_textures': 34,
            'skipped_tables': 5,
            'skipped_textures': 2,
          },
        },
      };
      await controller.advanceFlow();
      expect(controller.workerRecord?.counts?.textTables, 120);
      expect(controller.workerRecord?.counts?.appliedTextures, 34);
      expect(controller.workerRecord?.counts?.skippedTables, 5);
      expect(controller.workerRecord?.counts?.skippedTextures, 2);
      expect(host.resultNotifications, hasLength(1));
      expect(
        host.resultNotifications.last['text'],
        en.completedCounts(
          textTables: '120',
          appliedTextures: '34',
          skippedTables: '5',
          skippedTextures: '2',
        ),
      );

      // Root patch completion with valid counts posts completedCountsRoot.
      host.flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'complete',
          'action': 'patch',
          'root': true,
          'launch_allowed': true,
          'counts': <String, dynamic>{
            'text_tables': 10,
            'applied_textures': 4,
            'skipped_tables': 1,
            'skipped_textures': 0,
          },
        },
      };
      await controller.advanceFlow();
      expect(controller.workerRecord?.root, isTrue);
      expect(
        host.resultNotifications.last['text'],
        en.completedCountsRoot(
          textTables: '10',
          appliedTextures: '4',
          skippedTables: '1',
          skippedTextures: '0',
        ),
      );

      // Patch completion without valid counts falls back to completedNoCounts.
      host.flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'complete',
          'action': 'patch',
          'launch_allowed': true,
          'counts': <String, dynamic>{
            'text_tables': 10,
            'applied_textures': 4,
          },
        },
      };
      await controller.advanceFlow();
      expect(controller.workerRecord?.counts, isNull);
      expect(host.resultNotifications.last['text'], en.completedNoCounts);

      // Remove completion parses removed/redownloaded and keeps removalVerified.
      host.flowResponses['advance'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'complete',
          'action': 'remove',
          'removed': 7,
          'redownloaded': 2,
          'launch_allowed': true,
        },
      };
      await controller.advanceFlow();
      expect(controller.workerRecord?.removed, 7);
      expect(controller.workerRecord?.redownloaded, 2);
      expect(host.resultNotifications.last['text'], en.removalVerified);
    });

    test('silent update check stays quiet unless available and promotes on manual check', () async {
      final host = _FakeAndroidHostClient();
      var calls = 0;
      var nextResult = AndroidUpdateInfo(
        available: false,
        message: (_) => 'Up to date',
      );
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async {
          calls += 1;
          return nextResult;
        },
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.en, autoResume: false);

      // Up-to-date stays quiet.
      await controller.checkForUpdates(silent: true);
      expect(calls, 1);
      expect(controller.updateInfo, isNull);

      // Error stays quiet.
      nextResult = AndroidUpdateInfo(
        available: false,
        message: (_) => 'Offline',
        isError: true,
      );
      await controller.checkForUpdates(silent: true);
      expect(calls, 2);
      expect(controller.updateInfo, isNull);

      // Available update populates updateInfo and suppresses duplicate silent checks.
      nextResult = AndroidUpdateInfo(
        available: true,
        latestVersion: '2.1.6.0',
        changelog: '• Auto update prompt',
        downloadUrl:
            'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.6.0/hok-ace-patch.apk',
        message: (_) => 'Update available',
      );
      await controller.checkForUpdates(silent: true);
      expect(calls, 3);
      expect(controller.updateInfo?.available, isTrue);
      expect(controller.updateInfo?.latestVersion, '2.1.6.0');

      await controller.checkForUpdates(silent: true);
      expect(calls, 3);

      // In-flight silent check promotes when manual check is requested.
      final gate = Completer<AndroidUpdateInfo>();
      final host2 = _FakeAndroidHostClient();
      var gateCalls = 0;
      final promoted = AndroidController(
        host: host2,
        onCheckUpdate: (_) {
          gateCalls += 1;
          return gate.future;
        },
      );
      addTearDown(() async {
        promoted.dispose();
        await host2.close();
      });
      await promoted.initialize(language: AceLocale.en, autoResume: false);

      final silentFuture = promoted.checkForUpdates(silent: true);
      expect(promoted.updateChecking, isFalse);

      await promoted.checkForUpdates();
      expect(gateCalls, 1);
      expect(promoted.updateChecking, isTrue);

      gate.complete(
        AndroidUpdateInfo(
          available: false,
          message: (_) => 'You have the latest patcher version.',
        ),
      );
      await silentFuture;
      expect(promoted.updateInfo?.available, isFalse);
      expect(promoted.updateInfo?.message(const AceStrings(AceLocale.en)), 'You have the latest patcher version.');
    });

    test('parseUpdateReleaseBody preserves bytes/sha256 and rejects missing or invalid bytes', () async {
      const en = AceStrings(AceLocale.en);
      final host = _FakeAndroidHostClient();
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);

      host.flowResponses['parse_update'] = <String, dynamic>{
        'outcome': 'available',
        'available': true,
        'latest_version': '2.2.0.0',
        'download_url':
            'https://github.com/halixm-dev/hok-ace-patch/releases/download/v2.2.0.0/app.apk',
        'changelog': '- Faster updates',
        'bytes': 12345678,
        'sha256': 'a' * 64,
      };
      final valid = await controller.parseUpdateReleaseBody('{}');
      expect(valid.available, isTrue);
      expect(valid.isError, isFalse);
      expect(valid.latestVersion, '2.2.0.0');
      expect(valid.bytes, 12345678);
      expect(valid.sha256, 'a' * 64);

      host.flowResponses['parse_update'] = <String, dynamic>{
        'outcome': 'available',
        'available': true,
        'latest_version': '2.2.0.0',
        'download_url':
            'https://github.com/halixm-dev/hok-ace-patch/releases/download/v2.2.0.0/app.apk',
        'changelog': '- Missing bytes',
      };
      final missingBytes = await controller.parseUpdateReleaseBody('{}');
      expect(missingBytes.available, isFalse);
      expect(missingBytes.isError, isTrue);
      expect(missingBytes.message(en), en.theReleaseInformationCouldNotBe);

      host.flowResponses['parse_update'] = <String, dynamic>{
        'outcome': 'available',
        'available': true,
        'latest_version': '2.2.0.0',
        'download_url':
            'https://github.com/halixm-dev/hok-ace-patch/releases/download/v2.2.0.0/app.apk',
        'bytes': 0,
      };
      final zeroBytes = await controller.parseUpdateReleaseBody('{}');
      expect(zeroBytes.available, isFalse);
      expect(zeroBytes.isError, isTrue);
      expect(zeroBytes.message(en), en.theReleaseInformationCouldNotBe);
    });

    test('in-app update happy path tracks progress, verifies, launches installer, and never calls openUrl', () async {
      final downloadCompleter = Completer<AndroidUpdateDownloadResult>();
      final host = _FakeAndroidHostClient()
        ..canRequestPackageInstallsResult = true
        ..onDownloadUpdateApk = ({
          required String url,
          required String expectedVersion,
          required int expectedBytes,
          String? expectedSha256,
        }) =>
            downloadCompleter.future;
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          changelog: '- In-app updater',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/v2.2.0.0/app.apk',
          bytes: 4096,
          sha256: 'deadbeef',
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.checkForUpdates();

      final downloadFuture = controller.openUpdateDownload();
      await Future<void>.delayed(Duration.zero);
      expect(controller.updatePhase, AndroidUpdatePhase.downloading);
      expect(controller.updateBusy, isTrue);
      expect(controller.updateDownloadPercent, 0);
      expect(controller.updateDownloadProgress, 0.0);

      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.updateDownloadProgress,
          phase: 'downloading',
          percent: 45,
        ),
      );
      await Future<void>.delayed(Duration.zero);
      expect(controller.updateDownloadPercent, 45);
      expect(controller.updateDownloadProgress, closeTo(0.45, 0.001));

      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.updateDownloadProgress,
          phase: 'verifying',
        ),
      );
      await Future<void>.delayed(Duration.zero);
      expect(controller.updatePhase, AndroidUpdatePhase.verifying);
      expect(controller.updateBusy, isTrue);
      expect(controller.updateDownloadProgress, isNull);
      expect(controller.updateDownloadPercent, isNull);

      downloadCompleter.complete(
        const AndroidUpdateDownloadResult(
          ok: true,
          fileName: 'update-2.2.0.0.apk',
        ),
      );
      final launched = await downloadFuture;
      expect(launched, isTrue);
      expect(controller.updatePhase, AndroidUpdatePhase.idle);
      expect(controller.updateBusy, isFalse);
      expect(host.downloadRequests, hasLength(1));
      expect(host.downloadRequests.single['expectedVersion'], '2.2.0.0');
      expect(host.downloadRequests.single['expectedBytes'], 4096);
      expect(host.downloadRequests.single['expectedSha256'], 'deadbeef');
      expect(host.updateInstallerFiles, <String>['update-2.2.0.0.apk']);
      expect(host.openedUrls, isEmpty);
    });

    test('unknown app sources permission flow waits, opens settings, and auto-launches installer on resume', () async {
      final host = _FakeAndroidHostClient()
        ..canRequestPackageInstallsResult = false
        ..nextDownloadResult = const AndroidUpdateDownloadResult(
          ok: true,
          fileName: 'verified-2.2.0.0.apk',
        );
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          changelog: '- Needs install permission',
          downloadUrl: 'https://example.com/app.apk',
          bytes: 2048,
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.checkForUpdates();

      final started = await controller.downloadAndInstallUpdate();
      expect(started, isFalse);
      expect(
        controller.updatePhase,
        AndroidUpdatePhase.awaitingInstallPermission,
      );
      expect(controller.updateInstalling, isTrue);
      expect(host.updateInstallerFiles, isEmpty);

      final openedSettings = await controller.openUnknownAppSourcesForUpdate();
      expect(openedSettings, isTrue);
      expect(host.openUnknownAppSourcesCalls, 1);

      // Permission granted before returning to app -> refreshState auto-launches installer.
      host.canRequestPackageInstallsResult = true;
      await controller.refreshState();
      expect(controller.updatePhase, AndroidUpdatePhase.idle);
      expect(controller.updateInstalling, isFalse);
      expect(host.updateInstallerFiles, <String>['verified-2.2.0.0.apk']);
      expect(host.downloadRequests, hasLength(1));
    });

    test('cancelling during download and during awaitingInstallPermission cleans up cached APK', () async {
      final downloadCompleter = Completer<AndroidUpdateDownloadResult>();
      final host = _FakeAndroidHostClient()
        ..onDownloadUpdateApk = ({
          required String url,
          required String expectedVersion,
          required int expectedBytes,
          String? expectedSha256,
        }) =>
            downloadCompleter.future;
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          changelog: '- Cancel test',
          downloadUrl: 'https://example.com/app.apk',
          bytes: 2048,
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.checkForUpdates();

      // 1. Cancel during active download.
      final firstRun = controller.downloadAndInstallUpdate();
      await Future<void>.delayed(Duration.zero);
      expect(controller.updateBusy, isTrue);
      await controller.cancelUpdateDownload();
      expect(host.cancelUpdateDownloadCalls, 1);

      downloadCompleter.complete(
        const AndroidUpdateDownloadResult(ok: false, errorCode: 'cancelled'),
      );
      expect(await firstRun, isFalse);
      expect(controller.updatePhase, AndroidUpdatePhase.idle);
      expect(controller.updateInfo?.available, isTrue);
      expect(controller.updateInfo?.isError, isFalse);

      // 2. Cancel during awaitingInstallPermission deletes cached APK.
      host.onDownloadUpdateApk = null;
      host.canRequestPackageInstallsResult = false;
      host.nextDownloadResult = const AndroidUpdateDownloadResult(
        ok: true,
        fileName: 'cached-2.2.0.0.apk',
      );
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      expect(
        controller.updatePhase,
        AndroidUpdatePhase.awaitingInstallPermission,
      );

      await controller.cancelUpdateDownload();
      expect(controller.updatePhase, AndroidUpdatePhase.idle);
      expect(host.deletedUpdateApks, <String>['cached-2.2.0.0.apk']);
      expect(controller.updateInfo?.available, isTrue);
      expect(controller.updateInfo?.isError, isFalse);
    });

    test('a second tap or a late Cancel cannot start or finish a competing update', () async {
      final downloads = <Completer<AndroidUpdateDownloadResult>>[];
      final host = _FakeAndroidHostClient()
        ..canRequestPackageInstallsResult = true
        ..onDownloadUpdateApk = ({
          required String url,
          required String expectedVersion,
          required int expectedBytes,
          String? expectedSha256,
        }) {
          downloads.add(Completer<AndroidUpdateDownloadResult>());
          return downloads.last.future;
        };
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          downloadUrl: 'https://example.com/app.apk',
          bytes: 2048,
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.checkForUpdates();

      // Both taps arrive before the first one shows the download.
      final first = controller.downloadAndInstallUpdate();
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      await Future<void>.delayed(Duration.zero);
      expect(downloads, hasLength(1));
      expect(controller.updateBusy, isTrue);

      // The file is verified, then Cancel arrives before the installer opens.
      downloads.single.complete(
        const AndroidUpdateDownloadResult(ok: true, fileName: 'late.apk'),
      );
      await controller.cancelUpdateDownload();
      expect(await first, isFalse);
      expect(host.updateInstallerFiles, isEmpty);
      expect(host.deletedUpdateApks, <String>['late.apk']);
      expect(controller.updatePhase, AndroidUpdatePhase.idle);
      expect(controller.updateInfo?.isError, isFalse);

      // The next attempt is not cancelled.
      final next = controller.downloadAndInstallUpdate();
      await Future<void>.delayed(Duration.zero);
      downloads.last.complete(
        const AndroidUpdateDownloadResult(ok: true, fileName: 'next.apk'),
      );
      expect(await next, isTrue);
      expect(host.updateInstallerFiles, <String>['next.apk']);

      // Start arrives during the permission check. The installer must not replace the running patcher.
      host.onCanRequestPackageInstalls = () => unawaited(controller.startTranslate());
      final blocked = controller.downloadAndInstallUpdate();
      await Future<void>.delayed(Duration.zero);
      downloads.last.complete(
        const AndroidUpdateDownloadResult(ok: true, fileName: 'blocked.apk'),
      );
      expect(await blocked, isFalse);
      expect(host.updateInstallerFiles, <String>['next.apk']);
      expect(host.deletedUpdateApks, <String>['late.apk', 'blocked.apk']);
      expect(controller.updateInfo?.isError, isTrue);
    });

    test('Close during the first check ends the update attempt', () async {
      final host = _FakeAndroidHostClient();
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          downloadUrl: 'https://example.com/app.apk',
          bytes: 2048,
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.checkForUpdates();

      final attempt = controller.downloadAndInstallUpdate();
      controller.clearUpdateInfo();
      expect(await attempt, isFalse);
      expect(controller.updateInfo, isNull);
      expect(controller.updatePhase, AndroidUpdatePhase.idle);
      expect(host.updateInstallerFiles, isEmpty);
    });

    test('maps storage, incompatible, download_failed, installer unavailable, and updateInstallResult failures', () async {
      const en = AceStrings(AceLocale.en);
      final host = _FakeAndroidHostClient();
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          changelog: '- Failure mapping',
          downloadUrl: 'https://example.com/app.apk',
          bytes: 2048,
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.checkForUpdates();

      host.nextDownloadResult = const AndroidUpdateDownloadResult(
        ok: false,
        errorCode: 'storage',
      );
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      expect(controller.updateInfo?.isError, isTrue);
      expect(controller.updateInfo?.message(en), en.selfUpdateStorage);

      host.nextDownloadResult = const AndroidUpdateDownloadResult(
        ok: false,
        errorCode: 'incompatible',
      );
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      expect(controller.updateInfo?.isError, isTrue);
      expect(controller.updateInfo?.message(en), en.selfUpdateIncompatible);

      host.nextDownloadResult = const AndroidUpdateDownloadResult(
        ok: false,
        errorCode: 'download_failed',
      );
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      expect(controller.updateInfo?.isError, isTrue);
      expect(controller.updateInfo?.message(en), en.selfUpdateDownloadFailed);

      // Installer unavailable deletes cached APK and shows installer unavailable error.
      host.nextDownloadResult = const AndroidUpdateDownloadResult(
        ok: true,
        fileName: 'bad-installer.apk',
      );
      host.canRequestPackageInstallsResult = true;
      host.openUpdateApkInstallerResult = false;
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      expect(controller.updateInfo?.isError, isTrue);
      expect(controller.updateInfo?.message(en), en.selfUpdateInstallerUnavailable);
      expect(host.deletedUpdateApks, contains('bad-installer.apk'));

      // Installer opens, then native ActivityResultListener reports install failure.
      host.openUpdateApkInstallerResult = true;
      expect(await controller.downloadAndInstallUpdate(), isTrue);
      host.eventController.add(
        const AndroidPlatformEvent(
          type: AndroidEventType.updateInstallResult,
          failed: true,
        ),
      );
      await Future<void>.delayed(Duration.zero);
      expect(controller.updateInfo?.isError, isTrue);
      expect(controller.updateInfo?.message(en), en.selfUpdateInstallFailed);
    });

    test('fail-closed guard blocks download and installer launch when busy, pending, recovery, or unreadable', () async {
      const en = AceStrings(AceLocale.en);
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(
          pendingWork: true,
          step: 'RECOVER_PATCH',
        );
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          changelog: '- Blocked work',
          downloadUrl: 'https://example.com/app.apk',
          bytes: 2048,
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });
      await controller.initialize(language: AceLocale.en, autoResume: false);
      await controller.checkForUpdates();

      // 1. Blocked before download starts due to pending work.
      expect(controller.updateBlockedByWork, isTrue);
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      expect(controller.updateInfo?.isError, isTrue);
      expect(
        controller.updateInfo?.message(en),
        en.finishPatchingOrRecoveryBefore,
      );
      expect(host.downloadRequests, isEmpty);

      // 2. Each kind of unfinished work blocks, but the saved game APK alone does not.
      for (final (payload, blocked) in [
        (_FakeAndroidHostClient._reopenJson(recoveryPatch: true), true),
        (_FakeAndroidHostClient._reopenJson(recoverySetup: true), true),
        (
          _FakeAndroidHostClient._reopenJson(
            pendingWork: true,
            recoveryApk: true,
          ),
          true,
        ),
        (
          _FakeAndroidHostClient._reopenJson(recoveryApk: true, savedBytes: 9),
          false,
        ),
      ]) {
        host.reopenPayload = payload;
        await controller.refreshState();
        expect(controller.updateBlockedByWork, blocked, reason: '$payload');
      }
      expect(await controller.downloadAndInstallUpdate(), isTrue);
      expect(host.updateInstallerFiles, ['update.apk']);
      host
        ..downloadRequests.clear()
        ..updateInstallerFiles.clear();
      await controller.checkForUpdates();

      // 3. Unreadable reopen state fails closed.
      host.reopenPayload = _FakeAndroidHostClient._reopenJson();
      await controller.refreshState();
      expect(controller.updateBlockedByWork, isFalse);
      host.flowError = StateError('disk unreadable');
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      expect(controller.updateInfo?.isError, isTrue);
      expect(
        controller.updateInfo?.message(en),
        en.finishPatchingOrRecoveryBefore,
      );
      expect(host.downloadRequests, isEmpty);
      host.flowError = null;

      // 4. Work becomes active during download -> installer launch is blocked & cached APK deleted.
      host.onDownloadUpdateApk = ({
        required String url,
        required String expectedVersion,
        required int expectedBytes,
        String? expectedSha256,
      }) async {
        host.reopenPayload = _FakeAndroidHostClient._reopenJson(
          recoveryPatch: true,
        );
        return const AndroidUpdateDownloadResult(
          ok: true,
          fileName: 'blocked-install.apk',
        );
      };
      expect(await controller.downloadAndInstallUpdate(), isFalse);
      expect(controller.updateInfo?.isError, isTrue);
      expect(
        controller.updateInfo?.message(en),
        en.finishPatchingOrRecoveryBefore,
      );
      expect(host.updateInstallerFiles, isEmpty);
      expect(host.deletedUpdateApks, contains('blocked-install.apk'));
    });
  });
}
