import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/pc/pc_controller.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';

class _StubBridge implements BridgeClient {
  List<String> discoveredGames = const [];
  String resolvedPath = r'D:\Picked\WXQ';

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
  }) async => discoveredGames;

  @override
  Future<String> resolvePcGameRoot(String folder) async => resolvedPath;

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
  Future<String?> pollUsbStatus({
    required String workDir,
    required String resourcesDir,
    String? adbPathOverride,
  }) async => 'missing';

  @override
  Future<List<PendingRunSummary>> discoverPendingRuns({
    required String stateDir,
    String? workDir,
  }) async => const [];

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
  }) async => false;

  @override
  Stream<JobEvent> runWindowsPhoneWorkflow({
    required String jobId,
    required WindowsPhoneRequest request,
  }) => const Stream.empty();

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
  }) async => const UpdateReleaseParse(
    outcome: 'up_to_date',
    available: false,
    changelog: '',
  );
}

class _StubHost implements HostPlatform {
  _StubHost(this._freeSpace);

  int? Function(String path) _freeSpace;

  void setFreeSpace(int? Function(String path) fn) {
    _freeSpace = fn;
  }

  @override
  Future<int?> freeSpaceBytes(String path) async => _freeSpace(path);

  @override
  Future<String?> pickDirectory({
    required String title,
    required String initialDir,
  }) async => null;

  @override
  Future<String?> saveFile({
    required String title,
    required String initialFile,
    required String defaultExt,
  }) async => null;

  @override
  Future<bool> openUrl(String url) async => true;

  @override
  void setOnCloseRequested(VoidCallback? callback) {}

  @override
  Future<void> setPreventClose(bool prevent) async {}

  @override
  Future<void> closeWindow() async {}
}

class _StubSettings implements AppSettingsStore {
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

void main() {
  const gib = 1024 * 1024 * 1024;
  const env = AppEnvironment(
    defaultWorkDir: r'D:\Work\HOK ACE Patcher Data',
    resourcesDir: r'D:\Repo\resources',
    supplementDir: r'D:\Repo\resources\catalog_supplement',
    appVersion: '2.1.4.1',
  );
  const strings = AceStrings(AceLocale.en);

  group('PcController drive-aware preflight', () {
    test('same drive passes at 4 GiB and blocks below 4 GiB', () async {
      final host = _StubHost((_) => 4 * gib);
      final controller = PcController(
        bridge: _StubBridge(),
        host: host,
        settings: _StubSettings(),
        environment: env,
        initialWorkDir: r'D:\Work\HOK ACE Patcher Data',
        initialGameDir: r'd:\Games\WXQ',
      );
      addTearDown(controller.dispose);

      await controller.refreshSpace();
      expect(controller.blocker(strings), isEmpty);
      expect(
        controller.buildView(strings, AceLocale.en).installEnabled,
        isTrue,
      );

      host.setFreeSpace((_) => 4 * gib - 1);
      await controller.refreshSpace();
      expect(
        controller.blocker(strings),
        equals(strings.driveFreeNotEnough(free: '4.0')),
      );
      expect(
        controller.buildView(strings, AceLocale.en).installEnabled,
        isFalse,
      );
    });

    test(
      'cross drive passes at 5 GiB work / 2 GiB game and blocks when work or game drive is short',
      () async {
        const workDir = r'C:\Work\HOK ACE Patcher Data';
        const gameDir = r'D:\Games\WXQ';
        var workFree = 5 * gib;
        var gameFree = 2 * gib;
        final host = _StubHost((path) => path == gameDir ? gameFree : workFree);
        final controller = PcController(
          bridge: _StubBridge(),
          host: host,
          settings: _StubSettings(),
          environment: env,
          initialWorkDir: workDir,
          initialGameDir: gameDir,
        );
        addTearDown(controller.dispose);

        await controller.refreshSpace();
        expect(controller.blocker(strings), isEmpty);
        expect(
          controller.buildView(strings, AceLocale.en).installEnabled,
          isTrue,
        );

        workFree = 5 * gib - 1;
        gameFree = 10 * gib;
        await controller.refreshSpace();
        expect(
          controller.blocker(strings),
          equals(strings.driveFreeNotEnough(free: '5.0')),
        );
        expect(
          controller.buildView(strings, AceLocale.en).installEnabled,
          isFalse,
        );

        workFree = 5 * gib;
        gameFree = 2 * gib - 1;
        await controller.refreshSpace();
        expect(
          controller.blocker(strings),
          equals(strings.pcDiskFull(folder: gameDir)),
        );
        expect(
          controller.buildView(strings, AceLocale.en).installEnabled,
          isFalse,
        );
      },
    );

    test(
      'refreshes game drive free space when game folder is discovered or selected',
      () async {
        const workDir = r'C:\Work\HOK ACE Patcher Data';
        const discoveredGame = r'D:\Games\WXQ';
        const selectedGame = r'E:\Games\WXQ';
        final bridge = _StubBridge()
          ..discoveredGames = const [discoveredGame]
          ..resolvedPath = selectedGame;
        final host = _StubHost((path) {
          if (path == discoveredGame) {
            return 1 * gib;
          }
          if (path == selectedGame) {
            return 3 * gib;
          }
          return 6 * gib;
        });
        final controller = PcController(
          bridge: bridge,
          host: host,
          settings: _StubSettings(),
          environment: env,
          initialWorkDir: workDir,
        );
        addTearDown(controller.dispose);

        await controller.open();
        expect(controller.gameDir, equals(discoveredGame));
        expect(controller.gameFreeBytes, equals(1 * gib));
        expect(
          controller.blocker(strings),
          equals(strings.pcDiskFull(folder: discoveredGame)),
        );

        await controller.selectGameFolder(selectedGame);
        expect(controller.gameDir, equals(selectedGame));
        expect(controller.gameFreeBytes, equals(3 * gib));
        expect(controller.blocker(strings), isEmpty);
      },
    );
  });
}
