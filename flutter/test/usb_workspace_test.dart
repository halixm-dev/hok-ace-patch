import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import 'package:hokace_patcher/src/app/hok_ace_app.dart';
import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/pc/pc_controller.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';
import 'package:hokace_patcher/src/ui/shared/ace_feedback.dart';
import 'package:hokace_patcher/src/ui/shared/ace_widgets.dart';
import 'package:hokace_patcher/src/usb/adb_driver.dart';
import 'package:hokace_patcher/src/usb/usb_controller.dart';

class _MockUsbBridge implements BridgeClient {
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
  WindowsPhoneRequest? lastRequest;
  Map<String, int> counts = const {
    'text_tables': 12,
    'applied_textures': 5,
    'skipped_tables': 2,
    'skipped_textures': 1,
  };
  String sha256Digest =
      'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';

  @override
  Future<BridgeStatus> loadStatus() async => const BridgeStatus(
        coreVersion: '0.1.0',
        runningGameProcesses: [],
        discoveredGames: [],
        bridgeReady: true,
      );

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
    lastRequest = request;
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

class _MockHost implements HostPlatform {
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
      null;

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

class _MemorySettings implements AppSettingsStore {
  _MemorySettings({required this.workDir});

  final String workDir;

  @override
  Future<AppSettingsSnapshot> load() async => AppSettingsSnapshot(
        target: AppTarget.phone,
        language: AceLocale.en,
        workDir: workDir,
      );

  @override
  Future<void> save({
    AppTarget? target,
    AceLocale? language,
    String? workDir,
    String? pcGame,
  }) async {}
}

class _FakeDriverInstaller implements AdbDriverInstaller {
  int nextCode = 0;

