import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';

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
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                label,
                style: AceType.label.copyWith(color: AceColors.textMuted),
              ),
            ),
            const SizedBox(width: AceSpace.xs),
            OutlinedButton(
              onPressed: enabled ? onPressed : null,
              child: Text(buttonLabel),
            ),
          ],
        ),
        const SizedBox(height: AceSpace.xxs),
        Container(
          padding: const EdgeInsets.all(AceSpace.xs),
          decoration: BoxDecoration(
            color: AceColors.surface,
            borderRadius: BorderRadius.circular(AceRadius.field),
          ),
          child: Text(pathText, style: AceType.body),
        ),
      ],
    );
  }
}
