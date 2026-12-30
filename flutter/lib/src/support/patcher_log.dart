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

/// Take a phone's serial number out of a log: adb names the phone by it, and so do run records.
String maskPhoneSerial(String log) {
  final serials = {
    for (final match in RegExp(
      '"serial"\\s*:\\s*"([^"]{4,})"|device \'([^\']{4,})\'',
    ).allMatches(log))
      match[1] ?? match[2]!,
  };
  return serials.fold(
    log,
    (text, serial) => text.replaceAll(serial, '[phone]'),
  );
}