  @override
  Future<int> install() async => nextCode;
}

PendingRunSummary _authorizedRun({
  String root = r'D:\Work',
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

void main() {
  const en = AceStrings(AceLocale.en);

  group('projectUsbView parity', () {
    test('covers waiting, ready, and busy states', () {
      final waiting = projectUsbView(
        strings: en,
        busy: false,
        closing: false,
        stopping: false,
        stopSaved: false,
        runState: null,
        resultKind: null,
        addedCounts: null,
        removedCount: 0,
        error: null,
        pendingWork: false,
        pendingRuns: const [],
        pendingStop: false,
        nextAction: null,
        connected: false,
        blocker: '',
        usbStatus: 'missing',
        driverBusy: false,
      );
      expect(waiting.heading, equals(en.usbWaitingHeading));
      expect(waiting.buttonText, equals(en.start));
      expect(waiting.buttonEnabled, isFalse);
      expect(waiting.showActivitySendLog, isTrue);

      final ready = projectUsbView(
        strings: en,
        busy: false,
        closing: false,
        stopping: false,
        stopSaved: false,
        runState: null,
        resultKind: null,
        addedCounts: null,
        removedCount: 0,
        error: null,
        pendingWork: false,
        pendingRuns: const [],
        pendingStop: false,
        nextAction: null,
        connected: true,
        blocker: '',
        usbStatus: 'device',
        driverBusy: false,
      );
      expect(ready.heading, equals(en.usbReadyHeading));
      expect(ready.buttonEnabled, isTrue);

      for (final (runState, expectedHeading) in [
        ('continuing', en.continuingSavedWork),
        ('restoring', en.restoringYourGame),
        ('waiting', en.waitingForYou),
        ('working', en.workingOnYourGame),
      ]) {
        final busyView = projectUsbView(
          strings: en,
          busy: true,
          closing: false,
          stopping: false,
          stopSaved: false,
          runState: runState,
          resultKind: null,
          addedCounts: null,
          removedCount: 0,
          error: null,
          pendingWork: false,
          pendingRuns: const [],
          pendingStop: false,
          nextAction: null,
          connected: true,
          blocker: '',
          usbStatus: 'device',
          driverBusy: false,
        );
        expect(busyView.heading, equals(expectedHeading));
        expect(busyView.showProgress, isTrue);
        expect(busyView.showActions, isFalse);
      }

      final stoppingView = projectUsbView(
        strings: en,
        busy: true,
        closing: false,
        stopping: true,
        stopSaved: true,
        runState: 'working',
        resultKind: null,
        addedCounts: null,
        removedCount: 0,
        error: null,
        pendingWork: false,
        pendingRuns: const [],
        pendingStop: true,
        nextAction: null,
        connected: true,
        blocker: '',
        usbStatus: 'device',
        driverBusy: false,
      );
      expect(stoppingView.heading, equals(en.stoppingSafely));

      final closingView = projectUsbView(
        strings: en,
        busy: true,
        closing: true,
        stopping: false,
        stopSaved: false,
        runState: 'working',
        resultKind: null,
        addedCounts: null,
        removedCount: 0,
        error: null,
        pendingWork: false,
        pendingRuns: const [],
        pendingStop: false,
        nextAction: null,
        connected: true,
        blocker: '',
        usbStatus: 'device',
        driverBusy: false,
      );
      expect(closingView.heading, equals(en.closingSafely));
      expect(closingView.detail, equals(en.closeContinuationNote));
    });

    test('covers added, removed, cancelled, failed, and attention states', () {
      final added = projectUsbView(
        strings: en,
        busy: false,
        closing: false,
        stopping: false,
        stopSaved: false,
        runState: 'verified_complete',
        resultKind: UsbResultKind.added,
        addedCounts: const UsbAddedCounts(
          textTables: 12,
          appliedTextures: 5,
          skippedTables: 2,
          skippedTextures: 1,
        ),
        removedCount: 0,
        error: null,
        pendingWork: false,
        pendingRuns: const [],
        pendingStop: false,
        nextAction: null,
        connected: true,
        blocker: '',
        usbStatus: 'device',
        driverBusy: false,
      );
      expect(added.tone, equals(UsbStageTone.success));
      expect(added.items.length, equals(4));
      expect(added.buttonText, equals(en.runAgain));
      expect(added.note, equals(en.resultOpenGame));

      final removedZero = projectUsbView(
        strings: en,
        busy: false,
        closing: false,
        stopping: false,
        stopSaved: false,
        runState: null,
        resultKind: UsbResultKind.removed,
        addedCounts: null,
        removedCount: 0,
        error: null,
        pendingWork: false,
        pendingRuns: const [],
        pendingStop: false,
        nextAction: null,
        connected: true,
        blocker: '',
        usbStatus: 'device',
        driverBusy: false,
      );
      expect(removedZero.items, equals([en.alreadyUntranslated]));

      final missingRun = projectUsbView(
        strings: en,
        busy: false,
        closing: false,
        stopping: false,
        stopSaved: false,
        runState: null,
        resultKind: UsbResultKind.failed,
        addedCounts: null,
        removedCount: 0,
        error: const PcErrorInfo(
          keys: ['error_run_missing'],
          values: {},
          detail: 'missing',
        ),
        pendingWork: true,
        pendingRuns: const [],
        pendingStop: false,
        nextAction: null,
        connected: false,
        blocker: '',
        usbStatus: 'missing',
        driverBusy: false,
      );
      expect(missingRun.showRecoverySendLog, isTrue);
      expect(missingRun.showRecoverySendLog, isTrue);
      expect(missingRun.showActivitySendLog, isFalse);
      expect(missingRun.showDiscardMissing, isTrue);
      expect(missingRun.buttonText, equals(en.checkSavedWork));

      final stopAttention = projectUsbView(
        strings: en,
        busy: false,
        closing: false,
        stopping: false,
        stopSaved: false,
        runState: null,
        resultKind: null,
        addedCounts: null,
        removedCount: 0,
        error: null,
        pendingWork: true,
        pendingRuns: [_authorizedRun(stopRequested: true)],
        pendingStop: false,
        nextAction: null,
        connected: false,
        blocker: '',
        usbStatus: 'missing',
        driverBusy: false,
      );
      expect(stopAttention.buttonText, equals(en.finishStoppingSafely));
      expect(stopAttention.detail, equals(en.attentionStopSaved));

      final restoreAttention = projectUsbView(
        strings: en,
        busy: false,
        closing: false,
        stopping: false,
        stopSaved: false,
        runState: null,
        resultKind: null,
        addedCounts: null,
        removedCount: 0,
        error: null,
        pendingWork: true,
        pendingRuns: [_authorizedRun()],
        pendingStop: false,
        nextAction: 'restore_normal',
        connected: false,
        blocker: '',
        usbStatus: 'missing',
        driverBusy: false,
      );
      expect(restoreAttention.buttonText, equals(en.restoreGameApp));
      expect(restoreAttention.detail, equals(en.attentionRestoreNormal));
    });

    test('a blocked install names the cause and offers to install again', () {
      UsbViewState failed(String key, {bool stopRequested = false}) =>
          projectUsbView(
            strings: en,
            busy: false,
            closing: false,
            stopping: false,
            stopSaved: false,
            runState: null,
            resultKind: UsbResultKind.failed,
            addedCounts: null,
            removedCount: 0,
            error: PcErrorInfo(keys: [key], values: const {}, detail: 'raw'),
            pendingWork: true,
            pendingRuns: [_authorizedRun(stopRequested: stopRequested)],
            pendingStop: false,
            nextAction: 'restore_normal',
            connected: true,
            blocker: '',
            usbStatus: 'device',
            driverBusy: false,
          );

      final blocked = failed('error_install_blocked');
      expect(blocked.errorText, equals(en.errorInstallBlocked));
      expect(blocked.buttonText, equals(en.tryInstallationAgain));
      expect(blocked.buttonEnabled, isTrue);
      expect(
        failed('error_install_blocked', stopRequested: true).buttonText,
        equals(en.finishStoppingSafely),
      );
      expect(
        failed('error_play_protect_blocked').buttonText,
        equals(en.restoreGameApp),
      );
    });
  });

  group('WindowsAdbDriverInstaller', () {
    test('maps exit codes accurately', () {
      expect(adbDriverOutcomeForCode(0), equals(AdbDriverOutcome.installed));
      expect(adbDriverOutcomeForCode(1641), equals(AdbDriverOutcome.restart));
      expect(adbDriverOutcomeForCode(3010), equals(AdbDriverOutcome.restart));
      expect(
        adbDriverOutcomeForCode(1223),
        equals(AdbDriverOutcome.cancelled),
      );
      expect(
        adbDriverOutcomeForCode(1602),
        equals(AdbDriverOutcome.cancelled),
      );
      expect(adbDriverOutcomeForCode(-1), equals(AdbDriverOutcome.failed));
    });

    test('verifies SHA-256 and size before launching msiexec', () async {
      final previousOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      server.listen((request) {
        request.response
          ..statusCode = HttpStatus.ok
          ..add(utf8.encode('fake-msi-payload'))
          ..close();
      });
      try {
        final bridge = _MockUsbBridge();
        final uri = Uri.parse(
          'http://${server.address.address}:${server.port}/driver.msi',
        );
        String? invokedExe;
        List<String>? invokedArgs;

        final okInstaller = WindowsAdbDriverInstaller(
          bridge: bridge,
          url: uri,
          expectedSha256: bridge.sha256Digest,
          runProcess: (exe, args) async {
            invokedExe = exe;
            invokedArgs = args;
            return 0;
          },
        );
        expect(await okInstaller.install(), equals(0));
        expect(invokedExe, endsWith('msiexec.exe'));
        expect(invokedArgs, contains('/i'));
        expect(invokedArgs, contains('/norestart'));

        final badHashInstaller = WindowsAdbDriverInstaller(
          bridge: bridge,
          url: uri,
          expectedSha256: '0' * 64,
          runProcess: (_, _) async => 0,
        );
        await expectLater(
          badHashInstaller.install(),
          throwsA(isA<FormatException>()),
        );

        final tooLargeInstaller = WindowsAdbDriverInstaller(
          bridge: bridge,
          url: uri,
          expectedSha256: bridge.sha256Digest,
          maxBytes: 4,
          runProcess: (_, _) async => 0,
        );
        await expectLater(
          tooLargeInstaller.install(),
          throwsA(isA<FormatException>()),
        );
      } finally {
        await server.close(force: true);
        HttpOverrides.global = previousOverrides;
      }
    });
  });

  group('Phone detection before a run', () {
    late Directory temp;
    late _MockUsbBridge bridge;
    late List<String> log;
    late UsbController controller;

    setUp(() {
      temp = Directory.systemTemp.createTempSync('usb_detect_test_');
      bridge = _MockUsbBridge();
      log = [];
      controller = UsbController(
        bridge: bridge,
        host: _MockHost(),
        settings: _MemorySettings(workDir: temp.path),
        environment: AppEnvironment(
          defaultWorkDir: temp.path,
          resourcesDir: temp.path,
          supplementDir: temp.path,
          appVersion: '2.3.1.1',
          stateDir: temp.path,
        ),
        driverInstaller: _FakeDriverInstaller(),
        onLog: log.add,
      );
    });

    tearDown(() {
      controller.dispose();
      temp.deleteSync(recursive: true);
    });

    test('logs what adb sees once for each change', () async {
      await controller.pollUsbOnce();
      await controller.pollUsbOnce();
      bridge.usbStatus = 'unauthorized';
      await controller.pollUsbOnce();
      bridge
        ..usbStatus = 'device'
        ..usbDetail = 'SM S928B';
      await controller.pollUsbOnce();
      bridge
        ..usbStatus = 'multiple'
        ..usbDetail = 'device, offline';
      await controller.pollUsbOnce();
      bridge
        ..usbStatus = null
        ..usbDetail = 'Access is denied';
      await controller.pollUsbOnce();

      expect(log, [
        'phone missing',
        'phone unauthorized',
        'phone device (SM S928B)',
        'phone multiple (device, offline)',
        'adb cannot run: Access is denied',
      ]);
    });

    test('logs the phone again after the driver installer', () async {
      await controller.pollUsbOnce();
      await controller.installDriver();
      await controller.pollUsbOnce();

      expect(log, [
        'phone missing',
        'Universal ADB Driver installer started',
        'Universal ADB Driver installer exited with code 0.',
        'phone missing',
      ]);
    });

    test('says what is wrong and offers a driver only for a missing phone', () async {
      for (final (status, text, driver) in [
        ('missing', en.deviceNotConnected, true),
        ('unauthorized', en.deviceAllowUsbDebugging, false),
        ('offline', en.deviceOffline, false),
        ('multiple', en.deviceNotChosen, false),
        ('device', en.usbConnected, false),
        (null, en.deviceAdbFailed, false),
      ]) {
        bridge.usbStatus = status;
        await controller.pollUsbOnce();
        expect(controller.deviceStatusText(en), text, reason: '$status');
        expect(controller.offersDriver, driver, reason: '$status');
      }
    });

    test('shows an adb that never ran', () async {
      var updates = 0;
      controller.addListener(() => updates++);
      expect(controller.deviceStatusText(en), en.deviceNotConnected);
      bridge.usbStatus = null;
      await controller.pollUsbOnce();
      expect(updates, 1);
      expect(controller.deviceStatusText(en), en.deviceAdbFailed);
    });
  });

  group('Phone choice', () {
    const galaxy = UsbPhone(serial: 'FAKE1', model: 'SM S928B', state: 'device');
    const locked = UsbPhone(serial: 'FAKE2', model: '', state: 'unauthorized');
    const other = UsbPhone(serial: 'FAKE3', model: 'Pixel 9', state: 'device');

    testWidgets('patches the phone the player picks', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      final temp = Directory.systemTemp.createTempSync('usb_choice_test_');
      try {
        final sep = Platform.pathSeparator;
        File('${temp.path}${sep}pristine${sep}delta.bin')
          ..createSync(recursive: true)
          ..writeAsBytesSync(const [1]);
        final bridge = _MockUsbBridge();
        void connect(List<UsbPhone> phones) {
          bridge
            ..usbPhones = phones
            ..usbStatus = switch (phones) {
              [] => 'missing',
              [final only] => only.state,
              _ => 'multiple',
            };
        }

        connect(const [galaxy, locked]);
        await tester.pumpWidget(
          HokAceApp(
            bridge: bridge,
            host: _MockHost(),
            settings: _MemorySettings(workDir: temp.path),
            environment: AppEnvironment(
              defaultWorkDir: temp.path,
              resourcesDir: temp.path,
              supplementDir: temp.path,
              appVersion: '2.3.1.1',
              stateDir: temp.path,
            ),
            usbDriverInstaller: _FakeDriverInstaller(),
            initialTarget: AppTarget.phone,
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 100));

        Future<void> poll() async {
          await tester.pump(const Duration(seconds: 2));
          await tester.pump();
        }

        Future<void> pick(String serial) async {
          final tile = find.byKey(ValueKey<String>('usb-phone-$serial'));
          await tester.ensureVisible(tile);
          await tester.tap(tile);
          await tester.pump();
        }

        bool canStart() =>
            tester
                .widget<FilledButton>(find.widgetWithText(FilledButton, en.start))
                .onPressed !=
            null;

        final remove = find.text(en.removeTranslation);
        expect(find.text(en.deviceChooseHeading), findsOneWidget);
        expect(find.text(en.deviceNotChosen), findsOneWidget);
        expect(remove, findsNothing);
        expect(find.text(en.usbDriverInstall), findsNothing);
        expect(canStart(), isFalse);

        await pick('FAKE2');
        expect(find.text(en.deviceAllowUsbDebugging), findsOneWidget);
        expect(canStart(), isFalse);
        await pick('FAKE1');
        await poll();
        expect(find.text(en.usbReadyHeading), findsOneWidget);
        expect(canStart(), isTrue);

        // Another phone never takes the place of the chosen one, not even while the player confirms.
        await tester.ensureVisible(remove);
        await tester.tap(remove);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        connect(const [other]);
        await poll();
        await tester.tap(find.widgetWithText(FilledButton, en.removeTranslation));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(bridge.lastRequest, isNull);
        expect(find.text(en.deviceChooseHeading), findsOneWidget);
        expect(remove, findsNothing);
        expect(canStart(), isFalse);
        connect(const [galaxy]);
        await poll();
        expect(find.byType(AceChoiceTile), findsNothing);
        expect(canStart(), isTrue);

        await tester.ensureVisible(find.text(en.start));
        await tester.tap(find.text(en.start));
        await tester.pump();
        expect(bridge.lastRequest!.selectedSerial, 'FAKE1');
        await bridge.activeStream!.close();
        await tester.pump();
      } finally {
        debugDefaultTargetPlatformOverride = null;
        await tester.pumpWidget(const SizedBox());
        temp.deleteSync(recursive: true);
      }
    });
  });

  group('UsbWorkspace widget flows', () {
    testWidgets('supports prompts, Stop safely, Close, and Indonesian', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      final temp = Directory.systemTemp.createTempSync('usb_widget_test_');
      try {
        final deltaFile = File(
          '${temp.path}${Platform.pathSeparator}pristine${Platform.pathSeparator}delta.bin',
        )..createSync(recursive: true);
        deltaFile.writeAsBytesSync(const [1, 2, 3]);

        final bridge = _MockUsbBridge()..usbStatus = 'device';
        final host = _MockHost();
        final settings = _MemorySettings(workDir: temp.path);
        final driver = _FakeDriverInstaller();

        await tester.pumpWidget(
          HokAceApp(
            bridge: bridge,
            host: host,
            settings: settings,
            environment: AppEnvironment(
              defaultWorkDir: temp.path,
              resourcesDir: temp.path,
              supplementDir: temp.path,
              appVersion: '2.1.4.1',
              stateDir: temp.path,
            ),
            usbDriverInstaller: driver,
            initialTarget: AppTarget.phone,
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 100));

        expect(find.text('Ready to patch over USB'), findsOneWidget);
        expect(find.text('Remove translation'), findsOneWidget);
        // The driver is only for a phone Windows does not detect.
        expect(find.text(en.usbDriverInstall), findsNothing);

        // Start translation, handle SetupConsent and DownloadsWait, then Stop safely.
        await tester.ensureVisible(find.text('Start'));
        await tester.pump();
        await tester.tap(find.text('Start'));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));

        bridge.activeStream!.add(
          const JobEvent.prompt(
            promptId: 'p-1',
            kind: BridgePromptKind.setupConsent,
            planJson: '{}',
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(find.text(en.reinstallRequiredTitle), findsOneWidget);
        // Reinstalling waits for both consents, as first setup does on Android.
        FilledButton reinstall() => tester.widget<FilledButton>(
          find.widgetWithText(FilledButton, en.deleteDataAndReinstall),
        );
        expect(reinstall().onPressed, isNull);
        await tester.tap(find.text(en.iAcceptDeletionOfTheGamesLocal));
        await tester.pump();
        expect(reinstall().onPressed, isNull);
        await tester.tap(find.text(en.iWillUseScanToLogin));
        await tester.pump();
        expect(reinstall().onPressed, isNotNull);
        await tester.tap(find.text(en.deleteDataAndReinstall));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(bridge.promptResponses.last, equals(('usb-1', 'p-1', true)));

        bridge.activeStream!.add(
          const JobEvent.prompt(
            promptId: 'p-2',
            kind: BridgePromptKind.downloadsWait,
            planJson: '',
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(find.text(en.downloadGameDataTitle), findsOneWidget);
        await tester.tap(find.text(en.downloadsFinished));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(bridge.promptResponses.last, equals(('usb-1', 'p-2', true)));

        await tester.ensureVisible(find.text(en.stopSafely));
        await tester.pump();
        await tester.tap(find.text(en.stopSafely));
        await tester.pump();
        expect(bridge.stopRequested, isTrue);

        bridge.activeStream!.add(
          const JobEvent.failed(
            error: BridgeError(
              code: 'cancelled',
              keys: ['error_cancelled'],
              values: [],
              detail: 'cancelled',
            ),
          ),
        );
        await bridge.activeStream!.close();
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(find.text(en.workStopped), findsOneWidget);
        // The clock stood still at both prompts.
        expect(
          find.textContaining(
            RegExp(r'Waiting after .*first setup[\s\S]*Continued: add translation[\s\S]*'
                r'Waiting after .*update[\s\S]*Continued: add translation'),
          ),
          findsOneWidget,
        );

        // Trigger Remove confirmation dialog.
        await tester.ensureVisible(find.text('Remove translation'));
        await tester.pump();
        await tester.tap(find.text('Remove translation'));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(find.text(en.removeTheTranslationQuestion), findsOneWidget);
        await tester.tap(find.widgetWithText(FilledButton, en.removeTranslation));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));

        // Request window close while busy -> requestWindowsClose, then closeWindow on exit.
        host.onCloseRequested!.call();
        await tester.pump();
        expect(bridge.closeRequested, isTrue);
        expect(host.closed, isFalse);

        bridge.activeStream!.add(
          JobEvent.completed(reportJson: jsonEncode({'removed': ['1/1_0.db']})),
        );
        await bridge.activeStream!.close();
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(host.closed, isTrue);
      } finally {
        debugDefaultTargetPlatformOverride = null;
        temp.deleteSync(recursive: true);
      }
    });

    testWidgets('shows target_locked and Abort saved work on missing run', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      final temp = Directory.systemTemp.createTempSync('usb_missing_test_');
      try {
        final bridge = _MockUsbBridge()
          ..discoverError = const BridgeError(
            code: 'session_state',
            keys: ['error_run_missing'],
            values: [],
            detail: 'D:\\Gone',
          )
          ..discardedRoots = [r'D:\Gone'];
        final host = _MockHost();

        await tester.pumpWidget(
          HokAceApp(
            bridge: bridge,
            host: host,
            settings: _MemorySettings(workDir: temp.path),
            environment: AppEnvironment(
              defaultWorkDir: temp.path,
              resourcesDir: temp.path,
              supplementDir: temp.path,
              appVersion: '2.1.4.1',
              stateDir: temp.path,
            ),
            initialTarget: AppTarget.phone,
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 100));

        expect(find.byTooltip(en.targetLocked), findsOneWidget);
        expect(
          find.widgetWithText(TextButton, en.abortSavedWork),
          findsOneWidget,
        );
        final activityCard = tester.widget<AceActivityCard>(
          find.byType(AceActivityCard),
        );
        expect(activityCard.showScrollbar, isTrue);

        await tester.ensureVisible(find.text(en.abortSavedWork));
        await tester.pump();
        await tester.tap(find.text(en.abortSavedWork));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(find.text(en.abortSavedWorkQuestion), findsOneWidget);

        await tester.tap(find.text(en.abortSavedWork).last);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 300));
        expect(find.text(en.abortSavedWork), findsNothing);
      } finally {
        debugDefaultTargetPlatformOverride = null;
        temp.deleteSync(recursive: true);
      }
    });

