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
    this.sweep = false,
  });

  final Widget child;
  final AceTone tone;
  final Color? background;
  final Color? borderColor;
  final EdgeInsetsGeometry padding;
  final bool sweep;

  @override
  Widget build(BuildContext context) {
    final useSweep = sweep && tone == AceTone.neutral && background == null;
    if (useSweep) {
      return Material(
        color: Colors.transparent,
        borderRadius: BorderRadius.circular(AceRadius.card),
        clipBehavior: Clip.antiAlias,
        child: DecoratedBox(
          decoration: BoxDecoration(
            gradient: const LinearGradient(
              begin: Alignment.topLeft,
              end: Alignment.bottomRight,
              colors: [
                AceColors.surface,
                AceColors.cardSweepLilac,
                AceColors.cardSweepBlue,
              ],
            ),
            borderRadius: BorderRadius.circular(AceRadius.card),
            border: borderColor != null ? Border.all(color: borderColor!) : null,
          ),
          child: Padding(padding: padding, child: child),
        ),
      );
    }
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
