import 'dart:async';

import 'package:flutter/services.dart';

/// Supported shell providers on Android.
enum ShellProviderKind {
  wireless('wireless'),
  shizuku('shizuku'),
  root('root');

  const ShellProviderKind(this.key);

  final String key;

  static ShellProviderKind fromKey(String key) {
    return ShellProviderKind.values.firstWhere(
      (value) => value.key == key,
      orElse: () => ShellProviderKind.wireless,
    );
  }
}

/// Snapshot of Android device & provider readiness.
class ProviderEnvironment {
  const ProviderEnvironment({
    required this.sdkInt,
    required this.release,
    required this.manufacturer,
    required this.model,
    required this.shizukuInstalled,
    required this.shizukuAlive,
    required this.shizukuPermission,
    required this.shizukuUid,
    required this.wifiConnected,
    required this.wirelessPaired,
    required this.wirelessSwitchedOn,
  });

  factory ProviderEnvironment.fromMap(Map<Object?, Object?> raw) {
    return ProviderEnvironment(
      sdkInt: (raw['sdkInt'] as int?) ?? 0,
      release: (raw['release'] as String?) ?? '',
      manufacturer: (raw['manufacturer'] as String?) ?? '',
      model: (raw['model'] as String?) ?? '',
      shizukuInstalled: (raw['shizukuInstalled'] as bool?) ?? false,
      shizukuAlive: (raw['shizukuAlive'] as bool?) ?? false,
      shizukuPermission: (raw['shizukuPermission'] as bool?) ?? false,
      shizukuUid: (raw['shizukuUid'] as int?) ?? -1,
      wifiConnected: (raw['wifiConnected'] as bool?) ?? false,
      wirelessPaired: (raw['wirelessPaired'] as bool?) ?? false,
      wirelessSwitchedOn: (raw['wirelessSwitchedOn'] as bool?) ?? false,
    );
  }

  final int sdkInt;
  final String release;
  final String manufacturer;
  final String model;
  final bool shizukuInstalled;
  final bool shizukuAlive;
  final bool shizukuPermission;
  final int shizukuUid;
  final bool wifiConnected;
  final bool wirelessPaired;
  final bool wirelessSwitchedOn;
}

/// Android refused to start the patch service while the patcher is in the background. Nothing ran.
class WorkerStartRefusedException implements Exception {
  const WorkerStartRefusedException([this.message]);

  final String? message;

  @override
  String toString() => message ?? 'Android refused to start the patch service';
}

/// Asynchronous events emitted by [HokAceAndroid.events].
enum AndroidEventType {
  shizukuPermission,
  shizukuBinder,
  serviceTimeout,
  serviceCancel,
  workerLost,
  workerProgress,
  workerFinished,
  launchShortcut,
  unknown,
}

class AndroidPlatformEvent {
  const AndroidPlatformEvent({
    required this.type,
    this.granted,
    this.alive,
    this.line,
    this.record,
    this.error,
    this.action,
  });

  factory AndroidPlatformEvent.fromMap(Map<Object?, Object?> raw) {
    final typeName = raw['type'] as String?;
    final type = switch (typeName) {
      'shizuku_permission' => AndroidEventType.shizukuPermission,
      'shizuku_binder' => AndroidEventType.shizukuBinder,
      'service_timeout' => AndroidEventType.serviceTimeout,
      'service_cancel' => AndroidEventType.serviceCancel,
      'worker_lost' => AndroidEventType.workerLost,
      'worker_progress' => AndroidEventType.workerProgress,
      'worker_finished' => AndroidEventType.workerFinished,
      'launch_shortcut' => AndroidEventType.launchShortcut,
      _ => AndroidEventType.unknown,
    };
    return AndroidPlatformEvent(
      type: type,
      granted: raw['granted'] as bool?,
      alive: raw['alive'] as bool?,
      line: raw['line'] as String?,
      record: raw['record'] as String?,
      error: raw['error'] as String?,
      action: raw['action'] as String?,
    );
  }

