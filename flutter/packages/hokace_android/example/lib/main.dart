import 'package:flutter/widgets.dart';

void main() {
  runApp(const HokAceAndroidExampleApp());
}

class HokAceAndroidExampleApp extends StatelessWidget {
  const HokAceAndroidExampleApp({super.key});

  @override
  Widget build(BuildContext context) {
    return WidgetsApp(
      color: const Color(0xFF000000),
      builder: (BuildContext context, Widget? child) {
        return const Center(
          child: Text('hokace_android bare host'),
        );
      },
    );
  }
}
