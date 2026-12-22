import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';
import 'package:hokace_patcher/src/usb/adb_driver.dart';
import 'package:hokace_patcher/src/usb/usb_controller.dart';

class _FixtureHost implements HostPlatform {
  bool closed = false;
  bool preventClose = false;
  VoidCallback? onCloseRequested;

  @override
  Future<int?> freeSpaceBytes(String path) async => 16 * 1024 * 1024 * 1024;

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

class _NoopDriver implements AdbDriverInstaller {
  @override
  Future<int> install() async => 0;
}

class _ObservingBridge implements BridgeClient {
  _ObservingBridge(this.inner, {this.onEvent});

  final LiveBridgeClient inner;
  final Future<void> Function(JobEvent event, _ObservingBridge bridge)? onEvent;

  @override
  Future<BridgeStatus> loadStatus() => inner.loadStatus();

  @override
  Future<List<String>> discoverPcGames({
    String? rememberedDir,
    List<String> extraRoots = const [],
  }) =>
      inner.discoverPcGames(rememberedDir: rememberedDir, extraRoots: extraRoots);

  @override
  Future<String> resolvePcGameRoot(String folder) =>
      inner.resolvePcGameRoot(folder);

  @override
  Future<List<String>> runningPcProcesses() => inner.runningPcProcesses();

  @override
  Future<bool> hasPendingPcRecovery({
    required String workDir,
    required String gameDir,
  }) =>
      inner.hasPendingPcRecovery(workDir: workDir, gameDir: gameDir);

  @override
  Stream<JobEvent> runPcJob(PcJobRequest request) => inner.runPcJob(request);

  @override
  Future<String?> pollUsbStatus({
    required String workDir,
    required String resourcesDir,
    String? adbPathOverride,
  }) =>
      inner.pollUsbStatus(
        workDir: workDir,
        resourcesDir: resourcesDir,
        adbPathOverride: adbPathOverride,
      );

  @override
  Future<List<PendingRunSummary>> discoverPendingRuns({
    required String stateDir,
    String? workDir,
  }) =>
      inner.discoverPendingRuns(stateDir: stateDir, workDir: workDir);

  @override
  Future<List<String>> discardMissingRuns({required String stateDir}) =>
      inner.discardMissingRuns(stateDir: stateDir);

  @override
  Future<bool> requestWindowsStop(String jobId) =>
      inner.requestWindowsStop(jobId);

  @override
  Future<bool> requestWindowsClose(String jobId) =>
      inner.requestWindowsClose(jobId);

  @override
  Future<bool> respondWindowsPrompt({
    required String jobId,
    required String promptId,
    required bool approved,
  }) =>
      inner.respondWindowsPrompt(
        jobId: jobId,
        promptId: promptId,
        approved: approved,
      );

  @override
  Stream<JobEvent> runWindowsPhoneWorkflow({
    required String jobId,
    required WindowsPhoneRequest request,
  }) async* {
    await for (final event in inner.runWindowsPhoneWorkflow(
      jobId: jobId,
      request: request,
    )) {
      yield event;
      if (onEvent != null) {
        await Future<void>.delayed(Duration.zero);
        await onEvent!(event, this);
      }
    }
  }

  @override
  Future<bool> launchGameLauncher(String gameDir) =>
      inner.launchGameLauncher(gameDir);

  @override
  Future<String> sha256File(String path) => inner.sha256File(path);

  @override
  Future<Map<String, int>> resultCounts(String summaryJson) =>
      inner.resultCounts(summaryJson);

