import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_android/hokace_android.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const channel = MethodChannel(HokAceAndroid.methodChannelName);
  late HokAceAndroid plugin;
  final calls = <MethodCall>[];

  setUp(() {
    calls.clear();
    plugin = HokAceAndroid();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (MethodCall call) async {
      calls.add(call);
      switch (call.method) {
        case 'initRustContext':
          return true;
        case 'getLanguage':
          return 'id';
        case 'getProvider':
          return 'shizuku';
        case 'getAvailableProviders':
          return <String>['wireless', 'shizuku', 'root'];
        case 'getProviderEnvironment':
          return <String, Object?>{
            'sdkInt': 35,
            'release': '15',
            'manufacturer': 'Google',
            'model': 'Pixel',
            'shizukuInstalled': true,
            'shizukuAlive': true,
            'shizukuPermission': true,
            'shizukuUid': 2000,
            'wifiConnected': true,
            'wirelessPaired': false,
            'wirelessSwitchedOn': true,
          };
        case 'canRequestPackageInstalls':
          return true;
        case 'openApkInstaller':
          return true;
        case 'getDeviceId':
          return 'abc123';
        case 'publishShortcuts':
          return true;
        case 'consumeLaunchShortcutAction':
          return 'start';
        case 'flow':
          return '{"active":false,"stopping":false,"language":"en","provider":"shizuku"}';
        case 'startWorkerAction':
          return true;
        case 'runWorker':
          return '{"status":"done","action":"free_space"}';
        case 'readWorkerState':
          return '{"status":"running","action":"prepare"}';
        case 'readDiagnosticTrace':
          return 'trace line 1\n';
        case 'getElapsedRealtimeMs':
          return 123456;
        case 'getFilesDir':
          return '/data/user/0/dev.halixm.hokacepatcher/files';
        case 'getAppVersion':
          return '2.1.4.1';
        case 'askNotificationPermission':
          return true;
        default:
          return null;
      }
    });
  });

  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
  });

  test('provider selection and environment round-trip', () async {
    expect(await plugin.initRustContext(), isTrue);
    expect(await plugin.getLanguage(), 'id');
    await plugin.setLanguage('en');
    expect(
      calls.last,
      isA<MethodCall>()
          .having((c) => c.method, 'method', 'setLanguage')
          .having((c) => c.arguments, 'arguments', <String, Object?>{'language': 'en'}),
    );
    expect(await plugin.getProvider(), ShellProviderKind.shizuku);
    await plugin.setProvider(ShellProviderKind.root);
    expect(
      calls.last,
      isA<MethodCall>()
          .having((c) => c.method, 'method', 'setProvider')
          .having((c) => c.arguments, 'arguments', <String, Object?>{'provider': 'root'}),
    );

    final available = await plugin.getAvailableProviders();
    expect(available, <ShellProviderKind>[
      ShellProviderKind.wireless,
      ShellProviderKind.shizuku,
      ShellProviderKind.root,
    ]);

    final env = await plugin.getProviderEnvironment();
    expect(env.sdkInt, 35);
    expect(env.shizukuUid, 2000);
    expect(env.shizukuPermission, isTrue);
    expect(env.wirelessPaired, isFalse);
  });

  test('foreground service, installer, device ID, and shortcuts invoke expected methods', () async {
    await plugin.startPatchService(title: 'Patching', text: 'Step 1');
    await plugin.updatePatchNotification(title: 'Patching', text: 'Stopping', stopping: true);
    await plugin.stopPatchService();

    expect(await plugin.canRequestPackageInstalls(), isTrue);
    expect(await plugin.openRecoveryApkInstaller('a' * 64), isTrue);
    expect(await plugin.getDeviceId(), 'abc123');
    expect(await plugin.publishShortcuts(labels: <String, String>{'start': 'Start'}), isTrue);
    expect(await plugin.consumeLaunchShortcutAction(), 'start');

    expect(
      calls.map((c) => c.method).toList(),
      <String>[
        'startPatchService',
        'updatePatchNotification',
        'stopPatchService',
        'canRequestPackageInstalls',
        'openApkInstaller',
        'getDeviceId',
        'publishShortcuts',
        'consumeLaunchShortcutAction',
      ],
    );
  });

  test('a refused service start is its own exception, and the crash report is read', () async {
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    var code = 'WORKER_START_REFUSED';
    messenger.setMockMethodCallHandler(channel, (call) async {
      if (call.method == 'readDiagnosticReport') return 'report';
      throw PlatformException(code: code, message: 'background');
    });
    Future<bool> start() => plugin.startWorkerAction(
          requestJson: '{}',
          provider: ShellProviderKind.shizuku,
        );
    await expectLater(start(), throwsA(isA<WorkerStartRefusedException>()));
    code = 'INVALID_WORKER_REQUEST';
    await expectLater(start(), throwsA(isA<PlatformException>()));
    expect(await plugin.readDiagnosticReport(), 'report');
  });

  test('parses AndroidPlatformEvent payloads', () {
    final perm = AndroidPlatformEvent.fromMap(<String, Object?>{
      'type': 'shizuku_permission',
      'granted': true,
    });
    expect(perm.type, AndroidEventType.shizukuPermission);
    expect(perm.granted, isTrue);

    final timeout = AndroidPlatformEvent.fromMap(<String, Object?>{
      'type': 'service_timeout',
    });
    expect(timeout.type, AndroidEventType.serviceTimeout);

    final progress = AndroidPlatformEvent.fromMap(<String, Object?>{
      'type': 'worker_progress',
      'line': 'Preparing verified recovery material',
    });
    expect(progress.type, AndroidEventType.workerProgress);
    expect(progress.line, 'Preparing verified recovery material');

    final finished = AndroidPlatformEvent.fromMap(<String, Object?>{
      'type': 'worker_finished',
      'record': '{"status":"done"}',
      'error': null,
    });
    expect(finished.type, AndroidEventType.workerFinished);
    expect(finished.record, '{"status":"done"}');
    expect(finished.error, isNull);

    final shortcut = AndroidPlatformEvent.fromMap(<String, Object?>{
      'type': 'launch_shortcut',
      'action': 'check_update',
    });
    expect(shortcut.type, AndroidEventType.launchShortcut);
    expect(shortcut.action, 'check_update');
  });

  test('flow, worker action, cancel, and host inspection invoke expected methods', () async {
    expect(await plugin.flow('{"op":"status"}'), contains('"provider":"shizuku"'));
    expect(
      await plugin.startWorkerAction(
        requestJson: '{"action":"free_space","flow":"f1"}',
        provider: ShellProviderKind.root,
        title: 'Working',
        text: 'Freeing space',
      ),
      isTrue,
    );
    expect(
      await plugin.runWorker(
        requestJson: '{"action":"free_space","flow":"f1"}',
        provider: ShellProviderKind.shizuku,
      ),
      '{"status":"done","action":"free_space"}',
    );
    await plugin.requestWorkerCancel(text: 'Stopping safely');
    expect(await plugin.askNotificationPermission(), isTrue);
    await plugin.postResultNotification(
      title: 'Translation added',
      text: 'Done',
      openGame: true,
    );
    expect(await plugin.readWorkerState(), '{"status":"running","action":"prepare"}');
    expect(await plugin.readDiagnosticTrace(), 'trace line 1\n');
    expect(await plugin.getElapsedRealtimeMs(), 123456);
    expect(await plugin.getFilesDir(), '/data/user/0/dev.halixm.hokacepatcher/files');
    expect(await plugin.getAppVersion(), '2.1.4.1');

    expect(
      calls.map((c) => c.method).toList(),
      <String>[
        'flow',
        'startWorkerAction',
        'runWorker',
        'requestWorkerCancel',
        'askNotificationPermission',
        'postResultNotification',
        'readWorkerState',
        'readDiagnosticTrace',
        'getElapsedRealtimeMs',
        'getFilesDir',
        'getAppVersion',
      ],
    );
  });
}