  final AndroidEventType type;
  final bool? granted;
  final bool? alive;
  final String? line;
  final String? record;
  final String? error;
  final String? action;
}

/// Typed Dart wrapper around the `hokace_android` platform plugin.
class HokAceAndroid {
  HokAceAndroid({
    MethodChannel? methodChannel,
    EventChannel? eventChannel,
  })  : _methodChannel = methodChannel ?? const MethodChannel(methodChannelName),
        _eventChannel = eventChannel ?? const EventChannel(eventChannelName);

  static const String methodChannelName = 'dev.halixm.hokacepatcher/android';
  static const String eventChannelName = 'dev.halixm.hokacepatcher/android_events';

  final MethodChannel _methodChannel;
  final EventChannel _eventChannel;
  Stream<AndroidPlatformEvent>? _events;

  Stream<AndroidPlatformEvent> get events {
    return _events ??= _eventChannel.receiveBroadcastStream().map((dynamic raw) {
      if (raw is Map<Object?, Object?>) {
        return AndroidPlatformEvent.fromMap(raw);
      }
      return const AndroidPlatformEvent(type: AndroidEventType.unknown);
    });
  }

  Future<bool> initRustContext() async {
    return (await _methodChannel.invokeMethod<bool>('initRustContext')) ?? false;
  }

  Future<String> getLanguage() async {
    final code = await _methodChannel.invokeMethod<String>('getLanguage');
    return code == 'id' ? 'id' : 'en';
  }

  Future<void> setLanguage(String language) async {
    await _methodChannel.invokeMethod<void>('setLanguage', <String, Object?>{
      'language': language,
    });
  }

  Future<ShellProviderKind> getProvider() async {
    final key = await _methodChannel.invokeMethod<String>('getProvider');
    return ShellProviderKind.fromKey(key ?? 'wireless');
  }

  Future<void> setProvider(ShellProviderKind provider) async {
    await _methodChannel.invokeMethod<void>('setProvider', <String, Object?>{
      'provider': provider.key,
    });
  }

  Future<List<ShellProviderKind>> getAvailableProviders() async {
    final keys = await _methodChannel.invokeMethod<List<Object?>>('getAvailableProviders');
    return (keys ?? const <Object?>[])
        .whereType<String>()
        .map(ShellProviderKind.fromKey)
        .toList(growable: false);
  }

  Future<ProviderEnvironment> getProviderEnvironment() async {
    final raw = await _methodChannel.invokeMethod<Map<Object?, Object?>>('getProviderEnvironment');
    return ProviderEnvironment.fromMap(raw ?? const <Object?, Object?>{});
  }

  Future<bool> isShizukuInstalled() async {
    return (await _methodChannel.invokeMethod<bool>('isShizukuInstalled')) ?? false;
  }

  Future<bool> openShizuku() async {
    return (await _methodChannel.invokeMethod<bool>('openShizuku')) ?? false;
  }

  Future<bool> pingShizuku() async {
    return (await _methodChannel.invokeMethod<bool>('pingShizuku')) ?? false;
  }

  Future<bool> hasShizukuPermission() async {
    return (await _methodChannel.invokeMethod<bool>('hasShizukuPermission')) ?? false;
  }

  Future<bool> requestShizukuPermission() async {
    return (await _methodChannel.invokeMethod<bool>('requestShizukuPermission')) ?? false;
  }

  Future<int> getShizukuUid() async {
    return (await _methodChannel.invokeMethod<int>('getShizukuUid')) ?? -1;
  }

  Future<void> startPatchService({
    required String title,
    required String text,
    String cancelLabel = 'Cancel and recover',
    String channelName = 'Game patch progress',
  }) async {
    await _methodChannel.invokeMethod<void>('startPatchService', <String, Object?>{
      'title': title,
      'text': text,
      'cancelLabel': cancelLabel,
      'channelName': channelName,
    });
  }

