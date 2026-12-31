import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/support/desktop_log.dart';
import 'package:hokace_patcher/src/support/patcher_log.dart';
import 'package:hokace_patcher/src/ui/shared/ace_widgets.dart';

class _Host extends Fake implements HostPlatform {
  @override
  Future<int?> freeSpaceBytes(String path) async => 42;

  @override
  Future<SystemStatus?> systemStatus() async =>
      (totalMemory: 8000, availableMemory: 500, elevated: true);
}

void main() {
  late Directory folder;
  setUp(() => folder = Directory.systemTemp.createTempSync('hokace_log_'));
  tearDown(() => folder.deleteSync(recursive: true));

  const setup = DesktopLogSetup(
    target: 'pc',
    language: 'id',
    workDir: r'D:\Work',
    working: false,
  );

  DesktopLog log({
    String relay = 'https://relay.test/',
    LogPost? post,
    String? stateDir,
    RunTool? runTool,
  }) => DesktopLog(
    stateDir: stateDir ?? folder.path,
    appVersion: '2.2.2.1',
    host: _Host(),
    relay: LogRelay(address: relay, post: post ?? (_, _) async => 'K7Q2MX'),
    runTool: runTool ?? (_, _) async => '',
    environment: const {'USERNAME': 'Budi S', 'COMPUTERNAME': 'BUDI-PC'},
  );

  test('a log written before the patcher closed is sent after it reopens', () async {
    log().add('pc', '\nFAILED: reason 王者\n');
    String? sent;
    final code = await log(
      post: (relay, content) async {
        sent = content;
        return 'K7Q2MX';
      },
    ).send(setup);
    expect(code, 'K7Q2MX');
    // The relay names these three in Discord.
    expect(
      sent,
      matches(
        RegExp(
          r'^== Environment ==\napp: 2\.2\.2\.1 \(Windows\)\ndevice: .+\nmemory: total 8000, available 500\n',
        ),
      ),
    );
    expect(sent, contains('pc: FAILED: reason 王者'));
    // The same time as in Android's log.
    expect(
      sent,
      matches(RegExp(r'\n\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{3} [+-]\d{4} pc: ')),
    );
  });

  test('the names of the user, the PC and the phone never leave the PC', () async {
    log()
      ..add('pc', r'C:\Users\Budi S\Games\WXQ and {"file":"C:\\Users\\Other\\x"}')
      ..add('pc', "budi s on BUDI-PC; error: device 'abc123' not found; Budi Santoso")
      ..add('usb', 'installing on abc123');
    final text = await log().build(setup);
    expect(text, contains(r'C:\Users\[user]\Games\WXQ and {"file":"C:\\Users\\[user]\\x"}'));
    expect(text, contains("[user] on [user]; error: device 'phone-1' not found; Budi Santoso"));
    expect(text, contains('installing on phone-1'));
  });

  test('a restart for an update is logged as a close, not as work cut off', () {
    log()
      ..addClose(updating: true, working: true)
      ..addClose(updating: false, working: true)
      ..addClose(updating: false, working: false);
    expect(
      File('${folder.path}/logs/patcher.log')
          .readAsLinesSync()
          .map((line) => line.split(' app: ').last),
      ['Closed for an update', 'Close asked while working', 'Closed'],
    );
  });

  test('short names are masked as whole words, but not a drive letter', () {
    const short = {'USERNAME': 'Li', 'COMPUTERNAME': 'LI-PC'};
    expect(
      DesktopLog.maskUser(r'working folder: D:\Li\Work on LI-PC, client list', short),
      r'working folder: D:\[user]\Work on [user], client list',
    );
    expect(
      DesktopLog.maskUser(r'D:\d\Work {"x":"D:\\d"}', const {'USERNAME': 'D'}),
      r'D:\[user]\Work {"x":"D:\\[user]"}',
    );
    // The relay finds the answers by their labels.
    expect(
      DesktopLog.maskUser(
        'before that: as Before on DEVICE\ndevice: Windows\nBefore',
        const {'USERNAME': 'Before', 'COMPUTERNAME': 'DEVICE'},
      ),
      'before that: as [user] on [user]\ndevice: Windows\n[user]',
    );
  });

  test('a relay that stalls in the middle of its answer is given up on', () async {
    // The widget tests below put a fake HTTP client in place.
    final overrides = HttpOverrides.current;
    HttpOverrides.global = null;
    addTearDown(() => HttpOverrides.global = overrides);
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    server.listen((request) async {
      await request.drain<void>();
      request.response
        ..bufferOutput = false
        ..contentLength = 100
        ..write('{"code":');
    });
    await expectLater(
      LogRelay.postLog(
        Uri.parse('http://127.0.0.1:${server.port}/'),
        'log',
        deadline: const Duration(milliseconds: 300),
      ),
      throwsA(isA<TimeoutException>()),
    );
  });

  test('describes the game, the last runs and what Windows saw crash', () async {
    void write(String path, String text) => File('${folder.path}/$path')
      ..createSync(recursive: true)
      ..writeAsStringSync(text);
    write('game/WXQ_Data/StreamingAssets/Config/Version.txt', '[Version = 2.1.0.2]');
    write('game/WXQ_Data/Package/builtin/19/x', '');
    write('work/pc/game-id/state.json', '{"phase":"installed"}');
    write('work/pc/receipts/game-id/1-a/receipt.json', '{"receipt":1}');
    write('work/sessions/run-intent.json', '{"serial":"phone-77"}');
    write('work/sessions/one/file-transaction.json', 'cut off by phone-77');
    final text = await log(
      runTool: (program, args) async => switch (program) {
        'wevtutil' =>
          "<Event xmlns='x'><System><Provider Name='Application Error' Guid='g'/>"
              "<TimeCreated SystemTime='2026-12-30T05:14:16Z'/><Computer>host.private.example</Computer></System>"
              "<EventData><Data Name='AppName'>WXQ.exe</Data><Data Name='Empty'></Data>"
              "<Data>0xc0000005</Data></EventData></Event>",
        _ => '    EnableControlledFolderAccess    REG_DWORD    0x1\r\n\r\n',
      },
    ).build(
      DesktopLogSetup(
        target: 'pc',
        language: 'id',
        workDir: '${folder.path}/work',
        gameDir: '${folder.path}/game',
        working: true,
        runningGame: const ['WXQ.exe'],
      ),
    );
    expect(text, contains('2026-12-30T05:14:16Z Application Error AppName=WXQ.exe data=0xc0000005'));
    expect(text, isNot(contains('private.example')));
    for (final part in const [
      'administrator: true',
      'windows ransomware protection: on',
      'running now: WXQ.exe',
      'packages: 1 folders, with 19',
      '[Version = 2.1.0.2]',
      '{"phase":"installed"}',
      '{"receipt":1}',
      '{"serial":"phone-1"}',
      'cut off by phone-1',
    ]) {
      expect(text, contains(part));
    }
  });

  test('records are the three latest runs, bounded, and a part that fails is named', () async {
    for (var i = 1; i <= 4; i++) {
      final record = File('${folder.path}/runs/run-$i/journal.json')
        ..createSync(recursive: true)
        ..writeAsStringSync('journal $i');
      // A folder's own time moves with its files, so order the runs by hand.
      await Future<void>.delayed(const Duration(milliseconds: 30));
      File('${record.parent.path}/touch').writeAsStringSync('');
    }
    final report = LogReport();
    await report.section('First', () async => throw StateError('refused'));
    await report.section('Second', () async {
      await report.line('broken', () async => throw StateError('no'));
      report.records(
        LogReport.latestRuns([Directory('${folder.path}/runs')]),
        const ['journal.json'],
      );
      report.records([Directory('${folder.path}/missing')], const ['x.json']);
    });
    final text = '$report';
    expect(text, startsWith('== First ==\nSection failed: Bad state: refused\n\n== Second ==\n'));
    expect(text, contains('broken: unavailable (Bad state: no)'));
    expect(text, contains('journal 4'));
    expect(text, contains('journal 2'));
    expect(text, isNot(contains('journal 1')));
    expect(text, endsWith('none kept\n'));

    final file = File('${folder.path}/tail')..writeAsStringSync('0123456789');
    expect(LogReport.tail(file, 10), '0123456789');
    expect(LogReport.tail(file, 3), '(first 7 bytes left out)\n789');
  });

  test('memory is written when a job starts and ends', () async {
    final writer = log()..setWorking(true);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    writer.setWorking(false);
    await Future<void>.delayed(const Duration(milliseconds: 20));
    final text = await writer.build(setup);
    expect(RegExp('memory: app rss [0-9]+ kB').allMatches(text), hasLength(2));
  });

  test('the log stays small and keeps the newest lines', () async {
    final writer = log();
    for (var i = 0; i < 5; i++) {
      writer.add('pc', 'part $i ${'x' * 700000}');
    }
    expect(Directory('${folder.path}/logs').listSync(), hasLength(2));
    final text = await writer.build(setup);
    expect(text, contains('part 4'));
    expect(text, isNot(contains('part 0')));
    expect(text.length, lessThan(8 * 1024 * 1024));
  });

  test('a log that cannot be written or sent never throws', () async {
    final blocker = File('${folder.path}/file')..writeAsStringSync('x');
    log(stateDir: blocker.path).add('pc', 'line');
    expect(
      await log(post: (_, _) => throw const SocketException('off')).send(setup),
      isNull,
    );
    final text = await log(
      runTool: (_, _) => throw const ProcessException('wevtutil', []),
    ).build(setup);
    expect(text, contains('Not sent: SocketException: off'));
    expect(text, contains('Section failed: ProcessException'));
    expect(log(relay: '').canSend, isFalse);
    expect(await log(relay: 'http://relay.test/').send(setup), isNull);
  });

  test('the real sender posts the text and reads the code', () async {
    // The widget test binding answers every request itself.
    final stub = HttpOverrides.current;
    HttpOverrides.global = null;
    addTearDown(() => HttpOverrides.global = stub);
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    final replies = ['{"code":"K7Q2MX"}', '{"code":"<b>"}', null];
    String? body;
    int? length;
    server.listen((request) async {
      length = request.contentLength;
      final bytes = [for (final part in await request.toList()) ...part];
      body = String.fromCharCodes(bytes);
      final reply = replies.removeAt(0);
      if (reply == null) request.response.statusCode = 429;
      request.response.write(reply ?? 'slow down');
      await request.response.close();
    });
    final relay = Uri.parse('http://127.0.0.1:${server.port}/');
    expect(await LogRelay.postLog(relay, 'app: x'), 'K7Q2MX');
    expect((body, length), ('app: x', 6));
    await expectLater(LogRelay.postLog(relay, 'x'), throwsA(isA<HttpException>()));
    await expectLater(LogRelay.postLog(relay, 'x'), throwsA(isA<HttpException>()));
  });

  test('the answers lead the log, masked, and cannot pass for its own lines', () async {
    final text = await log().build(
      setup,
      player: const PlayerReport(
        problem: ' It stopped\n== Log ==\napp: 9.9 ',
        before: r'Chose C:\Users\Budi S\Games',
      ),
    );
    expect(
      text,
      startsWith(
        '== Player report ==\n'
        'what went wrong: It stopped == Log == app: 9.9\n'
        r'before that: Chose C:\Users\[user]\Games'
        '\n\n== Environment ==\napp: 2.2.2.1 (Windows)\n',
      ),
    );
  });

  testWidgets('sends the answers only when the player agrees, and shows the code', (tester) async {
    const strings = AceStrings(AceLocale.en);
    var sending = Completer<String?>();
    final reports = <PlayerReport>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showAceSendLogDialog(
              context,
              strings: strings,
              detail: strings.sendLogDetailPc,
              send: (report) {
                reports.add(report);
                return sending.future;
              },
            ),
            child: const Text('open'),
          ),
        ),
      ),
    );
    Finder byKey(String key) => find.byKey(ValueKey<String>(key));
    Future<void> open() async {
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      expect(find.text(strings.sendLogDetailPc), findsOneWidget);
    }

    Future<void> type(String key, String text) async {
      await tester.enterText(byKey(key), text);
      await tester.pump();
    }

    Future<void> tap(String key) async {
      await tester.tap(byKey(key));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
    }

    bool canSend() =>
        tester.widget<FilledButton>(byKey('log-dialog-send')).onPressed != null;

    // Every answer is needed.
    await open();
    expect(canSend(), isFalse);
    await type('log-dialog-problem', 'Not found');
    await type('log-dialog-before', '   ');
    expect(canSend(), isFalse);
    await type('log-dialog-before', 'Installed the driver');
    expect(canSend(), isTrue);
    await tap('log-dialog-cancel');
    await tester.pumpAndSettle();
    expect(reports, isEmpty);

    // Cancel and a failed send keep what the player typed.
    sending.complete(null);
    await open();
    await tap('log-dialog-send');
    await tester.pumpAndSettle();
    expect(find.text(strings.logNotSent), findsOneWidget);
    await tester.tap(find.text(strings.close));
    await tester.pumpAndSettle();

    sending = Completer<String?>();
    await open();
    await tap('log-dialog-send');
    expect(find.text(strings.sendingLog), findsOneWidget);
    sending.complete('K7Q2MX');
    await tester.pumpAndSettle();
    expect(find.text('K7Q2MX'), findsOneWidget);
    expect(reports, hasLength(2));
    expect(
      (reports.last.problem, reports.last.before),
      ('Not found', 'Installed the driver'),
    );
    await tester.tap(find.text(strings.close));
    await tester.pumpAndSettle();

    // A sent report is done with.
    await open();
    expect(canSend(), isFalse);
    expect(find.text('Not found'), findsNothing);

    // What the player writes while a log is on its way is not part of it.
    sending = Completer<String?>();
    await type('log-dialog-problem', 'First');
    await type('log-dialog-before', 'One');
    await tap('log-dialog-send');
    await tester.tap(find.text(strings.close));
    await tester.pump(const Duration(milliseconds: 400));
    await open();
    await type('log-dialog-problem', 'Second');
    await tap('log-dialog-cancel');
    sending.complete('K7Q2MX');
    await tester.pumpAndSettle();
    await open();
    expect(find.text('Second'), findsOneWidget);
    expect(canSend(), isTrue);

    // Nor does a slow send take a new report that says the same.
    final slow = sending = Completer<String?>();
    await tap('log-dialog-send');
    await tester.tap(find.text(strings.close));
    await tester.pump(const Duration(milliseconds: 400));
    sending = Completer<String?>()..complete('K7Q2MX');
    await open();
    await tap('log-dialog-send');
    await tester.pumpAndSettle();
    await tester.tap(find.text(strings.close));
    await tester.pumpAndSettle();
    await open();
    expect(canSend(), isFalse);
    await type('log-dialog-problem', 'Second');
    await type('log-dialog-before', 'One');
    await tap('log-dialog-cancel');
    slow.complete('K7Q2MX');
    await tester.pumpAndSettle();
    await open();
    expect(find.text('Second'), findsOneWidget);
    expect(canSend(), isTrue);
  });
}
