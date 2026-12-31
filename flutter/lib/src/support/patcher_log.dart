import 'dart:convert';
import 'dart:io';

/// Posts [content] to a relay and returns the code that names it there.
typedef LogPost = Future<String> Function(Uri relay, String content);

/// The log relay (`tools/log_relay`) behind **Send log** on Android and Windows. It passes a log to the
/// patcher's Discord server, where other people can read it, so a log is masked before it gets here.
class LogRelay {
  const LogRelay({
    this.address = const String.fromEnvironment('HOKACE_LOG_RELAY'),
    this.post = postLog,
  });

  final String address;
  final LogPost post;

  /// Whether this build knows the relay. Without it the app does not offer Send log.
  bool get available => address.startsWith('https://');

  Future<String> send(String log) => post(Uri.parse(address), log);

  /// Exactly one request, never redirected: the log goes to the relay or nowhere.
  /// [deadline] covers the wait for the answer and then the read of it, so a stalled relay cannot keep
  /// Send log busy.
  static Future<String> postLog(
    Uri relay,
    String content, {
    Duration deadline = const Duration(seconds: 45),
  }) async {
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 15);
    try {
      final body = utf8.encode(content);
      final request = await client.postUrl(relay);
      request
        ..followRedirects = false
        ..headers.contentType = ContentType('text', 'plain', charset: 'utf-8')
        ..contentLength = body.length
        ..add(body);
      final response = await request.close().timeout(deadline);
      final answer = await utf8.decodeStream(response).timeout(deadline);
      if (response.statusCode != HttpStatus.ok) {
        throw HttpException('Log relay answered ${response.statusCode}');
      }
      final code = (jsonDecode(answer) as Map<String, dynamic>)['code'];
      if (code is! String || !RegExp(r'^[A-Z2-9]{6}$').hasMatch(code)) {
        throw const HttpException('Log relay answered without a code');
      }
      return code;
    } finally {
      client.close(force: true);
    }
  }
}

/// The layout of a log on Android and Windows: titled sections of `key: value` lines and records. Every
/// part is best-effort, so one that fails is named and never costs the rest of the log. `DiagnosticReport.kt`
/// writes the sections only Android can answer in the same layout.
class LogReport {
  final StringBuffer _text = StringBuffer();

  Future<void> section(String title, Future<void> Function() body) async {
    if (_text.isNotEmpty) {
      _text.writeln();
    }
    _text.writeln('== $title ==');
    try {
      await body();
    } catch (error) {
      _text.writeln('Section failed: $error');
    }
  }

  Future<void> line(String key, Future<Object?> Function() value) async {
    String text;
    try {
      text = '${await value()}';
    } catch (error) {
      text = 'unavailable ($error)';
    }
    _text.writeln('$key: $text');
  }

  void write(String text) => _text.writeln(text.trimRight());

  /// The newest [limit] folders directly inside [parents]. Links are never followed.
  static List<Directory> latestRuns(
    Iterable<Directory> parents, {
    int limit = 3,
  }) {
    final runs = <(DateTime, Directory)>[];
    for (final parent in parents) {
      if (!FileSystemEntity.isDirectorySync(parent.path) ||
          FileSystemEntity.isLinkSync(parent.path)) {
        continue;
      }
      for (final run in parent.listSync(followLinks: false)) {
        if (run is Directory) {
          runs.add((run.statSync().modified, run));
        }
      }
    }
    runs.sort((a, b) => b.$1.compareTo(a.$1));
    return [for (final run in runs.take(limit)) run.$2];
  }

  /// What the files of [names] in [folders] say, unvalidated; each is bounded and links are only named.
  void records(Iterable<Directory> folders, Iterable<String> names) {
    var any = false;
    for (final folder in folders) {
      for (final name in names) {
        final path = '${folder.path}${Platform.pathSeparator}$name';
        final type = FileSystemEntity.typeSync(path, followLinks: false);
        if (type == FileSystemEntityType.notFound ||
            type == FileSystemEntityType.directory) {
          continue;
        }
        any = true;
        _text.writeln('--- $path ---');
        if (type == FileSystemEntityType.link) {
          _text.writeln('skipped link');
          continue;
        }
        try {
          write(tail(File(path), 128 * 1024));
        } catch (error) {
          _text.writeln('unreadable: $error');
        }
      }
    }
    if (!any) {
      _text.writeln('${names.join(', ')}: none kept');
    }
  }

  /// The last [limit] bytes of [file], which says when it was cut.
  static String tail(File file, int limit) {
    final input = file.openSync();
    try {
      final length = input.lengthSync();
      final cut = length > limit ? length - limit : 0;
      input.setPositionSync(cut);
      final text = utf8.decode(
        input.readSync(length - cut),
        allowMalformed: true,
      );
      return cut > 0 ? '(first $cut bytes left out)\n$text' : text;
    } finally {
      input.closeSync();
    }
  }

  @override
  String toString() => _text.toString();
}

