import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_tone.dart';

/// Rounded status or stage pill shared by PC, USB, Android, and shell cards.
class AceStatusPill extends StatelessWidget {
  const AceStatusPill({
    super.key,
    required this.label,
    this.tone = AceTone.neutral,
    this.background,
    this.foreground,
    this.borderColor,
    this.liveRegion = false,
    this.textStyle,
    this.alignment = Alignment.centerLeft,
  });

  final String label;
  final AceTone tone;
  final Color? background;
  final Color? foreground;
  final Color? borderColor;
  final bool liveRegion;
  final TextStyle? textStyle;
  final AlignmentGeometry? alignment;

  @override
  Widget build(BuildContext context) {
    Widget pill = Container(
      padding: const EdgeInsets.symmetric(
        horizontal: AceSpace.sm,
        vertical: AceSpace.xxs,
      ),
      decoration: BoxDecoration(
        color: background ?? tone.background,
        borderRadius: BorderRadius.circular(AceRadius.button),
        border: borderColor == null ? null : Border.all(color: borderColor!),
      ),
      child: Text(
        label,
        style: (textStyle ?? AceType.label).copyWith(
          color: foreground ?? tone.foreground,
        ),
      ),
    );
    if (liveRegion) {
      pill = Semantics(
        container: true,
        liveRegion: true,
        label: label,
        excludeSemantics: true,
        child: pill,
      );
    }
    if (alignment != null) {
      pill = Align(alignment: alignment!, child: pill);
    }
    return pill;
  }
}
