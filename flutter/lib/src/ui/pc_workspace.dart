import 'package:flutter/material.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import '../pc/pc_controller.dart';

const Map<AceLocale, String> _languageLabels = {
  AceLocale.en: 'English',
  AceLocale.id: 'Bahasa Indonesia',
};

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
            widget.strings.pcRemoveConfirmation,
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
        final view = projectPcView(
          strings: strings,
          language: widget.locale,
          appVersion: ctrl.environment.appVersion,
          busy: ctrl.busy,
          activeAction: ctrl.activeAction,
          resultKind: ctrl.resultKind,
          resultDuration: ctrl.resultDuration,
          gameDir: ctrl.gameDir,
          state: ctrl.state,
          installedLanguage: ctrl.installedLanguage,
          installedVersion: ctrl.installedVersion,
          recoverable: ctrl.recoverable,
          error: ctrl.error,
          blocker: blocker,
          elapsed: ctrl.elapsed,
        );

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
                      const SizedBox(width: AceSpace.md),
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
                  _PcErrorCard(
                    strings: strings,
                    errorText: view.errorText!,
                    onSaveLog: () => ctrl.saveLog(strings),
                  ),
                ],
                const SizedBox(height: AceSpace.md),
                _PcActivityCard(
                  strings: strings,
                  logs: ctrl.logs,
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
    final (chipBg, chipFg) = switch (view.stateTone) {
      PcStateTone.success => (AceColors.successSurface, AceColors.success),
      PcStateTone.warning => (AceColors.warningSurface, AceColors.warning),
      PcStateTone.muted => (AceColors.surfaceSubtle, AceColors.textMuted),
      PcStateTone.disabled => (AceColors.surfaceSubtle, AceColors.disabledText),
    };

    return Card(
      color: AceColors.cardSolid,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AceRadius.card),
        side: const BorderSide(color: AceColors.cardEdge),
      ),
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (view.resultKind != null)
              Container(
                padding: const EdgeInsets.symmetric(
                  horizontal: AceSpace.sm,
                  vertical: AceSpace.xxs,
                ),
                decoration: BoxDecoration(
                  color: view.resultKind == PcResultKind.failed
                      ? AceColors.errorSurface
                      : AceColors.successSurface,
                  borderRadius: BorderRadius.circular(AceRadius.button),
                ),
                child: Text(
                  view.resultText,
                  style: AceType.title.copyWith(
                    color: view.resultKind == PcResultKind.failed
                        ? AceColors.error
                        : AceColors.success,
                  ),
                ),
              )
            else if (view.showStateLabel)
              Semantics(
                container: true,
                liveRegion: true,
                label: view.stateText,
                excludeSemantics: true,
                child: Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: AceSpace.sm,
                    vertical: AceSpace.xxs,
                  ),
                  decoration: BoxDecoration(
                    color: chipBg,
                    borderRadius: BorderRadius.circular(AceRadius.button),
                  ),
                  child: Text(
                    view.stateText,
                    style: AceType.label.copyWith(color: chipFg),
                  ),
                ),
              ),
            if (view.showHeading) ...[
              const SizedBox(height: AceSpace.md),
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
            const SizedBox(height: AceSpace.md),
            if (view.showProgress)
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const LinearProgressIndicator(
                    minHeight: 6,
                    color: AceColors.ink,
                    backgroundColor: AceColors.disabledFill,
                  ),
                  const SizedBox(height: AceSpace.xs),
                  Text(view.elapsedLine, style: AceType.button),
                  if (lastOperationLine.isNotEmpty) ...[
                    const SizedBox(height: AceSpace.xxs),
                    Text(
                      lastOperationLine,
                      style: AceType.body.copyWith(color: AceColors.textMuted),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ],
                ],
              )
            else if (view.showActions)
              Wrap(
                spacing: AceSpace.xs,
                runSpacing: AceSpace.xs,
                children: [
                  FilledButton(
                    onPressed: view.installEnabled ? onInstall : null,
                    child: Text(view.installText),
                  ),
                  OutlinedButton(
                    onPressed: view.checkEnabled ? onCheck : null,
                    child: Text(strings.pcCheck),
                  ),
                  OutlinedButton(
                    onPressed: view.removeEnabled ? onRemove : null,
                    child: Text(strings.removeTranslation),
                  ),
                ],
              ),
          ],
        ),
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
    final textScale = MediaQuery.textScalerOf(context).scale(14.0) / 14.0;
    final locked = !view.folderEnabled;
    return Card(
      color: AceColors.cardSolid,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AceRadius.card),
        side: const BorderSide(color: AceColors.cardEdge),
      ),
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(strings.pcSetup, style: AceType.heading),
            const SizedBox(height: AceSpace.sm),
            _FolderField(
              label: strings.pcGameFolderLabel,
              buttonLabel: strings.pcChooseFolder,
              pathText: view.gameLabel,
              enabled: view.gameEnabled,
              onPressed: onPickGame,
            ),
            const SizedBox(height: AceSpace.sm),
            _FolderField(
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
                  color: hasSpaceBlocker
                      ? AceColors.error
                      : AceColors.textMuted,
                ),
              ),
            ],
            const SizedBox(height: AceSpace.sm),
            Text(
              strings.language,
              style: AceType.label.copyWith(color: AceColors.textMuted),
            ),
            const SizedBox(height: AceSpace.xxs),
            LayoutBuilder(
              builder: (context, constraints) {
                final twoColumns =
                    constraints.maxWidth >= 360 && textScale <= 1.15;
                if (twoColumns) {
                  return Row(
                    children: [
                      Expanded(
                        child: _LanguageChoice(
                          option: AceLocale.en,
                          selected: locale == AceLocale.en,
                          locked: locked,
                          onSelect: onLocaleChanged,
                        ),
                      ),
                      const SizedBox(width: AceSpace.xs),
                      Expanded(
                        child: _LanguageChoice(
                          option: AceLocale.id,
                          selected: locale == AceLocale.id,
                          locked: locked,
                          onSelect: onLocaleChanged,
                        ),
                      ),
                    ],
                  );
                }
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    _LanguageChoice(
                      option: AceLocale.en,
                      selected: locale == AceLocale.en,
                      locked: locked,
                      onSelect: onLocaleChanged,
                    ),
                    const SizedBox(height: AceSpace.xs),
                    _LanguageChoice(
                      option: AceLocale.id,
                      selected: locale == AceLocale.id,
                      locked: locked,
                      onSelect: onLocaleChanged,
                    ),
                  ],
                );
              },
            ),
          ],
        ),
      ),
    );
  }
}

