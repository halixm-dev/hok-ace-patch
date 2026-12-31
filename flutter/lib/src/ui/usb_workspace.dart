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
    this.onSendLog,
  });

  final VoidCallback? onSendLog;
  final UsbController controller;
  final AceStrings strings;
  final AceLocale locale;
  final ValueChanged<AceLocale> onLocaleChanged;

  @override
  State<UsbWorkspace> createState() => _UsbWorkspaceState();
}

class _UsbWorkspaceState extends State<UsbWorkspace> {
  String? _shownPromptId;
  bool _promptDialogOpen = false;
  BuildContext? _promptDialogContext;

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
      _handleControllerChanged();
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_handleControllerChanged);
    super.dispose();
  }

  void _handleControllerChanged() {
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
        ? strings.deleteDataAndReinstall
        : strings.downloadsFinished;

    var dataLossAccepted = false;
    var scanLoginAccepted = false;
    final accepted = ValueNotifier<bool>(!isConsent);
    final result = await showAceConfirmDialog(
      context,
      title: title,
      message: body,
      content: isConsent
          ? StatefulBuilder(
              builder: (context, setDialogState) {
                void update(VoidCallback change) {
                  setDialogState(change);
                  accepted.value = dataLossAccepted && scanLoginAccepted;
                }

                return Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text(
                      body,
                      style: AceType.body.copyWith(color: AceColors.textMuted),
                    ),
                    const SizedBox(height: AceSpace.sm),
                    AceConsentRow(
                      label: strings.iAcceptDeletionOfTheGamesLocal,
                      value: dataLossAccepted,
                      onChanged: (next) =>
                          update(() => dataLossAccepted = next),
                    ),
                    const SizedBox(height: AceSpace.xs),
                    AceConsentRow(
                      label: strings.iWillUseScanToLogin,
                      value: scanLoginAccepted,
                      onChanged: (next) =>
                          update(() => scanLoginAccepted = next),
                    ),
                  ],
                );
              },
            )
          : null,
      confirmEnabled: accepted,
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
      confirmLabel: widget.strings.removeTranslation,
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
          onSendLog: widget.onSendLog,
          onDiscardMissing: () => _confirmDiscardMissing(context),
          onStop: () => ctrl.stopSafely(strings),
          onRemove: ctrl.holdsDelta && !ctrl.pendingWork && !ctrl.needsPhoneChoice
              ? () => _confirmRemove(context)
              : null,
        );

        final setupCard = _UsbSetupCard(
          strings: strings,
          ctrl: ctrl,
          locale: widget.locale,
          onInstallDriver: ctrl.installDriver,
          onPickWorkDir: () => ctrl.chooseWorkDir(strings),
          spaceWarning: view.detail == ctrl.blockerText(strings)
              ? ''
              : ctrl.blockerText(strings),
          onLocaleChanged: widget.onLocaleChanged,
        );

        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            AceResponsiveTwoColumn(
              primary: statusCard,
              secondary: setupCard,
            ),
            const SizedBox(height: AceSpace.md),
            AceActivityCard(
              title: strings.patchingActivity,
              text: ctrl.logText,
              showSendLog: view.showActivitySendLog,
              sendLogLabel: strings.sendLog,
              showScrollbar: true,
              onSendLog: widget.onSendLog,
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
    required this.onSendLog,
    required this.onDiscardMissing,
    required this.onStop,
    required this.onRemove,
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
  final VoidCallback? onSendLog;
  final VoidCallback onDiscardMissing;
  final VoidCallback onStop;

  /// Null while there is no translation to remove, saved work must finish first, or no phone is chosen.
  final VoidCallback? onRemove;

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
              AceHeading(
                view.heading,
                color: tone.foreground,
                liveRegion: true,
              ),
              if (view.detail.isNotEmpty) ...[
                const SizedBox(height: AceSpace.xs),
                Text(
                  view.detail,
                  style: AceType.body.copyWith(color: AceColors.textMuted),
                ),
              ],
              if (view.errorText != null) ...[
                const SizedBox(height: AceSpace.sm),
                AceNoticeBanner(
                  text: view.errorText!,
                  tone: AceTone.error,
                  width: double.infinity,
                ),
              ],
              if (view.items.isNotEmpty) ...[
                const SizedBox(height: AceSpace.xs),
                for (final item in view.items)
                  AceMetricRow.fromLine(
                    item,
                    margin: const EdgeInsets.only(bottom: AceSpace.xxs),
                  ),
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
                  Wrap(
                    spacing: AceSpace.xs,
                    runSpacing: AceSpace.xs,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      FilledButton(
                        onPressed: view.buttonEnabled ? onMainAction : null,
                        child: Text(view.buttonText),
                      ),
                      if ((view.showRecoverySendLog || view.errorText != null) &&
                          onSendLog != null)
                        OutlinedButton(
                          onPressed: onSendLog,
                          child: Text(strings.sendLog),
                        ),
                      if (view.showDiscardMissing)
                        TextButton(
                          onPressed: driverBusy ? null : onDiscardMissing,
                          style: TextButton.styleFrom(
                            foregroundColor: AceColors.error,
                          ),
                          child: Text(strings.abortSavedWork),
                        ),
                      if (onRemove != null)
                        TextButton(
                          onPressed: driverBusy ? null : onRemove,
                          child: Text(strings.removeTranslation),
                        ),
                    ],
                  ),
                ],
                if (view.showProgress)
                  AceProgressSection(
                    value: progressFraction,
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

class _UsbSetupCard extends StatelessWidget {
  const _UsbSetupCard({
    required this.strings,
    required this.ctrl,
    required this.locale,
    required this.onInstallDriver,
    required this.onPickWorkDir,
    required this.onLocaleChanged,
    required this.spaceWarning,
  });

  final AceStrings strings;
  final UsbController ctrl;
  final AceLocale locale;
  final VoidCallback onInstallDriver;
  final VoidCallback onPickWorkDir;
  final ValueChanged<AceLocale> onLocaleChanged;
  final String spaceWarning;

  @override
  Widget build(BuildContext context) {
    final locked = ctrl.busy || ctrl.pendingWork || ctrl.driverBusy;
    final driverText = ctrl.driverStatusText(strings);

    return AceSurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(strings.pcSetup),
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
          for (final phone in ctrl.phoneChoices) ...[
            const SizedBox(height: AceSpace.xs),
            AceChoiceTile(
              key: ValueKey<String>('usb-phone-${phone.serial}'),
              title: phone.model.isEmpty
                  ? strings.deviceUnnamed
                  : phone.model,
              subtitle: phone.serial,
              selected: phone.serial == ctrl.chosenSerial,
              enabled: !locked,
              onTap: () => ctrl.choosePhone(phone),
            ),
          ],
          if (ctrl.offersDriver) ...[
            const SizedBox(height: AceSpace.xs),
            Align(
              alignment: Alignment.centerLeft,
              child: OutlinedButton(
                onPressed: (ctrl.busy || ctrl.driverBusy)
                    ? null
                    : onInstallDriver,
                child: Text(strings.usbDriverInstall),
              ),
            ),
          ],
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
          if (spaceWarning.isNotEmpty) ...[
            const SizedBox(height: AceSpace.xxs),
            Text(
              spaceWarning,
              style: AceType.body.copyWith(color: AceColors.error),
            ),
          ],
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
            minButtonHeight: 40,
            twoColumnBreakpoint: 320,
          ),
          if (ctrl.pendingWork && !ctrl.busy) ...[
            const SizedBox(height: AceSpace.xxs),
            Text(
              strings.choicesLocked,
              style: AceType.body.copyWith(color: AceColors.textMuted),
            ),
          ],
        ],
      ),
    );
  }
}
