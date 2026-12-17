import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import '../android/android_controller.dart';
import '../bridge/bridge_client.dart';
import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import '../pc/pc_controller.dart';
import '../platform/windows_host.dart';
import '../settings/app_settings.dart';
import '../ui/status_shell_screen.dart';
import '../usb/adb_driver.dart';
import '../usb/usb_controller.dart';

class HokAceApp extends StatefulWidget {
  const HokAceApp({
    super.key,
    required this.bridge,
    this.host,
    this.settings,
    this.environment,
    this.usbDriverInstaller,
    this.androidHost,
    this.initialLocale = AceLocale.en,
    this.initialTarget,
  });

  final BridgeClient bridge;
  final HostPlatform? host;
  final AppSettingsStore? settings;
  final AppEnvironment? environment;
  final AdbDriverInstaller? usbDriverInstaller;
  final AndroidHostClient? androidHost;
  final AceLocale initialLocale;
  final AppTarget? initialTarget;

  @override
  State<HokAceApp> createState() => _HokAceAppState();
}

class _HokAceAppState extends State<HokAceApp> {
  final GlobalKey<NavigatorState> _navigatorKey = GlobalKey<NavigatorState>();
  late final HostPlatform _host = widget.host ?? MethodChannelHostPlatform();
  late final AppSettingsStore _settings =
      widget.settings ?? FileAppSettingsStore();
  late final AppEnvironment _environment =
      widget.environment ?? AppEnvironment.detect();
  late final PcController _pcController = PcController(
    bridge: widget.bridge,
    host: _host,
    settings: _settings,
    environment: _environment,
  );
  late final UsbController _usbController = UsbController(
    bridge: widget.bridge,
    host: _host,
    settings: _settings,
    environment: _environment,
    driverInstaller: widget.usbDriverInstaller,
    onForcePhone: _forcePhoneTarget,
    onSyncWorkDir: (path) => _pcController.selectWorkDir(path),
    onSyncLocale: (locale) {
      if (_locale != locale && mounted) {
        setState(() {
          _locale = locale;
        });
      }
    },
    onCheckExternalBusy: () => _pcController.busy,
  );
  late final AndroidController _androidController = AndroidController(
    host: widget.androidHost,
    onSyncLocale: (locale) {
      if (_locale != locale && mounted) {
        setState(() {
          _locale = locale;
        });
      }
    },
  );

  late AceLocale _locale = widget.initialLocale;
  late AppTarget _target = widget.initialTarget ?? AppTarget.phone;

  @override
  void initState() {
    super.initState();
    _host.setOnCloseRequested(_handleCloseRequested);
    _pcController.addListener(_syncPreventClose);
    _usbController.addListener(_syncPreventClose);
    _restoreSettings();
  }

  void _syncPreventClose() {
    final prevent =
        _pcController.busy || _usbController.busy || _usbController.driverBusy;
    _host.setPreventClose(prevent);
  }

  void _forcePhoneTarget() {
    if (_target == AppTarget.phone || !mounted) {
      return;
    }
    setState(() {
      _target = AppTarget.phone;
    });
    if (defaultTargetPlatform == TargetPlatform.windows) {
      _usbController.startUsbPolling();
    }
  }

  Future<void> _restoreSettings() async {
    if (defaultTargetPlatform == TargetPlatform.android) {
      await _androidController.initialize();
      return;
    }
    final snapshot = await _settings.load();
    if (!mounted) {
      return;
    }
    setState(() {
      if (widget.initialTarget == null) {
        _target = snapshot.target;
      }
      _locale = snapshot.language;
    });
    await _usbController.initialize(
      workDir: snapshot.workDir,
      language: _locale,
    );
    if (snapshot.workDir != null) {
      await _pcController.selectWorkDir(snapshot.workDir!);
    }
    if (defaultTargetPlatform == TargetPlatform.windows) {
      final hasPending = await _usbController.discoverSavedWork();
      if (_target == AppTarget.phone) {
        _usbController.startUsbPolling();
      }
      if (!hasPending && _target == AppTarget.pc) {
        await _pcController.open(rememberedGame: snapshot.pcGame);
      }
    }
  }

  void _handleCloseRequested() {
    if (_pcController.busy) {
      final navContext = _navigatorKey.currentContext;
      if (navContext == null) {
        return;
      }
      final strings = AceStrings(_locale);
      showDialog<void>(
        context: navContext,
        builder: (dialogContext) {
          return AlertDialog(
            backgroundColor: AceColors.cardSolid,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(AceRadius.card),
            ),
            title: Text(strings.pcCloseWaitTitle, style: AceType.heading),
            content: Text(
              strings.pcCloseWait,
              style: AceType.body.copyWith(color: AceColors.textMuted),
            ),
            actions: [
              FilledButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: Text(strings.ok),
              ),
            ],
          );
        },
      );
      return;
    }
    if (_usbController.busy || _usbController.driverBusy) {
      _usbController.requestClose(AceStrings(_locale));
      return;
    }
    _host.closeWindow();
  }

  Future<void> _setLocale(AceLocale next) async {
    if (_locale == next ||
        _pcController.busy ||
        _usbController.busy ||
        _usbController.pendingWork ||
        _usbController.driverBusy ||
        _androidController.busy ||
        _androidController.pendingWork) {
      return;
    }
    if (defaultTargetPlatform == TargetPlatform.windows &&
        !await _usbController.settingsAvailable()) {
      return;
    }
    if (!mounted) {
      return;
    }
    setState(() {
      _locale = next;
    });
    if (defaultTargetPlatform == TargetPlatform.android) {
      await _androidController.syncLocale(next);
      return;
    }
    _usbController.syncLocale(next);
    await _settings.save(language: next);
  }

  Future<void> _setTarget(AppTarget next) async {
    if (_target == next ||
        _pcController.busy ||
        _usbController.busy ||
        _usbController.pendingWork ||
        _usbController.driverBusy) {
      return;
    }
    if (defaultTargetPlatform == TargetPlatform.windows &&
        !await _usbController.settingsAvailable()) {
      return;
    }
    if (!mounted) {
      return;
    }
    setState(() {
      _target = next;
    });
    await _settings.save(target: next);
    if (next == AppTarget.pc) {
      _usbController.stopUsbPolling();
      final snapshot = await _settings.load();
      await _pcController.open(rememberedGame: snapshot.pcGame);
    } else if (defaultTargetPlatform == TargetPlatform.windows) {
      await _usbController.refreshWorkDir();
      _usbController.startUsbPolling();
    }
  }

  @override
  void dispose() {
    _host.setOnCloseRequested(null);
    _pcController.removeListener(_syncPreventClose);
    _usbController.removeListener(_syncPreventClose);
    _pcController.dispose();
    _usbController.dispose();
    _androidController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final strings = AceStrings(_locale);
    return MaterialApp(
      navigatorKey: _navigatorKey,
      debugShowCheckedModeBanner: false,
      title: strings.communityPatcherHokAce,
      theme: aceTheme(),
      locale: Locale(_locale.code),
      supportedLocales: const [Locale('en'), Locale('id')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: StatusShellScreen(
        bridge: widget.bridge,
        strings: strings,
        locale: _locale,
        onLocaleChanged: _setLocale,
        target: _target,
        onTargetChanged: _setTarget,
        pcController: _pcController,
        usbController: _usbController,
        androidController: _androidController,
      ),
    );
  }
}
