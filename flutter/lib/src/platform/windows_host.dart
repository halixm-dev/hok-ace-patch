import 'dart:io';

import 'package:flutter/services.dart';

typedef SystemStatus = ({int totalMemory, int availableMemory, bool elevated});

abstract interface class HostPlatform {
  Future<String?> pickDirectory({
    required String title,
    required String initialDir,
  });

  Future<int?> freeSpaceBytes(String path);

  /// Memory in bytes, and whether the patcher runs as administrator; null where the host cannot say.
  Future<SystemStatus?> systemStatus();

  Future<void> setPreventClose(bool prevent);

  Future<void> closeWindow();

  Future<bool> openUrl(String url);

  void setOnCloseRequested(VoidCallback? callback);
}

class MethodChannelHostPlatform implements HostPlatform {
  MethodChannelHostPlatform() {
    _channel.setMethodCallHandler(_handleCall);
  }

  static const MethodChannel _channel = MethodChannel('hokace/windows_host');
  VoidCallback? _onCloseRequested;

  Future<dynamic> _handleCall(MethodCall call) async {
    if (call.method == 'onCloseRequested') {
      _onCloseRequested?.call();
    }
    return null;
  }

  @override
  Future<String?> pickDirectory({
    required String title,
    required String initialDir,
  }) async {
    if (!Platform.isWindows) {
      return null;
    }
    return _channel.invokeMethod<String>('pickDirectory', {
      'title': title,
      'initialDir': initialDir,
    });
  }

  @override
  Future<SystemStatus?> systemStatus() async {
    if (!Platform.isWindows) {
      return null;
    }
    final status = await _channel.invokeMapMethod<String, Object>('systemStatus');
    return status == null
        ? null
        : (
            totalMemory: status['totalMemory']! as int,
            availableMemory: status['availableMemory']! as int,
            elevated: status['elevated']! as bool,
          );
  }

  @override
  Future<int?> freeSpaceBytes(String path) async {
    if (!Platform.isWindows) {
      return null;
    }
    return _channel.invokeMethod<int>('freeSpaceBytes', {'path': path});
  }

  @override
  Future<void> setPreventClose(bool prevent) async {
    if (!Platform.isWindows) {
      return;
    }
    await _channel.invokeMethod<bool>('setPreventClose', {'prevent': prevent});
  }

  @override
  Future<void> closeWindow() async {
    if (!Platform.isWindows) {
      return;
    }
    await _channel.invokeMethod<bool>('closeWindow');
  }

  @override
  Future<bool> openUrl(String url) async {
    if (!Platform.isWindows) {
      return false;
    }
    final opened = await _channel.invokeMethod<bool>('openUrl', {'url': url});
    return opened ?? false;
  }

  @override
  void setOnCloseRequested(VoidCallback? callback) {
    _onCloseRequested = callback;
  }
}
