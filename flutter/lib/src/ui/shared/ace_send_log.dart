import 'dart:async';

import 'package:flutter/material.dart';

import '../../generated/strings.g.dart';
import '../../generated/tokens.g.dart';
import '../../support/patcher_log.dart';
import 'ace_dialogs.dart';
import 'ace_feedback.dart';
import 'ace_text_field.dart';

/// The player's answers until a log with them is sent, so a send that fails costs no typing.
class _Answers {
  String problem = '';
  String before = '';

  bool get complete => problem.trim().isNotEmpty && before.trim().isNotEmpty;
}

_Answers _unsent = _Answers();

/// Says what the log holds and who can read it, asks what went wrong, sends both only when the player has
/// answered and agrees, and then shows the code to quote when asking for help. [send] returns that code, or
/// null when it was not sent.
Future<void> showAceSendLogDialog(
  BuildContext context, {
  required AceStrings strings,
  required String detail,
  required Future<String?> Function(PlayerReport report) send,
}) async {
  final answers = _unsent;
  final complete = ValueNotifier<bool>(answers.complete);
  void update(VoidCallback change) {
    change();
    // A log sent while this dialog is open must not cost what is typed after it.
    _unsent = answers;
    complete.value = answers.complete;
  }

  final agreed = await showAceConfirmDialog(
    context,
    title: strings.sendLog,
    content: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(detail, style: AceType.body.copyWith(color: AceColors.textMuted)),
        const SizedBox(height: AceSpace.sm),
        AceTextField(
          key: const ValueKey<String>('log-dialog-problem'),
          label: strings.reportProblem,
          initialText: answers.problem,
          maxLength: PlayerReport.maxAnswer,
          lines: 3,
          onChanged: (text) => update(() => answers.problem = text),
        ),
        const SizedBox(height: AceSpace.sm),
        AceTextField(
          key: const ValueKey<String>('log-dialog-before'),
          label: strings.reportBefore,
          initialText: answers.before,
          maxLength: PlayerReport.maxAnswer,
          lines: 3,
          onChanged: (text) => update(() => answers.before = text),
        ),
      ],
    ),
    confirmEnabled: complete,
    confirmLabel: strings.sendLogNow,
    cancelLabel: strings.cancel,
    cancelKey: const ValueKey<String>('log-dialog-cancel'),
    confirmKey: const ValueKey<String>('log-dialog-send'),
  );
  if (agreed != true || !context.mounted) {
    return;
  }
  final report = PlayerReport(problem: answers.problem, before: answers.before);
  final sending = send(report);
  unawaited(
    sending.then((code) {
      // The player can open the dialog again during a send, and write something else or a new report.
      if (code != null &&
          identical(_unsent, answers) &&
          _unsent.problem == report.problem &&
          _unsent.before == report.before) {
        _unsent = _Answers();
      }
    }, onError: (_) {}),
  );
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
