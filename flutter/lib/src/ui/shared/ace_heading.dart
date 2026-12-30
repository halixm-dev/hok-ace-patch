import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';

/// A card title that screen readers list as a heading.
class AceHeading extends StatelessWidget {
  const AceHeading(this.text, {super.key, this.color, this.liveRegion = false});

  final String text;
  final Color? color;

  /// True for a title that states the current status, so a change is announced.
  final bool liveRegion;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      container: true,
      header: true,
      liveRegion: liveRegion,
      child: Text(text, style: AceType.heading.copyWith(color: color)),
    );
  }
}
