import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';

const double _kAceDialogMaxWidth = 440.0;
const EdgeInsets _kAceDialogInsetPadding = EdgeInsets.symmetric(
  horizontal: AceSpace.lg,
  vertical: AceSpace.xl,
);
const EdgeInsets _kAceDialogTitlePadding = EdgeInsets.fromLTRB(
  AceSpace.xl,
  AceSpace.xl,
  AceSpace.xl,
  AceSpace.xs,
);
const EdgeInsets _kAceDialogContentPadding = EdgeInsets.fromLTRB(
  AceSpace.xl,
  AceSpace.xs,
  AceSpace.xl,
  AceSpace.lg,
);
const EdgeInsets _kAceDialogActionsPadding = EdgeInsets.fromLTRB(
  AceSpace.xl,
  0,
  AceSpace.xl,
  AceSpace.lg,
);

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
        insetPadding: _kAceDialogInsetPadding,
        titlePadding: _kAceDialogTitlePadding,
        contentPadding: _kAceDialogContentPadding,
        actionsPadding: _kAceDialogActionsPadding,
        actionsAlignment: MainAxisAlignment.end,
        actionsOverflowButtonSpacing: AceSpace.xs,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.card),
        ),
        title: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: _kAceDialogMaxWidth),
          child: Text(title, style: AceType.heading),
        ),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: _kAceDialogMaxWidth),
          child:
              content ??
              Text(
                message ?? '',
                style: AceType.body.copyWith(color: AceColors.textMuted),
              ),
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
/// [content] replaces [message] when the text changes while the dialog is open.
Future<void> showAceMessageDialog({
  required BuildContext context,
  required String title,
  String? message,
  Widget? content,
  required String confirmLabel,
}) {
  return showDialog<void>(
    context: context,
    builder: (dialogContext) {
      return AlertDialog(
        backgroundColor: AceColors.cardSolid,
        insetPadding: _kAceDialogInsetPadding,
        titlePadding: _kAceDialogTitlePadding,
        contentPadding: _kAceDialogContentPadding,
        actionsPadding: _kAceDialogActionsPadding,
        actionsAlignment: MainAxisAlignment.end,
        actionsOverflowButtonSpacing: AceSpace.xs,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.card),
        ),
        title: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: _kAceDialogMaxWidth),
          child: Text(title, style: AceType.heading),
        ),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: _kAceDialogMaxWidth),
          child:
              content ??
              Text(
                message ?? '',
                style: AceType.body.copyWith(color: AceColors.textMuted),
              ),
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
