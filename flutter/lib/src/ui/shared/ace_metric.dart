import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_layout.dart';

/// White-surface label/value metric row shared by USB counts and Android results.
class AceMetricRow extends StatelessWidget {
  const AceMetricRow({
    super.key,
    required this.label,
    this.value = '',
    this.labelKey,
    this.valueKey,
    this.valueColor,
    this.margin,
    this.stackBreakpoint = 240,
  });

  /// Parses a `"Label: Value"` line into a metric row, falling back to label-only.
  factory AceMetricRow.fromLine(
    String line, {
    Key? key,
    Key? labelKey,
    Key? valueKey,
    Color? valueColor,
    EdgeInsetsGeometry? margin,
    double stackBreakpoint = 240,
  }) {
    final idx = line.lastIndexOf(': ');
    final label = idx >= 0 ? line.substring(0, idx) : line;
    final value = idx >= 0 ? line.substring(idx + 2) : '';
    return AceMetricRow(
      key: key,
      label: label,
      value: value,
      labelKey: labelKey,
      valueKey: valueKey,
      valueColor: valueColor,
      margin: margin,
      stackBreakpoint: stackBreakpoint,
    );
  }

  final String label;
  final String value;
  final Key? labelKey;
  final Key? valueKey;
  final Color? valueColor;
  final EdgeInsetsGeometry? margin;
  final double stackBreakpoint;

  @override
  Widget build(BuildContext context) {
    final textScale = MediaQuery.textScalerOf(context).scale(14.0) / 14.0;
    final columnWidth = AceColumnWidth.maybeOf(context);
    final labelWidget = Text(
      label,
      key: labelKey,
      style: AceType.body.copyWith(color: AceColors.textMuted),
    );
    final valueWidget = Text(
      value,
      key: valueKey,
      style: AceType.button.copyWith(color: valueColor ?? AceColors.ink),
    );

    Widget buildContent(double availableWidth) {
      if (value.isEmpty) {
        return labelWidget;
      }
      final stacked = availableWidth < stackBreakpoint || textScale >= 1.5;
      if (stacked) {
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            labelWidget,
            const SizedBox(height: AceSpace.xxs),
            valueWidget,
          ],
        );
      }
      return Row(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          Expanded(child: labelWidget),
          const SizedBox(width: AceSpace.sm),
          valueWidget,
        ],
      );
    }

    return Container(
      margin: margin,
      padding: const EdgeInsets.symmetric(
        horizontal: AceSpace.sm,
        vertical: AceSpace.xs,
      ),
      decoration: BoxDecoration(
        color: AceColors.surface,
        borderRadius: BorderRadius.circular(AceRadius.field),
        border: Border.all(color: AceColors.cardEdge),
      ),
      child: columnWidth != null
          ? buildContent(columnWidth - 2 * AceSpace.lg - 2 * AceSpace.sm)
          : LayoutBuilder(
              builder: (context, constraints) =>
                  buildContent(constraints.maxWidth),
            ),
    );
  }
}

/// Compact white-surface stacked label/value metric tile.
class AceMetricTile extends StatelessWidget {
  const AceMetricTile({
    super.key,
    required this.label,
    required this.value,
    this.labelKey,
    this.valueKey,
    this.valueColor,
  });

  final String label;
  final String value;
  final Key? labelKey;
  final Key? valueKey;
  final Color? valueColor;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: AceSpace.sm,
        vertical: AceSpace.xs,
      ),
      decoration: BoxDecoration(
        color: AceColors.surface,
        borderRadius: BorderRadius.circular(AceRadius.field),
        border: Border.all(color: AceColors.cardEdge),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            label,
            key: labelKey,
            style: AceType.label.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.xxs),
          Text(
            value,
            key: valueKey,
            style: AceType.button.copyWith(color: valueColor ?? AceColors.ink),
          ),
        ],
      ),
    );
  }
}