    test('the clock leaves out the waits for the player, not the stop after them', () async {
      final temp = await Directory.systemTemp.createTemp('usb_clock_test_');
      addTearDown(() => temp.deleteSync(recursive: true));
      Future<List<String>> run(
        Future<void> Function(UsbController, _MockUsbBridge) answer,
      ) async {
        var clock = DateTime(2026, 12, 31, 10);
        final bridge = _MockUsbBridge()..usbStatus = 'device';
        final controller = UsbController(
          bridge: bridge,
          host: _MockHost(),
          settings: _MemorySettings(workDir: temp.path),
          environment: AppEnvironment(
            defaultWorkDir: temp.path,
            resourcesDir: temp.path,
            supplementDir: temp.path,
            appVersion: '2.1.4.1',
            stateDir: temp.path,
          ),
          driverInstaller: _FakeDriverInstaller(),
          now: () => clock,
        );
        addTearDown(controller.dispose);
        await controller.initialize(workDir: temp.path, language: AceLocale.en);
        final done = controller.start(strings: en, remove: false);
        Future<void> send(JobEvent event) async {
          bridge.activeStream!.add(event);
          await Future<void>.delayed(Duration.zero);
        }

        await Future<void>.delayed(Duration.zero);
        clock = clock.add(const Duration(seconds: 10));
        for (var poll = 0; poll < 2; poll++) {
          await send(
            const JobEvent.phase(
              state: 'waiting',
              nextAction: 'connect_saved_phone',
              runId: 'run-1',
            ),
          );
          clock = clock.add(const Duration(minutes: 10));
        }
        await send(
          const JobEvent.phase(
            state: 'continuing',
            nextAction: 'reconcile',
            runId: 'run-1',
          ),
        );
        clock = clock.add(const Duration(seconds: 10));
        await send(
          const JobEvent.prompt(
            promptId: 'p-1',
            kind: BridgePromptKind.setupConsent,
            planJson: '{}',
          ),
        );
        clock = clock.add(const Duration(minutes: 5));
        await answer(controller, bridge);
        clock = clock.add(const Duration(seconds: 7));
        await send(
          const JobEvent.failed(
            error: BridgeError(
              code: 'cancelled',
              keys: ['error_cancelled'],
              values: [],
              detail: 'cancelled',
            ),
          ),
        );
        await bridge.activeStream!.close();
        await done;
        return controller.logText.split('\n');
      }

      const expected = [
        '10:00:00  Started: add translation',
        '10:00:10  Waiting after 0:10: the saved phone must be connected',
        '10:20:10  Continued: add translation',
        '10:20:20  Waiting after 0:20: the player must agree to the first setup',
        '10:25:20  Continued: stop safely',
        '10:25:27  Stopped after 0:27: the game files and app are consistent',
      ];
      expect(await run((c, _) => c.respondPrompt(false)), expected);
      expect(await run((c, _) => c.stopSafely(en)), expected);
      expect(await run((c, _) => c.requestClose(en)), expected);
    });

