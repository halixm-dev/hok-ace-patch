import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_tone.dart';

/// Rounded inline notice/warning/error banner shared by all workspaces.
class AceNoticeBanner extends StatelessWidget {
  const AceNoticeBanner({
    super.key,
    required this.text,
    this.tone = AceTone.neutral,
    this.backgroundColor,
    this.foregroundColor,
    this.borderColor,
    this.bordered = true,
    this.padding = const EdgeInsets.all(AceSpace.sm),
    this.borderRadius = AceRadius.field,
    this.textStyle,
    this.width,
  });

  final String text;
  final AceTone tone;
  final Color? backgroundColor;
  final Color? foregroundColor;
  final Color? borderColor;
  final bool bordered;
  final EdgeInsetsGeometry padding;
  final double borderRadius;
  final TextStyle? textStyle;
  final double? width;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: width,
      padding: padding,
      decoration: BoxDecoration(
        color: backgroundColor ?? tone.background,
        borderRadius: BorderRadius.circular(borderRadius),
        border: bordered ? Border.all(color: borderColor ?? tone.border) : null,
      ),
      child: Text(
        text,
        style: (textStyle ?? AceType.body).copyWith(
          color: foregroundColor ?? tone.foreground,
        ),
      ),
    );
  }
}
