import 'package:flutter/material.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import '../usb/usb_controller.dart';
import 'shared/ace_widgets.dart';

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
        if (!mounted ||
            widget.controller.activePrompt?.promptId != prompt.promptId) {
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
    final title = isConsent
        ? strings.reinstallRequiredTitle
        : strings.downloadGameDataTitle;
    final body = isConsent
        ? strings.reinstallRequired
        : strings.downloadGameData;
    final confirmLabel = isConsent
        ? strings.continueAction
        : strings.downloadsFinished;

    final result = await showAceConfirmDialog(
      context,
      title: title,
      message: body,
      confirmLabel: confirmLabel,
      cancelLabel: isConsent ? strings.cancel : null,
      destructive: isConsent,
      barrierDismissible: false,
      onDialogContext: (dialogContext) {
        _promptDialogContext = dialogContext;
      },
    );

    _promptDialogContext = null;
    _promptDialogOpen = false;
    if (widget.controller.activePrompt?.promptId == prompt.promptId) {
      await widget.controller.respondPrompt(result == true);
    }
  }

  Future<void> _confirmRemove(BuildContext context) async {
    final confirmed = await showAceConfirmDialog(
      context,
      title: widget.strings.removeTheTranslationQuestion,
      message: widget.strings.removeConfirmation,
      confirmLabel: widget.strings.removeTheTranslation,
      cancelLabel: widget.strings.cancel,
    );
    if (confirmed == true) {
      await widget.controller.start(strings: widget.strings, remove: true);
    }
  }

  Future<void> _confirmDiscardMissing(BuildContext context) async {
    final confirmed = await showAceConfirmDialog(
      context,
      title: widget.strings.abortSavedWorkQuestion,
      message: widget.strings.abortSavedWorkConfirmation,
      confirmLabel: widget.strings.abortSavedWork,
      cancelLabel: widget.strings.cancel,
      destructive: true,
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

        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            AceResponsiveTwoColumn(
              primary: statusCard,
              secondary: setupCard,
              horizontalGap: AceSpace.sm,
            ),
            if (view.errorText != null) ...[
              const SizedBox(height: AceSpace.md),
              AceErrorCard(
                title: strings.errorDetails,
                errorText: view.errorText!,
                showSaveLog: view.showErrorSave,
                saveLogLabel: strings.saveLogForHelp,
                onSaveLog: () => ctrl.saveLog(strings),
              ),
            ],
            const SizedBox(height: AceSpace.md),
            AceActivityCard(
              title: strings.patchingActivity,
              text: ctrl.logText,
              showSaveLog: view.showActivitySaveLog,
              saveLogLabel: strings.saveLogForHelp,
              scrollController: _logScrollController,
              showScrollbar: true,
              logBorderRadius: AceRadius.button,
              onSaveLog: () => ctrl.saveLog(strings),
            ),
          ],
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
    final tone = switch (view.tone) {
      UsbStageTone.success => AceTone.success,
      UsbStageTone.warning => AceTone.warning,
      UsbStageTone.subtle => AceTone.subtle,
    };

    final showBottom = view.showActions || view.showProgress;

    return AceSurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (view.stage.isNotEmpty) ...[
                AceStatusPill(
                  label: view.stage,
                  tone: tone,
                  alignment: Alignment.centerLeft,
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
                AceNoticeBanner(
                  text: view.note,
                  tone: AceTone.warning,
                  bordered: false,
                  padding: const EdgeInsets.symmetric(
                    horizontal: AceSpace.sm,
                    vertical: AceSpace.xs,
                  ),
                  borderRadius: AceRadius.button,
                  width: double.infinity,
                ),
              ],
            ],
          ),
          if (showBottom)
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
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
                if (view.showProgress)
                  AceProgressSection(
                    value: progressFraction,
                    minHeight: 8,
                    clipRadius: 4,
                    primaryLine: stepLine,
                    secondaryLine: operationLine,
                    stopLabel: stopButtonText,
                    stopEnabled: stopEnabled,
                    onStop: onStop,
                  ),
              ],
            ),
        ],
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

    return AceSurfaceCard(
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
            onPressed: (ctrl.busy || ctrl.driverBusy) ? null : onInstallDriver,
            child: Text(strings.usbDriverInstall),
          ),
          if (driverText != null && !ctrl.busy) ...[
            const SizedBox(height: AceSpace.xxs),
            Text(
              driverText,
              style: AceType.body.copyWith(
                color: ctrl.driverFailed
                    ? AceColors.error
                    : AceColors.textMuted,
              ),
            ),
          ],
          const SizedBox(height: AceSpace.sm),
          AceFolderField(
            label: strings.pcWorkingFolderLabel,
            buttonLabel: strings.changeFolder,
            pathText: ctrl.workDir,
            enabled: !locked,
            onPressed: onPickWorkDir,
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
          AceLanguageSelector(
            locale: locale,
            onLocaleChanged: onLocaleChanged,
            locked: locked,
            twoColumnBreakpoint: 320,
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
    );
  }
}