    test('infers removal completion on resumed run and tracks all 7 steps', () async {
      final kept = <String>[];
      final temp = await Directory.systemTemp.createTemp('usb_steps_test_');
      try {
        final bridge = _MockUsbBridge()..usbStatus = 'device';
        final host = _MockHost();
        final controller = UsbController(
          bridge: bridge,
          host: host,
          settings: _MemorySettings(workDir: temp.path),
          environment: AppEnvironment(
            defaultWorkDir: temp.path,
            resourcesDir: temp.path,
            supplementDir: temp.path,
            appVersion: '2.1.4.1',
            stateDir: temp.path,
          ),
          driverInstaller: _FakeDriverInstaller(),
          onLog: kept.add,
        );
        await controller.initialize(workDir: temp.path, language: AceLocale.en);

        final runFuture = controller.start(strings: en, remove: false);
        await Future<void>.delayed(Duration.zero);
        bridge.activeStream!.add(
          const JobEvent.log(message: '  pulled 3.1 MB instead of the whole layer'),
        );

        for (final (key, expectedIndex) in const [
          ('access', 2),
          ('install', 5),
          ('restore', 6),
        ]) {
          bridge.activeStream!.add(
            JobEvent.step(key: key, state: 'active', detail: ''),
          );
          await Future<void>.delayed(Duration.zero);
          expect(controller.stepIndex, equals(expectedIndex));
        }

        bridge.activeStream!.add(
          JobEvent.completed(
            reportJson: jsonEncode({
              'packages': <Object>[],
              'removed': ['1/1_0.db', '1/1.db'],
            }),
          ),
        );
        await bridge.activeStream!.close();
        await runFuture;

        expect(controller.resultKind, equals(UsbResultKind.removed));
        expect(controller.removedCount, equals(2));
        final [started, pulled, ended] = controller.logText.split('\n');
        expect(started, matches(r'^\d\d:\d\d:\d\d  Started: add translation$'));
        expect(pulled, matches(r'^\d\d:\d\d:\d\d    pulled 3\.1 MB'));
        expect(
          ended,
          matches(
            r'^\d\d:\d\d:\d\d  Finished in 0:0\d: translation removed, 2 original',
          ),
        );
        // The screen shows steps in other ways; the log on disk names them.
        expect(kept, contains('step restore active '));
      } finally {
        await temp.delete(recursive: true);
      }
    });

