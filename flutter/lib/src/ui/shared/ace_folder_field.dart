import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_layout.dart';

/// Folder path field with its pick/change action, shared by PC and USB setup.
class AceFolderField extends StatelessWidget {
  const AceFolderField({
    super.key,
    required this.label,
    required this.buttonLabel,
    required this.pathText,
    required this.enabled,
    required this.onPressed,
  });

  final String label;
  final String buttonLabel;
  final String pathText;
  final bool enabled;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final pathBox = Container(
      constraints: const BoxConstraints(minHeight: 40),
      padding: const EdgeInsets.symmetric(
        horizontal: AceSpace.sm,
        vertical: AceSpace.xs,
      ),
      alignment: Alignment.centerLeft,
      decoration: BoxDecoration(
        color: AceColors.surface,
        borderRadius: BorderRadius.circular(AceRadius.field),
        border: Border.all(color: AceColors.cardEdge),
      ),
      child: Text(pathText, style: AceType.body),
    );
    final actionButton = OutlinedButton(
      onPressed: enabled ? onPressed : null,
      style: OutlinedButton.styleFrom(
        minimumSize: const Size(0, 40),
        padding: const EdgeInsets.symmetric(
          horizontal: AceSpace.sm,
          vertical: AceSpace.xs,
        ),
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        // Desktop's compact density would make the button shorter than the path box.
        visualDensity: VisualDensity.standard,
      ),
      child: Text(buttonLabel),
    );

    final textScale = MediaQuery.textScalerOf(context).scale(14.0) / 14.0;
    final columnWidth = AceColumnWidth.maybeOf(context);

    Widget buildField(double availableWidth) {
      final stacked = availableWidth < 320 || textScale >= 1.5;
      if (stacked) {
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            pathBox,
            const SizedBox(height: AceSpace.xs),
            Align(alignment: Alignment.centerLeft, child: actionButton),
          ],
        );
      }
      return Row(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          Expanded(child: pathBox),
          const SizedBox(width: AceSpace.xs),
          actionButton,
        ],
      );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          label,
          style: AceType.label.copyWith(color: AceColors.textMuted),
        ),
        const SizedBox(height: AceSpace.xxs),
        // Avoid LayoutBuilder inside AceResponsiveTwoColumn's IntrinsicHeight.
        columnWidth != null
            ? buildField(columnWidth - 2 * AceSpace.lg)
            : LayoutBuilder(
                builder: (context, constraints) =>
                    buildField(constraints.maxWidth),
              ),
      ],
    );
  }
}
