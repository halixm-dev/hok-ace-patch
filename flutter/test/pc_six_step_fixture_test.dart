import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/pc/pc_controller.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';

class _FixtureHost implements HostPlatform {
  @override
  Future<int?> freeSpaceBytes(String path) async => 100 * 1024 * 1024 * 1024;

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
  void setOnCloseRequested(VoidCallback? callback) {}

  @override
  Future<void> setPreventClose(bool prevent) async {}

  @override
  Future<void> closeWindow() async {}
}

class _FixtureSettings implements AppSettingsStore {
  @override
  Future<AppSettingsSnapshot> load() async => const AppSettingsSnapshot(
    target: AppTarget.pc,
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

AppEnvironment _fixtureEnv(String workPath) {
  final repoRoot = Directory.current.parent.path;
  final sep = Platform.pathSeparator;
  final envResources = Platform.environment['HOK_PC_FIXTURE_RESOURCES'];
  final useEnv = envResources != null && envResources.isNotEmpty;
  final resourcesDir = useEnv ? envResources : '$repoRoot${sep}resources';
  final supplementDir = '$resourcesDir${sep}catalog_supplement';
  final releaseVersionFile = useEnv
      ? File('${Directory(envResources).parent.path}${sep}VERSION')
      : null;
  final versionFile =
      (releaseVersionFile != null && releaseVersionFile.existsSync())
      ? releaseVersionFile
      : File('$repoRoot${sep}VERSION');
  final version = versionFile.readAsStringSync().trim();
  return AppEnvironment(
    defaultWorkDir: workPath,
    resourcesDir: resourcesDir,
    supplementDir: supplementDir,
    appVersion: version,
  );
}

void main() {
  final gamePath = Platform.environment['HOK_PC_FIXTURE_GAME'];
  final workPath = Platform.environment['HOK_PC_FIXTURE_WORK'];
  final outPath = Platform.environment['HOK_PC_FIXTURE_OUT'];
  final mode = Platform.environment['HOK_PC_FIXTURE_MODE'] ?? 'step';
  final actionName = Platform.environment['HOK_PC_FIXTURE_ACTION'];
  final langCode = Platform.environment['HOK_PC_FIXTURE_LANG'] ?? 'en';
  final quickFlag = Platform.environment['HOK_PC_FIXTURE_QUICK'] == '1';

  final stepSkip =
      (mode != 'step' ||
              gamePath == null ||
              workPath == null ||
              outPath == null ||
              actionName == null)
          ? 'Opt-in six-step PC fixture step'
          : null;

  final recoverySkip =
      (mode != 'recovery' || gamePath == null || workPath == null)
          ? 'Opt-in PC interrupted-job recovery fixture'
          : null;

  test(
    'runs single PC fixture step through PcController',
    () async {
      final sep = Platform.pathSeparator;
      final controller = PcController(
        bridge: LiveBridgeClient(),
        host: _FixtureHost(),
        settings: _FixtureSettings(),
        environment: _fixtureEnv(workPath!),
        initialWorkDir: workPath,
        initialGameDir: gamePath,
      );

      final action = switch (actionName) {
        'status' => PcAction.status,
        'install' => PcAction.install,
        'restore' => PcAction.restore,
        _ => throw ArgumentError('Unknown HOK_PC_FIXTURE_ACTION: $actionName'),
      };
      final language = AceLocale.fromCode(langCode);

      await controller.runAction(
        action,
        language: language,
        quickStatus: quickFlag,
        autoFollowUp: false,
      );
      expect(controller.error, isNull, reason: controller.error?.detail);
      final report = Map<String, dynamic>.from(controller.lastReport!);
      report.remove('seconds');

      String? stateBase64;
      final pcDir = Directory('$workPath${sep}pc');
      if (pcDir.existsSync()) {
        for (final entry in pcDir.listSync(recursive: true)) {
          if (entry is File && entry.path.endsWith('${sep}state.json')) {
            stateBase64 = base64Encode(entry.readAsBytesSync());
            break;
          }
        }
      }

      File(outPath!).writeAsStringSync(
        jsonEncode({
          'result': report,
          'log': controller.lastEngineLogs,
          'state_b64': stateBase64,
        }),
      );
      controller.dispose();
    },
    skip: stepSkip,
    timeout: const Timeout(Duration(minutes: 5)),
  );

  test(
    'recovers interrupted PC job through PcController on restart',
    () async {
      final controller = PcController(
        bridge: LiveBridgeClient(),
        host: _FixtureHost(),
        settings: _FixtureSettings(),
        environment: _fixtureEnv(workPath!),
        initialWorkDir: workPath,
        initialGameDir: gamePath,
      );

      await controller.open();
      expect(controller.state, equals(pcStatePartly));
      expect(controller.recoverable, isTrue);

      await controller.runAction(
        PcAction.restore,
        language: AceLocale.en,
        autoFollowUp: false,
      );
      expect(controller.error, isNull, reason: controller.error?.detail);
      expect(controller.lastReport?['state'], equals(pcStateNotInstalled));
      controller.dispose();
    },
    skip: recoverySkip,
    timeout: const Timeout(Duration(minutes: 2)),
  );
}
