import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

@immutable
class BridgeStatus {
  const BridgeStatus({
    required this.coreVersion,
    required this.runningGameProcesses,
    required this.discoveredGames,
    required this.bridgeReady,
    this.errorDetail,
  });

  final String coreVersion;
  final List<String> runningGameProcesses;
  final List<String> discoveredGames;
  final bool bridgeReady;
  final String? errorDetail;
}

abstract interface class BridgeClient {
  Future<BridgeStatus> loadStatus();

  Future<List<String>> discoverPcGames({
    String? rememberedDir,
    List<String> extraRoots = const [],
  });

  Future<String> resolvePcGameRoot(String folder);

  Future<List<String>> runningPcProcesses();

  Future<bool> hasPendingPcRecovery({
    required String workDir,
    required String gameDir,
  });

  Stream<JobEvent> runPcJob(PcJobRequest request);

  Future<bool> launchGameLauncher(String gameDir);

  Future<String?> pollUsbStatus({
    required String workDir,
    required String resourcesDir,
    String? adbPathOverride,
  });

  Future<List<PendingRunSummary>> discoverPendingRuns({
    required String stateDir,
    String? workDir,
  });

  Future<List<String>> discardMissingRuns({required String stateDir});

  Future<bool> requestWindowsStop(String jobId);

  Future<bool> requestWindowsClose(String jobId);

  Future<bool> respondWindowsPrompt({
    required String jobId,
    required String promptId,
    required bool approved,
  });

  Stream<JobEvent> runWindowsPhoneWorkflow({
    required String jobId,
    required WindowsPhoneRequest request,
  });

  Future<String> sha256File(String path);

  Future<Map<String, int>> resultCounts(String summaryJson);

  Future<UpdateReleaseParse> parseWindowsUpdate({
    required String installed,
    required String body,
  });
}

class LiveBridgeClient implements BridgeClient {
  bool _initialized = false;

  Future<void> _ensureInitialized() async {
    if (_initialized) {
      return;
    }
    await RustLib.init(externalLibrary: _openExternalLibrary());
    await initBridge();
    _initialized = true;
  }

  ExternalLibrary? _openExternalLibrary() {
    if (Platform.isAndroid) {
      return ExternalLibrary.open('libhokace_bridge.so');
    }
    if (Platform.isWindows) {
      final envDll = Platform.environment['HOKACE_BRIDGE_DLL'];
      if (envDll != null && envDll.isNotEmpty) {
        if (!File(envDll).existsSync()) {
          throw StateError('HOKACE_BRIDGE_DLL not found: $envDll');
        }
        return ExternalLibrary.open(envDll);
      }
      final exeDir = File(Platform.resolvedExecutable).parent.path;
      final bundled = '$exeDir${Platform.pathSeparator}hokace_bridge.dll';
      if (File(bundled).existsSync()) {
        return ExternalLibrary.open(bundled);
      }
      final sep = Platform.pathSeparator;
      final workspaceDebug =
          '${Directory.current.path}$sep..${sep}rust${sep}hokace${sep}target${sep}debug${sep}hokace_bridge.dll';
      if (File(workspaceDebug).existsSync()) {
        return ExternalLibrary.open(workspaceDebug);
      }
      return ExternalLibrary.open('hokace_bridge.dll');
    }
    return null;
  }

  @override
  Future<BridgeStatus> loadStatus() async {
    try {
      await _ensureInitialized();
      final version = coreVersion();
      var running = const <String>[];
      var games = const <String>[];
      if (Platform.isWindows) {
        final procs = await pcRunningGameProcesses();
        final discovered = await pcDiscoverGames(extraRoots: const []);
        running = procs.running;
        games = discovered.candidates;
      }
      return BridgeStatus(
        coreVersion: version,
        runningGameProcesses: running,
        discoveredGames: games,
        bridgeReady: true,
      );
    } catch (error) {
      return BridgeStatus(
        coreVersion: '-',
        runningGameProcesses: const [],
        discoveredGames: const [],
        bridgeReady: false,
        errorDetail: error.toString(),
      );
    }
  }

  @override
  Future<List<String>> discoverPcGames({
    String? rememberedDir,
    List<String> extraRoots = const [],
  }) async {
    await _ensureInitialized();
    final result = await pcDiscoverGames(
      rememberedDir: rememberedDir,
      extraRoots: extraRoots,
    );
    return result.candidates;
  }

  @override
  Future<String> resolvePcGameRoot(String folder) async {
    await _ensureInitialized();
    return pcResolveGameRoot(folder: folder);
  }

  @override
  Future<List<String>> runningPcProcesses() async {
    await _ensureInitialized();
    final result = await pcRunningGameProcesses();
    return result.running;
  }

  @override
  Future<bool> hasPendingPcRecovery({
    required String workDir,
    required String gameDir,
  }) async {
    await _ensureInitialized();
    return pcPendingRecovery(workDir: workDir, gameDir: gameDir);
  }

  @override
  Stream<JobEvent> runPcJob(PcJobRequest request) async* {
    await _ensureInitialized();
    yield* pcRunJob(request: request);
  }

  @override
  Future<bool> launchGameLauncher(String gameDir) async {
    await _ensureInitialized();
    return pcLaunchGameLauncher(gameDir: gameDir);
  }

  @override
  Future<String?> pollUsbStatus({
    required String workDir,
    required String resourcesDir,
    String? adbPathOverride,
  }) async {
    await _ensureInitialized();
    final result = await windowsPollUsbStatus(
      workDir: workDir,
      resourcesDir: resourcesDir,
      adbPathOverride: adbPathOverride,
    );
    return result.status;
  }

  @override
  Future<List<PendingRunSummary>> discoverPendingRuns({
    required String stateDir,
    String? workDir,
  }) async {
    await _ensureInitialized();
    return windowsDiscoverPendingRuns(stateDir: stateDir, workDir: workDir);
  }

  @override
  Future<List<String>> discardMissingRuns({required String stateDir}) async {
    await _ensureInitialized();
    return windowsDiscardMissingRuns(stateDir: stateDir);
  }

  @override
  Future<bool> requestWindowsStop(String jobId) async {
    await _ensureInitialized();
    return windowsRequestStop(jobId: jobId);
  }

  @override
  Future<bool> requestWindowsClose(String jobId) async {
    await _ensureInitialized();
    return windowsRequestClose(jobId: jobId);
  }

  @override
  Future<bool> respondWindowsPrompt({
    required String jobId,
    required String promptId,
    required bool approved,
  }) async {
    await _ensureInitialized();
    return windowsRespondPrompt(
      jobId: jobId,
      promptId: promptId,
      approved: approved,
    );
  }

  @override
  Stream<JobEvent> runWindowsPhoneWorkflow({
    required String jobId,
    required WindowsPhoneRequest request,
  }) async* {
    await _ensureInitialized();
    yield* windowsRunPhoneWorkflow(jobId: jobId, request: request);
  }

  @override
  Future<String> sha256File(String path) async {
    await _ensureInitialized();
    return windowsSha256File(path: path);
  }

  @override
  Future<Map<String, int>> resultCounts(String summaryJson) async {
    await _ensureInitialized();
    final raw = androidResultCounts(summaryJson: summaryJson);
    final decoded = jsonDecode(raw) as Map<String, dynamic>;
    return decoded.map(
      (key, value) => MapEntry(key, (value as num).toInt()),
    );
  }

  @override
  Future<UpdateReleaseParse> parseWindowsUpdate({
    required String installed,
    required String body,
  }) async {
    await _ensureInitialized();
    return parseWindowsUpdateRelease(installed: installed, body: body);
  }
}
