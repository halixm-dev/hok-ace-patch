import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_android/hokace_android.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import 'package:hokace_patcher/src/android/android_controller.dart';
import 'package:hokace_patcher/src/android/android_models.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';
import 'package:hokace_patcher/src/support/desktop_log.dart';
import 'package:hokace_patcher/src/support/patcher_log.dart';

import 'capture_fakes.dart';
import 'capture_harness.dart';

const Size _kDesktopSize = Size(1040, 660);
const Size _kAndroidSize = Size(390, 844);
const double _kDpr = 2.0;

const AceStrings _en = AceStrings(AceLocale.en);
const AceStrings _id = AceStrings(AceLocale.id);

AppEnvironment _desktopEnv({String? workDir}) {
  final dir = workDir ?? r'D:\Work\HOK ACE Patcher Data';
  return AppEnvironment(
    defaultWorkDir: dir,
    resourcesDir: workDir ?? r'D:\Repo\resources',
    supplementDir: workDir ?? r'D:\Repo\resources\catalog_supplement',
    appVersion: '2.1.4.2',
    stateDir: workDir ?? dir,
  );
}

Directory _createTempWorkDir({bool withPristineDelta = false}) {
  final dir = Directory.systemTemp.createTempSync('hokace_ui_capture_');
  if (withPristineDelta) {
    final delta = File(
      '${dir.path}${Platform.pathSeparator}pristine${Platform.pathSeparator}delta.bin',
    )..createSync(recursive: true);
    delta.writeAsBytesSync(const [1, 2, 3]);
  }
  return dir;
}

Future<void> _deleteTempDir(Directory dir) async {
  if (dir.existsSync()) {
    dir.deleteSync(recursive: true);
  }
}

