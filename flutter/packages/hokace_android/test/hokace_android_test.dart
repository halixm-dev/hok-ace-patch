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
        case 'exportLogDocument':
          return true;
        case 'publishShortcuts':
          return true;
        case 'consumeLaunchShortcutAction':
          return 'start';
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

  test('foreground service, installer, SAF log export, and shortcuts invoke expected methods', () async {
    await plugin.startPatchService(title: 'Patching', text: 'Step 1');
    await plugin.updatePatchNotification(title: 'Patching', text: 'Stopping', stopping: true);
    await plugin.stopPatchService();

    expect(await plugin.canRequestPackageInstalls(), isTrue);
    expect(await plugin.openRecoveryApkInstaller('a' * 64), isTrue);
    expect(await plugin.exportLogDocument(fileName: 'trace.log', content: 'ok'), isTrue);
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
        'exportLogDocument',
        'publishShortcuts',
        'consumeLaunchShortcutAction',
      ],
    );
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
  });
}
