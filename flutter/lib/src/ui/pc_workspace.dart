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
  });

  final PcController controller;
  final AceStrings strings;
  final AceLocale locale;
  final ValueChanged<AceLocale> onLocaleChanged;

  @override
  State<PcWorkspace> createState() => _PcWorkspaceState();
}

class _PcWorkspaceState extends State<PcWorkspace> {
  final ScrollController _logScrollController = ScrollController();

  @override
  void dispose() {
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
          onRemove: () => _confirmRemove(context),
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
                saveLogLabel: strings.saveLogForHelp,
                onSaveLog: () => ctrl.saveLog(strings),
              ),
            ],
            const SizedBox(height: AceSpace.md),
            AceActivityCard(
              title: strings.patchingActivity,
              text: ctrl.logs.join('\n'),
              placeholder: strings.newMessagesAppearHereAsWeWork,
              showSaveLog: view.showActivitySaveLog,
              saveLogLabel: strings.saveLogForHelp,
              scrollController: _logScrollController,
              showScrollbar: true,
              onSaveLog: () => ctrl.saveLog(strings),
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
    required this.onRemove,
  });

  final AceStrings strings;
  final PcViewState view;
  final String lastOperationLine;
  final VoidCallback onInstall;
  final VoidCallback onCheck;
  final VoidCallback onRemove;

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
              const SizedBox(height: AceSpace.xs),
              Text(
                view.detail,
                style: AceType.body.copyWith(color: AceColors.textMuted),
              ),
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
