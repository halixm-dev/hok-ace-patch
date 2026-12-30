import 'package:flutter/material.dart';

import '../../generated/strings.g.dart';
import '../../generated/tokens.g.dart';
import 'ace_dialogs.dart';
import 'ace_feedback.dart';

/// Says what the log holds and who can read it, sends it only when the player agrees, and then shows
/// the code to quote when asking for help. [send] returns that code, or null when it was not sent.
Future<void> showAceSendLogDialog(
  BuildContext context, {
  required AceStrings strings,
  required String detail,
  required Future<String?> Function() send,
}) async {
  final agreed = await showAceConfirmDialog(
    context,
    title: strings.sendLog,
    message: detail,
    confirmLabel: strings.sendLogNow,
    cancelLabel: strings.cancel,
    cancelKey: const ValueKey<String>('log-dialog-cancel'),
    confirmKey: const ValueKey<String>('log-dialog-send'),
  );
  if (agreed != true || !context.mounted) {
    return;
  }
  final sending = send();
  await showAceMessageDialog(
    context: context,
    title: strings.sendLog,
    confirmLabel: strings.close,
    content: FutureBuilder<String?>(
      future: sending,
      builder: (context, sent) {
        final style = AceType.body.copyWith(color: AceColors.textMuted);
        final code = sent.data;
        return Semantics(
          liveRegion: true,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (sent.connectionState != ConnectionState.done) ...[
                Text(strings.sendingLog, style: style),
                const SizedBox(height: AceSpace.sm),
                const AceProgressBar(),
              ] else if (code == null)
                Text(strings.logNotSent, style: style)
              else ...[
                Text(strings.logSent, style: style),
                const SizedBox(height: AceSpace.sm),
                SelectableText(code, style: AceType.heading),
              ],
            ],
          ),
        );
      },
    ),
  );
}
