import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_android/hokace_android.dart';
import 'package:integration_test/integration_test.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  final plugin = HokAceAndroid();

  // Requires `libhokace_bridge.so` staged in `example/android/app/src/main/jniLibs/arm64-v8a/`.
  testWidgets('initializes Rust ndk-context on ARM64', (WidgetTester tester) async {
    expect(await plugin.initRustContext(), isTrue);
  });

  testWidgets('round-trips shell provider selection and reads environment', (WidgetTester tester) async {
    final original = await plugin.getProvider();
    try {
      for (final kind in ShellProviderKind.values) {
        await plugin.setProvider(kind);
        expect(await plugin.getProvider(), kind);
      }
    } finally {
      await plugin.setProvider(original);
    }

    final available = await plugin.getAvailableProviders();
    expect(available, isNotEmpty);

    final env = await plugin.getProviderEnvironment();
    expect(env.sdkInt, greaterThanOrEqualTo(29));
    expect(env.release, isNotEmpty);
    expect(env.manufacturer, isNotEmpty);
    expect(env.model, isNotEmpty);

    expect(await plugin.isShizukuInstalled(), isA<bool>());
    expect(await plugin.pingShizuku(), isA<bool>());
    expect(await plugin.hasShizukuPermission(), isA<bool>());
    expect(await plugin.getShizukuUid(), isA<int>());
    expect(await plugin.isWifiConnected(), isA<bool>());
    expect(await plugin.isWirelessPaired(), isA<bool>());
    expect(await plugin.isWirelessSwitchedOn(), isA<bool>());
    expect(await plugin.canRequestPackageInstalls(), isA<bool>());
  });

  testWidgets('starts, updates, and stops PatchWorkerService cleanly', (WidgetTester tester) async {
    await plugin.startPatchService(
      title: 'Plugin Test',
      text: 'Running ARM64 service check',
    );
    await plugin.updatePatchNotification(
      title: 'Plugin Test',
      text: 'Stopping',
      stopping: true,
    );
    await plugin.stopPatchService();

    // Service stop is asynchronous; poll briefly until isPatchServiceWorking() settles to false.
    var working = await plugin.isPatchServiceWorking();
    for (var i = 0; i < 20 && working; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 150));
      working = await plugin.isPatchServiceWorking();
    }
    expect(working, isFalse);
  });

  testWidgets('handles shortcuts, worker state, and event stream', (WidgetTester tester) async {
    expect(await plugin.publishShortcuts(labels: const <String, String>{}), isA<bool>());
    await plugin.consumeLaunchShortcutAction();
    expect(await plugin.isWorkerConnected(), isFalse);
    await plugin.closeWorker();

    final sub = plugin.events.listen((_) {});
    await sub.cancel();
  });
}
