import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_tone.dart';

/// Shared card surface used by the PC, USB, Android, and fallback workspaces.
class AceSurfaceCard extends StatelessWidget {
  const AceSurfaceCard({
    super.key,
    required this.child,
    this.tone = AceTone.neutral,
    this.background,
    this.borderColor,
    this.padding = const EdgeInsets.all(AceSpace.lg),
  });

  final Widget child;
  final AceTone tone;
  final Color? background;
  final Color? borderColor;
  final EdgeInsetsGeometry padding;

  @override
  Widget build(BuildContext context) {
    return Material(
      color: background ?? tone.background,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AceRadius.card),
        side: BorderSide(color: borderColor ?? tone.border),
      ),
      clipBehavior: Clip.antiAlias,
      child: Padding(padding: padding, child: child),
    );
  }
}
