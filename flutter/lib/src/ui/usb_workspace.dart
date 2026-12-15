import 'package:flutter/material.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import '../usb/usb_controller.dart';

const Map<AceLocale, String> _languageLabels = {
  AceLocale.en: 'English',
  AceLocale.id: 'Bahasa Indonesia',
};

class UsbWorkspace extends StatefulWidget {
  const UsbWorkspace({
    super.key,
    required this.controller,
    required this.strings,
    required this.locale,
    required this.onLocaleChanged,
  });

  final UsbController controller;
  final AceStrings strings;
  final AceLocale locale;
  final ValueChanged<AceLocale> onLocaleChanged;

  @override
  State<UsbWorkspace> createState() => _UsbWorkspaceState();
}

class _UsbWorkspaceState extends State<UsbWorkspace> {
  final ScrollController _logScrollController = ScrollController();
  String? _shownPromptId;
  bool _promptDialogOpen = false;
  BuildContext? _promptDialogContext;
  int _lastLogLength = 0;

  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_handleControllerChanged);
    _handleControllerChanged();
  }

  @override
  void didUpdateWidget(covariant UsbWorkspace oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_handleControllerChanged);
      widget.controller.addListener(_handleControllerChanged);
      _lastLogLength = 0;
      _handleControllerChanged();
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_handleControllerChanged);
    _logScrollController.dispose();
    super.dispose();
  }

  void _handleControllerChanged() {
    final currentLogLength = widget.controller.logText.length;
    if (currentLogLength != _lastLogLength) {
      _lastLogLength = currentLogLength;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || !_logScrollController.hasClients) {
          return;
        }
        _logScrollController.jumpTo(
          _logScrollController.position.maxScrollExtent,
        );
      });
    }
    final prompt = widget.controller.activePrompt;
    if (prompt == null) {
      if (_promptDialogOpen && _promptDialogContext != null) {
        final ctx = _promptDialogContext!;
        _promptDialogContext = null;
        _promptDialogOpen = false;
        _shownPromptId = null;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (ctx.mounted) {
            Navigator.of(ctx).pop();
          }
        });
      }
      return;
    }
    if (prompt.promptId != _shownPromptId && !_promptDialogOpen) {
      _shownPromptId = prompt.promptId;
      _promptDialogOpen = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || widget.controller.activePrompt?.promptId != prompt.promptId) {
          _promptDialogOpen = false;
          return;
        }
        _showPromptDialog(prompt);
      });
    }
  }

  Future<void> _showPromptDialog(UsbPromptRequest prompt) async {
    final strings = widget.strings;
    final isConsent = prompt.kind == BridgePromptKind.setupConsent;
    final title =
        isConsent ? strings.reinstallRequiredTitle : strings.downloadGameDataTitle;
    final body =
        isConsent ? strings.reinstallRequired : strings.downloadGameData;
    final confirmLabel =
        isConsent ? strings.continueAction : strings.downloadsFinished;

    final result = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (dialogContext) {
        _promptDialogContext = dialogContext;
        return AlertDialog(
          backgroundColor: AceColors.cardSolid,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(AceRadius.card),
          ),
          title: Text(title, style: AceType.heading),
          content: Text(
            body,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          actions: [
            if (isConsent)
              OutlinedButton(
                onPressed: () => Navigator.of(dialogContext).pop(false),
                child: Text(strings.cancel),
              ),
            FilledButton(
              style: isConsent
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

    _promptDialogContext = null;
    _promptDialogOpen = false;
    if (widget.controller.activePrompt?.promptId == prompt.promptId) {
      await widget.controller.respondPrompt(result == true);
    }
  }

  Future<void> _confirmRemove(BuildContext context) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) {
        return AlertDialog(
          backgroundColor: AceColors.cardSolid,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(AceRadius.card),
          ),
          title: Text(
            widget.strings.removeTheTranslationQuestion,
            style: AceType.heading,
          ),
          content: Text(
            widget.strings.removeConfirmation,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          actions: [
            OutlinedButton(
              onPressed: () => Navigator.of(dialogContext).pop(false),
              child: Text(widget.strings.cancel),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialogContext).pop(true),
              child: Text(widget.strings.removeTheTranslation),
            ),
          ],
        );
      },
    );
    if (confirmed == true) {
      await widget.controller.start(strings: widget.strings, remove: true);
    }
  }

  Future<void> _confirmDiscardMissing(BuildContext context) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) {
        return AlertDialog(
          backgroundColor: AceColors.cardSolid,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(AceRadius.card),
          ),
          title: Text(
            widget.strings.abortSavedWorkQuestion,
            style: AceType.heading,
          ),
          content: Text(
            widget.strings.abortSavedWorkConfirmation,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          actions: [
            OutlinedButton(
              onPressed: () => Navigator.of(dialogContext).pop(false),
              child: Text(widget.strings.cancel),
            ),
            FilledButton(
              style: FilledButton.styleFrom(
                backgroundColor: AceColors.error,
                foregroundColor: AceColors.onPanel,
              ),
              onPressed: () => Navigator.of(dialogContext).pop(true),
              child: Text(widget.strings.abortSavedWork),
            ),
          ],
        );
      },
    );
    if (confirmed == true) {
      await widget.controller.discardMissingRuns();
    }
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.controller,
      builder: (context, _) {
        final ctrl = widget.controller;
        final strings = widget.strings;
        final view = ctrl.buildView(strings);

        final statusCard = _UsbStatusCard(
          strings: strings,
          view: view,
          stepLine: ctrl.stepLineText(strings),
          operationLine: ctrl.operationLine,
          progressFraction: ctrl.progressFraction,
          stopButtonText: ctrl.closing
              ? strings.closingSafely
              : (ctrl.stopping
                    ? (ctrl.stopSaved
                          ? strings.stoppingSafely
                          : strings.savingStopRequest)
                    : strings.stopSafely),
          stopEnabled: ctrl.busy && !ctrl.stopping && !ctrl.closing,
          driverBusy: ctrl.driverBusy,
          onMainAction: () => ctrl.mainAction(strings),
          onSaveLog: () => ctrl.saveLog(strings),
          onDiscardMissing: () => _confirmDiscardMissing(context),
          onStop: () => ctrl.stopSafely(strings),
        );

        final setupCard = _UsbSetupCard(
          strings: strings,
          ctrl: ctrl,
          locale: widget.locale,
          onInstallDriver: ctrl.installDriver,
          onPickWorkDir: () => ctrl.chooseWorkDir(strings),
          onLocaleChanged: widget.onLocaleChanged,
          onRemove: () => _confirmRemove(context),
        );

        return LayoutBuilder(
          builder: (context, constraints) {
            final wide = constraints.maxWidth >= 740;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (wide)
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(flex: 3, child: statusCard),
                      const SizedBox(width: AceSpace.sm),
                      Expanded(flex: 2, child: setupCard),
                    ],
                  )
                else
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      statusCard,
                      const SizedBox(height: AceSpace.md),
                      setupCard,
                    ],
                  ),
                if (view.errorText != null) ...[
                  const SizedBox(height: AceSpace.md),
                  _UsbErrorCard(
                    strings: strings,
                    errorText: view.errorText!,
                    showSaveLog: view.showErrorSave,
                    onSaveLog: () => ctrl.saveLog(strings),
                  ),
                ],
                const SizedBox(height: AceSpace.md),
                _UsbActivityCard(
                  strings: strings,
                  logText: ctrl.logText,
                  showSaveLog: view.showActivitySaveLog,
                  scrollController: _logScrollController,
                  onSaveLog: () => ctrl.saveLog(strings),
                ),
              ],
            );
          },
        );
      },
    );
  }
}