void main() {
  if (!kCaptureEnabled) {
    test(
      'UI screenshot capture is opt-in (HOKACE_UI_CAPTURE=true)',
      () {},
      skip: 'Pass --dart-define=HOKACE_UI_CAPTURE=true to generate UI screenshots.',
    );
    return;
  }

  setUpAll(() async {
    TestWidgetsFlutterBinding.ensureInitialized();
    CaptureSession.prepareOutputDir();
    await CaptureSession.loadCaptureFonts();
  });

  tearDownAll(() async {
    await CaptureSession.writeManifestAndGallery();
  });

  group('Windows PC', () {
    testWidgets('pc_no_game_en', (tester) async {
      final bridge = CaptureBridgeClient()..discoveredGames = const [];
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_no_game_en',
        folder: 'pc',
        title: 'PC — No game found',
        description: 'Empty discovery state before choosing a PC game folder.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'no_game',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_not_installed_en', (tester) async {
      final bridge = CaptureBridgeClient()..installedState = 'not_installed';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_not_installed_en',
        folder: 'pc',
        title: 'PC — Not installed',
        description: 'Discovered game checked with no translation installed.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'not_installed',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_installed_en', (tester) async {
      final bridge = CaptureBridgeClient()
        ..installedState = 'installed'
        ..installedLanguage = 'en'
        ..installedVersion = '2.1.4.2';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_installed_en',
        folder: 'pc',
        title: 'PC — Installed (EN)',
        description: 'Current English translation installed and verified.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'installed',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_installed_switch_id', (tester) async {
      final bridge = CaptureBridgeClient()
        ..installedState = 'installed'
        ..installedLanguage = 'en'
        ..installedVersion = '2.1.4.2';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: const AppSettingsSnapshot(
          target: AppTarget.pc,
          language: AceLocale.id,
          workDir: r'D:\Work\HOK ACE Patcher Data',
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'pc_installed_switch_id',
        folder: 'pc',
        title: 'PC — Switch language (ID)',
        description: 'English installed while Bahasa Indonesia is selected.',
        platform: TargetPlatform.windows,
        locale: AceLocale.id,
        routeState: 'installed_switch',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
          initialLocale: AceLocale.id,
        ),
        act: (t) async {
          await t.tap(find.text(_id.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_update_available_en', (tester) async {
      final bridge = CaptureBridgeClient()
        ..installedState = 'installed'
        ..installedLanguage = 'en'
        ..installedVersion = '2.0.0.1';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_update_available_en',
        folder: 'pc',
        title: 'PC — Update available',
        description: 'Older translation version 2.0.0.1 detected vs app 2.1.4.2.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'update_available',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_recovery_needed_en', (tester) async {
      final bridge = CaptureBridgeClient()..pendingRecovery = true;
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_recovery_needed_en',
        folder: 'pc',
        title: 'PC — Recovery needed',
        description: 'Pending PC recovery surfaced on open.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'recovery_needed',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_low_space_en', (tester) async {
      final bridge = CaptureBridgeClient()..installedState = 'not_installed';
      final host = CaptureHostPlatform()..freeBytes = 3 * 1024 * 1024 * 1024;
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_low_space_en',
        folder: 'pc',
        title: 'PC — Low disk space',
        description: 'Only 3 GiB free: disk blocker shown and install disabled.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'low_space',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_installing_busy_en', (tester) async {
      final bridge = CaptureBridgeClient()
        ..installedState = 'not_installed'
        ..holdJobCompleter = Completer<void>();
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_installing_busy_en',
        folder: 'pc',
        title: 'PC — Installing (busy)',
        description: 'Indeterminate progress bar and elapsed timer during install.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'installing_busy',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
          await t.tap(find.widgetWithText(FilledButton, _en.pcInstall));
          await t.pump();
          await t.pump(const Duration(milliseconds: 300));
        },
        beforeUnmount: (t) async {
          final hold = bridge.holdJobCompleter;
          if (hold != null && !hold.isCompleted) {
            hold.complete();
          }
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_success_added_en', (tester) async {
      final bridge = CaptureBridgeClient()..installedState = 'not_installed';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_success_added_en',
        folder: 'pc',
        title: 'PC — Success (Translation added)',
        description: 'Completed install followed by status verification.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'success_added',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
          await t.tap(find.widgetWithText(FilledButton, _en.pcInstall));
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_error_process_en', (tester) async {
      final bridge = CaptureBridgeClient()..runningProcesses = const ['WXQ.exe'];
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_error_process_en',
        folder: 'pc',
        title: 'PC — Error (Game running)',
        description: 'Error details card when WXQ.exe is still open.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'error_process',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_error_file_in_use_en', (tester) async {
      final bridge = CaptureBridgeClient()
        ..installError = const BridgeError(
          code: 'pc_file_in_use_by',
          keys: ['pc_file_in_use_by'],
          values: [
            StringPair(
              key: 'programs',
              value: 'Microsoft OneDrive (OneDrive.exe), WXQ Helper (WXQHelper.exe)',
            ),
            StringPair(
              key: 'file',
              value: r'D:\Games\WXQ\WXQ_Data\Package\builtin\19\19.db',
            ),
          ],
          detail: 'file in use',
        );
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_error_file_in_use_en',
        folder: 'pc',
        title: 'PC — Error (File in use)',
        description: 'Names the apps that hold a game file open.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'error_file_in_use',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
          initialLocale: AceLocale.en,
        ),
        act: (t) async {
          const strings = AceStrings(AceLocale.en);
          await t.tap(find.text(strings.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
          await t.tap(find.widgetWithText(FilledButton, strings.pcInstall));
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_log_dialog_en', (tester) async {
      final bridge = CaptureBridgeClient();
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      final temp = _createTempWorkDir();
      await captureScenario(
        tester: tester,
        id: 'pc_log_dialog_en',
        folder: 'pc',
        title: 'PC — Send log dialog',
        description: 'Dialog that says who can read the log before it is sent.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'log_dialog',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
          initialLocale: AceLocale.en,
          desktopLog: DesktopLog(
            stateDir: temp.path,
            appVersion: '2.1.4.2',
            relay: const LogRelay(address: 'https://relay.test/'),
          ),
        ),
        act: (t) async {
          await t.tap(
            find.byKey(const ValueKey<String>('desktop-overflow-menu-button')),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
          await t.tap(find.byKey(const ValueKey<String>('desktop-log-button')));
          await t.pump();
          await t.pump(const Duration(milliseconds: 400));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('pc_error_file_in_use_id', (tester) async {
      final bridge = CaptureBridgeClient()
        ..installError = const BridgeError(
          code: 'pc_file_in_use_by',
          keys: ['pc_file_in_use_by'],
          values: [
            StringPair(
              key: 'programs',
              value: 'Microsoft OneDrive (OneDrive.exe), WXQ Helper (WXQHelper.exe)',
            ),
            StringPair(
              key: 'file',
              value: r'D:\Games\WXQ\WXQ_Data\Package\builtin\19\19.db',
            ),
          ],
          detail: 'file in use',
        );
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: const AppSettingsSnapshot(
          target: AppTarget.pc,
          language: AceLocale.id,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'pc_error_file_in_use_id',
        folder: 'pc',
        title: 'PC — Error (File in use)',
        description: 'Names the apps that hold a game file open.',
        platform: TargetPlatform.windows,
        locale: AceLocale.id,
        routeState: 'error_file_in_use',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
          initialLocale: AceLocale.id,
        ),
        act: (t) async {
          const strings = AceStrings(AceLocale.id);
          await t.tap(find.text(strings.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
          await t.tap(find.widgetWithText(FilledButton, strings.pcInstall));
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_log_dialog_id', (tester) async {
      final bridge = CaptureBridgeClient();
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: const AppSettingsSnapshot(
          target: AppTarget.pc,
          language: AceLocale.id,
        ),
      );
      final temp = _createTempWorkDir();
      await captureScenario(
        tester: tester,
        id: 'pc_log_dialog_id',
        folder: 'pc',
        title: 'PC — Send log dialog',
        description: 'Dialog that says who can read the log before it is sent.',
        platform: TargetPlatform.windows,
        locale: AceLocale.id,
        routeState: 'log_dialog',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
          initialLocale: AceLocale.id,
          desktopLog: DesktopLog(
            stateDir: temp.path,
            appVersion: '2.1.4.2',
            relay: const LogRelay(address: 'https://relay.test/'),
          ),
        ),
        act: (t) async {
          await t.tap(
            find.byKey(const ValueKey<String>('desktop-overflow-menu-button')),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
          await t.tap(find.byKey(const ValueKey<String>('desktop-log-button')));
          await t.pump();
          await t.pump(const Duration(milliseconds: 400));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('pc_remove_dialog_en', (tester) async {
      final bridge = CaptureBridgeClient()
        ..installedState = 'installed'
        ..installedLanguage = 'en'
        ..installedVersion = '2.1.4.2';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_remove_dialog_en',
        folder: 'pc',
        title: 'PC — Remove confirmation dialog',
        description: 'Confirmation modal shown when tapping Remove translation.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'remove_dialog',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
          await t.tap(find.text(_en.removeTranslation));
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
        },
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('pc_close_wait_dialog_en', (tester) async {
      final bridge = CaptureBridgeClient()
        ..installedState = 'not_installed'
        ..holdJobCompleter = Completer<void>();
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore();
      await captureScenario(
        tester: tester,
        id: 'pc_close_wait_dialog_en',
        folder: 'pc',
        title: 'PC — Please wait close dialog',
        description: 'Modal blocking window close while a PC job is running.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'close_wait_dialog',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(),
          initialTarget: AppTarget.pc,
        ),
        act: (t) async {
          await t.tap(find.text(_en.pcCheck));
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
          await t.tap(find.widgetWithText(FilledButton, _en.pcInstall));
          await t.pump();
          host.onCloseRequested?.call();
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
        },
        beforeUnmount: (t) async {
          final hold = bridge.holdJobCompleter;
          if (hold != null && !hold.isCompleted) {
            hold.complete();
          }
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        onCleanup: bridge.dispose,
      );
    });
  });

  group('Windows USB', () {
    testWidgets('usb_waiting_en', (tester) async {
      final temp = _createTempWorkDir();
      final bridge = CaptureBridgeClient()..usbStatus = 'missing';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_waiting_en',
        folder: 'usb',
        title: 'USB — Waiting for phone (EN)',
        description: 'No USB device detected yet in English.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'waiting',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_choose_phone_en', (tester) async {
      final temp = _createTempWorkDir();
      final bridge = CaptureBridgeClient()
        ..usbStatus = 'multiple'
        ..usbPhones = const [
          UsbPhone(serial: 'R5CX10ABCDE', model: 'SM S928B', state: 'device'),
          UsbPhone(serial: 'emulator-5554', model: '', state: 'offline'),
        ];
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_choose_phone_en',
        folder: 'usb',
        title: 'USB — Choose a phone (EN)',
        description: 'Two phones to choose from in English.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'choose',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_log_dialog_en', (tester) async {
      final temp = _createTempWorkDir();
      final bridge = CaptureBridgeClient()..usbStatus = 'missing';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_log_dialog_en',
        folder: 'usb',
        title: 'USB — Send log dialog (EN)',
        description: 'The questions to answer before the log is sent.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'log_dialog',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        act: (tester) async {
          await tester.ensureVisible(find.text('Send log').last);
          await tester.tap(find.text('Send log').last);
          await tester.pumpAndSettle();
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_waiting_id', (tester) async {
      final temp = _createTempWorkDir();
      final bridge = CaptureBridgeClient()..usbStatus = 'missing';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.id,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_waiting_id',
        folder: 'usb',
        title: 'USB — Waiting for phone (ID)',
        description: 'No USB device detected yet in Bahasa Indonesia.',
        platform: TargetPlatform.windows,
        locale: AceLocale.id,
        routeState: 'waiting',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
          initialLocale: AceLocale.id,
        ),
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_ready_en', (tester) async {
      final temp = _createTempWorkDir(withPristineDelta: true);
      final bridge = CaptureBridgeClient()..usbStatus = 'device';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_ready_en',
        folder: 'usb',
        title: 'USB — Ready',
        description: 'Phone connected over USB with pristine delta present.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'ready',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_running_progress_en', (tester) async {
      final temp = _createTempWorkDir(withPristineDelta: true);
      final bridge = CaptureBridgeClient()..usbStatus = 'device';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_running_progress_en',
        folder: 'usb',
        title: 'USB — Running progress',
        description: 'Active workflow at 42/100 progress with live log line.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'running',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        act: (t) async {
          await t.ensureVisible(find.text(_en.start));
          await t.tap(find.text(_en.start));
          await t.pump();
          await t.pump(const Duration(milliseconds: 50));
          bridge.activeStream?.add(
            const JobEvent.step(key: 'translate', state: 'active', detail: ''),
          );
          bridge.activeStream?.add(
            JobEvent.progress(done: BigInt.from(42), total: BigInt.from(100)),
          );
          bridge.activeStream?.add(
            const JobEvent.log(message: 'Translating game text tables (42/100)...'),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 50));
        },
        beforeUnmount: (t) async {
          final stream = bridge.activeStream;
          if (stream != null && !stream.isClosed) {
            stream.add(const JobEvent.completed(reportJson: '{}'));
            await stream.close();
          }
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_result_added_en', (tester) async {
      final temp = _createTempWorkDir(withPristineDelta: true);
      final bridge = CaptureBridgeClient()..usbStatus = 'device';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_result_added_en',
        folder: 'usb',
        title: 'USB — Result added (EN)',
        description: 'Completed translation result with summary counts.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'result_added',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        act: (t) async {
          await t.ensureVisible(find.text(_en.start));
          await t.tap(find.text(_en.start));
          await t.pump();
          await t.pump(const Duration(milliseconds: 50));
          bridge.activeStream?.add(const JobEvent.completed(reportJson: '{}'));
          await bridge.activeStream?.close();
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_result_added_id', (tester) async {
      final temp = _createTempWorkDir(withPristineDelta: true);
      final bridge = CaptureBridgeClient()..usbStatus = 'device';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.id,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_result_added_id',
        folder: 'usb',
        title: 'USB — Result added (ID)',
        description: 'Completed translation result in Bahasa Indonesia.',
        platform: TargetPlatform.windows,
        locale: AceLocale.id,
        routeState: 'result_added',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
          initialLocale: AceLocale.id,
        ),
        act: (t) async {
          await t.ensureVisible(find.text(_id.start));
          await t.tap(find.text(_id.start));
          await t.pump();
          await t.pump(const Duration(milliseconds: 50));
          bridge.activeStream?.add(const JobEvent.completed(reportJson: '{}'));
          await bridge.activeStream?.close();
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_failed_en', (tester) async {
      final temp = _createTempWorkDir(withPristineDelta: true);
      final bridge = CaptureBridgeClient()..usbStatus = 'device';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_failed_en',
        folder: 'usb',
        title: 'USB — Failed',
        description: 'Workflow failure surfacing localized error details card.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'failed',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        act: (t) async {
          await t.ensureVisible(find.text(_en.start));
          await t.tap(find.text(_en.start));
          await t.pump();
          await t.pump(const Duration(milliseconds: 50));
          bridge.activeStream?.add(
            const JobEvent.failed(
              error: BridgeError(
                code: 'device_error',
                keys: ['error_read_failed'],
                values: [
                  StringPair(
                    key: 'output',
                    value: 'USB connection dropped during transfer',
                  ),
                ],
                detail: 'USB connection dropped during transfer',
              ),
            ),
          );
          await bridge.activeStream?.close();
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_install_blocked_en', (tester) async {
      final temp = _createTempWorkDir(withPristineDelta: true);
      final bridge = CaptureBridgeClient()
        ..usbStatus = 'device'
        ..pendingRuns = [CaptureBridgeClient.authorizedRun(root: temp.path)];
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_install_blocked_en',
        folder: 'usb',
        title: 'USB — Phone blocked the install',
        description: 'Names the refused install and offers to install again.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'failed',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        act: (t) async {
          await t.ensureVisible(find.text(_en.continueSavedWork));
          await t.tap(find.text(_en.continueSavedWork));
          await t.pump();
          await t.pump(const Duration(milliseconds: 50));
          bridge.activeStream?.add(
            const JobEvent.failed(
              error: BridgeError(
                code: 'device_error',
                keys: ['error_install_blocked'],
                values: [],
                detail: 'The phone blocked the game app installation.',
              ),
            ),
          );
          await bridge.activeStream?.close();
          await t.pump();
          await t.pump(const Duration(milliseconds: 100));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_pending_recovery_en', (tester) async {
      final temp = _createTempWorkDir();
      final bridge = CaptureBridgeClient()
        ..usbStatus = 'missing'
        ..pendingRuns = [CaptureBridgeClient.authorizedRun(root: temp.path)];
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_pending_recovery_en',
        folder: 'usb',
        title: 'USB — Pending recovery',
        description: 'Authorized saved run locks target switch and prompts continue.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'pending_recovery',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_missing_run_en', (tester) async {
      final temp = _createTempWorkDir();
      final bridge = CaptureBridgeClient()
        ..discoverError = const BridgeError(
          code: 'session_state',
          keys: ['error_run_missing'],
          values: [StringPair(key: 'detail', value: r'D:\Gone')],
          detail: r'D:\Gone',
        )
        ..discardedRoots = const [r'D:\Gone'];
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_missing_run_en',
        folder: 'usb',
        title: 'USB — Missing saved run',
        description: 'Target locked with Abort saved work button when run path is missing.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'missing_run',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_setup_consent_dialog_en', (tester) async {
      final temp = _createTempWorkDir(withPristineDelta: true);
      final bridge = CaptureBridgeClient()..usbStatus = 'device';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_setup_consent_dialog_en',
        folder: 'usb',
        title: 'USB — Setup consent dialog',
        description: 'Destructive confirmation dialog for first-time setup.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'setup_consent_dialog',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        act: (t) async {
          await t.ensureVisible(find.text(_en.start));
          await t.tap(find.text(_en.start));
          await t.pump();
          await t.pump(const Duration(milliseconds: 50));
          bridge.activeStream?.add(
            const JobEvent.prompt(
              promptId: 'p-1',
              kind: BridgePromptKind.setupConsent,
              planJson: '{}',
            ),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        beforeUnmount: (t) async {
          final stream = bridge.activeStream;
          if (stream != null && !stream.isClosed) {
            stream.add(const JobEvent.completed(reportJson: '{}'));
            await stream.close();
          }
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });

    testWidgets('usb_downloads_wait_dialog_en', (tester) async {
      final temp = _createTempWorkDir(withPristineDelta: true);
      final bridge = CaptureBridgeClient()..usbStatus = 'device';
      final host = CaptureHostPlatform();
      final settings = CaptureSettingsStore(
        snapshot: AppSettingsSnapshot(
          target: AppTarget.phone,
          language: AceLocale.en,
          workDir: temp.path,
        ),
      );
      await captureScenario(
        tester: tester,
        id: 'usb_downloads_wait_dialog_en',
        folder: 'usb',
        title: 'USB — Downloads wait dialog',
        description: 'Single-button dialog waiting for in-game downloads.',
        platform: TargetPlatform.windows,
        locale: AceLocale.en,
        routeState: 'downloads_wait_dialog',
        logicalSize: _kDesktopSize,
        dpr: _kDpr,
        builder: () => buildCaptureHokAceApp(
          bridge: bridge,
          host: host,
          settings: settings,
          environment: _desktopEnv(workDir: temp.path),
          usbDriverInstaller: CaptureDriverInstaller(),
          initialTarget: AppTarget.phone,
        ),
        act: (t) async {
          await t.ensureVisible(find.text(_en.start));
          await t.tap(find.text(_en.start));
          await t.pump();
          await t.pump(const Duration(milliseconds: 50));
          bridge.activeStream?.add(
            const JobEvent.prompt(
              promptId: 'p-2',
              kind: BridgePromptKind.downloadsWait,
              planJson: '',
            ),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        beforeUnmount: (t) async {
          final stream = bridge.activeStream;
          if (stream != null && !stream.isClosed) {
            stream.add(const JobEvent.completed(reportJson: '{}'));
            await stream.close();
          }
          await t.pump();
          await t.pump(const Duration(milliseconds: 200));
        },
        onCleanup: () async {
          await bridge.dispose();
          await _deleteTempDir(temp);
        },
      );
    });
  });

  group('Android', () {
    Future<void> runAndroidScenario(
      WidgetTester tester, {
      required String id,
      required String title,
      required String description,
      required AceLocale locale,
      required String routeState,
      required CaptureAndroidHost host,
      AndroidController? controllerOverride,
      Future<void> Function(AndroidController ctrl)? beforePump,
      Future<void> Function(WidgetTester t)? act,
      bool captureFullPage = true,
    }) async {
      final controller =
          controllerOverride ??
          AndroidController(
            host: host,
            logRelay: const LogRelay(address: 'https://relay.test/'),
          );
      if (beforePump != null) {
        await beforePump(controller);
      }
      final bridge = CaptureBridgeClient();
      await captureScenario(
        tester: tester,
        id: id,
        folder: 'android',
        title: title,
        description: description,
        platform: TargetPlatform.android,
        locale: locale,
        routeState: routeState,
        logicalSize: _kAndroidSize,
        dpr: _kDpr,
        captureFullPage: captureFullPage,
        builder: () => buildCaptureShellApp(
          bridge: bridge,
          locale: locale,
          androidController: controller,
        ),
        act: act,
        onCleanup: () async {
          controller.dispose();
          await host.dispose();
          await bridge.dispose();
        },
      );
    }

    testWidgets('android_idle_ready_en', (tester) async {
      final host = CaptureAndroidHost();
      await runAndroidScenario(
        tester,
        id: 'android_idle_ready_en',
        title: 'Android — Idle ready (EN)',
        description: 'Shizuku installed, alive, and authorized.',
        locale: AceLocale.en,
        routeState: 'idle_ready',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
      );
    });

    testWidgets('android_idle_ready_id', (tester) async {
      final host = CaptureAndroidHost()..savedLanguage = 'id';
      await runAndroidScenario(
        tester,
        id: 'android_idle_ready_id',
        title: 'Android — Idle ready (ID)',
        description: 'Shizuku ready state localized in Bahasa Indonesia.',
        locale: AceLocale.id,
        routeState: 'idle_ready',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.id, autoResume: false),
      );
    });

    testWidgets('android_idle_needs_access_en', (tester) async {
      final host = CaptureAndroidHost()
        ..environment = const ProviderEnvironment(
          sdkInt: 35,
          release: '15',
          manufacturer: 'Xiaomi',
          model: 'Redmi Note 9 Pro',
          shizukuInstalled: false,
          shizukuAlive: false,
          shizukuPermission: false,
          shizukuUid: -1,
          wifiConnected: true,
          wirelessPaired: false,
          wirelessSwitchedOn: false,
        );
      await runAndroidScenario(
        tester,
        id: 'android_idle_needs_access_en',
        title: 'Android — Needs Shizuku access',
        description: 'Shizuku is not installed; Install Shizuku CTA displayed.',
        locale: AceLocale.en,
        routeState: 'idle_needs_access',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
      );
    });

    testWidgets('android_wireless_pairing_en', (tester) async {
      final host = CaptureAndroidHost()
        ..provider = ShellProviderKind.wireless
        ..environment = const ProviderEnvironment(
          sdkInt: 35,
          release: '15',
          manufacturer: 'Xiaomi',
          model: 'Redmi Note 9 Pro',
          shizukuInstalled: true,
          shizukuAlive: true,
          shizukuPermission: true,
          shizukuUid: 2000,
          wifiConnected: true,
          wirelessPaired: false,
          wirelessSwitchedOn: false,
        );
      await runAndroidScenario(
        tester,
        id: 'android_wireless_pairing_en',
        title: 'Android — Wireless pairing + guide',
        description:
            'Wireless debugging Pair readiness with expanded setup guide; '
            'the pairing code is entered in the patcher notification.',
        locale: AceLocale.en,
        routeState: 'wireless_pairing',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
        act: (t) async {
          final toggle = find.byKey(const ValueKey<String>('android-guide-toggle'));
          await t.ensureVisible(toggle);
          await t.tap(toggle);
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
      );
    });

    testWidgets('android_overflow_menu_update_available_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pristineDeltaHeld: true,
        );
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          changelog: '- Faster Android patching\n- Improved wireless pairing',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/v2.2.0.0/app.apk',
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      await runAndroidScenario(
        tester,
        id: 'android_overflow_menu_update_available_en',
        title: 'Android — Overflow menu with update available',
        description: 'Overflow menu showing Report to Discord, GitHub source, and warning-colored Update available.',
        locale: AceLocale.en,
        routeState: 'overflow_menu_update_available',
        host: host,
        controllerOverride: controller,
        beforePump: (c) async {
          await c.initialize(language: AceLocale.en, autoResume: false);
          await c.checkForUpdates();
        },
        act: (t) async {
          final menu = find.byKey(
            const ValueKey<String>('android-overflow-menu-button'),
          );
          await t.tap(menu);
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
        },
      );
    });

    testWidgets('android_update_available_en', (tester) async {
      final host = CaptureAndroidHost();
      final controller = AndroidController(
        host: host,
        onCheckUpdate: (_) async => AndroidUpdateInfo(
          available: true,
          latestVersion: '2.2.0.0',
          changelog: '- Faster Android patching\n- Improved wireless pairing',
          downloadUrl:
              'https://github.com/halixm-dev/hok-ace-patch/releases/download/v2.2.0.0/app.apk',
          message: (_) => 'A newer patcher version is available.',
        ),
      );
      await runAndroidScenario(
        tester,
        id: 'android_update_available_en',
        title: 'Android — Update available',
        description: 'Update card rendered after checking for updates.',
        locale: AceLocale.en,
        routeState: 'update_available',
        host: host,
        controllerOverride: controller,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
        act: (t) async {
          final menu = find.byKey(
            const ValueKey<String>('android-overflow-menu-button'),
          );
          await t.tap(menu);
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
          final btn = find.byKey(
            const ValueKey<String>('android-check-updates-button'),
          );
          await t.tap(btn);
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
      );
    });

    testWidgets('android_recovery_expanded_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          recoveryPatch: true,
          recoverySetup: true,
          recoveryApk: true,
          recoveryApkId: 'a' * 64,
        );
      await runAndroidScenario(
        tester,
        id: 'android_recovery_expanded_en',
        title: 'Android — Recovery options expanded',
        description: 'Recovery card toggled open showing patch, setup, and APK actions.',
        locale: AceLocale.en,
        routeState: 'recovery_expanded',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
        act: (t) async {
          final toggle = find.byKey(
            const ValueKey<String>('android-recovery-toggle-button'),
          );
          await t.ensureVisible(toggle);
          await t.tap(toggle);
          await t.pump();
          await t.pump(const Duration(milliseconds: 150));
        },
      );
    });

    testWidgets('android_confirm_first_setup_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          active: true,
          pendingWork: true,
        );
      host.flowResponses['start'] = <String, dynamic>{
        'step': 'confirm_first_setup',
        'preparation': 'prep-42',
        'run': 'run-99',
      };
      await runAndroidScenario(
        tester,
        id: 'android_confirm_first_setup_en',
        title: 'Android — Confirm first setup (EN)',
        description: 'Dual-checkbox consent card for first-time setup.',
        locale: AceLocale.en,
        routeState: 'confirmFirstSetup',
        host: host,
        beforePump: (c) async {
          await c.initialize(language: AceLocale.en, autoResume: false);
          await c.startTranslate();
        },
      );
    });

    testWidgets('android_confirm_first_setup_id', (tester) async {
      final host = CaptureAndroidHost()
        ..savedLanguage = 'id'
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          active: true,
          pendingWork: true,
          language: 'id',
        );
      host.flowResponses['start'] = <String, dynamic>{
        'step': 'confirm_first_setup',
        'preparation': 'prep-42',
        'run': 'run-99',
      };
      await runAndroidScenario(
        tester,
        id: 'android_confirm_first_setup_id',
        title: 'Android — Confirm first setup (ID)',
        description: 'Dual-checkbox consent card in Bahasa Indonesia.',
        locale: AceLocale.id,
        routeState: 'confirmFirstSetup',
        host: host,
        beforePump: (c) async {
          await c.initialize(language: AceLocale.id, autoResume: false);
          await c.startTranslate();
        },
      );
    });

    testWidgets('android_waiting_for_downloads_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          step: 'WAIT_FOR_DOWNLOADS',
          id: 'setup-77',
          pendingWork: true,
        );
      await runAndroidScenario(
        tester,
        id: 'android_waiting_for_downloads_en',
        title: 'Android - Waiting for setup downloads',
        description: 'Setup download confirmation card after reinstalling game.',
        locale: AceLocale.en,
        routeState: 'waitingForDownloads',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
      );
    });

    testWidgets('android_source_downloads_wait_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pendingWork: true,
          wait: 'SOURCE_DOWNLOADS',
          savedRun: <String, dynamic>{
            'id': 'run-1',
            'action': 'translate',
            'lifecycle': 'authorized',
            'source_downloads': 'required',
          },
        );
      await runAndroidScenario(
        tester,
        id: 'android_source_downloads_wait_en',
        title: 'Android — Source downloads wait',
        description: 'Waiting for in-game source resource downloads.',
        locale: AceLocale.en,
        routeState: 'sourceDownloadsWait',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
      );
    });

    testWidgets('android_running_en', (tester) async {
      final host = CaptureAndroidHost()
        ..serviceWorking = true
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          active: true,
          pendingWork: true,
          workerState: <String, dynamic>{
            'status': 'running',
            'action': 'patch',
            'step': 'build',
            'steps': 6,
          },
        );
      await runAndroidScenario(
        tester,
        id: 'android_running_en',
        title: 'Android — Running',
        description: 'Active worker progress card with live log lines.',
        locale: AceLocale.en,
        routeState: 'running',
        host: host,
        beforePump: (c) async {
          await c.initialize(language: AceLocale.en, autoResume: false);
          host.eventController.add(
            const AndroidPlatformEvent(
              type: AndroidEventType.workerProgress,
              line: 'Connecting to shell provider...',
            ),
          );
          host.eventController.add(
            const AndroidPlatformEvent(
              type: AndroidEventType.workerProgress,
              line: 'Applying English text tables (12/24)...',
            ),
          );
          host.eventController.add(
            const AndroidPlatformEvent(
              type: AndroidEventType.workerProgress,
              line: 'Updating localized texture bundles...',
            ),
          );
        },
      );
    });

    testWidgets('android_completed_en', (tester) async {
      final host = CaptureAndroidHost();
      host.flowResponses['remove'] = <String, dynamic>{
        'step': 'end',
        'end': 'result',
        'record': <String, dynamic>{
          'status': 'done',
          'action': 'remove',
          'launch_allowed': true,
        },
      };
      await runAndroidScenario(
        tester,
        id: 'android_completed_en',
        title: 'Android — Completed',
        description: 'Result card rendered after completing translation removal.',
        locale: AceLocale.en,
        routeState: 'completed',
        host: host,
        beforePump: (c) async {
          await c.initialize(language: AceLocale.en, autoResume: false);
          await c.startRemove();
        },
      );
    });

    testWidgets('android_run_failed_en', (tester) async {
      final host = CaptureAndroidHost()
        ..flowResponses['start'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{'action': 'patch', 'flow': 'flow-1'},
        }
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'end',
          'end': 'failed',
          'record': <String, dynamic>{
            'status': 'error',
            'action': 'patch',
            'error': 'The phone disconnected while files were being copied',
          },
        };
      await runAndroidScenario(
        tester,
        id: 'android_run_failed_en',
        title: 'Android — Run failed',
        description: 'A failed run keeps its log open in the Patching activity row.',
        locale: AceLocale.en,
        routeState: 'idle',
        host: host,
        beforePump: (c) async {
          await c.initialize(language: AceLocale.en, autoResume: false);
          await c.startTranslate();
          host.serviceWorking = false;
          await c.advanceFlow();
        },
      );
    });

    testWidgets('android_space_freed_en', (tester) async {
      final host = CaptureAndroidHost()
        ..flowResponses['launch'] = <String, dynamic>{
          'step': 'start',
          'request': <String, dynamic>{
            'action': 'free_space',
            'remove_saved_apks': false,
            'flow': 'flow-free',
          },
        }
        ..flowResponses['advance'] = <String, dynamic>{
          'step': 'end',
          'end': 'result',
        };
      await runAndroidScenario(
        tester,
        id: 'android_space_freed_en',
        title: 'Android - Space freed result',
        description: 'Result card shown after Free up space completes.',
        locale: AceLocale.en,
        routeState: 'spaceFreed',
        host: host,
        beforePump: (c) async {
          await c.initialize(language: AceLocale.en, autoResume: false);
          await c.launchFreeSpace();
          host.serviceWorking = false;
          host.eventController.add(
            const AndroidPlatformEvent(
              type: AndroidEventType.workerFinished,
              record:
                  '{"status":"space_freed","action":"free_space","flow":"flow-free",'
                  '"freed_bytes":2500000000,"free_bytes":5000000000,'
                  '"removed_saved_apks":false}',
            ),
          );
          for (var i = 0; i < 20 && c.route != AndroidScreenRoute.completed; i++) {
            await Future<void>.microtask(() {});
          }
        },
      );
    });

    testWidgets('android_stop_card_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pendingWork: true,
          step: 'RECOVER_PATCH',
        );
      await runAndroidScenario(
        tester,
        id: 'android_stop_card_en',
        title: 'Android — Stop / Recovery card',
        description: 'Interrupted patch state locking setup choices.',
        locale: AceLocale.en,
        routeState: 'stopCard',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
      );
    });

    testWidgets('android_install_blocked_id', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pendingWork: true,
          step: 'RECOVER_PATCH',
          recoveryPatch: true,
          workerState: <String, dynamic>{
            'status': 'recovery_required',
            'action': 'patch',
            'error':
                'Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]',
          },
        );
      await runAndroidScenario(
        tester,
        id: 'android_install_blocked_id',
        title: 'Android — Install blocked by the phone',
        description: 'The phone refused the game app; the card offers to install again.',
        locale: AceLocale.id,
        routeState: 'stopCard',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.id, autoResume: false),
      );
    });

    testWidgets('android_storage_wait_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pendingWork: true,
          wait: 'STORAGE',
          recoveryPatch: true,
        );
      await runAndroidScenario(
        tester,
        id: 'android_storage_wait_en',
        title: 'Android — Storage wait',
        description: 'Low-storage pause card with Free up space action.',
        locale: AceLocale.en,
        routeState: 'storageWait',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
      );
    });

    testWidgets('android_redownload_wait_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pendingWork: true,
          wait: 'REDOWNLOAD_DOWNLOAD',
          savedRun: <String, dynamic>{
            'id': 'run-1',
            'action': 'translate',
            'lifecycle': 'claimed',
          },
          workerState: <String, dynamic>{
            'status': 'waiting',
            'action': 'patch',
            'worked_ms': 40000,
            'messages': <String>[
              '10:00:30  Damaged game files found; deleting them so the game downloads them again',
            ],
          },
        );
      await runAndroidScenario(
        tester,
        id: 'android_redownload_wait_en',
        title: 'Android — Re-download wait',
        description:
            'Shown after automatic Re-download deletion while waiting for the player to finish downloading assets.',
        locale: AceLocale.en,
        routeState: 'redownloadWait',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
      );
    });

    testWidgets('android_emergency_restore_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pendingWork: true,
          step: 'VERIFY',
          id: 'emerg-uuid-1',
          recoveryApk: true,
          recoveryApkId: 'a' * 64,
        );
      await runAndroidScenario(
        tester,
        id: 'android_emergency_restore_en',
        title: 'Android — Emergency restore',
        description: 'Emergency APK reinstall and verify card.',
        locale: AceLocale.en,
        routeState: 'emergencyRestore',
        host: host,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
      );
    });

    testWidgets('android_overflow_menu_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pristineDeltaHeld: true,
        );
      await runAndroidScenario(
        tester,
        id: 'android_overflow_menu_en',
        title: 'Android — Overflow menu (EN)',
        description: 'Masthead kebab menu open in English showing tool actions.',
        locale: AceLocale.en,
        routeState: 'overflow_menu',
        host: host,
        captureFullPage: false,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
        act: (t) async {
          await t.tap(
            find.byKey(const ValueKey<String>('android-overflow-menu-button')),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
        },
      );
    });

    testWidgets('android_log_dialog_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pristineDeltaHeld: true,
        );
      await runAndroidScenario(
        tester,
        id: 'android_log_dialog_en',
        title: 'Android — Send log dialog',
        description: 'Dialog that says who can read the log before it is sent.',
        locale: AceLocale.en,
        routeState: 'log_dialog',
        host: host,
        controllerOverride: AndroidController(
          host: host,
          logRelay: const LogRelay(address: 'https://relay.test/'),
        ),
        captureFullPage: false,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
        act: (t) async {
          await t.tap(
            find.byKey(const ValueKey<String>('android-overflow-menu-button')),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
          await t.tap(find.byKey(const ValueKey<String>('android-log-button')));
          await t.pump();
          await t.pump(const Duration(milliseconds: 400));
        },
      );
    });

    testWidgets('android_log_dialog_id', (tester) async {
      final host = CaptureAndroidHost()
        ..savedLanguage = 'id'
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pristineDeltaHeld: true,
        );
      await runAndroidScenario(
        tester,
        id: 'android_log_dialog_id',
        title: 'Android — Send log dialog',
        description: 'Dialog that says who can read the log before it is sent.',
        locale: AceLocale.id,
        routeState: 'log_dialog',
        host: host,
        controllerOverride: AndroidController(
          host: host,
          logRelay: const LogRelay(address: 'https://relay.test/'),
        ),
        captureFullPage: false,
        beforePump: (c) => c.initialize(language: AceLocale.id, autoResume: false),
        act: (t) async {
          await t.tap(
            find.byKey(const ValueKey<String>('android-overflow-menu-button')),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
          await t.tap(find.byKey(const ValueKey<String>('android-log-button')));
          await t.pump();
          await t.pump(const Duration(milliseconds: 400));
        },
      );
    });

    testWidgets('android_overflow_menu_id', (tester) async {
      final host = CaptureAndroidHost()
        ..savedLanguage = 'id'
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pristineDeltaHeld: true,
        );
      await runAndroidScenario(
        tester,
        id: 'android_overflow_menu_id',
        title: 'Android — Overflow menu (ID)',
        description: 'Masthead kebab menu open in Bahasa Indonesia.',
        locale: AceLocale.id,
        routeState: 'overflow_menu',
        host: host,
        captureFullPage: false,
        beforePump: (c) => c.initialize(language: AceLocale.id, autoResume: false),
        act: (t) async {
          await t.tap(
            find.byKey(const ValueKey<String>('android-overflow-menu-button')),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
        },
      );
    });

    testWidgets('android_remove_dialog_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pristineDeltaHeld: true,
        );
      await runAndroidScenario(
        tester,
        id: 'android_remove_dialog_en',
        title: 'Android — Remove confirmation dialog',
        description: 'Confirmation dialog opened from the overflow menu.',
        locale: AceLocale.en,
        routeState: 'remove_dialog',
        host: host,
        captureFullPage: false,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
        act: (t) async {
          await t.tap(
            find.byKey(const ValueKey<String>('android-overflow-menu-button')),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
          final btn = find.byKey(const ValueKey<String>('android-remove-button'));
          await t.tap(btn);
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
        },
      );
    });

    testWidgets('android_free_space_dialog_en', (tester) async {
      final host = CaptureAndroidHost()
        ..reopenPayload = CaptureAndroidHost.reopenJson(
          pendingWork: true,
          step: 'VERIFY',
          id: 'emerg-uuid-1',
          recoveryApk: true,
          savedBytes: 4200000000,
          prepareBytes: 8500000000,
          recoveryApkId: 'a' * 64,
        );
      await runAndroidScenario(
        tester,
        id: 'android_free_space_dialog_en',
        title: 'Android — Free up space dialog',
        description: 'Dialog with optional Saved APK removal checkbox.',
        locale: AceLocale.en,
        routeState: 'free_space_dialog',
        host: host,
        captureFullPage: false,
        beforePump: (c) => c.initialize(language: AceLocale.en, autoResume: false),
        act: (t) async {
          await t.tap(
            find.byKey(const ValueKey<String>('android-overflow-menu-button')),
          );
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
          final btn = find.byKey(
            const ValueKey<String>('android-free-space-button'),
          );
          await t.tap(btn);
          await t.pump();
          await t.pump(const Duration(milliseconds: 250));
        },
      );
    });
  });

  group('Fallback Shell', () {
    testWidgets('shell_fallback_ready_en', (tester) async {
      final bridge = CaptureBridgeClient()
        ..bridgeReady = true
        ..coreVersion = '0.1.0';
      await captureScenario(
        tester: tester,
        id: 'shell_fallback_ready_en',
        folder: 'shell',
        title: 'Fallback shell — Ready',
        description: 'StatusShellScreen fallback rendered without controllers.',
        platform: TargetPlatform.android,
        locale: AceLocale.en,
        routeState: 'fallback_ready',
        logicalSize: _kAndroidSize,
        dpr: _kDpr,
        builder: () => buildCaptureShellApp(
          bridge: bridge,
          locale: AceLocale.en,
        ),
        onCleanup: bridge.dispose,
      );
    });

    testWidgets('shell_fallback_error_en', (tester) async {
      final bridge = CaptureBridgeClient()
        ..bridgeReady = false
        ..coreVersion = '0.1.0'
        ..statusErrorDetail = 'Failed to initialize native Rust bridge';
      await captureScenario(
        tester: tester,
        id: 'shell_fallback_error_en',
        folder: 'shell',
        title: 'Fallback shell — Bridge error',
        description: 'StatusShellScreen fallback displaying bridge error banner.',
        platform: TargetPlatform.android,
        locale: AceLocale.en,
        routeState: 'fallback_error',
        logicalSize: _kAndroidSize,
        dpr: _kDpr,
        builder: () => buildCaptureShellApp(
          bridge: bridge,
          locale: AceLocale.en,
        ),
        onCleanup: bridge.dispose,
      );
    });
  });
}
