import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_bridge/hokace_bridge.dart';
import 'package:hokace_patcher/src/app/hok_ace_app.dart';
import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/generated/tokens.g.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';
import 'package:hokace_patcher/src/update/desktop_update_controller.dart';

class _TestBridge implements BridgeClient {
  UpdateReleaseParse nextParse = const UpdateReleaseParse(
    outcome: 'up_to_date',
    available: false,
    changelog: '',
  );
  String? lastInstalledVersion;
  String? lastReleaseBody;
  String nextSha256 =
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
  }) async => const [];

  @override
  Future<String> resolvePcGameRoot(String folder) async => folder;

  @override
  Future<List<String>> runningPcProcesses() async => const [];

  @override
  Future<bool> hasPendingPcRecovery({
    required String workDir,
    required String gameDir,
  }) async => false;

  @override
  Stream<JobEvent> runPcJob(PcJobRequest request) => const Stream.empty();

  @override
  Future<UsbPollResult> pollUsbStatus({
    required String workDir,
    required String resourcesDir,
    String? adbPathOverride,
  }) async => const UsbPollResult(status: 'missing', detail: '', phones: []);

  @override
  Future<List<PendingRunSummary>> discoverPendingRuns({
    required String stateDir,
    String? workDir,
  }) async => const [];

  @override
  Future<List<String>> discardMissingRuns({required String stateDir}) async =>
      const [];

  @override
  Future<bool> requestWindowsStop(String jobId) async => true;

  @override
  Future<bool> requestWindowsClose(String jobId) async => true;

  @override
  Future<bool> respondWindowsPrompt({
    required String jobId,
    required String promptId,
    required bool approved,
  }) async => true;

  @override
  Stream<JobEvent> runWindowsPhoneWorkflow({
    required String jobId,
    required WindowsPhoneRequest request,
  }) => const Stream.empty();

  @override
  Future<String> sha256File(String path) async => nextSha256;

  @override
  Future<bool> launchGameLauncher(String gameDir) async => false;

  @override
  Future<Map<String, int>> resultCounts(String summaryJson) async => const {};

  @override
  Future<UpdateReleaseParse> parseWindowsUpdate({
    required String installed,
    required String body,
  }) async {
    lastInstalledVersion = installed;
    lastReleaseBody = body;
    return nextParse;
  }
}

class _TestHost implements HostPlatform {
  final List<String> openedUrls = <String>[];
  bool openUrlResult = true;
  bool preventClose = false;
  bool closedWindow = false;
  VoidCallback? onCloseRequested;

  @override
  Future<String?> pickDirectory({
    required String title,
    required String initialDir,
  }) async => null;

  @override
  Future<SystemStatus?> systemStatus() async => null;

  @override
  Future<int?> freeSpaceBytes(String path) async => 20 * 1024 * 1024 * 1024;

  @override
  Future<void> setPreventClose(bool prevent) async {
    preventClose = prevent;
  }

  @override
  Future<void> closeWindow() async {
    closedWindow = true;
  }

  @override
  Future<bool> openUrl(String url) async {
    openedUrls.add(url);
    return openUrlResult;
  }

  @override
  void setOnCloseRequested(VoidCallback? callback) {
    onCloseRequested = callback;
  }
}

class _MemorySettings implements AppSettingsStore {
  _MemorySettings({
    this.target = AppTarget.pc,
    this.language = AceLocale.en,
  });

  AppTarget target;
  AceLocale language;

  @override
  Future<AppSettingsSnapshot> load() async => AppSettingsSnapshot(
    target: target,
    language: language,
  );

  @override
  Future<void> save({
    String? workDir,
    String? pcGame,
    AppTarget? target,
    AceLocale? language,
  }) async {
    if (target != null) {
      this.target = target;
    }
    if (language != null) {
      this.language = language;
    }
  }
}

