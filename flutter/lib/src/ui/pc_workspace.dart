import 'package:flutter/material.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import '../pc/pc_controller.dart';
import 'shared/ace_widgets.dart';

class PcWorkspace extends StatefulWidget {
  const PcWorkspace({
    super.key,
    required this.controller,
    required this.strings,
    required this.locale,
    required this.onLocaleChanged,
    this.onSendLog,
  });

  final VoidCallback? onSendLog;
  final PcController controller;
  final AceStrings strings;
  final AceLocale locale;
  final ValueChanged<AceLocale> onLocaleChanged;

  @override
  State<PcWorkspace> createState() => _PcWorkspaceState();
}

class _PcWorkspaceState extends State<PcWorkspace> {
  final ScrollController _logScrollController = ScrollController();
  bool _redownloadDialogOpen = false;

  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_handleControllerChanged);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _handleControllerChanged();
    });
  }

  @override
  void didUpdateWidget(covariant PcWorkspace oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_handleControllerChanged);
      widget.controller.addListener(_handleControllerChanged);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _handleControllerChanged();
      });
    }
  }

  void _handleControllerChanged() {
    if (!mounted) {
      return;
    }
    if (widget.controller.redownloadDialogPending && !_redownloadDialogOpen) {
      _redownloadDialogOpen = true;
      widget.controller.acknowledgeRedownloadDialog();
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) {
          _redownloadDialogOpen = false;
          return;
        }
        _showRedownloadDialog();
      });
    }
  }

  Future<void> _showRedownloadDialog() async {
    try {
      await showDialog<void>(
        context: context,
        barrierDismissible: true,
        builder: (dialogContext) {
          return ListenableBuilder(
            listenable: widget.controller,
            builder: (context, _) {
              final strings = widget.strings;
              final view = widget.controller.buildView(strings, widget.locale);
              return AlertDialog(
                backgroundColor: AceColors.cardSolid,
                surfaceTintColor: Colors.transparent,
                shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(AceRadius.card),
                ),
                title: Text(
                  strings.pcRedownloadWaitingHeading,
                  style: AceType.heading,
                ),
                content: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 420),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        view.notice,
                        style: AceType.body.copyWith(
                          color: AceColors.textMuted,
                        ),
                      ),
                      if (view.launcherLaunchNote.isNotEmpty) ...[
                        const SizedBox(height: AceSpace.sm),
                        AceNoticeBanner(
                          text: view.launcherLaunchNote,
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
                ),
                actions: [
                  OutlinedButton(
                    onPressed: () => widget.controller.openGameLauncher(),
                    child: Text(strings.pcRedownloadOpenLauncher),
                  ),
                  FilledButton(
                    onPressed: () {
                      Navigator.of(dialogContext).pop();
                      widget.controller.downloadsFinished(
                        language: widget.locale,
                      );
                    },
                    child: Text(strings.pcRedownloadDownloadsFinished),
                  ),
                ],
              );
            },
          );
        },
      );
    } finally {
      if (mounted) {
        setState(() {
          _redownloadDialogOpen = false;
        });
        if (widget.controller.redownloadDialogPending) {
          _handleControllerChanged();
        }
      } else {
        _redownloadDialogOpen = false;
      }
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_handleControllerChanged);
    _logScrollController.dispose();
    super.dispose();
  }

  Future<void> _confirmRemove(BuildContext context) async {
    final confirmed = await showAceConfirmDialog(
      context,
      title: widget.strings.removeTheTranslationQuestion,
      message: widget.strings.pcRemoveConfirmation,
      confirmLabel: widget.strings.removeTheTranslation,
      cancelLabel: widget.strings.cancel,
    );
    if (confirmed == true) {
      await widget.controller.runAction(
        PcAction.restore,
        language: widget.locale,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.controller,
      builder: (context, _) {
        final ctrl = widget.controller;
        final strings = widget.strings;
        final blocker = ctrl.blocker(strings);
        final view = ctrl.buildView(strings, widget.locale);

        final statusCard = _PcStatusCard(
          strings: strings,
          view: view,
          lastOperationLine: ctrl.lastOperationLine,
          onInstall: () =>
              ctrl.runAction(PcAction.install, language: widget.locale),
          onCheck: () => ctrl.runAction(
            PcAction.status,
            language: widget.locale,
            quickStatus: true,
          ),
          showLauncherNote: !_redownloadDialogOpen,
          onRemove: () => _confirmRemove(context),
          onOpenLauncher: () => ctrl.openGameLauncher(),
          onDownloadsFinished: () =>
              ctrl.downloadsFinished(language: widget.locale),
        );

        final setupCard = _PcSetupCard(
          strings: strings,
          view: view,
          workDir: ctrl.workDir,
          spaceText: ctrl.spaceLabel(strings),
          hasSpaceBlocker: blocker.isNotEmpty,
          locale: widget.locale,
          onPickGame: () => ctrl.pickGameFolder(strings),
          onPickWorkDir: () => ctrl.pickWorkDir(strings),
          onLocaleChanged: (next) {
            ctrl.clearCompletedResultOnLanguageChange();
            widget.onLocaleChanged(next);
          },
        );

        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            AceResponsiveTwoColumn(primary: statusCard, secondary: setupCard),
            if (view.errorText != null) ...[
              const SizedBox(height: AceSpace.md),
              AceErrorCard(
                title: strings.errorDetails,
                errorText: view.errorText!,
                sendLogLabel: strings.sendLog,
                onSendLog: widget.onSendLog,
              ),
            ],
            const SizedBox(height: AceSpace.md),
            AceActivityCard(
              title: strings.patchingActivity,
              text: ctrl.logs.join('\n'),
              placeholder: strings.newMessagesAppearHereAsWeWork,
              showSendLog: view.showActivitySendLog,
              sendLogLabel: strings.sendLog,
              scrollController: _logScrollController,
              showScrollbar: true,
              onSendLog: widget.onSendLog,
            ),
          ],
        );
      },
    );
  }
}