  Future<void> updatePatchNotification({
    required String title,
    required String text,
    String? cancelLabel,
    bool stopping = false,
  }) async {
    await _methodChannel.invokeMethod<void>('updatePatchNotification', <String, Object?>{
      'title': title,
      'text': text,
      'cancelLabel': cancelLabel,
      'stopping': stopping,
    });
  }

  Future<void> stopPatchService() async {
    await _methodChannel.invokeMethod<void>('stopPatchService');
  }

  Future<bool> isPatchServiceWorking() async {
    return (await _methodChannel.invokeMethod<bool>('isPatchServiceWorking')) ?? false;
  }

  Future<bool> askNotificationPermission() async {
    return (await _methodChannel.invokeMethod<bool>('askNotificationPermission')) ?? false;
  }

  Future<void> postResultNotification({
    required String title,
    required String text,
    bool openGame = false,
    String channelName = 'Patch results',
    String openGameLabel = 'Open game',
  }) async {
    await _methodChannel.invokeMethod<void>('postResultNotification', <String, Object?>{
      'title': title,
      'text': text,
      'openGame': openGame,
      'channelName': channelName,
      'openGameLabel': openGameLabel,
    });
  }

  Future<bool> canRequestPackageInstalls() async {
    return (await _methodChannel.invokeMethod<bool>('canRequestPackageInstalls')) ?? false;
  }

  Future<bool> openUnknownAppSourcesSettings() async {
    return (await _methodChannel.invokeMethod<bool>('openUnknownAppSourcesSettings')) ?? false;
  }

  Future<bool> openRecoveryApkInstaller(String recoveryId) async {
    return (await _methodChannel.invokeMethod<bool>('openApkInstaller', <String, Object?>{
          'kind': 'recovery',
          'idOrName': recoveryId,
        })) ??
        false;
  }

  Future<bool> openUpdateApkInstaller(String fileName) async {
    return (await _methodChannel.invokeMethod<bool>('openApkInstaller', <String, Object?>{
          'kind': 'update',
          'idOrName': fileName,
        })) ??
        false;
  }

  Future<bool> openGame() async {
    return (await _methodChannel.invokeMethod<bool>('openGame')) ?? false;
  }

  Future<bool> openUrl(String url) async {
    return (await _methodChannel.invokeMethod<bool>('openUrl', <String, Object?>{
          'url': url,
        })) ??
        false;
  }

  Future<bool> isWifiConnected() async {
    return (await _methodChannel.invokeMethod<bool>('isWifiConnected')) ?? false;
  }

  Future<bool> isWirelessPaired() async {
    return (await _methodChannel.invokeMethod<bool>('isWirelessPaired')) ?? false;
  }

  Future<bool> isWirelessSwitchedOn() async {
    return (await _methodChannel.invokeMethod<bool>('isWirelessSwitchedOn')) ?? false;
  }

  Future<bool> openWirelessSettings() async {
    return (await _methodChannel.invokeMethod<bool>('openWirelessSettings')) ?? false;
  }

  Future<bool> askForPairingCode({String? text}) async {
    return (await _methodChannel.invokeMethod<bool>('askForPairingCode', <String, Object?>{
          'text': ?text,
        })) ??
        false;
  }

  Future<bool> pairWireless(String code) async {
    return (await _methodChannel.invokeMethod<bool>('pairWireless', <String, Object?>{
          'code': code,
        })) ??
        false;
  }

  Future<void> forgetWirelessPairing() async {
    await _methodChannel.invokeMethod<void>('forgetWirelessPairing');
  }

  /// Android's ID for this app on this phone, which run records contain.
  Future<String?> getDeviceId() => _methodChannel.invokeMethod<String>('getDeviceId');

  Future<bool> publishShortcuts({Map<String, String> labels = const <String, String>{}}) async {
    return (await _methodChannel.invokeMethod<bool>('publishShortcuts', <String, Object?>{
          'labels': labels,
        })) ??
        false;
  }

