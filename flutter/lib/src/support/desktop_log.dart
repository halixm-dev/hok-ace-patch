import 'dart:async';
import 'dart:io';

import '../platform/windows_host.dart';
import '../settings/app_settings.dart';
import '../shared/time_format.dart';
import 'patcher_log.dart';

/// Runs a Windows tool and returns what it printed.
typedef RunTool = Future<String> Function(String program, List<String> args);

/// What the log says about the player's setup when it is sent.
class DesktopLogSetup {
  const DesktopLogSetup({
    required this.target,
    required this.language,
    required this.workDir,
    required this.working,
    this.gameDir,
    this.runningGame = const [],
  });

  final String target;
  final String language;
  final String workDir;
  final bool working;
  final String? gameDir;

  /// Game and launcher programs that run now.
  final List<String> runningGame;
}

/// The Windows patcher's log. Job lines and memory readings go to disk at once, so they survive a patcher
/// that closes by itself; what Windows and the last runs can tell is added when the log is sent. All of
/// it is best-effort: a full or protected drive never stops the work it describes.
class DesktopLog {
  DesktopLog({
    required this.stateDir,
    required this.appVersion,
    this.relay = const LogRelay(),
    HostPlatform? host,
    RunTool? runTool,
    Map<String, String>? environment,
  }) : _host = host,
       _runTool = runTool ?? _run,
       _environment = environment ?? Platform.environment;

  factory DesktopLog.forApp(AppEnvironment app, HostPlatform host) => DesktopLog(
    stateDir: app.effectiveStateDir,
    appVersion: app.appVersion,
    host: host,
  );

  final String stateDir;
  final String appVersion;
  final LogRelay relay;
  final HostPlatform? _host;
  final RunTool _runTool;
  final Map<String, String> _environment;
  Timer? _sampler;

  static const int _maxBytes = 1024 * 1024;

  bool get canSend => relay.available;

  File _file(String name) => File(_join([stateDir, 'logs', name]));

  void add(String source, String line) {
    try {
      final file = _file('patcher.log');
      file.parent.createSync(recursive: true);
      if (file.existsSync() && file.lengthSync() > _maxBytes) {
        file.renameSync(_file('patcher.log.1').path);
      }
      // Flushed line by line: the last one before a crash is the useful one.
      file.writeAsStringSync(
        '${logStamp(DateTime.now())} $source: ${line.trim()}\n',
        mode: FileMode.append,
        flush: true,
      );
    } catch (_) {
      // Best-effort.
    }
  }

  /// Marks a close that was asked for. An `Opened` without one before the next may have ended by itself.
  void addClose({required bool updating, required bool working}) => add(
    'app',
    updating
        ? 'Closed for an update'
        : working
        ? 'Close asked while working'
        : 'Closed',
  );

  /// Write a memory reading now and then while a job runs, as `RunMemory.kt` does on Android.
  void setWorking(bool working) {
    if (working == (_sampler != null)) {
      return;
    }
    _sampler?.cancel();
    _sampler = working
        ? Timer.periodic(
            const Duration(seconds: 15),
            (_) => unawaited(sampleMemory()),
          )
        : null;
    unawaited(sampleMemory());
  }

  Future<void> sampleMemory() async {
    try {
      add(
        'memory',
        'app rss ${ProcessInfo.currentRss ~/ 1024} kB, '
            'peak ${ProcessInfo.maxRss ~/ 1024} kB; PC ${await _memory()}',
      );
    } catch (_) {
      // Evidence only.
    }
  }

  Future<String> _memory() async {
    final status = await _host?.systemStatus();
    return status == null
        ? 'unknown'
        : 'total ${status.totalMemory}, available ${status.availableMemory}';
  }

  /// The log as it leaves this PC.
  Future<String> build(DesktopLogSetup setup, {PlayerReport? player}) async {
    final report = LogReport();
    await report.section('Environment', () => _describe(report, setup));
    await report.section('Previous app crashes and hangs', () async {
      report.write(crashes(await _runTool('wevtutil', _crashQuery)));
    });
    if (setup.gameDir case final game?) {
      await report.section('Game', () => _describeGame(report, game, setup));
    }
    await report.section('Latest runs (unvalidated records)', () async {
      final pc = _join([setup.workDir, 'pc']);
      report.records(LogReport.latestRuns([Directory(pc)], limit: 5), const [
        'state.json',
      ]);
      report.records(
        LogReport.latestRuns(
          LogReport.latestRuns([Directory(_join([pc, 'receipts']))]),
        ),
        const ['receipt.json'],
      );
      final sessions = Directory(_join([setup.workDir, 'sessions']));
      report.records([Directory(stateDir)], const ['unfinished-runs.json']);
      report.records([sessions], const ['run-intent.json']);
      report.records(LogReport.latestRuns([sessions]), const [
        'file-transaction.json',
        'apk-journal.json',
        'completion-receipt.json',
      ]);
    });
    await report.section('Log', () async {
      for (final name in const ['patcher.log.1', 'patcher.log']) {
        final file = _file(name);
        if (file.existsSync()) {
          report.write(LogReport.tail(file, 2 * _maxBytes));
        }
      }
    });
    return maskUser(maskPhones('${player ?? ''}$report'), _environment);
  }

