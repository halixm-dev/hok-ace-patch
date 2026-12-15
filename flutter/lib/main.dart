import 'package:flutter/material.dart';

import 'src/app/font_licenses.dart';
import 'src/app/hok_ace_app.dart';
import 'src/bridge/bridge_client.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  registerFontLicenses();
  runApp(HokAceApp(bridge: LiveBridgeClient()));
}
