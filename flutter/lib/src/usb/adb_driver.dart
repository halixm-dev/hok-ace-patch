import 'dart:async';
import 'dart:io';

import '../bridge/bridge_client.dart';

const String adbDriverInstallerUrl =
    'https://github.com/koush/adb.clockworkmod.com/releases/download/v1.0.0/UniversalAdbDriverSetup.msi';
const String adbDriverInstallerSha256 =
    '4e77e303bba6cf84588bdb6da91f7a875d406f7930cbe9f4d2aae0b643c0c928';
const int adbDriverMaxBytes = 20 * 1024 * 1024;
const Set<int> adbDriverRestartCodes = {1641, 3010};
const Set<int> adbDriverCancelledCodes = {1223, 1602};

enum AdbDriverOutcome { installed, restart, cancelled, failed }

AdbDriverOutcome adbDriverOutcomeForCode(int code) {
  if (code == 0) {
    return AdbDriverOutcome.installed;
  }
  if (adbDriverRestartCodes.contains(code)) {
    return AdbDriverOutcome.restart;
  }
  if (adbDriverCancelledCodes.contains(code)) {
    return AdbDriverOutcome.cancelled;
  }
  return AdbDriverOutcome.failed;
}

abstract interface class AdbDriverInstaller {
  Future<int> install();
}

typedef AdbProcessRunner = Future<int> Function(
  String executable,
  List<String> arguments,
);

class WindowsAdbDriverInstaller implements AdbDriverInstaller {
  WindowsAdbDriverInstaller({
    required this.bridge,
    Uri? url,
    this.expectedSha256 = adbDriverInstallerSha256,
    this.maxBytes = adbDriverMaxBytes,
    this.timeout = const Duration(seconds: 30),
    AdbProcessRunner? runProcess,
  })  : url = url ?? Uri.parse(adbDriverInstallerUrl),
        _runProcess = runProcess ?? _defaultRunProcess;

  final BridgeClient bridge;
  final Uri url;
  final String expectedSha256;
  final int maxBytes;
  final Duration timeout;
  final AdbProcessRunner _runProcess;

  static Future<int> _defaultRunProcess(
    String executable,
    List<String> arguments,
  ) async {
    final result = await Process.run(executable, arguments);
    return result.exitCode;
  }

  @override
  Future<int> install() async {
    final tempDir = await Directory.systemTemp.createTemp('hok-ace-adb-driver-');
    try {
      final installer = File(
        '${tempDir.path}${Platform.pathSeparator}UniversalAdbDriverSetup.msi',
      );
      final client = HttpClient()..connectionTimeout = timeout;
      try {
        final request = await client.getUrl(url).timeout(timeout);
        final response = await request.close().timeout(timeout);
        if (response.statusCode != HttpStatus.ok) {
          throw HttpException(
            'Unexpected HTTP status ${response.statusCode}',
            uri: url,
          );
        }
        final sink = installer.openWrite();
        var total = 0;
        try {
          await for (final chunk in response.timeout(timeout)) {
            total += chunk.length;
            if (total > maxBytes) {
              throw const FormatException('Installer exceeds maximum size');
            }
            sink.add(chunk);
          }
          await sink.flush();
        } finally {
          await sink.close();
        }
      } finally {
        client.close(force: true);
      }

      final digest = await bridge.sha256File(installer.path);
      if (digest.toLowerCase() != expectedSha256.toLowerCase()) {
        throw const FormatException('Installer SHA-256 mismatch');
      }

      final systemRoot = Platform.environment['SystemRoot'] ?? r'C:\Windows';
      final sep = Platform.pathSeparator;
      final msiexec = '$systemRoot${sep}System32${sep}msiexec.exe';
      return await _runProcess(
        msiexec,
        ['/i', installer.path, '/norestart'],
      );
    } finally {
      try {
        await tempDir.delete(recursive: true);
      } catch (_) {
        // Best-effort cleanup of the temp directory.
      }
    }
  }
}
