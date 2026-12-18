import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

const _licenseAssets = <String, String>{
  'Barlow / Barlow Condensed': 'assets/fonts/OFL.txt',
  'Commissioner': 'assets/fonts/commissioner-OFL.txt',
  'Fragment Mono': 'assets/fonts/fragmentmono-OFL.txt',
  'Ace Heading (Hubot Sans)': 'assets/fonts/hubotsans-OFL.txt',
};

void registerFontLicenses() {
  LicenseRegistry.addLicense(() async* {
    for (final entry in _licenseAssets.entries) {
      final text = await rootBundle.loadString(entry.value);
      yield LicenseEntryWithLineBreaks([entry.key], text);
    }
  });
}
