import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import 'package:hokace_patcher/src/app/hok_ace_app.dart';
import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';
import 'package:hokace_patcher/src/ui/shared/ace_surface_card.dart';

class FakeBridgeClient implements BridgeClient {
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
  Future<String?> pollUsbStatus({
    required String workDir,
    required String resourcesDir,
    String? adbPathOverride,
  }) async =>
      'missing';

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
  Future<Map<String, int>> resultCounts(String summaryJson) async => const {};
}

class _FakeHostPlatform implements HostPlatform {
  @override
  Future<int?> freeSpaceBytes(String path) async => 20 * 1024 * 1024 * 1024;

  @override
  Future<String?> pickDirectory({
    required String title,
    required String initialDir,
  }) async =>
      null;

  @override
  Future<String?> saveFile({
    required String title,
    required String initialFile,
    required String defaultExt,
  }) async =>
      null;

  @override
  void setOnCloseRequested(VoidCallback? callback) {}

  @override
  Future<void> setPreventClose(bool prevent) async {}

  @override
  Future<void> closeWindow() async {}
}

class _FakeSettingsStore implements AppSettingsStore {
  @override
  Future<AppSettingsSnapshot> load() async => const AppSettingsSnapshot(
    target: AppTarget.phone,
    language: AceLocale.en,
  );

  @override
  Future<void> save({
    AppTarget? target,
    AceLocale? language,
    String? workDir,
    String? pcGame,
  }) async {}
}

Widget _buildTestApp() {
  return HokAceApp(
    bridge: FakeBridgeClient(),
    host: _FakeHostPlatform(),
    settings: _FakeSettingsStore(),
    initialTarget: AppTarget.phone,
  );
}

void main() {
  testWidgets('renders bridge status and switches locale live', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      await tester.pumpWidget(_buildTestApp());
      await tester.pumpAndSettle();

      expect(find.text('COMMUNITY PATCHER  /  HOK ACE'), findsOneWidget);
      expect(find.text('Ready when you are'), findsOneWidget);
      expect(find.text('Patcher version: 0.1.0'), findsNWidgets(2));

      await tester.tap(find.text('Bahasa Indonesia'));
      await tester.pumpAndSettle();

      expect(find.text('PATCHER KOMUNITAS  /  HOK ACE'), findsOneWidget);
      expect(find.text('Siap dimulai'), findsOneWidget);
      expect(find.text('Versi patcher: 0.1.0'), findsNWidgets(2));
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('adapts layout cleanly for narrow width and large text scale', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(textScaler: TextScaler.linear(1.5)),
          child: _buildTestApp(),
        ),
      );
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      final enTop = tester.getTopLeft(find.text('English')).dy;
      final idTop = tester.getTopLeft(find.text('Bahasa Indonesia')).dy;
      expect(idTop, greaterThan(enTop));
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('lays out status and setup cards side by side on wide view', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      tester.view.physicalSize = const Size(960, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(_buildTestApp());
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      final statusLeft =
          tester.getTopLeft(find.text('02  /  READY TO PLAY')).dx;
      final languageLeft = tester.getTopLeft(find.text('Language')).dx;
      expect(languageLeft, greaterThan(statusLeft));

      final cards = find.byType(AceSurfaceCard);
      expect(cards, findsNWidgets(2));
      final statusCard = tester.getRect(cards.at(0));
      final languageCard = tester.getRect(cards.at(1));
      expect(statusCard.left, closeTo(16, 0.1));
      expect(languageCard.right, closeTo(960 - 16, 0.1));
      expect(statusCard.top, closeTo(languageCard.top, 0.1));
      expect(statusCard.height, closeTo(languageCard.height, 0.1));
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('exposes screen-reader semantics and T13 generated keys', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      final handle = tester.ensureSemantics();

      await tester.pumpWidget(_buildTestApp());
      await tester.pumpAndSettle();

      expect(find.bySemanticsLabel('Ready when you are'), findsOneWidget);
      expect(find.bySemanticsLabel('Try again'), findsOneWidget);
      handle.dispose();

      const en = AceStrings(AceLocale.en);
      const id = AceStrings(AceLocale.id);
      expect(en.s01YourTranslation, equals('01  /  YOUR TRANSLATION'));
      expect(id.s01YourTranslation, equals('01  /  BAHASA PILIHAN'));
      expect(en.continueAction, equals('Continue'));
      expect(id.continueAction, equals('Lanjutkan'));
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
