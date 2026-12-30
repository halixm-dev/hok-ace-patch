import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_tone.dart';

/// Rounded inline notice/warning/error banner shared by all workspaces.
class AceNoticeBanner extends StatelessWidget {
  const AceNoticeBanner({
    super.key,
    this.text,
    this.child,
    this.tone = AceTone.neutral,
    this.backgroundColor,
    this.foregroundColor,
    this.borderColor,
    this.bordered = true,
    this.padding = const EdgeInsets.all(AceSpace.sm),
    this.borderRadius = AceRadius.field,
    this.textStyle,
    this.width,
  }) : assert(text != null || child != null, 'Provide text or child');

  final String? text;
  final Widget? child;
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
    final banner = Container(
      width: width,
      padding: padding,
      decoration: BoxDecoration(
        color: backgroundColor ?? tone.background,
        borderRadius: BorderRadius.circular(borderRadius),
        border: bordered ? Border.all(color: borderColor ?? tone.border) : null,
      ),
      child:
          child ??
          Text(
            text!,
            style: (textStyle ?? AceType.body).copyWith(
              color: foregroundColor ?? tone.foreground,
            ),
          ),
    );
    // An error appears while the player looks elsewhere, so it is announced.
    return tone == AceTone.error
        ? Semantics(container: true, liveRegion: true, child: banner)
        : banner;
  }
}
