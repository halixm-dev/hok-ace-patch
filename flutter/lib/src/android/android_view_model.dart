import 'package:flutter/foundation.dart';
import 'package:hokace_android/hokace_android.dart';

import '../generated/strings.g.dart';

/// Presentation model for Android's provider-readiness card.
@immutable
class AndroidProviderReadiness {
  const AndroidProviderReadiness({
    required this.needsAccess,
    required this.heading,
    required this.detail,
    required this.primaryLabel,
    required this.onPrimaryPressed,
  });

  final bool needsAccess;
  final String heading;
  final String detail;
  final String primaryLabel;
  final VoidCallback? onPrimaryPressed;
}

AndroidProviderReadiness projectAndroidProviderReadiness({
  required ShellProviderKind provider,
  required ProviderEnvironment? environment,
  required AceStrings strings,
  required VoidCallback onOpenShizuku,
  required VoidCallback onRequestShizukuPermission,
  required VoidCallback onPairWireless,
  required VoidCallback onOpenWirelessSettings,
  required VoidCallback onStartPatching,
}) {
  final ready = AndroidProviderReadiness(
    needsAccess: false,
    heading: strings.readyWhenYouAre,
    detail: strings.letsGetStarted,
    primaryLabel: strings.startPatching,
    onPrimaryPressed: onStartPatching,
  );
  switch (provider) {
    case ShellProviderKind.shizuku:
      if (environment == null || !environment.shizukuInstalled) {
        return AndroidProviderReadiness(
          needsAccess: true,
          heading: strings.installShizuku,
          detail: strings.shizukuIsRequiredInstallItFrom,
          primaryLabel: strings.getShizuku,
          onPrimaryPressed: onOpenShizuku,
        );
      }
      if (!environment.shizukuAlive) {
        return AndroidProviderReadiness(
          needsAccess: true,
          heading: strings.startShizuku,
          detail: strings.shizukuMustBeRunningStartItThen,
          primaryLabel: strings.openShizuku,
          onPrimaryPressed: onOpenShizuku,
        );
      }
      if (!environment.shizukuPermission) {
        return AndroidProviderReadiness(
          needsAccess: true,
          heading: strings.authorizeShizuku,
          detail: strings.openShizukuStartItAndAllowHokAce,
          primaryLabel: strings.authorizeShizuku,
          onPrimaryPressed: onRequestShizukuPermission,
        );
      }
      return ready;

    case ShellProviderKind.wireless:
      if (environment != null &&
          environment.sdkInt > 0 &&
          environment.sdkInt < 30) {
        return AndroidProviderReadiness(
          needsAccess: true,
          heading: strings.providerWireless,
          detail: strings.wirelessRequiresAndroid11,
          primaryLabel: strings.startPatching,
          onPrimaryPressed: null,
        );
      }
      if (environment == null || !environment.wifiConnected) {
        return AndroidProviderReadiness(
          needsAccess: true,
          heading: strings.connectToWifi,
          detail: strings.wirelessNoWifi,
          primaryLabel: strings.openWirelessDebuggingButton,
          onPrimaryPressed: onOpenWirelessSettings,
        );
      }
      if (!environment.wirelessPaired) {
        return AndroidProviderReadiness(
          needsAccess: true,
          heading: strings.pairWirelessDebugging,
          detail: strings.pairWirelessInstruction,
          primaryLabel: strings.pair,
          onPrimaryPressed: onPairWireless,
        );
      }
      if (!environment.wirelessSwitchedOn) {
        return AndroidProviderReadiness(
          needsAccess: true,
          heading: strings.turnOnWirelessDebugging,
          detail: strings.wirelessOffIdle,
          primaryLabel: strings.openWirelessDebuggingButton,
          onPrimaryPressed: onOpenWirelessSettings,
        );
      }
      return ready;

    case ShellProviderKind.root:
      return ready;
  }
}

String androidProviderLabel(ShellProviderKind provider, AceStrings strings) {
  switch (provider) {
    case ShellProviderKind.wireless:
      return strings.providerWireless;
    case ShellProviderKind.shizuku:
      return strings.providerShizuku;
    case ShellProviderKind.root:
      return strings.providerRoot;
  }
}

String androidProviderDescription(
  ShellProviderKind provider,
  AceStrings strings,
) {
  switch (provider) {
    case ShellProviderKind.wireless:
      return strings.connectionWirelessDescription;
    case ShellProviderKind.shizuku:
      return strings.connectionShizukuDescription;
    case ShellProviderKind.root:
      return strings.connectionRootDescription;
  }
}

List<String> androidGuideLines({
  required ShellProviderKind provider,
  required int? sdkInt,
  required AceStrings strings,
}) {
  final sdk = sdkInt ?? 30;
  switch (provider) {
    case ShellProviderKind.wireless:
      if (sdk > 0 && sdk < 30) {
        return <String>[strings.wirelessRequiresAndroid11];
      }
      return <String>[
        strings.wirelessGuideWifi,
        strings.wirelessGuideDeveloper,
        strings.wirelessGuideSwitch,
        strings.wirelessGuidePair,
        strings.wirelessGuideStart,
      ];
    case ShellProviderKind.root:
      return <String>[
        strings.rootGuideRoot,
        strings.rootGuideAllow,
        strings.rootGuideStart,
        strings.rootGuideHiding,
      ];
    case ShellProviderKind.shizuku:
      return <String>[
        strings.shizukuGuideInstall,
        if (sdk >= 30)
          strings.shizukuGuideStart
        else
          strings.shizukuGuideStartAndroid10,
        strings.shizukuGuideAllow,
      ];
  }
}

/// Strips the numbered stage prefix ("03  /  ") from a shared status stage label.
String androidStagePillLabel(String raw) {
  final slash = raw.indexOf('/');
  return (slash >= 0 ? raw.substring(slash + 1) : raw).trim();
}

/// Decimal size label matching Rust `storage_budget::free_space_label`.
///
/// When [nonBreaking] is true, replaces regular spaces with `\u00A0` so
/// numbers and units never wrap across lines (matching Android `UiText.size`).
String formatAndroidFreeSpaceLabel(int bytes, {bool nonBreaking = false}) {
  const gb = 1000000000;
  const tenthGb = 100000000;
  const mb = 1000000;
  final value = bytes < 0 ? 0 : bytes;
  final String label;
  if (value >= gb) {
    final tenths = value ~/ tenthGb;
    label = '${tenths ~/ 10}.${tenths % 10} GB';
  } else if (value > 0 && value < mb) {
    label = '<1 MB';
  } else {
    label = '${value ~/ mb} MB';
  }
  return nonBreaking ? label.replaceAll(' ', '\u00A0') : label;
}

String formatAndroidBytes(int bytes) {
  if (bytes <= 0) {
    return '0 B';
  }
  const mb = 1024 * 1024;
  if (bytes >= mb) {
    return '${(bytes / mb).toStringAsFixed(1)} MB';
  }
  if (bytes >= 1024) {
    return '${(bytes / 1024).toStringAsFixed(1)} KB';
  }
  return '$bytes B';
}
