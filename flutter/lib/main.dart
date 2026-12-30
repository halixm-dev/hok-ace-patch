import 'dart:async';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/material.dart';

import 'src/app/font_licenses.dart';
import 'src/app/hok_ace_app.dart';
import 'src/bridge/bridge_client.dart';
import 'src/platform/windows_host.dart';
import 'src/settings/app_settings.dart';
import 'src/support/desktop_log.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  registerFontLicenses();
  final host = MethodChannelHostPlatform();
  final desktopLog = Platform.isWindows
      ? DesktopLog.forApp(AppEnvironment.detect(), host)
      : null;
  if (desktopLog != null) {
    _logCrashes(desktopLog);
  }
  runApp(
    HokAceApp(bridge: LiveBridgeClient(), host: host, desktopLog: desktopLog),
  );
}

/// Keeps what an error said, for a log sent after the patcher is opened again.
void _logCrashes(DesktopLog log) {
  log.add('app', 'Opened ${log.appVersion}');
  unawaited(log.sampleMemory());
  final report = FlutterError.onError;
  FlutterError.onError = (details) {
    log.add('error', '${details.exceptionAsString()}\n${details.stack}');
    report?.call(details);
  };
  PlatformDispatcher.instance.onError = (error, stack) {
    log.add('error', '$error\n$stack');
    return false;
  };
}
