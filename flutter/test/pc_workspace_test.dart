import 'dart:async';
import 'dart:convert';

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
import 'package:hokace_patcher/src/support/desktop_log.dart';
import 'package:hokace_patcher/src/support/patcher_log.dart';
import 'package:hokace_patcher/src/ui/shared/ace_widgets.dart';
import 'package:hokace_patcher/src/ui/shared/ace_surface_card.dart';

class _MockPcBridge implements BridgeClient {
  List<String> discoveredGames = const [r'D:\Games\WXQ'];
  List<String> runningProcesses = const [];
  bool pendingRecovery = false;
  BridgeError? resolveError;
  String resolvedPath = r'D:\Picked\WXQ';
  String installedState = 'not_installed';
  String? installedLanguage;
  String? installedVersion;
  bool foreignBase = false;
  bool foreignBackupAvailable = false;
  bool installForeignBase = false;
  bool installRestoredFromForeignBackup = false;
  bool installAlreadyCurrent = false;
  bool restoreForeignBase = false;
  bool launchGameLauncherResult = true;
  final List<String> launchedGameDirs = [];
  List<String> foreignPackages = const [];
  int foreignPackagesBytes = 0;
  List<String> missingPackages = const [];
  List<String> deletedPackages = const [];
  String? launcherExePath;
  bool installRedownloadWaiting = false;
  Completer<void>? holdJobCompleter;
  final List<PcJobRequest> recordedJobs = [];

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
    if (request.action == PcAction.install && installRedownloadWaiting) {
      installedState = 'redownload_waiting';
      installedLanguage = null;
      installedVersion = null;
      foreignBase = false;
      foreignBackupAvailable = false;
      pendingRecovery = false;
      yield JobEvent.completed(
        reportJson: jsonEncode({
          'action': 'install',
          'state': 'redownload_waiting',
          'deleted_packages': deletedPackages,
          'missing_packages': missingPackages,
          'foreign_packages': foreignPackages,
          'launcher_exe_path': launcherExePath,
        }),
      );
    } else if (request.action == PcAction.install) {
      installedState = 'installed';
      installedLanguage = request.language == BridgeLanguage.id ? 'id' : 'en';
      installedVersion = request.version;
      foreignBase = installForeignBase;
      foreignBackupAvailable = false;
      pendingRecovery = false;
      yield JobEvent.completed(
        reportJson: jsonEncode({
          'action': 'install',
          'state': installedState,
          'language': installedLanguage,
          'foreign_base': installForeignBase,
          'restored_from_foreign_backup': installRestoredFromForeignBackup,
          'already_current': installAlreadyCurrent,
          'counts': {'translated': 10},
        }),
      );
    } else if (request.action == PcAction.restore) {
      foreignBase = false;
      foreignBackupAvailable = false;
      installedState = 'not_installed';
      installedLanguage = null;
      installedVersion = null;
      pendingRecovery = false;
      yield JobEvent.completed(
        reportJson: jsonEncode({
          'action': 'restore',
          'state': installedState,
          'language': null,
          'foreign_base': restoreForeignBase,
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
          'foreign_base': foreignBase,
          'foreign_backup_available': foreignBackupAvailable,
          'foreign_packages': foreignPackages,
          'foreign_packages_bytes': foreignPackagesBytes,
          'missing_packages': missingPackages,
          'deleted_packages': deletedPackages,
          'launcher_exe_path': launcherExePath,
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
  Future<bool> launchGameLauncher(String gameDir) async {
    launchedGameDirs.add(gameDir);
    return launchGameLauncherResult;
  }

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

class _MockHost implements HostPlatform {
  String? nextPickedDir;
  int? freeBytes = 20 * 1024 * 1024 * 1024;
  bool preventClose = false;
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
  Future<void> closeWindow() async {}
}

class _MemorySettings implements AppSettingsStore {
  AppSettingsSnapshot snapshot = const AppSettingsSnapshot(
    target: AppTarget.pc,
    language: AceLocale.en,
    workDir: r'D:\Work\HOK ACE Patcher Data',
  );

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

Widget _buildPcApp({
  required _MockPcBridge bridge,
  required _MockHost host,
  required _MemorySettings settings,
  String relay = 'https://relay.test/',
}) {
  return HokAceApp(
    desktopLog: DesktopLog(
      stateDir: r'\\?\none', // Nothing is written by these tests.
      appVersion: '2.1.4.1',
      relay: LogRelay(address: relay),
    ),
    bridge: bridge,
    host: host,
    settings: settings,
    environment: const AppEnvironment(
      defaultWorkDir: r'D:\Work\HOK ACE Patcher Data',
      resourcesDir: r'D:\Repo\resources',
      supplementDir: r'D:\Repo\resources\catalog_supplement',
      appVersion: '2.1.4.1',
    ),
    initialTarget: AppTarget.pc,
  );
}

void main() {
  testWidgets(
    'PC foreign without backup shows package/size warning, redownload dialog, launcher fallback, persistent card, and Downloads finished flow',
    (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      const en = AceStrings(AceLocale.en);
      try {
        tester.view.physicalSize = const Size(1040, 800);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);

        final bridge = _MockPcBridge()
          ..installedState = 'foreign'
          ..foreignBackupAvailable = false
          ..foreignPackages = const ['0', '10']
          ..foreignPackagesBytes = 2 * 1024 * 1024 * 1024
          ..deletedPackages = const ['0', '10']
          ..missingPackages = const ['0', '10']
          ..installRedownloadWaiting = true;
        final host = _MockHost();
        final settings = _MemorySettings();

        await tester.pumpWidget(
          _buildPcApp(bridge: bridge, host: host, settings: settings),
        );
        await tester.pumpAndSettle();

        // 1. Check reports foreign without backup + package list & size.
        await tester.tap(find.text(en.pcCheck));
        await tester.pumpAndSettle();

        final expectedForeignWarning = en.pcForeignWarningRedownload(
          packages: '0, 10',
          size: '2.0 GB',
        );
        final warningBanner = tester.widget<AceNoticeBanner>(
          find.byType(AceNoticeBanner),
        );
        expect(warningBanner.tone, AceTone.warning);
        expect(warningBanner.text, expectedForeignWarning);
        final installBtn = tester.widget<FilledButton>(
          find.widgetWithText(FilledButton, en.pcInstall),
        );
        expect(installBtn.onPressed, isNotNull);

        // 2. Install deletes conflicting packages and opens the redownload dialog.
        await tester.tap(find.widgetWithText(FilledButton, en.pcInstall));
        await tester.pumpAndSettle();

        final expectedWaitingBody = en.pcRedownloadWaitingBody(
          packages: '0, 10',
        );
        expect(find.byType(AlertDialog), findsOneWidget);
        expect(
          find.descendant(
            of: find.byType(AlertDialog),
            matching: find.text(en.pcRedownloadWaitingHeading),
          ),
          findsOneWidget,
        );
        expect(
          find.descendant(
            of: find.byType(AlertDialog),
            matching: find.text(expectedWaitingBody),
          ),
          findsOneWidget,
        );

        // 3. Open game launcher succeeds -> calls bridge without missing note.
        bridge.launchGameLauncherResult = true;
        await tester.tap(
          find.descendant(
            of: find.byType(AlertDialog),
            matching: find.text(en.pcRedownloadOpenLauncher),
          ),
        );
        await tester.pumpAndSettle();
        expect(bridge.launchedGameDirs, [r'D:\Games\WXQ']);
        expect(find.text(en.pcRedownloadLauncherMissing), findsNothing);

        // 4. Open game launcher returns false -> shows manual fallback note in dialog.
        bridge.launchGameLauncherResult = false;
        await tester.tap(
          find.descendant(
            of: find.byType(AlertDialog),
            matching: find.text(en.pcRedownloadOpenLauncher),
          ),
        );
        await tester.pumpAndSettle();
        expect(bridge.launchedGameDirs, [r'D:\Games\WXQ', r'D:\Games\WXQ']);
        expect(
          find.descendant(
            of: find.byType(AlertDialog),
            matching: find.text(en.pcRedownloadLauncherMissing),
          ),
          findsOneWidget,
        );

        // 5. Dismissing dialog leaves persistent redownload_waiting status card + buttons.
        Navigator.of(tester.element(find.byType(AlertDialog))).pop();
        await tester.pumpAndSettle();
        expect(find.byType(AlertDialog), findsNothing);
        expect(find.text(en.pcRedownloadWaitingHeading), findsOneWidget);
        expect(find.text(expectedWaitingBody), findsOneWidget);
        expect(find.text(en.pcRedownloadLauncherMissing), findsOneWidget);
        expect(
          find.widgetWithText(FilledButton, en.pcRedownloadDownloadsFinished),
          findsOneWidget,
        );
        expect(
          find.widgetWithText(OutlinedButton, en.pcRedownloadOpenLauncher),
          findsOneWidget,
        );
        expect(
          find.widgetWithText(OutlinedButton, en.pcCheck),
          findsOneWidget,
        );

        // 6a. Tapping Downloads finished while packages are still missing re-opens dialog.
        await tester.tap(
          find.widgetWithText(FilledButton, en.pcRedownloadDownloadsFinished),
        );
        await tester.pumpAndSettle();
        expect(find.byType(AlertDialog), findsOneWidget);

        // 6b. Once originals are downloaded, Downloads finished completes install cleanly.
        bridge.installRedownloadWaiting = false;
        await tester.tap(
          find.descendant(
            of: find.byType(AlertDialog),
            matching: find.text(en.pcRedownloadDownloadsFinished),
          ),
        );
        await tester.pumpAndSettle();
        expect(find.byType(AlertDialog), findsNothing);
        expect(find.text(en.translationAdded), findsOneWidget);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    },
  );
  testWidgets(
    'PC foreign state enables Install and shows backup or overpatch warning banner without repair advice',
    (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      const en = AceStrings(AceLocale.en);
      try {
        tester.view.physicalSize = const Size(1040, 800);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);

        final bridge = _MockPcBridge()
          ..installedState = 'foreign'
          ..foreignBackupAvailable = true;
        final host = _MockHost();
        final settings = _MemorySettings();

        await tester.pumpWidget(
          _buildPcApp(bridge: bridge, host: host, settings: settings),
        );
        await tester.pumpAndSettle();

        await tester.tap(find.text(en.pcCheck));
        await tester.pumpAndSettle();

        final backupBanner = tester.widget<AceNoticeBanner>(
          find.byType(AceNoticeBanner),
        );
        expect(backupBanner.tone, AceTone.warning);
        expect(backupBanner.text, en.pcForeignWarningBackup);
        expect(find.text(en.pcRepairAdvice), findsNothing);
        final installButton = tester.widget<FilledButton>(
          find.widgetWithText(FilledButton, en.pcInstall),
        );
        expect(installButton.onPressed, isNotNull);

        // Without backup available -> overpatch warning banner, still enabled.
        bridge.foreignBackupAvailable = false;
        await tester.tap(find.text(en.pcCheck));
        await tester.pumpAndSettle();

        final overpatchBanner = tester.widget<AceNoticeBanner>(
          find.byType(AceNoticeBanner),
        );
        expect(overpatchBanner.tone, AceTone.warning);
        expect(overpatchBanner.text, en.pcForeignWarningOverpatch);
        expect(find.text(en.pcRepairAdvice), findsNothing);
        final installButton2 = tester.widget<FilledButton>(
          find.widgetWithText(FilledButton, en.pcInstall),
        );
        expect(installButton2.onPressed, isNotNull);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    },
  );

  testWidgets(
    'PC foreign-base install, already-current, backup restore, installed check, and remove show expected banners',
    (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      const en = AceStrings(AceLocale.en);
      try {
        tester.view.physicalSize = const Size(1040, 800);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);

        final bridge = _MockPcBridge()
          ..installedState = 'foreign'
          ..foreignBackupAvailable = false
          ..installForeignBase = true;
        final host = _MockHost();
        final settings = _MemorySettings();

        await tester.pumpWidget(
          _buildPcApp(bridge: bridge, host: host, settings: settings),
        );
        await tester.pumpAndSettle();

        // 1. Completed install with foreign_base: true
        await tester.tap(find.widgetWithText(FilledButton, en.pcInstall));
        await tester.pumpAndSettle();
        var banner = tester.widget<AceNoticeBanner>(
          find.byType(AceNoticeBanner),
        );
        expect(banner.tone, AceTone.warning);
        expect(banner.text, en.pcForeignInstalledNote);

        // 2. Completed install with foreign_base: true and already_current: true
        bridge.installAlreadyCurrent = true;
        await tester.tap(find.widgetWithText(FilledButton, en.pcReapply));
        await tester.pumpAndSettle();
        banner = tester.widget<AceNoticeBanner>(find.byType(AceNoticeBanner));
        expect(banner.tone, AceTone.warning);
        expect(
          banner.text,
          '${en.pcForeignAlreadyCurrent}\n${en.pcForeignInstalledNote}',
        );

        // 3. Completed install with restored_from_foreign_backup: true
        bridge
          ..installForeignBase = false
          ..installAlreadyCurrent = false
          ..installRestoredFromForeignBackup = true;
        await tester.tap(find.widgetWithText(FilledButton, en.pcReapply));
        await tester.pumpAndSettle();
        banner = tester.widget<AceNoticeBanner>(find.byType(AceNoticeBanner));
        expect(banner.tone, AceTone.warning);
        expect(banner.text, en.pcForeignRestoredBackupNote);

        // 4. Standalone Check with state == 'installed' and foreign_base: true
        bridge
          ..installedState = 'installed'
          ..installedLanguage = 'en'
          ..foreignBase = true;
        await tester.tap(find.text(en.pcCheck));
        await tester.pumpAndSettle();
        banner = tester.widget<AceNoticeBanner>(find.byType(AceNoticeBanner));
        expect(banner.tone, AceTone.warning);
        expect(banner.text, en.pcForeignInstalledNote);

        // 5. Completed restore with foreign_base: true
        bridge.restoreForeignBase = true;
        await tester.tap(find.text('Remove translation'));
        await tester.pumpAndSettle();
        await tester.tap(find.widgetWithText(FilledButton, en.removeTranslation));
        await tester.pumpAndSettle();
        banner = tester.widget<AceNoticeBanner>(find.byType(AceNoticeBanner));
        expect(banner.tone, AceTone.warning);
        expect(banner.text, en.pcForeignRemoveNote);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    },
  );
  testWidgets('auto-discovers PC game and runs Check -> Install -> Switch -> Restore',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    try {
    tester.view.physicalSize = const Size(1040, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    final bridge = _MockPcBridge();
    final host = _MockHost();
    final settings = _MemorySettings();

    await tester.pumpWidget(
      _buildPcApp(bridge: bridge, host: host, settings: settings),
    );
    await tester.pumpAndSettle();

    expect(find.text(r'D:\Games\WXQ'), findsOneWidget);
    expect(find.text('Not checked yet'), findsOneWidget);
    expect(find.text('Send log'), findsOneWidget);
    expect(find.text('Remove translation'), findsNothing);

    // Language selector sits side-by-side at 1040px wide
    final enRect = tester.getRect(find.widgetWithText(OutlinedButton, 'English'));
    final idRect = tester.getRect(
      find.widgetWithText(OutlinedButton, 'Bahasa Indonesia'),
    );
    expect(enRect.top, closeTo(idRect.top, 0.5));

    // Check
    await tester.tap(find.text('Check'));
    await tester.pumpAndSettle();
    expect(find.text('Not installed'), findsOneWidget);

    // Install English (triggers install + follow-up status)
    await tester.tap(find.text('Install'));
    await tester.pumpAndSettle();
    final successHeading = tester.widget<Text>(find.text('Translation added'));
    expect(successHeading.style?.color, equals(AceColors.success));
    expect(find.byType(AceStatusPill), findsNothing);
    expect(
      find.widgetWithText(TextButton, 'Remove translation'),
      findsOneWidget,
    );

    // Switch to Indonesian
    await tester.tap(find.text('Bahasa Indonesia'));
    await tester.pumpAndSettle();
    expect(find.text('Ganti bahasa'), findsWidgets);

    await tester.tap(find.widgetWithText(FilledButton, 'Ganti bahasa'));
    await tester.pumpAndSettle();
    expect(find.text('Terjemahan diterapkan'), findsOneWidget);

    // Remove translation opens confirmation dialog (Cancel before Remove)
    await tester.tap(find.text('Hapus terjemahan'));
    await tester.pumpAndSettle();
    expect(find.text('Hapus terjemahan?'), findsOneWidget);
    await tester.tap(find.text('Hapus terjemahan').last);
    await tester.pumpAndSettle();
    expect(find.text('Terjemahan dihapus'), findsOneWidget);
    expect(
      bridge.recordedJobs.map((j) => j.action),
      equals([
        PcAction.status,
        PcAction.install,
        PcAction.status,
        PcAction.install,
        PcAction.status,
        PcAction.restore,
        PcAction.status,
      ]),
    );
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('centers at maxWidth 1200 and keeps cards equal height',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    try {
      const width = 1400.0;
      const maxWidth = 1200.0;
      const expectedLeft = (width - maxWidth) / 2;
      const expectedRight = width - expectedLeft;
      tester.view.physicalSize = const Size(width, 800);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      final bridge = _MockPcBridge();
      await tester.pumpWidget(
        _buildPcApp(
          bridge: bridge,
          host: _MockHost(),
          settings: _MemorySettings(),
        ),
      );
      await tester.pumpAndSettle();

      final cards = find.byType(AceSurfaceCard);
      expect(cards, findsNWidgets(3));
      final status = tester.getRect(cards.at(0));
      final setup = tester.getRect(cards.at(1));
      final activity = tester.getRect(cards.at(2));

      expect(status.left, closeTo(expectedLeft, 0.1));
      expect(status.right, closeTo(setup.left - 16, 0.1));
      expect(setup.right, closeTo(expectedRight, 0.1));
      expect(status.top, closeTo(setup.top, 0.1));
      expect(status.height, closeTo(setup.height, 0.1));
      expect(activity.left, closeTo(expectedLeft, 0.1));
      expect(activity.right, closeTo(expectedRight, 0.1));

      final install = tester.getRect(
        find.widgetWithText(FilledButton, 'Install'),
      );
      expect(status.bottom - install.bottom, closeTo(20, 0.5));
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('shows invalid folder error and process guard refusal',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    try {
    tester.view.physicalSize = const Size(1040, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    final bridge = _MockPcBridge()..discoveredGames = const [];
    final host = _MockHost()..nextPickedDir = r'D:\Empty';
    final settings = _MemorySettings();

    await tester.pumpWidget(
      _buildPcApp(bridge: bridge, host: host, settings: settings),
    );
    await tester.pumpAndSettle();

    expect(find.text('No PC game found on this computer.'), findsOneWidget);

    // Invalid picked folder surfaces localized BridgeError + single Send log button
    bridge.resolveError = const BridgeError(
      code: 'pc_game_folder_invalid',
      keys: ['pc_game_folder_invalid'],
      values: [StringPair(key: 'path', value: r'D:\Empty')],
      detail: 'invalid',
    );
    await tester.tap(find.text('Choose folder'));
    await tester.pumpAndSettle();
    // The reason sits in the status card, under its heading.
    expect(
      find.descendant(
        of: find.ancestor(
          of: find.text('Work stopped'),
          matching: find.byType(AceSurfaceCard),
        ),
        matching: find.textContaining(r'D:\Empty'),
      ),
      findsOneWidget,
    );
    expect(find.text('Send log'), findsOneWidget);
    await tester.ensureVisible(find.text('Send log'));
    await tester.tap(find.text('Send log'));
    await tester.pumpAndSettle();
    expect(
      find.text(const AceStrings(AceLocale.en).sendLogDetailPc),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey<String>('log-dialog-cancel')));
    await tester.pumpAndSettle();

    // A build that does not know the relay offers no button.
    await tester.pumpWidget(
      _buildPcApp(bridge: bridge, host: host, settings: settings, relay: ''),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining(r'D:\Empty'), findsOneWidget);
    expect(find.text('Send log'), findsNothing);

    // Valid picked folder + blocked by running game process
    bridge.resolveError = null;
    host.nextPickedDir = r'D:\Picked\WXQ';
    await tester.tap(find.text('Choose folder'));
    await tester.pumpAndSettle();
    expect(find.text(r'D:\Picked\WXQ'), findsOneWidget);

    bridge.runningProcesses = const ['WXQ.exe'];
    await tester.tap(find.text('Check'));
    await tester.pumpAndSettle();
    final failedHeading = tester.widget<Text>(find.text('Work stopped'));
    expect(failedHeading.style?.color, equals(AceColors.warning));
    expect(find.byType(AceStatusPill), findsNothing);
    expect(find.textContaining('WXQ.exe'), findsWidgets);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('prevents close while busy and surfaces pending recovery on open',
      (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    try {
    tester.view.physicalSize = const Size(1040, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    final bridge = _MockPcBridge()
      ..pendingRecovery = true
      ..holdJobCompleter = Completer<void>();
    final host = _MockHost();
    final settings = _MemorySettings();

    await tester.pumpWidget(
      _buildPcApp(bridge: bridge, host: host, settings: settings),
    );
    await tester.pumpAndSettle();

    expect(find.text('The translation is partly installed'), findsOneWidget);
    expect(find.text('Recover and install'), findsOneWidget);

    await tester.tap(find.text('Recover and install'));
    await tester.pump();
    expect(host.preventClose, isTrue);
    expect(find.text('Installing the translation'), findsOneWidget);
    expect(find.byType(AceStatusPill), findsNothing);

    host.onCloseRequested?.call();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));
    expect(
      find.text('Please wait'),
      findsOneWidget,
    );
    await tester.tap(find.text('OK'));
    await tester.pump();

    bridge.holdJobCompleter!.complete();
    await tester.pumpAndSettle();
    expect(host.preventClose, isFalse);
    expect(find.text('Translation added'), findsOneWidget);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
