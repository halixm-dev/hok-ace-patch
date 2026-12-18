import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';

/// Exposes the actual allocated width of an [AceResponsiveTwoColumn] column
/// so descendants can make responsive decisions without relying on
/// [LayoutBuilder] inside [IntrinsicHeight].
class AceColumnWidth extends InheritedWidget {
  const AceColumnWidth({super.key, required this.width, required super.child});

  final double width;

  static double? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<AceColumnWidth>()?.width;

  @override
  bool updateShouldNotify(AceColumnWidth oldWidget) => width != oldWidget.width;
}

/// Responsive two-column workspace layout with a 3:2 split on wide screens.
class AceResponsiveTwoColumn extends StatelessWidget {
  const AceResponsiveTwoColumn({
    super.key,
    required this.primary,
    required this.secondary,
    this.breakpoint = 740,
    this.primaryFlex = 3,
    this.secondaryFlex = 2,
    this.horizontalGap = AceSpace.md,
    this.verticalGap = AceSpace.md,
  });

  final Widget primary;
  final Widget secondary;
  final double breakpoint;
  final int primaryFlex;
  final int secondaryFlex;
  final double horizontalGap;
  final double verticalGap;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth >= breakpoint) {
          final available = (constraints.maxWidth - horizontalGap).clamp(
            0.0,
            double.infinity,
          );
          final totalFlex = primaryFlex + secondaryFlex;
          final primaryWidth = available * primaryFlex / totalFlex;
          final secondaryWidth = available * secondaryFlex / totalFlex;
          return IntrinsicHeight(
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(
                  flex: primaryFlex,
                  child: AceColumnWidth(width: primaryWidth, child: primary),
                ),
                SizedBox(width: horizontalGap),
                Expanded(
                  flex: secondaryFlex,
                  child: AceColumnWidth(
                    width: secondaryWidth,
                    child: secondary,
                  ),
                ),
              ],
            ),
          );
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            AceColumnWidth(width: constraints.maxWidth, child: primary),
            SizedBox(height: verticalGap),
            AceColumnWidth(width: constraints.maxWidth, child: secondary),
          ],
        );
      },
    );
  }
}