class _PcStatusCard extends StatelessWidget {
  const _PcStatusCard({
    required this.strings,
    required this.view,
    required this.lastOperationLine,
    required this.onInstall,
    required this.onCheck,
    required this.showLauncherNote,
    required this.onRemove,
    required this.onOpenLauncher,
    required this.onDownloadsFinished,
  });

  final AceStrings strings;
  final PcViewState view;
  final String lastOperationLine;
  final VoidCallback onInstall;
  final VoidCallback onCheck;
  final bool showLauncherNote;
  final VoidCallback onRemove;
  final VoidCallback onOpenLauncher;
  final VoidCallback onDownloadsFinished;

  @override
  Widget build(BuildContext context) {
    final stateTone = switch (view.stateTone) {
      PcStateTone.success => AceTone.success,
      PcStateTone.warning => AceTone.warning,
      PcStateTone.muted => AceTone.subtle,
      PcStateTone.disabled => AceTone.disabled,
    };

    final showBottom = view.showProgress || view.showActions;

    return AceSurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (view.resultKind != null)
                AceStatusPill(
                  label: view.resultText,
                  tone: view.resultKind == PcResultKind.failed
                      ? AceTone.error
                      : AceTone.success,
                )
              else if (view.showStateLabel)
                AceStatusPill(
                  label: view.stateText,
                  tone: stateTone,
                  liveRegion: true,
                ),
              if (view.showHeading) ...[
                const SizedBox(height: AceSpace.sm),
                Text(
                  view.heading,
                  style: AceType.heading.copyWith(
                    color: view.attentionHeading
                        ? AceColors.warning
                        : AceColors.ink,
                  ),
                ),
              ],
              if (view.detail.isNotEmpty) ...[
                const SizedBox(height: AceSpace.xs),
                Text(
                  view.detail,
                  style: AceType.body.copyWith(color: AceColors.textMuted),
                ),
              ],
              if (view.notice.isNotEmpty) ...[
                const SizedBox(height: AceSpace.xs),
                AceNoticeBanner(
                  text: view.notice,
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
              if (showLauncherNote && view.launcherLaunchNote.isNotEmpty) ...[
                const SizedBox(height: AceSpace.xs),
                Text(
                  view.launcherLaunchNote,
                  style: AceType.body.copyWith(color: AceColors.warning),
                ),
              ],
              if (view.showChecklist) ...[
                const SizedBox(height: AceSpace.sm),
                Text(
                  strings.pcSetupTip,
                  style: AceType.body.copyWith(color: AceColors.textMuted),
                ),
              ],
            ],
          ),
          if (showBottom)
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const SizedBox(height: AceSpace.md),
                if (view.showProgress)
                  AceProgressSection(
                    primaryLine: view.elapsedLine,
                    secondaryLine: lastOperationLine,
                  )
                else
                  Wrap(
                    spacing: AceSpace.xs,
                    runSpacing: AceSpace.xs,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      if (view.showRedownloadActions) ...[
                        FilledButton(
                          onPressed: view.installEnabled
                              ? onDownloadsFinished
                              : null,
                          child: Text(strings.pcRedownloadDownloadsFinished),
                        ),
                        OutlinedButton(
                          onPressed: view.checkEnabled ? onOpenLauncher : null,
                          child: Text(strings.pcRedownloadOpenLauncher),
                        ),
                        OutlinedButton(
                          onPressed: view.checkEnabled ? onCheck : null,
                          child: Text(strings.pcCheck),
                        ),
                      ] else ...[
                        FilledButton(
                          onPressed: view.installEnabled ? onInstall : null,
                        child: Text(view.installText),
                      ),
                      OutlinedButton(
                        onPressed: view.checkEnabled ? onCheck : null,
                        child: Text(strings.pcCheck),
                      ),
                      if (view.removeEnabled)
                        TextButton(
                          onPressed: onRemove,
                          style: TextButton.styleFrom(
                            foregroundColor: AceColors.error,
                          ),
                          child: Text(strings.removeTranslation),
                        ),
                      ],
                    ],
                  ),
              ],
            ),
        ],
      ),
    );
  }
}

