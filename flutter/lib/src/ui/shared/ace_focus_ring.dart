import 'package:flutter/material.dart';

/// Draws a 2 px [color] border over [child] while a control inside it has keyboard focus.
///
/// For controls that take no button theme; themed buttons use `aceFocusSide`.
class AceFocusRing extends StatelessWidget {
  const AceFocusRing({
    super.key,
    required this.color,
    required this.borderRadius,
    required this.child,
  });

  final Color color;
  final BorderRadius borderRadius;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      child: Builder(
        builder: (context) => DecoratedBox(
          position: DecorationPosition.foreground,
          decoration: BoxDecoration(
            borderRadius: borderRadius,
            border: Focus.of(context).hasFocus
                ? Border.all(color: color, width: 2)
                : null,
          ),
          child: child,
        ),
      ),
    );
  }
}