class _UsbStatusCard extends StatelessWidget {
  const _UsbStatusCard({
    required this.strings,
    required this.view,
    required this.stepLine,
    required this.operationLine,
    required this.progressFraction,
    required this.stopButtonText,
    required this.stopEnabled,
    required this.driverBusy,
    required this.onMainAction,
    required this.onSaveLog,
    required this.onDiscardMissing,
    required this.onStop,
  });

  final AceStrings strings;
  final UsbViewState view;
  final String stepLine;
  final String operationLine;
  final double? progressFraction;
  final String stopButtonText;
  final bool stopEnabled;
  final bool driverBusy;
  final VoidCallback onMainAction;
  final VoidCallback onSaveLog;
  final VoidCallback onDiscardMissing;
  final VoidCallback onStop;

  @override
  Widget build(BuildContext context) {
    final (badgeBg, badgeFg) = switch (view.tone) {
      UsbStageTone.success => (AceColors.successSurface, AceColors.success),
      UsbStageTone.warning => (AceColors.warningSurface, AceColors.warning),
      UsbStageTone.subtle => (AceColors.surfaceSubtle, AceColors.ink),
    };

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (view.stage.isNotEmpty) ...[
              Container(
                padding: const EdgeInsets.symmetric(
                  horizontal: AceSpace.sm,
                  vertical: AceSpace.xxs,
                ),
                decoration: BoxDecoration(
                  color: badgeBg,
                  borderRadius: BorderRadius.circular(AceRadius.button),
                ),
                child: Text(
                  view.stage,
                  style: AceType.label.copyWith(color: badgeFg),
                ),
              ),
              const SizedBox(height: AceSpace.md),
            ],
            Text(view.heading, style: AceType.heading),
            if (view.detail.isNotEmpty) ...[
              const SizedBox(height: AceSpace.xxs),
              Text(
                view.detail,
                style: AceType.body.copyWith(color: AceColors.textMuted),
              ),
            ],
            if (view.items.isNotEmpty) ...[
              const SizedBox(height: AceSpace.xs),
              for (final item in view.items) _CountRow(item: item),
            ],
            if (view.note.isNotEmpty) ...[
              const SizedBox(height: AceSpace.xs),
              Container(
                width: double.infinity,
                padding: const EdgeInsets.symmetric(
                  horizontal: AceSpace.sm,
                  vertical: AceSpace.xs,
                ),
                decoration: BoxDecoration(
                  color: AceColors.warningSurface,
                  borderRadius: BorderRadius.circular(AceRadius.button),
                ),
                child: Text(
                  view.note,
                  style: AceType.body.copyWith(color: AceColors.warning),
                ),
              ),
            ],
            const SizedBox(height: AceSpace.md),
            if (view.showActions) ...[
              Row(
                children: [
                  Expanded(
                    child: FilledButton(
                      onPressed: view.buttonEnabled ? onMainAction : null,
                      child: Text(view.buttonText),
                    ),
                  ),
                  if (view.showRecoverySave) ...[
                    const SizedBox(width: AceSpace.xs),
                    OutlinedButton(
                      onPressed: onSaveLog,
                      child: Text(strings.saveLogForHelp),
                    ),
                  ],
                ],
              ),
              if (view.showDiscardMissing) ...[
                const SizedBox(height: AceSpace.xs),
                SizedBox(
                  width: double.infinity,
                  child: OutlinedButton(
                    onPressed: driverBusy ? null : onDiscardMissing,
                    child: Text(strings.abortSavedWork),
                  ),
                ),
              ],
            ],
            if (view.showProgress) ...[
              ClipRRect(
                borderRadius: BorderRadius.circular(4),
                child: LinearProgressIndicator(
                  value: progressFraction,
                  minHeight: 8,
                  color: AceColors.ink,
                  backgroundColor: AceColors.disabledFill,
                ),
              ),
              const SizedBox(height: AceSpace.xs),
              Text(stepLine, style: AceType.button),
              if (operationLine.isNotEmpty) ...[
                const SizedBox(height: AceSpace.xxs),
                Text(
                  operationLine,
                  style: AceType.body.copyWith(color: AceColors.textMuted),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
              ],
              const SizedBox(height: AceSpace.md),
              SizedBox(
                width: double.infinity,
                child: OutlinedButton(
                  onPressed: stopEnabled ? onStop : null,
                  child: Text(stopButtonText),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _CountRow extends StatelessWidget {
  const _CountRow({required this.item});

  final String item;

  @override
  Widget build(BuildContext context) {
    final idx = item.lastIndexOf(': ');
    final label = idx >= 0 ? item.substring(0, idx) : item;
    final value = idx >= 0 ? item.substring(idx + 2) : '';

    return Container(
      margin: const EdgeInsets.only(bottom: AceSpace.xxs),
      padding: const EdgeInsets.symmetric(
        horizontal: AceSpace.sm,
        vertical: AceSpace.xxs,
      ),
      decoration: BoxDecoration(
        color: AceColors.surface,
        borderRadius: BorderRadius.circular(AceRadius.button),
      ),
      child: Row(
        children: [
          Expanded(child: Text(label, style: AceType.body)),
          if (idx >= 0) Text(value, style: AceType.button),
        ],
      ),
    );
  }
}

class _UsbSetupCard extends StatelessWidget {
  const _UsbSetupCard({
    required this.strings,
    required this.ctrl,
    required this.locale,
    required this.onInstallDriver,
    required this.onPickWorkDir,
    required this.onLocaleChanged,
    required this.onRemove,
  });

  final AceStrings strings;
  final UsbController ctrl;
  final AceLocale locale;
  final VoidCallback onInstallDriver;
  final VoidCallback onPickWorkDir;
  final ValueChanged<AceLocale> onLocaleChanged;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) {
    final locked = ctrl.busy || ctrl.pendingWork || ctrl.driverBusy;
    final driverText = ctrl.driverStatusText(strings);
    final blocker = ctrl.blockerText(strings);
    final languageNote = (ctrl.pendingWork && !ctrl.busy)
        ? strings.choicesLocked
        : (ctrl.holdsDelta
              ? strings.languageNoteNoClear
              : strings.languageNoteClearFirst);

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(strings.pcSetup, style: AceType.heading),
            const SizedBox(height: AceSpace.sm),
            Text(
              strings.deviceLabel,
              style: AceType.label.copyWith(color: AceColors.textMuted),
            ),
            const SizedBox(height: AceSpace.xxs),
            Text(
              ctrl.deviceStatusText(strings),
              style: AceType.body.copyWith(
                color: ctrl.connected ? AceColors.success : AceColors.textMuted,
              ),
            ),
            const SizedBox(height: AceSpace.xs),
            OutlinedButton(
              onPressed: (ctrl.busy || ctrl.driverBusy)
                  ? null
                  : onInstallDriver,
              child: Text(strings.usbDriverInstall),
            ),
            if (driverText != null && !ctrl.busy) ...[
              const SizedBox(height: AceSpace.xxs),
              Text(
                driverText,
                style: AceType.body.copyWith(
                  color: ctrl.driverFailed ? AceColors.error : AceColors.textMuted,
                ),
              ),
            ],
            const SizedBox(height: AceSpace.sm),
            Row(
              children: [
                Expanded(
                  child: Text(
                    strings.pcWorkingFolderLabel,
                    style: AceType.label.copyWith(color: AceColors.textMuted),
                  ),
                ),
                const SizedBox(width: AceSpace.xs),
                OutlinedButton(
                  onPressed: locked ? null : onPickWorkDir,
                  child: Text(strings.changeFolder),
                ),
              ],
            ),
            const SizedBox(height: AceSpace.xxs),
            Container(
              padding: const EdgeInsets.all(AceSpace.xs),
              decoration: BoxDecoration(
                color: AceColors.surface,
                borderRadius: BorderRadius.circular(AceRadius.button),
              ),
              child: Text(ctrl.workDir, style: AceType.body),
            ),
            const SizedBox(height: AceSpace.xxs),
            Text(
              ctrl.spaceLabelText(strings),
              style: AceType.body.copyWith(
                color: blocker.isNotEmpty ? AceColors.error : AceColors.textMuted,
              ),
            ),
            const SizedBox(height: AceSpace.sm),
            Text(
              strings.language,
              style: AceType.label.copyWith(color: AceColors.textMuted),
            ),
            const SizedBox(height: AceSpace.xxs),
            Row(
              children: [
                for (final option in [AceLocale.en, AceLocale.id]) ...[
                  if (option == AceLocale.id) const SizedBox(width: AceSpace.xs),
                  Expanded(
                    child: OutlinedButton(
                      onPressed: locked ? null : () => onLocaleChanged(option),
                      style: OutlinedButton.styleFrom(
                        backgroundColor: locale == option
                            ? AceColors.panelBottom
                            : AceColors.surface,
                        foregroundColor: locale == option
                            ? AceColors.onPanel
                            : AceColors.ink,
                      ),
                      child: Text(_languageLabels[option]!),
                    ),
                  ),
                ],
              ],
            ),
            const SizedBox(height: AceSpace.xxs),
            Text(
              languageNote,
              style: AceType.body.copyWith(color: AceColors.textMuted),
            ),
            if (ctrl.holdsDelta) ...[
              const SizedBox(height: AceSpace.sm),
              OutlinedButton(
                onPressed: locked ? null : onRemove,
                child: Text(strings.removeTranslation),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _UsbErrorCard extends StatelessWidget {
  const _UsbErrorCard({
    required this.strings,
    required this.errorText,
    required this.showSaveLog,
    required this.onSaveLog,
  });

  final AceStrings strings;
  final String errorText;
  final bool showSaveLog;
  final VoidCallback onSaveLog;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(AceSpace.lg),
      decoration: BoxDecoration(
        color: AceColors.errorSurface,
        borderRadius: BorderRadius.circular(AceRadius.card),
        border: Border.all(color: AceColors.error),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(strings.errorDetails, style: AceType.heading),
          const SizedBox(height: AceSpace.xxs),
          Text(errorText, style: AceType.body),
          if (showSaveLog) ...[
            const SizedBox(height: AceSpace.md),
            OutlinedButton(
              onPressed: onSaveLog,
              child: Text(strings.saveLogForHelp),
            ),
          ],
        ],
      ),
    );
  }
}

class _UsbActivityCard extends StatelessWidget {
  const _UsbActivityCard({
    required this.strings,
    required this.logText,
    required this.showSaveLog,
    required this.scrollController,
    required this.onSaveLog,
  });

  final AceStrings strings;
  final String logText;
  final bool showSaveLog;
  final ScrollController scrollController;
  final VoidCallback onSaveLog;

  @override
  Widget build(BuildContext context) {
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(strings.patchingActivity, style: AceType.heading),
                ),
                if (showSaveLog)
                  OutlinedButton(
                    onPressed: onSaveLog,
                    child: Text(strings.saveLogForHelp),
                  ),
              ],
            ),
            const SizedBox(height: AceSpace.xs),
            Container(
              height: 170,
              padding: const EdgeInsets.all(AceSpace.sm),
              decoration: BoxDecoration(
                color: AceColors.surface,
                borderRadius: BorderRadius.circular(AceRadius.button),
              ),
              child: Scrollbar(
                controller: scrollController,
                child: SingleChildScrollView(
                  controller: scrollController,
                  child: SelectableText(logText, style: AceType.log),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