  Future<String?> consumeLaunchShortcutAction() async {
    return _methodChannel.invokeMethod<String>('consumeLaunchShortcutAction');
  }

  Future<bool> isWorkerConnected() async {
    return (await _methodChannel.invokeMethod<bool>('isWorkerConnected')) ?? false;
  }

  Future<void> closeWorker() async {
    await _methodChannel.invokeMethod<void>('closeWorker');
  }

  /// Dispatch one JSON command to the Rust `AutomaticFlow` state machine and return its JSON response.
  Future<String> flow(String commandJson) async {
    final response = await _methodChannel.invokeMethod<String>('flow', <String, Object?>{
      'command': commandJson,
    });
    return response ?? '';
  }

  /// Start the foreground service and execute a Rust worker action on the service's own thread
  /// so work continues even if the Flutter UI closes (trap T10).
  ///
  /// Progress lines arrive on [events] as [AndroidEventType.workerProgress] and completion as
  /// [AndroidEventType.workerFinished]. Returns `false` if another worker action is already running.
  /// Throws [WorkerStartRefusedException] when Android does not allow a start from the background.
  Future<bool> startWorkerAction({
    required String requestJson,
    required ShellProviderKind provider,
    String title = 'HOK ACE Language Patcher',
    String text = 'Starting',
    String cancelLabel = 'Cancel and recover',
    String channelName = 'Game patch progress',
  }) async {
    try {
      return (await _methodChannel.invokeMethod<bool>('startWorkerAction', <String, Object?>{
            'request': requestJson,
            'provider': provider.key,
            'title': title,
            'text': text,
            'cancelLabel': cancelLabel,
            'channelName': channelName,
          })) ??
          false;
    } on PlatformException catch (error) {
      if (error.code == 'WORKER_START_REFUSED') {
        throw WorkerStartRefusedException(error.message);
      }
      rethrow;
    }
  }

  /// Run one Rust worker request directly on a background thread and return the saved `worker-state.json`.
  Future<String> runWorker({
    required String requestJson,
    required ShellProviderKind provider,
  }) async {
    final record = await _methodChannel.invokeMethod<String>('runWorker', <String, Object?>{
      'request': requestJson,
      'provider': provider.key,
    });
    return record ?? '';
  }

  /// Signal the active Rust worker to stop safely at its next boundary.
  Future<void> requestWorkerCancel({String? text}) async {
    await _methodChannel.invokeMethod<void>(
      'requestWorkerCancel',
      text == null ? null : <String, Object?>{'text': text},
    );
  }

  /// Read the persisted `worker-state.json` from the app's private files directory, or `null` if absent.
  Future<String?> readWorkerState() async {
    return _methodChannel.invokeMethod<String>('readWorkerState');
  }

  /// Read rotated + active diagnostic trace logs (`trace.log.1` + `trace.log`).
  Future<String> readDiagnosticTrace() async {
    return (await _methodChannel.invokeMethod<String>('readDiagnosticTrace')) ?? '';
  }

  /// Read the phone, app and memory state, why Android ended the app before, and the latest runs' records.
  Future<String> readDiagnosticReport() async {
    return (await _methodChannel.invokeMethod<String>('readDiagnosticReport')) ?? '';
  }

  /// Monotonic elapsed realtime in milliseconds (`SystemClock.elapsedRealtime`) for `AutomaticFlow` moments.
  Future<int> getElapsedRealtimeMs() async {
    return (await _methodChannel.invokeMethod<int>('getElapsedRealtimeMs')) ?? 0;
  }

  /// App-private files directory path (`context.filesDir.path`).
  Future<String> getFilesDir() async {
    return (await _methodChannel.invokeMethod<String>('getFilesDir')) ?? '';
  }

  /// Installed Android package `versionName`, or empty if unavailable.
  Future<String> getAppVersion() async {
    return (await _methodChannel.invokeMethod<String>('getAppVersion')) ?? '';
  }
}
