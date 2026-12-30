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
import 'package:hokace_patcher/src/ui/shared/ace_choice.dart';
import 'package:hokace_patcher/src/ui/shared/ace_masthead.dart';
import 'package:hokace_patcher/src/ui/shared/ace_dialogs.dart';
import 'package:hokace_patcher/src/ui/shared/ace_feedback.dart';
import 'package:hokace_patcher/src/ui/shared/ace_folder_field.dart';
import 'package:hokace_patcher/src/ui/shared/ace_metric.dart';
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
  Future<SystemStatus?> systemStatus() async => null;

  @override
  Future<bool> openUrl(String url) async => true;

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

class _FailedBridgeClient extends FakeBridgeClient {
  @override
  Future<BridgeStatus> loadStatus() async => const BridgeStatus(
    coreVersion: '0.1.0',
    runningGameProcesses: [],
    discoveredGames: [],
    bridgeReady: false,
    errorDetail: 'bridge detail',
  );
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

      expect(find.text('COMMUNITY PATCHER · V0.1.0'), findsOneWidget);
      expect(find.text('Ready'), findsOneWidget);
      expect(find.text('Try again'), findsNothing);

      await tester.tap(find.text('Bahasa Indonesia'));
      await tester.pumpAndSettle();

      expect(find.text('PATCHER KOMUNITAS · V0.1.0'), findsOneWidget);
      expect(find.text('Siap'), findsOneWidget);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('says the patcher could not start instead of Ready', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      await tester.pumpWidget(
        HokAceApp(
          bridge: _FailedBridgeClient(),
          host: _FakeHostPlatform(),
          settings: _FakeSettingsStore(),
          initialTarget: AppTarget.phone,
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('The patcher could not start'), findsOneWidget);
      expect(find.text('bridge detail'), findsOneWidget);
      expect(find.text('Try again'), findsOneWidget);
      expect(find.text('Ready'), findsNothing);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('keeps the selected language readable while locked', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: aceTheme(),
        home: Scaffold(
          body: AceLanguageSelector(
            locale: AceLocale.en,
            onLocaleChanged: (_) {},
            locked: true,
          ),
        ),
      ),
    );
    final button = tester.widget<OutlinedButton>(
      find.widgetWithText(OutlinedButton, 'English'),
    );
    const disabled = {WidgetState.disabled};
    expect(
      button.style!.backgroundColor!.resolve(disabled),
      AceColors.disabledFill,
    );
    expect(
      button.style!.foregroundColor!.resolve(disabled),
      AceColors.disabledText,
    );
  });

  testWidgets('masthead keeps the target switch and menu at the right edge', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: AceMasthead(
            strings: const AceStrings(AceLocale.en),
            coreVersion: '2.1.4.2',
            showTargetSwitch: true,
            target: AppTarget.pc,
            onTargetChanged: (_) {},
            trailingAction: const SizedBox(key: ValueKey('menu'), width: 48),
          ),
        ),
      ),
    );
    final masthead = tester.getRect(find.byType(AceMasthead));
    final menu = tester.getRect(find.byKey(const ValueKey('menu')));
    expect(menu.right, closeTo(masthead.right, 0.1));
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
      expect(find.byKey(const ValueKey<String>('ace-shell-backdrop')), findsOneWidget);
      expect(find.byKey(const ValueKey<String>('ace-backdrop-watermark')), findsOneWidget);
      expect(find.byKey(const ValueKey<String>('ace-masthead-wordmark')), findsOneWidget);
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
          tester.getTopLeft(find.text('Ready')).dx;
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

  testWidgets('renders shared wordmark and backdrop on Windows without overflow at 320 px 2.0 scale', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    try {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(textScaler: TextScaler.linear(2.0)),
          child: _buildTestApp(),
        ),
      );
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(find.byKey(const ValueKey<String>('ace-shell-backdrop')), findsOneWidget);
      expect(find.byKey(const ValueKey<String>('ace-backdrop-watermark')), findsOneWidget);
      expect(find.byKey(const ValueKey<String>('ace-masthead-wordmark')), findsOneWidget);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets(
    'AceMasthead with target switch does not overflow at 480 px 2.0 scale',
    (tester) async {
      tester.view.physicalSize = const Size(480, 640);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(
        MaterialApp(
          home: MediaQuery(
            data: const MediaQueryData(textScaler: TextScaler.linear(2.0)),
            child: Scaffold(
              body: SingleChildScrollView(
                padding: const EdgeInsets.all(16),
                child: AceMasthead(
                  strings: const AceStrings(AceLocale.en),
                  coreVersion: '1.11.0.1',
                  showTargetSwitch: true,
                  target: AppTarget.pc,
                  onTargetChanged: (_) {},
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(
        find.byKey(const ValueKey<String>('ace-masthead-wordmark')),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'AceMasthead renders combined version subtitle and high-contrast target pill',
    (tester) async {
      final semanticsHandle = tester.ensureSemantics();
      try {
        const strings = AceStrings(AceLocale.en);
        AppTarget? tappedTarget;

        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: Padding(
                padding: const EdgeInsets.all(16),
                child: AceMasthead(
                  strings: strings,
                  coreVersion: '2.1.4.2',
                  showTargetSwitch: true,
                  target: AppTarget.pc,
                  onTargetChanged: (next) => tappedTarget = next,
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();

        final subtitleText = tester.widget<Text>(
          find.text(strings.communityPatcherVersion(version: '2.1.4.2')),
        );
        expect(subtitleText.style?.fontSize, equals(AceType.label.fontSize));
        expect(subtitleText.style?.color, equals(AceColors.accentGold));
        expect(
          find.text('${strings.patcherVersion}: 2.1.4.2'),
          findsNothing,
        );

        final pcTextFinder = find.text(strings.targetPcShort);
        final androidTextFinder = find.text(strings.targetAndroidShort);

        final pcText = tester.widget<Text>(pcTextFinder);
        final androidText = tester.widget<Text>(androidTextFinder);
        expect(pcText.style?.color, equals(AceColors.ink));
        expect(androidText.style?.color, equals(AceColors.onPanelMuted));

        final pcMaterial = tester.widget<Material>(
          find.ancestor(of: pcTextFinder, matching: find.byType(Material)).first,
        );
        final androidMaterial = tester.widget<Material>(
          find
              .ancestor(of: androidTextFinder, matching: find.byType(Material))
              .first,
        );
        expect(pcMaterial.color, equals(AceColors.surface));
        expect(androidMaterial.color, equals(Colors.transparent));

        expect(
          tester.getSemantics(pcTextFinder),
          matchesSemantics(
            label: strings.targetPcShort,
            isButton: true,
            isSelected: true,
            hasSelectedState: true,
            isEnabled: true,
            hasEnabledState: true,
            isFocusable: true,
            hasFocusAction: true,
            hasTapAction: true,
          ),
        );
        expect(
          tester.getSemantics(androidTextFinder),
          matchesSemantics(
            label: strings.targetAndroidShort,
            isButton: true,
            isSelected: false,
            hasSelectedState: true,
            isEnabled: true,
            hasEnabledState: true,
            isFocusable: true,
            hasFocusAction: true,
            hasTapAction: true,
          ),
        );

        await tester.tap(androidTextFinder);
        await tester.pump();
        expect(tappedTarget, equals(AppTarget.phone));

        tappedTarget = null;
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: Padding(
                padding: const EdgeInsets.all(16),
                child: AceMasthead(
                  strings: strings,
                  coreVersion: '2.1.4.2',
                  showTargetSwitch: true,
                  target: AppTarget.pc,
                  targetLocked: true,
                  onTargetChanged: (next) => tappedTarget = next,
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();

        await tester.tap(androidTextFinder);
        await tester.pump();
        expect(tappedTarget, isNull);
        expect(
          tester.getSemantics(androidTextFinder),
          matchesSemantics(
            label: strings.targetAndroidShort,
            isButton: true,
            isSelected: false,
            hasSelectedState: true,
            isEnabled: false,
            hasEnabledState: true,
          ),
        );
      } finally {
        semanticsHandle.dispose();
      }
    },
  );

  testWidgets(
    'AceFolderField aligns path and button in a row and stacks cleanly when narrow',
    (tester) async {
      var taps = 0;

      await tester.pumpWidget(
        MaterialApp(
          theme: aceTheme(),
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: 360,
                child: AceFolderField(
                  label: 'Game folder',
                  buttonLabel: 'Change folder',
                  pathText: r'C:\Games\HoK',
                  enabled: true,
                  onPressed: () => taps++,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final labelRect = tester.getRect(find.text('Game folder'));
      final pathRect = tester.getRect(find.text(r'C:\Games\HoK'));
      final buttonRect = tester.getRect(
        find.widgetWithText(OutlinedButton, 'Change folder'),
      );
      expect(pathRect.top, greaterThan(labelRect.bottom));
      expect(buttonRect.left, greaterThan(pathRect.right));
      expect(buttonRect.height, greaterThanOrEqualTo(40));

      await tester.tap(find.widgetWithText(OutlinedButton, 'Change folder'));
      await tester.pump();
      expect(taps, equals(1));

      await tester.pumpWidget(
        MaterialApp(
          theme: aceTheme(),
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: 280,
                child: AceFolderField(
                  label: 'Game folder',
                  buttonLabel: 'Change folder',
                  pathText: r'C:\Games\HoK',
                  enabled: false,
                  onPressed: () => taps++,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      final narrowPathRect = tester.getRect(find.text(r'C:\Games\HoK'));
      final narrowButtonRect = tester.getRect(
        find.widgetWithText(OutlinedButton, 'Change folder'),
      );
      expect(narrowButtonRect.top, greaterThan(narrowPathRect.bottom));
      await tester.tap(find.widgetWithText(OutlinedButton, 'Change folder'));
      await tester.pump();
      expect(taps, equals(1));
    },
  );

  testWidgets(
    'AceProgressBar, AceLogBox, AceActivityCard, AceSurfaceCard, and AceMetric primitives follow Slice 2 defaults',
    (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);

      await tester.pumpWidget(
        MaterialApp(
          theme: aceTheme(),
          home: Scaffold(
            body: SingleChildScrollView(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const AceProgressBar(value: 0.5),
                  const SizedBox(height: 12),
                  const AceLogBox(text: 'Uncontrolled log', maxHeight: 80),
                  const SizedBox(height: 12),
                  AceActivityCard(
                    title: 'Activity',
                    text: '',
                    scrollController: controller,
                    maxHeight: 120,
                  ),
                  const SizedBox(height: 12),
                  const AceSurfaceCard(
                    key: ValueKey<String>('surface-card'),
                    child: Text('Card'),
                  ),
                  const SizedBox(height: 12),
                  const AceMetricRow(
                    key: ValueKey<String>('metric-row'),
                    label: 'Files updated',
                    value: '42',
                  ),
                  const SizedBox(height: 12),
                  const AceMetricTile(
                    key: ValueKey<String>('metric-tile'),
                    label: 'Space freed',
                    value: '120 MB',
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);

      final progress = tester.widget<LinearProgressIndicator>(
        find.byType(LinearProgressIndicator),
      );
      expect(progress.minHeight, equals(8));
      expect(progress.color, equals(AceColors.panelBottom));
      expect(progress.backgroundColor, equals(AceColors.surfaceSubtle));
      final clip = tester.widget<ClipRRect>(
        find.descendant(
          of: find.byType(AceProgressBar),
          matching: find.byType(ClipRRect),
        ),
      );
      expect(clip.borderRadius, equals(BorderRadius.circular(999)));

      expect(find.byType(Scrollbar), findsOneWidget);

      final card = tester.widget<Material>(
        find.descendant(
          of: find.byKey(const ValueKey<String>('surface-card')),
          matching: find.byType(Material),
        ),
      );
      expect(card.color, equals(AceColors.card));
      expect(
        (card.shape! as RoundedRectangleBorder).side.color,
        equals(AceColors.cardEdge),
      );

      expect(find.byKey(const ValueKey<String>('metric-row')), findsOneWidget);
      expect(find.text('Files updated'), findsOneWidget);
      expect(find.text('42'), findsOneWidget);
      expect(find.byKey(const ValueKey<String>('metric-tile')), findsOneWidget);
      expect(find.text('Space freed'), findsOneWidget);
      expect(find.text('120 MB'), findsOneWidget);
    },
  );

  testWidgets(
    'showAceConfirmDialog constrains width to 440 and preserves Cancel before destructive Confirm',
    (tester) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      bool? result;
      await tester.pumpWidget(
        MaterialApp(
          theme: aceTheme(),
          home: Builder(
            builder: (context) => Scaffold(
              body: Center(
                child: FilledButton(
                  onPressed: () async {
                    result = await showAceConfirmDialog(
                      context,
                      title: 'Remove translation?',
                      message:
                          'This is a long confirmation message that should stay comfortably constrained inside the dialog width.',
                      cancelLabel: 'Cancel',
                      confirmLabel: 'Remove',
                      destructive: true,
                      cancelKey: const ValueKey<String>('dlg-cancel'),
                      confirmKey: const ValueKey<String>('dlg-confirm'),
                    );
                  },
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        ),
      );

      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();

      final cancelRect = tester.getRect(
        find.byKey(const ValueKey<String>('dlg-cancel')),
      );
      final confirmRect = tester.getRect(
        find.byKey(const ValueKey<String>('dlg-confirm')),
      );
      expect(cancelRect.left, lessThan(confirmRect.left));

      final msgRect = tester.getRect(
        find.textContaining('long confirmation message'),
      );
      expect(msgRect.width, lessThanOrEqualTo(440.1));

      await tester.tap(find.byKey(const ValueKey<String>('dlg-confirm')));
      await tester.pumpAndSettle();
      expect(result, isTrue);
    },
  );

  testWidgets(
    'desktop workspace caps width at 1200 on ultrawide and fills with 16px gutters at 1040',
    (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      try {
        tester.view.physicalSize = const Size(1600, 900);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);

        await tester.pumpWidget(
          HokAceApp(
            bridge: FakeBridgeClient(),
            host: _FakeHostPlatform(),
            settings: _FakeSettingsStore(),
            initialTarget: AppTarget.pc,
          ),
        );
        await tester.pumpAndSettle();

        final mastheadRect = tester.getRect(find.byType(AceMasthead));
        expect(mastheadRect.width, closeTo(1200, 0.5));
        expect(mastheadRect.left, closeTo((1600 - 1200) / 2, 0.5));

        tester.view.physicalSize = const Size(1040, 660);
        await tester.pumpAndSettle();

        final compactMastheadRect = tester.getRect(find.byType(AceMasthead));
        expect(compactMastheadRect.left, closeTo(16, 0.5));
        expect(compactMastheadRect.right, closeTo(1040 - 16, 0.5));
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    },
  );

  testWidgets('exposes screen-reader semantics and T13 generated keys', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      final handle = tester.ensureSemantics();

      await tester.pumpWidget(_buildTestApp());
      await tester.pumpAndSettle();

      expect(find.bySemanticsLabel('Ready'), findsOneWidget);
      expect(find.bySemanticsLabel('Bahasa Indonesia'), findsOneWidget);
      handle.dispose();

      const en = AceStrings(AceLocale.en);
      const id = AceStrings(AceLocale.id);
      expect(en.continueAction, equals('Continue'));
      expect(id.continueAction, equals('Lanjutkan'));
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