class _FolderField extends StatelessWidget {
  const _FolderField({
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

class _LanguageChoice extends StatelessWidget {
  const _LanguageChoice({
    required this.option,
    required this.selected,
    required this.locked,
    required this.onSelect,
  });

  final AceLocale option;
  final bool selected;
  final bool locked;
  final ValueChanged<AceLocale> onSelect;

  @override
  Widget build(BuildContext context) {
    final label = _languageLabels[option]!;
    return Semantics(
      container: true,
      button: true,
      selected: selected,
      label: label,
      excludeSemantics: true,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 40),
        child: OutlinedButton(
          onPressed: locked ? null : () => onSelect(option),
          style: OutlinedButton.styleFrom(
            backgroundColor: selected
                ? AceColors.panelBottom
                : AceColors.surface,
            foregroundColor: selected ? AceColors.onPanel : AceColors.ink,
          ),
          child: Text(label),
        ),
      ),
    );
  }
}

class _PcErrorCard extends StatelessWidget {
  const _PcErrorCard({
    required this.strings,
    required this.errorText,
    required this.onSaveLog,
  });

  final AceStrings strings;
  final String errorText;
  final VoidCallback onSaveLog;

  @override
  Widget build(BuildContext context) {
    return Card(
      color: AceColors.errorSurface,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AceRadius.card),
        side: const BorderSide(color: AceColors.error),
      ),
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(strings.errorDetails, style: AceType.heading),
            const SizedBox(height: AceSpace.xxs),
            Text(errorText, style: AceType.body),
            const SizedBox(height: AceSpace.md),
            OutlinedButton(
              onPressed: onSaveLog,
              child: Text(strings.saveLogForHelp),
            ),
          ],
        ),
      ),
    );
  }
}

class _PcActivityCard extends StatelessWidget {
  const _PcActivityCard({
    required this.strings,
    required this.logs,
    required this.showSaveLog,
    required this.scrollController,
    required this.onSaveLog,
  });

  final AceStrings strings;
  final List<String> logs;
  final bool showSaveLog;
  final ScrollController scrollController;
  final VoidCallback onSaveLog;

  @override
  Widget build(BuildContext context) {
    final bodyText =
        logs.isEmpty ? strings.newMessagesAppearHereAsWeWork : logs.join('\n');
    return Card(
      color: AceColors.cardSolid,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AceRadius.card),
        side: const BorderSide(color: AceColors.cardEdge),
      ),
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
                borderRadius: BorderRadius.circular(AceRadius.field),
              ),
              child: SingleChildScrollView(
                controller: scrollController,
                child: SelectableText(
                  bodyText,
                  style: AceType.log.copyWith(
                    color: logs.isEmpty ? AceColors.textMuted : AceColors.ink,
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
