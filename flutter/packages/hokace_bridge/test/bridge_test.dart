import 'dart:convert';
import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:hokace_bridge/hokace_bridge.dart';
import 'package:test/test.dart';

String _repoRoot() {
  var dir = Directory.current.absolute;
  for (var i = 0; i < 6; i++) {
    if (File('${dir.path}${Platform.pathSeparator}AGENTS.md').existsSync()) {
      return dir.path;
    }
    dir = dir.parent;
  }
  throw StateError('Could not locate repo root from ${Directory.current.path}');
}

void main() {
  final root = _repoRoot();
  final dllPath =
      '$root${Platform.pathSeparator}rust${Platform.pathSeparator}hokace${Platform.pathSeparator}target${Platform.pathSeparator}debug${Platform.pathSeparator}hokace_bridge.dll';

  setUpAll(() async {
    expect(
      File(dllPath).existsSync(),
      isTrue,
      reason: 'Expected compiled bridge DLL at $dllPath',
    );
    await RustLib.init(externalLibrary: ExternalLibrary.open(dllPath));
    await initBridge();
  });

  group('hokace-bridge (no Python)', () {
    test('coreVersion returns hokace-core version', () {
      expect(coreVersion(), equals('0.1.0'));
    });

    test('PC helpers run without Python', () async {
      final idA = pcGameId(resolvedPath: r'D:\Games\WXQ');
      final idB = pcGameId(resolvedPath: r'd:\games\wxq');
      expect(idA.length, equals(24));
      expect(idA, equals(idB));

      final procs = await pcRunningGameProcesses();
      expect(procs.running, isA<List<String>>());

      final discovered = await pcDiscoverGames(extraRoots: const []);
      expect(discovered.candidates, isA<List<String>>());
    });

    test('pcResolveGameRoot resolves folder and WXQ.exe or throws BridgeError',
        () async {
      final temp = await Directory.systemTemp.createTemp('hokace_bridge_res_');
      try {
        final gameDir = Directory('${temp.path}${Platform.pathSeparator}game')
          ..createSync();
        Directory(
          '${gameDir.path}${Platform.pathSeparator}WXQ_Data${Platform.pathSeparator}Package${Platform.pathSeparator}builtin',
        ).createSync(recursive: true);
        final exeFile = File('${gameDir.path}${Platform.pathSeparator}WXQ.exe')
          ..writeAsStringSync('');

        final fromDir = await pcResolveGameRoot(folder: gameDir.path);
        final fromExe = await pcResolveGameRoot(folder: '"${exeFile.path}"');
        expect(fromDir, equals(gameDir.resolveSymbolicLinksSync()));
        expect(fromExe, equals(fromDir));

        final emptyDir =
            Directory('${temp.path}${Platform.pathSeparator}not_game')
              ..createSync();
        await expectLater(
          () => pcResolveGameRoot(folder: emptyDir.path),
          throwsA(
            isA<BridgeError>().having(
              (e) => e.keys,
              'keys',
              equals(['pc_game_folder_invalid']),
            ),
          ),
        );
      } finally {
        await temp.delete(recursive: true);
      }
    });

    test('pcPendingRecovery detects interrupted job and restore recovers it',
        () async {
      final temp = await Directory.systemTemp.createTemp('hokace_bridge_rec_');
      try {
        final gameDir = Directory('${temp.path}${Platform.pathSeparator}game')
          ..createSync();
        Directory(
          '${gameDir.path}${Platform.pathSeparator}WXQ_Data${Platform.pathSeparator}Package${Platform.pathSeparator}builtin',
        ).createSync(recursive: true);
        File('${gameDir.path}${Platform.pathSeparator}WXQ.exe')
            .writeAsStringSync('');
        final workDir = Directory('${temp.path}${Platform.pathSeparator}work')
          ..createSync();

        final resolvedGame = await pcResolveGameRoot(folder: gameDir.path);
        expect(
          await pcPendingRecovery(
            workDir: workDir.path,
            gameDir: resolvedGame,
          ),
          isFalse,
        );

        final gameId = pcGameId(resolvedPath: resolvedGame);
        final receiptDir = Directory(
          '${workDir.path}${Platform.pathSeparator}pc${Platform.pathSeparator}receipts${Platform.pathSeparator}$gameId${Platform.pathSeparator}interrupted',
        )..createSync(recursive: true);
        final liveFile =
            File('$resolvedGame${Platform.pathSeparator}payload')
              ..writeAsStringSync('translated');
        final backupFile =
            File('$resolvedGame${Platform.pathSeparator}payload.ace-old')
              ..writeAsStringSync('original');

        const beforeHash =
            '0682c5f2076f099c34cfdd15a9e063849ed437a49677e6fcc5b4198c76575be5';
        const afterHash =
            '2e9d18230693bf31734a9244fe7b2bad6e79d4df30084a808b97dd36b1012b0d';
        File('${receiptDir.path}${Platform.pathSeparator}receipt.json')
            .writeAsStringSync(
          jsonEncode({
            'state': 'pending',
            'files': [
              {
                'relative': 'payload',
                'before': beforeHash,
                'after': afterHash,
              },
            ],
          }),
        );

        expect(
          await pcPendingRecovery(
            workDir: workDir.path,
            gameDir: resolvedGame,
          ),
          isTrue,
        );

        final checkEvents = <JobEvent>[];
        await for (final event in pcRunJob(
          request: PcJobRequest(
            action: PcAction.status,
            gameDir: resolvedGame,
            workDir: workDir.path,
            resourcesDir: '$root${Platform.pathSeparator}resources',
            supplementDir:
                '$root${Platform.pathSeparator}resources${Platform.pathSeparator}catalog_supplement',
            version: '2.1.4.1',
            language: BridgeLanguage.en,
            quick: true,
            followBtree: false,
          ),
        )) {
          checkEvents.add(event);
        }
        final checkDone = checkEvents.whereType<JobEvent_Completed>().single;
        final checkReport =
            jsonDecode(checkDone.reportJson) as Map<String, dynamic>;
        expect(checkReport['state'], equals('partly_installed'));
        expect(checkReport['recoverable'], isTrue);

        final restoreEvents = <JobEvent>[];
        await for (final event in pcRunJob(
          request: PcJobRequest(
            action: PcAction.restore,
            gameDir: resolvedGame,
            workDir: workDir.path,
            resourcesDir: '$root${Platform.pathSeparator}resources',
            supplementDir:
                '$root${Platform.pathSeparator}resources${Platform.pathSeparator}catalog_supplement',
            version: '2.1.4.1',
            language: BridgeLanguage.en,
            quick: false,
            followBtree: false,
          ),
        )) {
          restoreEvents.add(event);
        }
        final restoreDone = restoreEvents.whereType<JobEvent_Completed>().single;
        final restoreReport =
            jsonDecode(restoreDone.reportJson) as Map<String, dynamic>;
        expect(restoreReport['state'], equals('not_installed'));
        expect(liveFile.readAsStringSync(), equals('original'));
        expect(backupFile.existsSync(), isFalse);
        expect(
          await pcPendingRecovery(
            workDir: workDir.path,
            gameDir: resolvedGame,
          ),
          isFalse,
        );
      } finally {
        await temp.delete(recursive: true);
      }
    });

    test('pcRunJob streams failure and typed BridgeError on missing restore backup',
        () async {
      final temp = await Directory.systemTemp.createTemp('hokace_bridge_pc_');
      try {
        final gameDir = Directory('${temp.path}${Platform.pathSeparator}game')
          ..createSync();
        final workDir = Directory('${temp.path}${Platform.pathSeparator}work')
          ..createSync();
        final events = <JobEvent>[];
        await for (final event in pcRunJob(
          request: PcJobRequest(
            action: PcAction.restore,
            gameDir: gameDir.path,
            workDir: workDir.path,
            resourcesDir: '$root${Platform.pathSeparator}resources',
            supplementDir:
                '$root${Platform.pathSeparator}resources${Platform.pathSeparator}catalog_supplement',
            version: '2.0.4.1',
            language: BridgeLanguage.en,
            quick: false,
            followBtree: false,
          ),
        )) {
          events.add(event);
        }

        final failed = events.whereType<JobEvent_Failed>().single;
        expect(failed.error.code, isNotEmpty);
        expect(failed.error.detail, isNotEmpty);
      } finally {
        await temp.delete(recursive: true);
      }
    });

    test('Windows phone discovery, recoveryOnly, and discardMissingRuns',
        () async {
      final temp =
          await Directory.systemTemp.createTemp('hokace_bridge_winphone_');
      try {
        final stateDir = Directory('${temp.path}${Platform.pathSeparator}state')
          ..createSync();
        final workDir = Directory('${temp.path}${Platform.pathSeparator}work')
          ..createSync();

        expect(
          await windowsDiscoverPendingRuns(
            stateDir: stateDir.path,
            workDir: workDir.path,
          ),
          isEmpty,
        );

        expect(await windowsRequestStop(jobId: 'nonexistent'), isFalse);
        expect(await windowsRequestClose(jobId: 'nonexistent'), isFalse);
        expect(
          await windowsRespondPrompt(
            jobId: 'nonexistent',
            promptId: 'prompt-1',
            approved: true,
          ),
          isFalse,
        );

        final sampleFile =
            File('${temp.path}${Platform.pathSeparator}sample.bin')
              ..writeAsStringSync('hello');
        expect(
          windowsSha256File(path: sampleFile.path),
          equals(
            '2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824',
          ),
        );

        final pollMissing = await windowsPollUsbStatus(
          workDir: workDir.path,
          resourcesDir: '$root${Platform.pathSeparator}resources',
          adbPathOverride: '${temp.path}${Platform.pathSeparator}no-adb.exe',
        );
        expect(pollMissing.status, isNull);

        // Low disk space override triggers error_work_dir_full before claiming a run.
        final lowSpaceEvents = <JobEvent>[];
        await for (final event in windowsRunPhoneWorkflow(
          jobId: 'low-space',
          request: WindowsPhoneRequest(
            stateDir: stateDir.path,
            adbPath: '${temp.path}${Platform.pathSeparator}no-adb.exe',
            workDir: workDir.path,
            resourcesDir: '$root${Platform.pathSeparator}resources',
            language: BridgeLanguage.en,
            remove: false,
            recoveryOnly: false,
            explicitRetry: false,
            freeSpaceOverrideBytes: BigInt.from(107374182),
            initialStopRequested: false,
          ),
        )) {
          lowSpaceEvents.add(event);
        }
        final lowSpaceFail = lowSpaceEvents.whereType<JobEvent_Failed>().single;
        expect(lowSpaceFail.error.keys, equals(['error_work_dir_full']));
        expect(
          lowSpaceFail.error.values.any((p) => p.key == 'free' && p.value == '0.1'),
          isTrue,
        );

        // recoveryOnly with no saved work returns nothing_to_recover without ADB or Python.
        final events = <JobEvent>[];
        await for (final event in windowsRunPhoneWorkflow(
          jobId: 'recovery-empty',
          request: WindowsPhoneRequest(
            stateDir: stateDir.path,
            adbPath: '${temp.path}${Platform.pathSeparator}no-adb.exe',
            workDir: workDir.path,
            resourcesDir: '$root${Platform.pathSeparator}resources',
            language: BridgeLanguage.en,
            remove: false,
            recoveryOnly: true,
            explicitRetry: false,
            initialStopRequested: false,
          ),
        )) {
          events.add(event);
        }
        final completed = events.whereType<JobEvent_Completed>().single;
        final report =
            jsonDecode(completed.reportJson) as Map<String, dynamic>;
        expect(report['nothing_to_recover'], isTrue);

        // Seed unfinished-runs.json with a missing directory and discard it.
        final missingDir = '${temp.path}${Platform.pathSeparator}deleted-work';
        File('${stateDir.path}${Platform.pathSeparator}unfinished-runs.json')
            .writeAsStringSync(
          jsonEncode({
            'schema': 1,
            'roots': [
              {
                'root': missingDir,
                'run_id': '11111111-1111-4111-8111-111111111111',
              },
            ],
          }),
        );
        final removed =
            await windowsDiscardMissingRuns(stateDir: stateDir.path);
        expect(removed, equals([missingDir]));
        expect(
          await windowsDiscoverPendingRuns(
            stateDir: stateDir.path,
            workDir: workDir.path,
          ),
          isEmpty,
        );
      } finally {
        await temp.delete(recursive: true);
      }
    });

    test('Android preflight, result counts, and progress transition', () async {
      final reportJson = await androidPreflight(
        engineDir: '$root${Platform.pathSeparator}resources',
      );
      final report = jsonDecode(reportJson) as Map<String, dynamic>;
      expect(report['full_codec_gate'], isTrue);
      expect(report['catalog_textures'], greaterThan(0));
      expect((report['languages'] as Map).keys, containsAll(['en', 'id']));

      final emptyDir =
          await Directory.systemTemp.createTemp('hokace_bridge_android_');
      try {
        await expectLater(
          () => androidPreflight(engineDir: emptyDir.path),
          throwsA(
            isA<BridgeError>()
                .having((e) => e.code, 'code', equals('missing_catalog')),
          ),
        );
      } finally {
        await emptyDir.delete(recursive: true);
      }

      final countsJson = androidResultCounts(
        summaryJson: jsonEncode({
          'packages': [
            {
              'mode': 'text',
              'stage_report': {'replacement_count': 12},
            },
            {
              'mode': 'graphics',
              'stage_report': {'replacement_count': 5},
            },
          ],
          'text_skipped': [
            {'dropped_count': 2},
          ],
          'graphics_skipped': [
            {'skipped_count': 1},
          ],
        }),
      );
      final counts = jsonDecode(countsJson) as Map<String, dynamic>;
      expect(counts['text_tables'], equals(12));
      expect(counts['applied_textures'], equals(5));
      expect(counts['skipped_tables'], equals(2));
      expect(counts['skipped_textures'], equals(1));

      expect(
        androidProgressTransition(
          action: BridgePatchAction.patch,
          current: BridgeProgressStep.build,
          candidate: BridgeProgressStep.write,
          root: true,
        ),
        equals(BridgeProgressStep.write),
      );
      expect(
        androidProgressTransition(
          action: BridgePatchAction.patch,
          current: BridgeProgressStep.build,
          candidate: BridgeProgressStep.restoreGameApp,
          root: true,
        ),
        equals(BridgeProgressStep.build),
      );
    });
  });
}
