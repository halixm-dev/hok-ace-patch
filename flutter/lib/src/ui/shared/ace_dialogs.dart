import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';

/// Shared confirmation dialog used by PC, USB, and Android workspaces.
Future<bool?> showAceConfirmDialog(
  BuildContext context, {
  required String title,
  String? message,
  Widget? content,
  required String confirmLabel,
  String? cancelLabel,
  bool destructive = false,
  bool barrierDismissible = true,
  Key? cancelKey,
  Key? confirmKey,
  ValueChanged<BuildContext>? onDialogContext,
}) {
  assert(cancelLabel != null || message != null || content != null);
  return showDialog<bool>(
    context: context,
    barrierDismissible: barrierDismissible,
    builder: (dialogContext) {
      onDialogContext?.call(dialogContext);
      return AlertDialog(
        backgroundColor: AceColors.cardSolid,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.card),
        ),
        title: Text(title, style: AceType.heading),
        content:
            content ??
            Text(
              message ?? '',
              style: AceType.body.copyWith(color: AceColors.textMuted),
            ),
        actions: [
          if (cancelLabel != null)
            OutlinedButton(
              key: cancelKey,
              onPressed: () => Navigator.of(dialogContext).pop(false),
              child: Text(cancelLabel),
            ),
          FilledButton(
            key: confirmKey,
            style: destructive
                ? FilledButton.styleFrom(
                    backgroundColor: AceColors.error,
                    foregroundColor: AceColors.onPanel,
                  )
                : null,
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: Text(confirmLabel),
          ),
        ],
      );
    },
  );
}

/// Shared one-button message dialog for blocking notices such as close-wait.
Future<void> showAceMessageDialog({
  required BuildContext context,
  required String title,
  required String message,
  required String confirmLabel,
}) {
  return showDialog<void>(
    context: context,
    builder: (dialogContext) {
      return AlertDialog(
        backgroundColor: AceColors.cardSolid,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.card),
        ),
        title: Text(title, style: AceType.heading),
        content: Text(
          message,
          style: AceType.body.copyWith(color: AceColors.textMuted),
        ),
        actions: [
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: Text(confirmLabel),
          ),
        ],
      );
    },
  );
}
