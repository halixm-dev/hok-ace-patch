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
  Map<PcAction, List<JobEvent>> jobEvents = const {};
  List<String> runningProcesses = const [];
  void Function()? onJob;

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
  Future<List<String>> runningPcProcesses() async => runningProcesses;

  @override
  Future<bool> hasPendingPcRecovery({
    required String workDir,
    required String gameDir,
  }) async => false;

  @override
  Stream<JobEvent> runPcJob(PcJobRequest request) {
    onJob?.call();
    return _events(request);
  }

  Stream<JobEvent> _events(PcJobRequest request) =>
      Stream.fromIterable(jobEvents[request.action] ?? const []);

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

  test('the launcher downloads pause the run, and it goes on after them', () async {
    var clock = DateTime(2026, 12, 31, 10);
    final bridge = _StubBridge()
      ..jobEvents = const {
        PcAction.install: [
          JobEvent.completed(
            reportJson: '{"state":"redownload_waiting","deleted_packages":["10"]}',
          ),
        ],
        PcAction.status: [
          JobEvent.completed(reportJson: '{"state":"redownload_waiting"}'),
        ],
      };
    final controller = PcController(
      bridge: bridge,
      host: _StubHost((_) => 100 * gib),
      settings: _StubSettings(),
      environment: env,
      initialGameDir: r'D:\Games\WXQ',
      now: () => clock,
    );
    addTearDown(controller.dispose);
    List<String> runLines() => [
      for (final line in controller.logText.split('\n'))
        if (!RegExp('Game folder|Working folder|Language').hasMatch(line)) line,
    ];

    bridge.onJob = () => clock = clock.add(const Duration(seconds: 40));
    await controller.runAction(PcAction.install, language: AceLocale.en);
    clock = clock.add(const Duration(minutes: 20));
    // A check leaves the run waiting.
    bridge.onJob = () => clock = clock.add(const Duration(seconds: 3));
    await controller.runAction(PcAction.status, language: AceLocale.en);
    expect(controller.state, 'redownload_waiting');
    expect(controller.elapsed, const Duration(seconds: 40));
    // The launcher still runs: the run keeps waiting.
    bridge.runningProcesses = const ['launcher.exe'];
    await controller.downloadsFinished();
    clock = clock.add(const Duration(minutes: 1));
    bridge
      ..runningProcesses = const []
      ..jobEvents = const {
        PcAction.install: [
          JobEvent.completed(reportJson: '{"state":"installed"}'),
        ],
        PcAction.status: [
          JobEvent.completed(reportJson: '{"state":"installed","language":"en"}'),
        ],
      };
    // The card then offers the plain install button.
    await controller.runAction(PcAction.install, language: AceLocale.en);
    expect(controller.resultDuration, const Duration(seconds: 43));
    expect(runLines().take(8), [
      '10:00:00  Started: add translation',
      '10:00:40  Waiting after 0:40: deleted conflicting packages (10)',
      '10:20:40  Started: check',
      '10:20:43  Finished in 0:03: redownload_waiting',
      '10:20:43  Continued: add translation',
      '10:20:43  Waiting after 0:40: Close the game before patching: launcher.exe',
      '10:21:43  Continued: add translation',
      '10:21:46  Finished in 0:43: translation added',
    ]);
  });

  test('logs a patch and the check after it as two timed runs', () async {
    final kept = <String>[];
    final controller = PcController(
      bridge: _StubBridge()
        ..jobEvents = const {
          PcAction.install: [
            JobEvent.log(message: 'PC catalog: en stage reused (3 assets patched)\n'),
            JobEvent.completed(reportJson: '{"state":"installed"}'),
          ],
          PcAction.status: [
            JobEvent.completed(reportJson: '{"state":"installed","language":"en"}'),
          ],
        },
      host: _StubHost((_) => 100 * gib),
      settings: _StubSettings(),
      environment: env,
      initialGameDir: r'D:\Games\WXQ',
      onLog: kept.add,
    );
    addTearDown(controller.dispose);
    await controller.runAction(PcAction.install, language: AceLocale.en);

    final lines = controller.logText.split('\n');
    expect(lines, everyElement(matches(r'^\d\d:\d\d:\d\d  \S')));
    expect(lines.map((line) => line.substring(10)), kept);
    expect(kept, [
      'Started: add translation',
      r'Game folder: D:\Games\WXQ',
      r'Working folder: D:\Work\HOK ACE Patcher Data',
      'Language: English',
      'PC catalog: en stage reused (3 assets patched)',
      matches(r'^Finished in 0:0\d: translation added$'),
      'Started: check',
      r'Game folder: D:\Games\WXQ',
      r'Working folder: D:\Work\HOK ACE Patcher Data',
      matches(r'^Finished in 0:0\d: installed \(en\)$'),
    ]);
  });

  // A panic in the Rust job closes its event stream with no result.
  for (final action in [
    PcAction.install,
    PcAction.restore,
    PcAction.cleanForeign,
    PcAction.status,
  ]) {
    test('a ${action.name} job that ends without a result is a failure', () async {
      final bridge = _StubBridge()
        ..jobEvents = {
          PcAction.status: const [
            JobEvent.completed(
              reportJson: '{"state":"installed","language":"en"}',
            ),
          ],
          action: const [JobEvent.log(message: 'last line before the crash')],
        };
      final controller = PcController(
        bridge: bridge,
        host: _StubHost((_) => 100 * gib),
        settings: _StubSettings(),
        environment: env,
        initialGameDir: r'D:\Games\WXQ',
      );
      addTearDown(controller.dispose);

      await controller.runAction(action, language: AceLocale.en);

      expect(controller.busy, isFalse);
      expect(controller.resultKind, PcResultKind.failed);
      expect(controller.error?.keys, ['unexpected_error']);
      expect(
        controller.logText,
        contains('PC job stream ended without a result'),
      );
      expect(controller.logText, isNot(contains('translation added')));
      expect(controller.logText, isNot(contains('translation removed')));
      // The check after a failed change still reports what the game holds.
      expect(
        controller.state,
        action == PcAction.status ? isNull : 'installed',
      );
    });
  }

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
        equals(strings.driveFreeNotEnough(free: '4.0', need: '4')),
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
          equals(strings.driveFreeNotEnough(free: '5.0', need: '5')),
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
