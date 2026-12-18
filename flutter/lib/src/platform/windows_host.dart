import 'dart:io';

import 'package:flutter/services.dart';

abstract interface class HostPlatform {
  Future<String?> pickDirectory({
    required String title,
    required String initialDir,
  });

  Future<String?> saveFile({
    required String title,
    required String initialFile,
    required String defaultExt,
  });

  Future<int?> freeSpaceBytes(String path);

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
  Future<String?> saveFile({
    required String title,
    required String initialFile,
    required String defaultExt,
  }) async {
    if (!Platform.isWindows) {
      return null;
    }
    return _channel.invokeMethod<String>('saveFile', {
      'title': title,
      'initialFile': initialFile,
      'defaultExt': defaultExt,
    });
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