/// Take phones' serial numbers and local network addresses out of a log: adb names phones by them, run
/// records name the player's own, and mDNS names every phone on the same Wi-Fi. Each phone or address keeps
/// one label through the log (`phone-1`, `address-1`); ports, connection states and this device's own
/// loopback stay.
String maskPhones(String log) {
  final phones = <String, String>{};
  final hosts = <String>{};
  for (final match in _serial.allMatches(log)) {
    final name = [
      for (var group = 1; group <= match.groupCount; group++) match[group],
    ].nonNulls.first;
    final parts = _wirelessName.firstMatch(name)!;
    final serial = parts[1] ?? parts[2]!;
    // Over Wi-Fi adb names a phone by its address, which is masked below and keeps its port.
    final host = _host.firstMatch(serial)?[1] ?? '';
    final address = InternetAddress.tryParse(host);
    if (address == null) {
      phones.putIfAbsent(serial, () => 'phone-${phones.length + 1}');
    } else if (!address.isLoopback) {
      hosts.add(host);
    }
  }
  var maskSerials = (String text) => text;
  if (phones.isNotEmpty) {
    // The longer serial first, in case another one starts it.
    final serials = phones.keys.toList()
      ..sort((a, b) => b.length.compareTo(a.length));
    final any = serials.map(RegExp.escape).join('|');
    // A shorter one is also part of ordinary words, so only a wireless debugging name gives it away.
    final long = serials.where((serial) => serial.length >= 4);
    final serial = RegExp(
      [
        'adb-($any)-[A-Za-z0-9]{6}(?![A-Za-z0-9])',
        '(?<=adb-)($any)(?=\\._adb)',
        ...long.map(RegExp.escape),
      ].join('|'),
    );
    maskSerials = (text) => text.replaceAllMapped(
      serial,
      (match) => phones[match[1] ?? match[2] ?? match[0]]!,
    );
  }
  final addresses = <String, String>{};
  final known = hosts.map(RegExp.escape).join('|');
  final address = hosts.isEmpty
      ? _address
      : RegExp(
          '${_address.pattern}|(?<![\\d:]|\\d\\.)(?:$known)(?!\\w|\\.\\d)',
          caseSensitive: false,
        );
  // Serial numbers only between the addresses: a neighbour can call its phone `fe80`.
  return log.splitMapJoin(
    address,
    onMatch: (match) {
      // One address has several spellings in IPv6.
      final address = InternetAddress.tryParse(match[0]!)?.rawAddress;
      return address == null
          ? maskSerials(match[0]!)
          : addresses.putIfAbsent(
              address.join('.'),
              () => 'address-${addresses.length + 1}',
            );
    },
    onNonMatch: maskSerials,
  );
}

/// Where a log names a phone. Records and command output can also sit inside a JSON string, escaped.
final RegExp _serial = RegExp(
  [
    // Run records, and a target printed in an error.
    r'''\\?["']serial\\?["']\s*:\s*\\?["']([^"'\\\s[\]]{4,})''',
    // adb's errors, and the command of one that timed out.
    r"device '([^'\s[\]]{4,})'",
    r"'-s', '([^'\s]{4,})'",
    r'error_run_ambiguous: ([\w.:-]{4,})(?![\w.:\\/-])',
    // A row of `adb devices`, then of `adb devices -l`.
    '(?:^|\\\\[nrt]|[\\s"\'])([\\w.:-]{4,})(?:\\t|\\\\t)(?:$_states)\\b',
    '(?:^|\\\\[nrt]|[\\s"\'])([\\w.:-]{4,})[ \\t]+(?:$_states)[ \\t]+(?:usb|product|model|transport_id):',
    // Wireless debugging: what `AdbMdns.kt` traces, a full service name, and `adb-<serial>-<6 characters>`.
    r'mDNS names (\S{4,}) at ',
    r'(?:(?<![\w.\\-])|(?<=\\[nrt]))([\w.-]{4,})\._adb(?:-tls-(?:connect|pairing))?\._tcp',
    r'(?:(?<![\w-])|(?<=\\[nrt]))(adb-[\w.:-]{4,}-[A-Za-z0-9]{6})(?![\w-])',
  ].join('|'),
  multiLine: true,
);

const String _states =
    'device|offline|unauthorized|authorizing|connecting|recovery|rescue|sideload|bootloader|host|no permissions';

/// The serial number in a wireless debugging name (1), or the name itself (2).
final RegExp _wirelessName = RegExp(
  r'^(?:adb-(.+?)(?:-[A-Za-z0-9]{6})?|(.+?))(?:\._adb\S*)?$',
);

/// The address in what adb calls a phone over Wi-Fi: `<address>:<port>`, with IPv6 in brackets.
final RegExp _host = RegExp(
  r'^\[?([\da-f:.]+?)(?:%\w+)?\]?(?::\d{1,5})?$',
  caseSensitive: false,
);

/// Private IPv4, and any IPv6 but loopback and multicast: a public IPv6 address names a home just as well.
/// Version numbers look like IPv4, so public IPv4 stays unless adb names a phone by it, and so does `10.`
/// after a version word.
final RegExp _address = RegExp(
  [
    r'(?<!\d|\d\.)(?:10\.(?<!version\w{0,16}\W{0,4}10\.|\bv ?10\.)\d{1,3}|192\.168|169\.254|172\.(?:1[6-9]|2\d|3[01])|'
        r'100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7]))\.\d{1,3}\.\d{1,3}(?!\d|\.\d)',
    r'(?:(?<![\w:])|(?<=\\[nrt]))(?:[23][\da-f]{3}|fe[89ab][\da-f]|f[cd][\da-f]{2})(?:::?[\da-f]{1,4}){1,7}(?:::)?(?!\w|\.\d)',
    // IPv4 in the hexadecimal spelling of IPv6; the dotted one is IPv4 above.
    r'(?:(?<![\w:])|(?<=\\[nrt]))::ffff:(?!7f[\da-f]{2}:)[\da-f]{1,4}:[\da-f]{1,4}(?!\w|:[\da-f]|\.\d)',
  ].join('|'),
  caseSensitive: false,
);
