import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_android/hokace_android.dart';

import 'package:hokace_patcher/src/android/android_controller.dart';
import 'package:hokace_patcher/src/android/android_models.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';

class _FakeAndroidHostClient implements AndroidHostClient {
  final StreamController<AndroidPlatformEvent> eventController =
      StreamController<AndroidPlatformEvent>.broadcast();

  bool rustReady = true;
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
  int cancelCalls = 0;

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
    bool recoveryPatch = false,
    bool recoverySetup = false,
    bool recoveryApk = false,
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
      'recovery_material': <String, dynamic>{
        'patch': recoveryPatch,
        'setup': recoverySetup,
        'saved_apk': recoveryApk,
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
    startedWorkerActions.add(<String, Object?>{
      'request': requestJson,
      'provider': provider,
      'title': title,
      'text': text,
      'cancelLabel': cancelLabel,
    });
    serviceWorking = true;
    return true;
  }

  @override
  Future<void> requestWorkerCancel() async {
    cancelCalls += 1;
  }

  @override
  Future<String?> readWorkerState() async => null;

  @override
  Future<String> readDiagnosticTrace() async => '';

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
  Future<bool> openShizuku() async => true;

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
  Future<bool> openUpdateApkInstaller(String fileName) async => true;

  @override
  Future<bool> openGame() async => true;

  @override
  Future<bool> openUrl(String url) async => true;

  @override
  Future<bool> exportLogDocument({
    required String fileName,
    required String content,
  }) async =>
      true;

  Future<void> close() => eventController.close();
}

void main() {
  group('AndroidController startup & reopen routing', () {
    test('initializes idle state, publishes localized shortcuts, and consumes launch shortcut', () async {
      final host = _FakeAndroidHostClient()..launchShortcut = 'export';
      final controller = AndroidController(host: host);
      addTearDown(() async {
        controller.dispose();
        await host.close();
      });

      await controller.initialize(language: AceLocale.id);

      expect(controller.initialized, isTrue);
      expect(controller.rustReady, isTrue);
      expect(controller.route, AndroidScreenRoute.idle);
      expect(controller.pendingWork, isFalse);
      expect(controller.pendingShortcut, AndroidShortcutAction.exportLog);
      expect(controller.currentProviderState, AndroidProviderState.ready);

      // Initialized with Indonesian shortcuts.
      expect(host.publishedShortcuts, hasLength(1));
      const idStrings = AceStrings(AceLocale.id);
      expect(host.publishedShortcuts.single['start'], idStrings.start);
      expect(host.publishedShortcuts.single['export'], idStrings.saveLogForHelp);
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
      expect(controller.serviceWorking, isTrue);
      expect(controller.route, AndroidScreenRoute.running);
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
          reopen: makeReopen(wait: AndroidSavedWait.redownloadAnswer),
          serviceWorking: false,
        ),
        AndroidScreenRoute.redownloadConsent,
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
      final controller = AndroidController(host: host);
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
      expect(controller.liveMessages, <String>[
        'Preparing verified recovery material',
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
      expect(controller.liveMessages, isEmpty);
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

    test('records redownload consent, source downloads, update parse, tick, shortcut, and terminal errors', () async {
      final sha = 'a' * 64;
      final planSha = 'b' * 64;
      final host = _FakeAndroidHostClient()
        ..reopenPayload = _FakeAndroidHostClient._reopenJson(
          pendingWork: false,
          wait: 'REDOWNLOAD_ANSWER',
          recoveryApk: true,
          recoveryApkId: sha,
          savedRun: <String, dynamic>{
            'id': 'run-rd',
            'action': 'translate',
            'lifecycle': 'claimed',
            'source_downloads': 'required',
            'redownload': <String, dynamic>{
              'plan_id': 'plan-1',
              'plan_sha256': planSha,
              'files': 2,
              'packages': <String>['15'],
              'bytes': 4096,
              'state': 'awaiting_consent',
              'needs_answer': true,
            },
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

      await controller.declineRedownload();
      final declineCall = host.flowCalls.lastWhere((c) => c['op'] == 'decline_redownload');
      expect(declineCall['run'], 'run-rd');
      expect(declineCall['plan_sha256'], planSha);
      expect(host.cancelCalls, 0);

      await controller.approveRedownload();
      final approveCall = host.flowCalls.lastWhere((c) => c['op'] == 'approve_redownload');
      expect(approveCall['run'], 'run-rd');
      expect(approveCall['plan_sha256'], planSha);
      expect(host.flowCalls.any((c) => c['op'] == 'start'), isTrue);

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
      expect(controller.pendingShortcut, AndroidShortcutAction.exportLog);
      await controller.dispatchPendingShortcut();
      expect(controller.pendingShortcut, isNull);
    });
  });
}