    testWidgets(
      'shows foreign-base warning banner on completed USB install and remove',
      (tester) async {
        debugDefaultTargetPlatformOverride = TargetPlatform.windows;
        final temp = Directory.systemTemp.createTempSync('usb_foreign_test_');
        try {
          final deltaFile = File(
            '${temp.path}${Platform.pathSeparator}pristine${Platform.pathSeparator}delta.bin',
          )..createSync(recursive: true);
          deltaFile.writeAsBytesSync(const [1, 2, 3]);

          final bridge = _MockUsbBridge()..usbStatus = 'device';
          final host = _MockHost();

          await tester.pumpWidget(
            HokAceApp(
              bridge: bridge,
              host: host,
              settings: _MemorySettings(workDir: temp.path),
              environment: AppEnvironment(
                defaultWorkDir: temp.path,
                resourcesDir: temp.path,
                supplementDir: temp.path,
                appVersion: '2.1.4.1',
                stateDir: temp.path,
              ),
              initialTarget: AppTarget.phone,
            ),
          );
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 100));

          // 1. Completed USB install with foreign_base: true
          await tester.ensureVisible(find.text('Start'));
          await tester.pump();
          await tester.tap(find.text('Start'));
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 50));
          bridge.activeStream!.add(
            JobEvent.completed(
              reportJson: jsonEncode({
                'counts': bridge.counts,
                'foreign_base': true,
              }),
            ),
          );
          await bridge.activeStream!.close();
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 50));

          var banner = tester.widget<AceNoticeBanner>(
            find.byType(AceNoticeBanner),
          );
          expect(banner.tone, AceTone.warning);
          expect(
            banner.text,
            '${en.resultOpenGame}\n${en.mobileForeignInstalledNote}',
          );

          // 2. Completed USB remove with foreign_base: true
          await tester.ensureVisible(find.text('Remove translation'));
          await tester.pump();
          await tester.tap(find.text('Remove translation'));
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 50));
          await tester.tap(find.widgetWithText(FilledButton, en.removeTranslation));
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 50));

          bridge.activeStream!.add(
            JobEvent.completed(
              reportJson: jsonEncode({
                'removed': ['1/1_0.db'],
                'foreign_base': true,
              }),
            ),
          );
          await bridge.activeStream!.close();
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 50));

          banner = tester.widget<AceNoticeBanner>(find.byType(AceNoticeBanner));
          expect(banner.tone, AceTone.warning);
          expect(
            banner.text,
            '${en.removedLoginNote}\n${en.mobileForeignRemoveNote}',
          );
        } finally {
          debugDefaultTargetPlatformOverride = null;
          temp.deleteSync(recursive: true);
        }
      },
    );

    testWidgets('blocks target switch when pending run appears after startup', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      final temp = Directory.systemTemp.createTempSync('usb_target_lock_');
      try {
        final bridge = _MockUsbBridge()..usbStatus = 'device';
        final host = _MockHost();

        await tester.pumpWidget(
          HokAceApp(
            bridge: bridge,
            host: host,
            settings: _MemorySettings(workDir: temp.path),
            environment: AppEnvironment(
              defaultWorkDir: temp.path,
              resourcesDir: temp.path,
              supplementDir: temp.path,
              appVersion: '2.1.4.1',
              stateDir: temp.path,
            ),
            initialTarget: AppTarget.phone,
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 100));

        // Simulate a pending run appearing on disk after startup.
        bridge.pendingRuns = [_authorizedRun(root: temp.path)];

        await tester.tap(find.text(en.targetPcShort));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));

        expect(find.byTooltip(en.targetLocked), findsOneWidget);
        expect(find.text(en.recoveryNeedsAttention), findsOneWidget);
      } finally {
        debugDefaultTargetPlatformOverride = null;
        temp.deleteSync(recursive: true);
      }
    });
  });
}
