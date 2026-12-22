import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_android/hokace_android.dart';

import 'package:hokace_patcher/src/android/android_view_model.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';

ProviderEnvironment _environment({
  int sdkInt = 35,
  bool shizukuInstalled = true,
  bool shizukuAlive = true,
  bool shizukuPermission = true,
  bool shizukuUid = true,
  bool wifiConnected = true,
  bool wirelessPaired = true,
  bool wirelessSwitchedOn = true,
}) {
  return ProviderEnvironment(
    sdkInt: sdkInt,
    release: sdkInt == 29 ? '10' : '15',
    manufacturer: 'Xiaomi',
    model: 'Redmi Note 9 Pro',
    shizukuInstalled: shizukuInstalled,
    shizukuAlive: shizukuAlive,
    shizukuPermission: shizukuPermission,
    shizukuUid: shizukuUid ? 2000 : 0,
    wifiConnected: wifiConnected,
    wirelessPaired: wirelessPaired,
    wirelessSwitchedOn: wirelessSwitchedOn,
  );
}

void main() {
  const strings = AceStrings(AceLocale.en);
  var calls = <String>[];

  AndroidProviderReadiness project(
    ShellProviderKind provider,
    ProviderEnvironment? environment,
  ) {
    return projectAndroidProviderReadiness(
      provider: provider,
      environment: environment,
      strings: strings,
      onOpenShizuku: () => calls.add('shizuku'),
      onRequestShizukuPermission: () => calls.add('permission'),
      onPairWireless: () => calls.add('pair'),
      onOpenWirelessSettings: () => calls.add('wireless'),
      onStartPatching: () => calls.add('start'),
    );
  }

  setUp(() => calls = <String>[]);

  group('projectAndroidProviderReadiness', () {
    test('Shizuku reports install, start, authorize, and ready states', () {
      final missing = project(ShellProviderKind.shizuku, null);
      expect(missing.needsAccess, isTrue);
      expect(missing.heading, strings.installShizuku);
      expect(missing.primaryLabel, strings.getShizuku);
      missing.onPrimaryPressed!();
      expect(calls, <String>['shizuku']);

      final stopped = project(
        ShellProviderKind.shizuku,
        _environment(shizukuAlive: false),
      );
      expect(stopped.heading, strings.startShizuku);
      stopped.onPrimaryPressed!();
      expect(calls.last, 'shizuku');

      final unauthorized = project(
        ShellProviderKind.shizuku,
        _environment(shizukuPermission: false),
      );
      expect(unauthorized.heading, strings.authorizeShizuku);
      unauthorized.onPrimaryPressed!();
      expect(calls.last, 'permission');

      final ready = project(ShellProviderKind.shizuku, _environment());
      expect(ready.needsAccess, isFalse);
      expect(ready.heading, strings.readyWhenYouAre);
      ready.onPrimaryPressed!();
      expect(calls.last, 'start');
    });

    test('Wireless reports SDK, Wi-Fi, pairing, switch, and ready states', () {
      final oldAndroid = project(
        ShellProviderKind.wireless,
        _environment(sdkInt: 29),
      );
      expect(oldAndroid.needsAccess, isTrue);
      expect(oldAndroid.detail, strings.wirelessRequiresAndroid11);
      expect(oldAndroid.onPrimaryPressed, isNull);

      final noWifi = project(
        ShellProviderKind.wireless,
        _environment(wifiConnected: false),
      );
      expect(noWifi.heading, strings.connectToWifi);
      noWifi.onPrimaryPressed!();
      expect(calls.last, 'wireless');

      final unpaired = project(
        ShellProviderKind.wireless,
        _environment(wirelessPaired: false),
      );
      expect(unpaired.heading, strings.pairWirelessDebugging);
      expect(unpaired.primaryLabel, strings.pair);
      unpaired.onPrimaryPressed!();
      expect(calls.last, 'pair');

      final switchedOff = project(
        ShellProviderKind.wireless,
        _environment(wirelessSwitchedOn: false),
      );
      expect(switchedOff.heading, strings.turnOnWirelessDebugging);
      switchedOff.onPrimaryPressed!();
      expect(calls.last, 'wireless');

      final ready = project(ShellProviderKind.wireless, _environment());
      expect(ready.needsAccess, isFalse);
      ready.onPrimaryPressed!();
      expect(calls.last, 'start');
    });

    test('Root is always ready and starts patching', () {
      final ready = project(ShellProviderKind.root, null);
      expect(ready.needsAccess, isFalse);
      expect(ready.heading, strings.readyWhenYouAre);
      ready.onPrimaryPressed!();
      expect(calls, <String>['start']);
    });
  });

  group('Android labels, guides, and formatting', () {
    test('provider labels and descriptions follow the selected provider', () {
      expect(
        androidProviderLabel(ShellProviderKind.wireless, strings),
        strings.providerWireless,
      );
      expect(
        androidProviderLabel(ShellProviderKind.shizuku, strings),
        strings.providerShizuku,
      );
      expect(
        androidProviderLabel(ShellProviderKind.root, strings),
        strings.providerRoot,
      );
      expect(
        androidProviderDescription(ShellProviderKind.root, strings),
        strings.connectionRootDescription,
      );
    });

    test('guide lines adapt to provider and Android SDK', () {
      expect(
        androidGuideLines(
          provider: ShellProviderKind.wireless,
          sdkInt: 29,
          strings: strings,
        ),
        <String>[strings.wirelessRequiresAndroid11],
      );
      expect(
        androidGuideLines(
          provider: ShellProviderKind.wireless,
          sdkInt: 35,
          strings: strings,
        ),
        hasLength(5),
      );
      expect(
        androidGuideLines(
          provider: ShellProviderKind.shizuku,
          sdkInt: 29,
          strings: strings,
        ),
        contains(strings.shizukuGuideStartAndroid10),
      );
      expect(
        androidGuideLines(
          provider: ShellProviderKind.shizuku,
          sdkInt: 35,
          strings: strings,
        ),
        contains(strings.shizukuGuideStart),
      );
      expect(
        androidGuideLines(
          provider: ShellProviderKind.root,
          sdkInt: null,
          strings: strings,
        ),
        hasLength(4),
      );
    });

    test('formatAndroidFreeSpaceLabel matches Rust decimal labels', () {
      expect(formatAndroidFreeSpaceLabel(-5), '0 MB');
      expect(formatAndroidFreeSpaceLabel(0), '0 MB');
      expect(formatAndroidFreeSpaceLabel(1), '<1 MB');
      expect(formatAndroidFreeSpaceLabel(1000000), '1 MB');
      expect(formatAndroidFreeSpaceLabel(37896229), '37 MB');
      expect(formatAndroidFreeSpaceLabel(999999999), '999 MB');
      expect(formatAndroidFreeSpaceLabel(1000000000), '1.0 GB');
      expect(formatAndroidFreeSpaceLabel(2500000000), '2.5 GB');
      expect(formatAndroidFreeSpaceLabel(2499999999), '2.4 GB');
      expect(
        formatAndroidFreeSpaceLabel(2499999999, nonBreaking: true),
        '2.4\u00A0GB',
      );
      expect(
        formatAndroidFreeSpaceLabel(37896229, nonBreaking: true),
        '37\u00A0MB',
      );
      expect(
        formatAndroidFreeSpaceLabel(1, nonBreaking: true),
        '<1\u00A0MB',
      );
    });

    test('androidStagePillLabel strips numbered stage prefixes', () {
      const en = AceStrings(AceLocale.en);
      const id = AceStrings(AceLocale.id);
      expect(androidStagePillLabel(en.s03Working), 'IN PROGRESS');
      expect(androidStagePillLabel(en.s03Done), 'DONE');
      expect(androidStagePillLabel(en.s03NeedsAttention), 'NEEDS ATTENTION');
      expect(androidStagePillLabel(id.s03Working), 'SEDANG BERJALAN');
      expect(androidStagePillLabel(id.s03Done), 'SELESAI');
      expect(androidStagePillLabel(id.s03NeedsAttention), 'PERLU PERHATIAN');
      expect(androidStagePillLabel('  READY  '), 'READY');
    });

    test('formatAndroidBytes renders B, KB, and MB', () {
      expect(formatAndroidBytes(0), '0 B');
      expect(formatAndroidBytes(512), '512 B');
      expect(formatAndroidBytes(2048), '2.0 KB');
      expect(formatAndroidBytes(5 * 1024 * 1024), '5.0 MB');
    });
  });
}