  Future<void> _describe(LogReport report, DesktopLogSetup setup) async {
    // The relay shows the first lines of these names in Discord.
    await report.line('app', () async => '$appVersion (Windows)');
    await report.line(
      'device',
      () async =>
          '${Platform.operatingSystemVersion}, '
          '${Platform.numberOfProcessors} threads, '
          '${_environment['PROCESSOR_IDENTIFIER'] ?? 'unknown processor'}',
    );
    await report.line('memory', _memory);
    await report.line('sent', () async => logStamp(DateTime.now()));
    await report.line('windows language', () async => Platform.localeName);
    await report.line(
      'administrator',
      () async => (await _host?.systemStatus())?.elevated ?? 'unknown',
    );
    await report.line('app folder', () async => Platform.resolvedExecutable);
    await report.line('target', () async => setup.target);
    await report.line('patch language', () async => setup.language);
    await report.line('action running', () async => setup.working);
    await report.line('working folder', () async => setup.workDir);
    await report.line(
      'free on working drive',
      () async => '${await _host?.freeSpaceBytes(setup.workDir)} bytes',
    );
    await report.line(
      'windows ransomware protection',
      () async =>
          (await _runTool('reg', const [
            'query',
            r'HKLM\SOFTWARE\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access',
            '/v',
            'EnableControlledFolderAccess',
          ])).trimRight().endsWith('0x1')
          ? 'on'
          : 'off',
    );
  }

  Future<void> _describeGame(
    LogReport report,
    String game,
    DesktopLogSetup setup,
  ) async {
    await report.line('folder', () async => game);
    await report.line(
      'free on game drive',
      () async => '${await _host?.freeSpaceBytes(game)} bytes',
    );
    await report.line(
      'running now',
      () async => setup.runningGame.isEmpty
          ? 'no game or launcher'
          : setup.runningGame.join(', '),
    );
    final data = _join([game, 'WXQ_Data']);
    await report.line('packages', () async {
      final names = [
        for (final entry in Directory(
          _join([data, 'Package', 'builtin']),
        ).listSync(followLinks: false))
          if (entry is Directory) entry.uri.pathSegments.reversed.skip(1).first,
      ];
      // The patch lives in the short-named ones; the rest are hundreds of art packages.
      final short = names.where((name) => name.length < 3).toList()..sort();
      return '${names.length} folders, with ${short.join(' ')}';
    });
    report.records(
      [Directory(_join([data, 'StreamingAssets', 'Config'])), Directory(game)],
      const ['Version.txt', 'launcherConfig.json'],
    );
  }

  /// Send the log. Returns its code, or null when it was not sent.
  Future<String?> send(DesktopLogSetup setup, {PlayerReport? player}) async {
    if (!canSend) {
      return null;
    }
    try {
      return await relay.send(await build(setup, player: player));
    } catch (error) {
      add('log', 'Not sent: $error');
      return null;
    }
  }

  static const List<String> _crashQuery = [
    'qe',
    'Application',
    "/q:*[System[Provider[@Name='Application Error' or @Name='Application Hang']] and "
        "EventData[Data='hokace_patcher.exe' or Data='hokace-cli.exe' or Data='WXQ.exe']]",
    '/c:10',
    '/rd:true',
    '/f:xml',
  ];

  /// One line for each crash or hang in Windows' event XML. The computer and account it names stay out.
  static String crashes(String events) {
    final lines = [
      for (final event in RegExp(
        r'<Event .*?</Event>',
        dotAll: true,
      ).allMatches(events))
        [
          RegExp(r"SystemTime='([^']*)'").firstMatch(event[0]!)?[1],
          RegExp(r"Provider Name='([^']*)'").firstMatch(event[0]!)?[1],
          for (final data in RegExp(
            r"<Data(?: Name='([^']*)')?>([^<]*)</Data>",
          ).allMatches(event[0]!))
            if (data[2]!.trim().isNotEmpty)
              '${data[1] ?? 'data'}=${data[2]!.trim()}',
        ].nonNulls.join(' '),
    ];
    return lines.isEmpty ? 'none recorded' : lines.join('\n');
  }

  static final RegExp _userFolder = RegExp(
    r'''([a-z]:[\\/]+users[\\/]+)[^\\/:*?"'<>|\r\n]+''',
    caseSensitive: false,
  );

  /// The lines the relay shows in Discord. An account can be called `Before`.
  static const String _relayLabels =
      'what went wrong|before that|app|device|memory';

  /// Hide who is signed in to Windows and the PC's name. Other members of the Discord server can read a
  /// sent log, and folder paths hold the account name, which is often the person's own.
  static String maskUser(String text, Map<String, String> environment) {
    var masked = text.replaceAllMapped(
      _userFolder,
      (match) => '${match[1]}[user]',
    );
    // The longer name first: masking `Li` would otherwise leave the rest of `LI-PC`.
    final names = [
      environment['USERNAME'] ?? '',
      environment['COMPUTERNAME'] ?? '',
    ]..sort((a, b) => b.length.compareTo(a.length));
    for (final name in names.where((name) => name.isNotEmpty)) {
      // Whole words only, and never the letter of a drive or a label the relay looks for.
      masked = masked.replaceAllMapped(
        RegExp(
          '^(?:$_relayLabels): |(?<!\\w)(${RegExp.escape(name)})(?!\\w|:[\\\\/])',
          caseSensitive: false,
          multiLine: true,
        ),
        (match) => match[1] == null ? match[0]! : '[user]',
      );
    }
    return masked;
  }

  static String _join(List<String> parts) => parts.join(Platform.pathSeparator);

  static Future<String> _run(String program, List<String> args) async {
    final root = Platform.environment['SystemRoot'] ?? r'C:\Windows';
    final result = await Process.run(
      '$root\\System32\\$program.exe',
      args,
    ).timeout(const Duration(seconds: 10));
    return '${result.stdout}';
  }
}