void main() {
  group('DesktopUpdateController', () {
    test('uses AppEnvironment.appVersion and maps available update + changelog', () async {
      final bridge = _TestBridge()
        ..nextParse = const UpdateReleaseParse(
          outcome: 'available',
          available: true,
          latestVersion: '2.1.5.1',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.5.1/hok-ace-patch-windows-x64.exe',
          bytes: 11,
          sha256:
              'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
          changelog: '• Faster PC patcher',
        );
      final host = _TestHost();
      final controller = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        fetchRelease: (_) async =>
            const DesktopHttpResponse(statusCode: 200, body: '{"ok":true}'),
      );
      addTearDown(controller.dispose);

      await controller.checkForUpdates();

      expect(bridge.lastInstalledVersion, '2.1.4.2');
      expect(controller.updateAvailable, isTrue);
      expect(controller.updateInfo?.latestVersion, '2.1.5.1');
      expect(controller.updateInfo?.changelog, '• Faster PC patcher');
      expect(controller.updateInfo?.isError, isFalse);
    });

    test('maps HTTP errors, timeout, offline, and missing Windows asset', () async {
      final bridge = _TestBridge();
      final host = _TestHost();
      final strings = const AceStrings(AceLocale.en);

      Future<DesktopUpdateInfo?> runCheck(
        DesktopReleaseFetcher fetcher, {
        UpdateReleaseParse? parse,
      }) async {
        if (parse != null) {
          bridge.nextParse = parse;
        }
        final controller = DesktopUpdateController(
          bridge: bridge,
          host: host,
          appVersion: '2.1.4.2',
          isWorkBusy: () => false,
          fetchRelease: fetcher,
        );
        addTearDown(controller.dispose);
        await controller.checkForUpdates();
        return controller.updateInfo;
      }

      final rateLimited = await runCheck(
        (_) async => const DesktopHttpResponse(statusCode: 403, body: ''),
      );
      expect(rateLimited?.isError, isTrue);
      expect(rateLimited?.message(strings), strings.githubIsLimitingUpdateChecksTry);

      final notFound = await runCheck(
        (_) async => const DesktopHttpResponse(statusCode: 404, body: ''),
      );
      expect(notFound?.message(strings), strings.noPublishedPatcherReleaseWasFound);

      final timedOut = await runCheck(
        (_) => Future<DesktopHttpResponse>.error(TimeoutException('slow')),
      );
      expect(timedOut?.message(strings), strings.updateCheckTimedOutTryAgain);

      final offline = await runCheck(
        (_) => Future<DesktopHttpResponse>.error(
          const SocketException('offline'),
        ),
      );
      expect(offline?.message(strings), strings.cannotReachGithubCheckYourInternet);

      final missingAsset = await runCheck(
        (_) async => const DesktopHttpResponse(statusCode: 200, body: '{}'),
        parse: const UpdateReleaseParse(
          outcome: 'no_apk',
          available: false,
          changelog: '',
        ),
      );
      expect(missingAsset?.isError, isTrue);
      expect(
        missingAsset?.message(strings),
        strings.aNewerReleaseHasNoDownloadableWindows,
      );
    });

    test('busy guard blocks install and surfaces localized notice', () async {
      final bridge = _TestBridge()
        ..nextParse = const UpdateReleaseParse(
          outcome: 'available',
          available: true,
          latestVersion: '2.1.5.1',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.5.1/hok-ace-patch-windows-x64.exe',
          bytes: 11,
          changelog: '',
        );
      final host = _TestHost();
      var busy = true;
      final controller = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => busy,
        fetchRelease: (_) async =>
            const DesktopHttpResponse(statusCode: 200, body: '{}'),
      );
      addTearDown(controller.dispose);

      await controller.checkForUpdates();
      await controller.downloadAndInstallUpdate();

      expect(
        controller.linkError,
        const AceStrings(AceLocale.en).finishPatchingOrRecoveryBefore,
      );
      controller.syncLocale(AceLocale.id);
      expect(
        controller.linkError,
        const AceStrings(AceLocale.id).finishPatchingOrRecoveryBefore,
      );
      expect(host.openedUrls, isEmpty);
      expect(host.closedWindow, isFalse);
      busy = false;
    });

    test('primary single-file self-replacement verifies sha256, launches copied helper, and closes window', () async {
      final tempRoot = await Directory.systemTemp.createTemp(
        'hokace-update-test-',
      );
      addTearDown(() async {
        if (tempRoot.existsSync()) {
          await tempRoot.delete(recursive: true);
        }
      });
      final targetDir = Directory('${tempRoot.path}${Platform.pathSeparator}bin')
        ..createSync();
      final updatesDir = Directory(
        '${tempRoot.path}${Platform.pathSeparator}updates',
      );
      final targetBootstrap = File(
        '${targetDir.path}${Platform.pathSeparator}hok-ace-patch-windows-x64.exe',
      )..writeAsStringSync('old-bootstrap');

      final expectedSha =
          'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';
      final bridge = _TestBridge()
        ..nextSha256 = expectedSha
        ..nextParse = UpdateReleaseParse(
          outcome: 'available',
          available: true,
          latestVersion: '2.1.5.1',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.5.1/hok-ace-patch-windows-x64.exe',
          bytes: 11,
          sha256: expectedSha,
          changelog: '• Self update',
        );
      final host = _TestHost()..preventClose = true;

      String? launchedHelper;
      List<String>? launchedArgs;
      final observedMessages = <String>[];

      final controller = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        updatesDirOverride: updatesDir,
        readEnv: (key) =>
            key == desktopBootstrapExeEnv ? targetBootstrap.path : null,
        fetchRelease: (_) async =>
            const DesktopHttpResponse(statusCode: 200, body: '{}'),
        downloadFile: (uri, destination, expectedBytes, onProgress) async {
          onProgress(5, 11);
          await destination.writeAsString('new-release');
          onProgress(11, 11);
          return 11;
        },
        launchHelper: (helperPath, args) async {
          launchedHelper = helperPath;
          launchedArgs = args;
        },
      );
      controller.addListener(() {
        if (controller.progressMessage != null) {
          observedMessages.add(controller.progressMessage!);
        }
      });
      addTearDown(controller.dispose);

      await controller.checkForUpdates();
      await controller.downloadAndInstallUpdate();

      expect(launchedHelper, isNotNull);
      expect(File(launchedHelper!).existsSync(), isTrue);
      expect(File(launchedHelper!).parent.path, updatesDir.path);
      expect(launchedArgs, isNotNull);
      expect(launchedArgs!.length, 3);
      expect(launchedArgs![0], desktopApplyUpdateFlag);
      expect(File(launchedArgs![1]).parent.path, targetDir.path);
      expect(File(launchedArgs![1]).readAsStringSync(), 'new-release');
      expect(launchedArgs![2], targetBootstrap.path);
      expect(host.preventClose, isFalse);
      expect(host.closedWindow, isTrue);
      expect(
        observedMessages.any((m) => m.contains('45%') || m.contains('100%')),
        isTrue,
      );
    });

    test('digest mismatch deletes downloaded temp file and surfaces localized error', () async {
      final tempRoot = await Directory.systemTemp.createTemp(
        'hokace-update-digest-',
      );
      addTearDown(() async {
        if (tempRoot.existsSync()) {
          await tempRoot.delete(recursive: true);
        }
      });
      final updatesDir = Directory(
        '${tempRoot.path}${Platform.pathSeparator}updates',
      );
      final targetBootstrap = File(
        '${tempRoot.path}${Platform.pathSeparator}hok-ace-patch-windows-x64.exe',
      )..writeAsStringSync('old-bootstrap');

      final bridge = _TestBridge()
        ..nextSha256 =
            'cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc'
        ..nextParse = const UpdateReleaseParse(
          outcome: 'available',
          available: true,
          latestVersion: '2.1.5.1',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.5.1/hok-ace-patch-windows-x64.exe',
          bytes: 11,
          sha256:
              'dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd',
          changelog: '',
        );
      final host = _TestHost();
      File? downloadedFile;
      var helperLaunched = false;

      final controller = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        updatesDirOverride: updatesDir,
        readEnv: (key) =>
            key == desktopBootstrapExeEnv ? targetBootstrap.path : null,
        fetchRelease: (_) async =>
            const DesktopHttpResponse(statusCode: 200, body: '{}'),
        downloadFile: (uri, destination, expectedBytes, onProgress) async {
          downloadedFile = destination;
          await destination.writeAsString('corrupt-exe');
          return 11;
        },
        launchHelper: (_, _) async {
          helperLaunched = true;
        },
      );
      addTearDown(controller.dispose);

      await controller.checkForUpdates();
      await controller.downloadAndInstallUpdate();

      expect(downloadedFile, isNotNull);
      expect(downloadedFile!.existsSync(), isFalse);
      expect(helperLaunched, isFalse);
      expect(host.closedWindow, isFalse);
      expect(controller.updateInfo?.isError, isTrue);
      expect(
        controller.updateInfo?.message(const AceStrings(AceLocale.en)),
        const AceStrings(AceLocale.en).windowsUpdateVerifyFailed,
      );
    });

    test('falls back to opening verified download URL when HOKACE_BOOTSTRAP_EXE is absent', () async {
      final downloadUrl =
          'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.5.1/hok-ace-patch-windows-x64.exe';
      final bridge = _TestBridge()
        ..nextParse = UpdateReleaseParse(
          outcome: 'available',
          available: true,
          latestVersion: '2.1.5.1',
          downloadUrl: downloadUrl,
          bytes: 11,
          changelog: '',
        );
      final host = _TestHost();
      final controller = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        readEnv: (_) => null,
        fetchRelease: (_) async =>
            const DesktopHttpResponse(statusCode: 200, body: '{}'),
      );
      addTearDown(controller.dispose);

      await controller.checkForUpdates();
      await controller.downloadAndInstallUpdate();

      expect(host.openedUrls, <String>[downloadUrl]);
      expect(host.closedWindow, isFalse);
    });

    test('silent check stays quiet on non-available outcomes and promotes on manual check', () async {
      final bridge = _TestBridge();
      final host = _TestHost();
      final strings = const AceStrings(AceLocale.en);

      Future<DesktopUpdateController> runSilent(
        DesktopReleaseFetcher fetcher, {
        UpdateReleaseParse? parse,
      }) async {
        if (parse != null) {
          bridge.nextParse = parse;
        }
        final controller = DesktopUpdateController(
          bridge: bridge,
          host: host,
          appVersion: '2.1.4.2',
          isWorkBusy: () => false,
          fetchRelease: fetcher,
        );
        addTearDown(controller.dispose);
        await controller.checkForUpdates(silent: true);
        return controller;
      }

      for (final controller in [
        await runSilent(
          (_) async => const DesktopHttpResponse(statusCode: 200, body: '{}'),
          parse: const UpdateReleaseParse(
            outcome: 'up_to_date',
            available: false,
            changelog: '',
          ),
        ),
        await runSilent(
          (_) async => const DesktopHttpResponse(statusCode: 200, body: '{}'),
          parse: const UpdateReleaseParse(
            outcome: 'newer_installed',
            available: false,
            changelog: '',
          ),
        ),
        await runSilent(
          (_) async => const DesktopHttpResponse(statusCode: 200, body: '{}'),
          parse: const UpdateReleaseParse(
            outcome: 'no_apk',
            available: false,
            changelog: '',
          ),
        ),
        await runSilent(
          (_) async => const DesktopHttpResponse(statusCode: 403, body: ''),
        ),
        await runSilent(
          (_) async => const DesktopHttpResponse(statusCode: 404, body: ''),
        ),
        await runSilent(
          (_) => Future<DesktopHttpResponse>.error(
            const SocketException('offline'),
          ),
        ),
        await runSilent(
          (_) => Future<DesktopHttpResponse>.error(TimeoutException('slow')),
        ),
      ]) {
        expect(controller.updateInfo, isNull);
        expect(controller.hasVisibleCard, isFalse);
        expect(controller.checking, isFalse);
      }

      // Calling manual check while a silent check is in flight promotes it.
      final completer = Completer<DesktopHttpResponse>();
      var fetchCount = 0;
      bridge.nextParse = const UpdateReleaseParse(
        outcome: 'up_to_date',
        available: false,
        changelog: '',
      );
      final promoted = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        fetchRelease: (_) {
          fetchCount += 1;
          return completer.future;
        },
      );
      addTearDown(promoted.dispose);

      final silentFuture = promoted.checkForUpdates(silent: true);
      expect(promoted.busy, isTrue);
      expect(promoted.checking, isFalse);
      expect(promoted.hasVisibleCard, isFalse);

      await promoted.checkForUpdates();
      expect(fetchCount, 1);
      expect(promoted.checking, isTrue);
      expect(promoted.hasVisibleCard, isTrue);

      completer.complete(const DesktopHttpResponse(statusCode: 200, body: '{}'));
      await silentFuture;
      expect(promoted.updateInfo?.message(strings), strings.youHaveTheLatestPatcherVersion);
      expect(promoted.hasVisibleCard, isTrue);

      // Silent check skips re-fetching once an update is already available.
      var availableFetches = 0;
      bridge.nextParse = const UpdateReleaseParse(
        outcome: 'available',
        available: true,
        latestVersion: '2.1.5.1',
        downloadUrl:
            'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.5.1/hok-ace-patch-windows-x64.exe',
        bytes: 11,
        changelog: '• Auto check',
      );
      final availableController = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        fetchRelease: (_) async {
          availableFetches += 1;
          return const DesktopHttpResponse(statusCode: 200, body: '{}');
        },
      );
      addTearDown(availableController.dispose);
      await availableController.checkForUpdates(silent: true);
      expect(availableFetches, 1);
      expect(availableController.updateAvailable, isTrue);
      await availableController.checkForUpdates(silent: true);
      expect(availableFetches, 1);
    });
  });

  group('Desktop masthead overflow menu and update card widgets', () {
    testWidgets('shows overflow menu, gold badge, update card, and Discord/GitHub actions on PC and USB', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      addTearDown(() {
        debugDefaultTargetPlatformOverride = null;
      });
      tester.view.physicalSize = const Size(1280, 900);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final bridge = _TestBridge()
        ..nextParse = const UpdateReleaseParse(
          outcome: 'available',
          available: true,
          latestVersion: '2.1.5.1',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.5.1/hok-ace-patch-windows-x64.exe',
          bytes: 11,
          changelog: '• Added Windows in-app updates',
        );
      final host = _TestHost();
      final updateController = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        readEnv: (_) => null,
        fetchRelease: (_) async =>
            const DesktopHttpResponse(statusCode: 200, body: '{}'),
      );
      addTearDown(updateController.dispose);

      await tester.pumpWidget(
        HokAceApp(
          bridge: bridge,
          host: host,
          settings: _MemorySettings(target: AppTarget.pc),
          environment: const AppEnvironment(
            appVersion: '2.1.4.2',
            defaultWorkDir: r'C:\tmp\work',
            resourcesDir: r'C:\tmp\resources',
            supplementDir: r'C:\tmp\supplement',
          ),
          desktopUpdateController: updateController,
          autoCheckUpdates: false,
          initialTarget: AppTarget.pc,
        ),
      );
      await tester.pumpAndSettle();

      final menuFinder = find.byKey(
        const ValueKey<String>('desktop-overflow-menu-button'),
      );
      expect(menuFinder, findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('desktop-overflow-menu-badge')),
        findsNothing,
      );

      // Open overflow menu and check for updates.
      await tester.tap(menuFinder);
      await tester.pumpAndSettle();
      expect(find.text('Check for updates'), findsOneWidget);
      expect(find.text('Report to Discord'), findsOneWidget);
      expect(find.text('GitHub source'), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey<String>('desktop-check-updates-button')),
      );
      await tester.pumpAndSettle();

      // Gold badge, update card, changelog, and Download button appear.
      expect(
        find.byKey(const ValueKey<String>('desktop-overflow-menu-badge')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey<String>('desktop-update-card')),
        findsOneWidget,
      );
      expect(find.text('Patcher updates'), findsOneWidget);
      expect(find.text('Available version: 2.1.5.1'), findsOneWidget);
      expect(find.text("What's new"), findsOneWidget);
      expect(find.text('• Added Windows in-app updates'), findsOneWidget);

      // Tooltip and warning color when update is available.
      final popup = tester.widget<PopupMenuButton<dynamic>>(menuFinder);
      expect(
        popup.tooltip,
        const AceStrings(AceLocale.en).overflowMenuUpdateAvailable,
      );
      await tester.tap(menuFinder);
      await tester.pumpAndSettle();
      final updateMenuText = tester.widget<Text>(
        find.descendant(
          of: find.byKey(
            const ValueKey<String>('desktop-check-updates-button'),
          ),
          matching: find.byType(Text),
        ),
      );
      expect(updateMenuText.data, 'Update available');
      expect(updateMenuText.style?.color, AceColors.warning);

      // Report to Discord failure surfaces a dismissible localized banner.
      host.openUrlResult = false;
      await tester.tap(
        find.byKey(const ValueKey<String>('desktop-report-discord-button')),
      );
      await tester.pumpAndSettle();

      expect(host.openedUrls, <String>[desktopDiscordSupportUrl]);
      expect(
        find.byKey(const ValueKey<String>('desktop-link-error-banner')),
        findsOneWidget,
      );
      expect(
        find.text(const AceStrings(AceLocale.en).helpLinkUnavailable),
        findsOneWidget,
      );

      // Dismiss the error banner.
      await tester.tap(
        find.byKey(const ValueKey<String>('desktop-link-error-dismiss')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('desktop-link-error-banner')),
        findsNothing,
      );

      // Open GitHub source succeeds.
      host.openUrlResult = true;
      await tester.tap(menuFinder);
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey<String>('desktop-github-source-button')),
      );
      await tester.pumpAndSettle();
      expect(host.openedUrls.last, desktopGitHubSourceUrl);

      // Switch to Android USB target and verify overflow menu & update card stay visible.
      await tester.tap(
        find.text(const AceStrings(AceLocale.en).targetAndroidShort),
      );
      await tester.pumpAndSettle();
      expect(menuFinder, findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('desktop-update-card')),
        findsOneWidget,
      );
    });

    testWidgets('uses Indonesian localization in overflow menu and update card', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      addTearDown(() {
        debugDefaultTargetPlatformOverride = null;
      });
      tester.view.physicalSize = const Size(1280, 900);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final bridge = _TestBridge()
        ..nextParse = const UpdateReleaseParse(
          outcome: 'up_to_date',
          available: false,
          changelog: '',
        );
      final host = _TestHost();
      final updateController = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        initialLocale: AceLocale.id,
        fetchRelease: (_) async =>
            const DesktopHttpResponse(statusCode: 200, body: '{}'),
      );
      addTearDown(updateController.dispose);

      await tester.pumpWidget(
        HokAceApp(
          bridge: bridge,
          host: host,
          settings: _MemorySettings(
            target: AppTarget.pc,
            language: AceLocale.id,
          ),
          environment: const AppEnvironment(
            appVersion: '2.1.4.2',
            defaultWorkDir: r'C:\tmp\work',
            resourcesDir: r'C:\tmp\resources',
            supplementDir: r'C:\tmp\supplement',
          ),
          desktopUpdateController: updateController,
          autoCheckUpdates: false,
          initialLocale: AceLocale.id,
          initialTarget: AppTarget.pc,
        ),
      );
      await tester.pumpAndSettle();

      final idStrings = const AceStrings(AceLocale.id);
      await tester.tap(
        find.byKey(const ValueKey<String>('desktop-overflow-menu-button')),
      );
      await tester.pumpAndSettle();
      expect(find.text(idStrings.checkForUpdates), findsOneWidget);
      expect(find.text(idStrings.reportToDiscord), findsOneWidget);
      expect(find.text(idStrings.githubSource), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey<String>('desktop-check-updates-button')),
      );
      await tester.pumpAndSettle();
      expect(find.text(idStrings.patcherUpdates), findsOneWidget);
      expect(find.text(idStrings.youHaveTheLatestPatcherVersion), findsOneWidget);
    });

    testWidgets('automatically checks on Windows startup and shows prompt only when available', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      addTearDown(() {
        debugDefaultTargetPlatformOverride = null;
      });
      tester.view.physicalSize = const Size(1280, 900);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final bridge = _TestBridge()
        ..nextParse = const UpdateReleaseParse(
          outcome: 'available',
          available: true,
          latestVersion: '2.1.6.0',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.1.6.0/hok-ace-patch-windows-x64.exe',
          bytes: 11,
          changelog: '• Startup prompt',
        );
      final host = _TestHost();
      final updateController = DesktopUpdateController(
        bridge: bridge,
        host: host,
        appVersion: '2.1.4.2',
        isWorkBusy: () => false,
        readEnv: (_) => null,
        fetchRelease: (_) async =>
            const DesktopHttpResponse(statusCode: 200, body: '{}'),
      );
      addTearDown(updateController.dispose);

      await tester.pumpWidget(
        HokAceApp(
          bridge: bridge,
          host: host,
          settings: _MemorySettings(target: AppTarget.pc),
          environment: const AppEnvironment(
            appVersion: '2.1.4.2',
            defaultWorkDir: r'C:\tmp\work',
            resourcesDir: r'C:\tmp\resources',
            supplementDir: r'C:\tmp\supplement',
          ),
          desktopUpdateController: updateController,
          initialTarget: AppTarget.pc,
        ),
      );
      await tester.pumpAndSettle();

      expect(
        find.byKey(const ValueKey<String>('desktop-update-card')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey<String>('desktop-overflow-menu-badge')),
        findsOneWidget,
      );
      expect(find.text('Available version: 2.1.6.0'), findsOneWidget);
      expect(find.text('• Startup prompt'), findsOneWidget);
      expect(
        find.byKey(const ValueKey<String>('desktop-download-update-button')),
        findsOneWidget,
      );
    });
  });
}