class _PcSetupCard extends StatelessWidget {
  const _PcSetupCard({
    required this.strings,
    required this.view,
    required this.workDir,
    required this.spaceText,
    required this.hasSpaceBlocker,
    required this.locale,
    required this.onPickGame,
    required this.onPickWorkDir,
    required this.onLocaleChanged,
  });

  final AceStrings strings;
  final PcViewState view;
  final String workDir;
  final String spaceText;
  final bool hasSpaceBlocker;
  final AceLocale locale;
  final VoidCallback onPickGame;
  final VoidCallback onPickWorkDir;
  final ValueChanged<AceLocale> onLocaleChanged;

  @override
  Widget build(BuildContext context) {
    final locked = !view.folderEnabled;
    return AceSurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(strings.pcSetup, style: AceType.heading),
          const SizedBox(height: AceSpace.sm),
          AceFolderField(
            label: strings.pcGameFolderLabel,
            buttonLabel: strings.pcChooseFolder,
            pathText: view.gameLabel,
            enabled: view.gameEnabled,
            onPressed: onPickGame,
          ),
          const SizedBox(height: AceSpace.sm),
          AceFolderField(
            label: strings.pcWorkingFolderLabel,
            buttonLabel: strings.changeFolder,
            pathText: workDir,
            enabled: view.folderEnabled,
            onPressed: onPickWorkDir,
          ),
          if (spaceText.isNotEmpty) ...[
            const SizedBox(height: AceSpace.xxs),
            Text(
              spaceText,
              style: AceType.body.copyWith(
                color: hasSpaceBlocker ? AceColors.error : AceColors.textMuted,
              ),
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
        ],
      ),
    );
  }
}