  @override
  Future<UpdateReleaseParse> parseWindowsUpdate({
    required String installed,
    required String body,
  }) => inner.parseWindowsUpdate(installed: installed, body: body);
}

void main() {
  final configPath = Platform.environment['HOK_USB_SMOKE_CONFIG'];
  const en = AceStrings(AceLocale.en);

  test(
    'Windows phone fake-ADB smoke parity',
    () async {
      final config = jsonDecode(await File(configPath!).readAsString())
          as Map<String, dynamic>;
      final mode = config['mode'] as String;
      final stateDir = config['state_dir'] as String;
      final workDir = config['work_dir'] as String;
      final resourcesDir = config['resources_dir'] as String;
      final adbPath = config['adb_path'] as String;
      final producerJson = config['producer_json'] as String?;
      final freeOverride = config['free_space_override_bytes'] as int?;
      final remove = config['remove'] as bool? ?? false;
      final recoveryOnly = config['recovery_only'] as bool? ?? false;
      final controlOnPullDone = config['control_on_pull_done'] as String?;
      final approveSetup = config['approve_setup'] as bool? ?? true;

      final live = LiveBridgeClient();
      final events = <JobEvent>[];
      late UsbController controller;
      var controlSent = false;

      final bridge = _ObservingBridge(
        live,
        onEvent: (event, _) async {
          events.add(event);
          if (!controlSent &&
              controlOnPullDone != null &&
              event is JobEvent_Step &&
              event.key == 'pull' &&
              event.state == 'done') {
            controlSent = true;
            if (controlOnPullDone == 'stop') {
              await controller.stopSafely(en);
            } else if (controlOnPullDone == 'close') {
              await controller.requestClose(en);
            }
          }
          if (event is JobEvent_Prompt) {
            if (event.kind == BridgePromptKind.setupConsent) {
              await controller.respondPrompt(approveSetup);
            } else if (event.kind == BridgePromptKind.downloadsWait) {
              await controller.respondPrompt(true);
            }
          }
        },
      );

      final host = _FixtureHost();
      controller = UsbController(
        bridge: bridge,
        host: host,
        settings: _MemorySettings(workDir: workDir),
        environment: AppEnvironment(
          defaultWorkDir: workDir,
          resourcesDir: resourcesDir,
          supplementDir: '$resourcesDir${Platform.pathSeparator}catalog_supplement',
          appVersion: '2.1.4.1',
          stateDir: stateDir,
          adbPathOverride: adbPath,
        ),
        driverInstaller: _NoopDriver(),
        freeSpaceOverrideBytes: freeOverride,
        producerJsonOverride: producerJson,
        adbPathOverride: adbPath,
      );
      await controller.initialize(workDir: workDir, language: AceLocale.en);

      if (mode == 'run') {
        await controller.start(
          strings: en,
          remove: remove,
          recoveryOnly: recoveryOnly,
        );
      } else if (mode == 'recover') {
        final hasPending = await controller.discoverSavedWork();
        expect(hasPending, isTrue);
        await controller.mainAction(en);
      } else if (mode == 'close_then_recover') {
        await controller.start(
          strings: en,
          remove: remove,
          recoveryOnly: recoveryOnly,
        );
        expect(controller.resultKind, equals(UsbResultKind.failed));
        expect(controller.error?.keys, equals(['error_close_preserved']));

        final restarted = UsbController(
          bridge: bridge,
          host: _FixtureHost(),
          settings: _MemorySettings(workDir: workDir),
          environment: AppEnvironment(
            defaultWorkDir: workDir,
            resourcesDir: resourcesDir,
            supplementDir:
                '$resourcesDir${Platform.pathSeparator}catalog_supplement',
            appVersion: '2.1.4.1',
            stateDir: stateDir,
            adbPathOverride: adbPath,
          ),
          driverInstaller: _NoopDriver(),
          freeSpaceOverrideBytes: freeOverride,
          producerJsonOverride: producerJson,
          adbPathOverride: adbPath,
        );
        await restarted.initialize(workDir: workDir, language: AceLocale.en);
        final discovered = await restarted.discoverSavedWork();
        expect(discovered, isTrue);
        expect(restarted.pendingRuns.length, equals(1));
        await restarted.mainAction(en);
        controller = restarted;
      } else {
        throw StateError('Unknown smoke mode: $mode');
      }

      final resultPayload = {
        'result_kind': controller.resultKind?.name,
        'removed_count': controller.removedCount,
        'added_counts': controller.addedCounts == null
            ? null
            : {
                'text_tables': controller.addedCounts!.textTables,
                'applied_textures': controller.addedCounts!.appliedTextures,
                'skipped_tables': controller.addedCounts!.skippedTables,
                'skipped_textures': controller.addedCounts!.skippedTextures,
              },
        'error_keys': controller.error?.keys,
        'error_values': controller.error?.values,
        'pending_work': controller.pendingWork,
        'phases': [
          for (final e in events.whereType<JobEvent_Phase>())
            [e.state, e.nextAction],
        ],
      };
      final outPath = config['output_json'] as String;
      await File(outPath).writeAsString(jsonEncode(resultPayload));
    },
    skip: configPath == null || configPath.isEmpty,
    timeout: const Timeout(Duration(minutes: 2)),
  );
}
