import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';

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
          return IntrinsicHeight(
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(flex: primaryFlex, child: primary),
                SizedBox(width: horizontalGap),
                Expanded(flex: secondaryFlex, child: secondary),
              ],
            ),
          );
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            primary,
            SizedBox(height: verticalGap),
            secondary,
          ],
        );
      },
    );
  }
}
