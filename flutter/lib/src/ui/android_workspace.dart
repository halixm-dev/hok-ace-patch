import 'dart:async';

import 'package:flutter/material.dart';
import 'package:hokace_android/hokace_android.dart';

import '../android/android_controller.dart';
import '../android/android_models.dart';
import '../android/android_view_model.dart';
import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import 'shared/ace_widgets.dart';

/// Shows the Remove translation confirmation dialog and starts removal if confirmed.
Future<void> showAndroidRemoveConfirmationDialog(
  BuildContext context,
  AndroidController controller,
  AceStrings strings,
) async {
  final isRoot = controller.provider == ShellProviderKind.root;
  final confirmed = await showAceConfirmDialog(
    context,
    title: strings.removeTranslation,
    message: isRoot
        ? strings.removeConfirmationRoot
        : strings.removeConfirmation,
    confirmLabel: strings.removeTheTranslation,
    cancelLabel: strings.cancel,
    cancelKey: const ValueKey<String>('remove-dialog-cancel'),
    confirmKey: const ValueKey<String>('remove-dialog-confirm'),
  );
  if (confirmed == true && context.mounted) {
    await controller.startRemove();
  }
}

/// White rounded consent checkbox row shared by Android setup cards and dialogs.
Widget _buildConsentCheckboxRow({required Widget child}) {
  return Material(
    color: AceColors.surface,
    shape: RoundedRectangleBorder(
      borderRadius: BorderRadius.circular(AceRadius.field),
      side: const BorderSide(color: AceColors.cardEdge),
    ),
    clipBehavior: Clip.antiAlias,
    child: Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AceSpace.xs,
        vertical: AceSpace.xxs,
      ),
      child: child,
    ),
  );
}

/// Shows the Free up space confirmation dialog with optional saved APK removal.
Future<void> showAndroidFreeSpaceConfirmationDialog(
  BuildContext context,
  AndroidController controller,
  AceStrings strings,
) async {
  final recovery = controller.reopenState?.recoveryMaterial;
  final isStorageWait =
      controller.reopenState?.wait == AndroidSavedWait.storage;
  final showRemoveSavedApks =
      !isStorageWait &&
      (recovery?.savedBytes ?? 0) > 0 &&
      (recovery?.prepareBytes ?? 0) > 0;
  var removeSavedApks = false;
  final confirmed = await showAceConfirmDialog(
    context,
    title: strings.freeUpSpaceQuestion,
    confirmLabel: strings.freeSpace,
    cancelLabel: strings.cancel,
    cancelKey: const ValueKey<String>('free-space-dialog-cancel'),
    confirmKey: const ValueKey<String>('free-space-dialog-confirm'),
    content: StatefulBuilder(
      builder: (dialogContext, setDialogState) {
        return SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                strings.freeUpSpaceConfirmation,
                style: AceType.body.copyWith(color: AceColors.textMuted),
              ),
              if (showRemoveSavedApks) ...[
                const SizedBox(height: AceSpace.sm),
                _buildConsentCheckboxRow(
                  child: CheckboxListTile(
                    key: const ValueKey<String>(
                      'free-space-remove-apks-checkbox',
                    ),
                    contentPadding: EdgeInsets.zero,
                    controlAffinity: ListTileControlAffinity.leading,
                    value: removeSavedApks,
                    onChanged: (value) {
                      setDialogState(() {
                        removeSavedApks = value ?? false;
                      });
                    },
                    title: Text(
                      strings.removeSavedApks(
                        saved: formatAndroidFreeSpaceLabel(
                          recovery!.savedBytes,
                          nonBreaking: true,
                        ),
                        prepare: formatAndroidFreeSpaceLabel(
                          recovery.prepareBytes,
                          nonBreaking: true,
                        ),
                      ),
                      style: AceType.body,
                    ),
                  ),
                ),
              ],
            ],
          ),
        );
      },
    ),
  );
  if (confirmed == true &&
      context.mounted &&
      !controller.busy &&
      !controller.flowActive) {
    await controller.launchFreeSpace(removeSavedApks: removeSavedApks);
  }
}

enum _AndroidOverflowAction {
  freeSpace,
  checkUpdates,
  remove,
  reportDiscord,
  githubSource,
}

/// Masthead kebab overflow menu for Android tool actions.
class AndroidOverflowMenuButton extends StatelessWidget {
  const AndroidOverflowMenuButton({
    super.key,
    required this.controller,
    required this.strings,
  });

  final AndroidController controller;
  final AceStrings strings;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: controller,
      builder: (context, _) {
        final updateAvailable = controller.updateInfo?.available ?? false;
        final tooltip = updateAvailable
            ? strings.overflowMenuUpdateAvailable
            : strings.overflowMenu;
        return PopupMenuButton<_AndroidOverflowAction>(
          key: const ValueKey<String>('android-overflow-menu-button'),
          tooltip: tooltip,
          color: AceColors.card,
          surfaceTintColor: Colors.transparent,
          elevation: 4,
          position: PopupMenuPosition.under,
          shape: const RoundedRectangleBorder(
            borderRadius: BorderRadius.all(Radius.circular(AceRadius.card)),
            side: BorderSide(color: AceColors.cardEdge),
          ),
          onSelected: (action) {
            switch (action) {
              case _AndroidOverflowAction.freeSpace:
                unawaited(
                  showAndroidFreeSpaceConfirmationDialog(
                    context,
                    controller,
                    strings,
                  ),
                );
              case _AndroidOverflowAction.checkUpdates:
                unawaited(controller.checkForUpdates());
              case _AndroidOverflowAction.remove:
                unawaited(
                  showAndroidRemoveConfirmationDialog(
                    context,
                    controller,
                    strings,
                  ),
                );
              case _AndroidOverflowAction.reportDiscord:
                unawaited(controller.openDiscordSupport());
              case _AndroidOverflowAction.githubSource:
                unawaited(controller.openGitHubSource());
            }
          },
          itemBuilder: (menuContext) {
            final isChecking = controller.updateChecking;
            final isUpdateAvailable = controller.updateInfo?.available ?? false;
            final updateLabel = isChecking
                ? strings.checkingForUpdates
                : isUpdateAvailable
                ? strings.updateAvailable
                : strings.checkForUpdates;
            return <PopupMenuEntry<_AndroidOverflowAction>>[
              PopupMenuItem<_AndroidOverflowAction>(
                key: const ValueKey<String>('android-free-space-button'),
                value: _AndroidOverflowAction.freeSpace,
                enabled: !controller.busy && !controller.flowActive,
                child: Text(strings.freeUpSpace),
              ),
              PopupMenuItem<_AndroidOverflowAction>(
                key: const ValueKey<String>('android-check-updates-button'),
                value: _AndroidOverflowAction.checkUpdates,
                enabled: !isChecking,
                child: Text(
                  updateLabel,
                  style: isUpdateAvailable && !isChecking
                      ? const TextStyle(color: AceColors.warning)
                      : null,
                ),
              ),
              if (controller.pristineDeltaHeld)
                PopupMenuItem<_AndroidOverflowAction>(
                  key: const ValueKey<String>('android-remove-button'),
                  value: _AndroidOverflowAction.remove,
                  enabled: !controller.choicesLocked,
                  child: Text(strings.removeTranslation),
                ),
              PopupMenuItem<_AndroidOverflowAction>(
                key: const ValueKey<String>('android-report-discord-button'),
                value: _AndroidOverflowAction.reportDiscord,
                child: Text(strings.reportToDiscord),
              ),
              PopupMenuItem<_AndroidOverflowAction>(
                key: const ValueKey<String>('android-github-source-button'),
                value: _AndroidOverflowAction.githubSource,
                child: Text(strings.githubSource),
              ),
            ];
          },
          child: Semantics(
            button: true,
            child: SizedBox(
              width: 48,
              height: 48,
              child: Stack(
                alignment: Alignment.center,
                children: [
                  const Icon(Icons.more_vert, color: AceColors.onPanel),
                  if (updateAvailable)
                    Positioned(
                      top: 10,
                      right: 10,
                      child: ExcludeSemantics(
                        child: Container(
                          key: const ValueKey<String>(
                            'android-overflow-menu-badge',
                          ),
                          width: 8,
                          height: 8,
                          decoration: const BoxDecoration(
                            color: AceColors.accentGold,
                            shape: BoxShape.circle,
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

/// Android-native workspace for HOK ACE Language Patcher.
///
/// Slice 3 covers the Provider Picker (Wireless debugging paired through the
/// patcher notification, Shizuku, Root), localized connection guides, language
/// selection, running status/stop controls, and the First Setup confirmation &
/// download-wait flows.
class AndroidWorkspace extends StatefulWidget {
  const AndroidWorkspace({
    super.key,
    required this.controller,
    required this.strings,
    required this.locale,
    required this.onLocaleChanged,
  });

  final AndroidController controller;
  final AceStrings strings;
  final AceLocale locale;
  final ValueChanged<AceLocale> onLocaleChanged;

  @override
  State<AndroidWorkspace> createState() => _AndroidWorkspaceState();
}

class _AndroidWorkspaceState extends State<AndroidWorkspace>
    with WidgetsBindingObserver {
  final ScrollController _logScrollController = ScrollController();
  Timer? _pollTimer;
  bool _guideExpanded = false;
  bool _recoveryExpanded = false;
  bool _setupDataLossAccepted = false;
  bool _setupScanLoginAccepted = false;
  bool _setupUpdatesFinished = false;
  AndroidScreenRoute? _lastRoute;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _lastRoute = widget.controller.route;
    widget.controller.addListener(_onControllerChanged);
    _syncPollingTimer();
    _schedulePendingShortcut();
    _scheduleLogScrollToBottom();
  }

  @override
  void didUpdateWidget(covariant AndroidWorkspace oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onControllerChanged);
      widget.controller.addListener(_onControllerChanged);
      _lastRoute = widget.controller.route;
      _syncPollingTimer();
      _schedulePendingShortcut();
      _scheduleLogScrollToBottom();
    }
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    _pollTimer = null;
    _logScrollController.dispose();
    widget.controller.removeListener(_onControllerChanged);
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      unawaited(widget.controller.refreshState());
    }
  }

  void _syncPollingTimer() {
    if (widget.controller.needsPolling) {
      _pollTimer ??= Timer.periodic(
        const Duration(seconds: 2),
        (_) => unawaited(widget.controller.tick()),
      );
    } else {
      _pollTimer?.cancel();
      _pollTimer = null;
    }
  }

  void _schedulePendingShortcut() {
    if (widget.controller.pendingShortcut == null) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      unawaited(widget.controller.dispatchPendingShortcut());
    });
  }

  void _onControllerChanged() {
    final nextRoute = widget.controller.route;
    if (nextRoute != _lastRoute) {
      _lastRoute = nextRoute;
      if (nextRoute != AndroidScreenRoute.confirmFirstSetup) {
        _setupDataLossAccepted = false;
        _setupScanLoginAccepted = false;
      }
      if (nextRoute != AndroidScreenRoute.confirmSetupUpdate &&
          nextRoute != AndroidScreenRoute.waitingForDownloads) {
        _setupUpdatesFinished = false;
      }
    }
    _syncPollingTimer();
    _schedulePendingShortcut();
    _scheduleLogScrollToBottom();
  }

  void _scheduleLogScrollToBottom() {
    if (widget.controller.route != AndroidScreenRoute.running ||
        widget.controller.liveMessages.isEmpty) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_logScrollController.hasClients) {
        return;
      }
      _logScrollController.jumpTo(_logScrollController.position.maxScrollExtent);
    });
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.controller,
      builder: (context, _) {
        final controller = widget.controller;
        final strings = widget.strings;
        final route = controller.route;
        final hideSetupCard = route == AndroidScreenRoute.running;
        final showRecoveryCard =
            !hideSetupCard &&
            route != AndroidScreenRoute.emergencyRestore &&
            (controller.reopenState?.recoveryMaterial.any ?? false);

        final primaryCard = _buildPrimaryCard(controller, strings);
        final primaryStack = showRecoveryCard
            ? Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  primaryCard,
                  const SizedBox(height: AceSpace.md),
                  _buildRecoveryCard(controller, strings),
                ],
              )
            : primaryCard;

        return Column(
          key: const ValueKey<String>('android-workspace'),
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (controller.updateInfo != null) ...[
              _buildUpdatePromptCard(controller, strings),
              const SizedBox(height: AceSpace.md),
            ],
            if (hideSetupCard)
              primaryStack
            else
              AceResponsiveTwoColumn(
                breakpoint: 740,
                primary: primaryStack,
                secondary: _buildSetupCard(controller, strings),
              ),
          ],
        );
      },
    );
  }

  Widget _buildUpdatePromptCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final info = controller.updateInfo!;
    return AceSurfaceCard(
      key: const ValueKey<String>('android-update-card'),
      background: info.isError
          ? AceColors.errorSurface
          : info.available
          ? AceColors.warningSurface
          : AceColors.card,
      borderColor: info.isError
          ? AceColors.error
          : info.available
          ? AceColors.warning
          : AceColors.cardEdge,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(strings.patcherUpdates, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            info.latestVersion != null && info.latestVersion!.isNotEmpty
                ? '${strings.availableVersion}: ${info.latestVersion}'
                : info.message,
            style: AceType.body.copyWith(
              color: info.isError ? AceColors.error : AceColors.ink,
            ),
          ),
          if (info.available && info.changelog.isNotEmpty) ...[
            const SizedBox(height: AceSpace.xs),
            Text(strings.whatsNew, style: AceType.label),
            const SizedBox(height: AceSpace.xxs),
            Text(
              info.changelog,
              style: AceType.body.copyWith(color: AceColors.textMuted),
            ),
          ],
          const SizedBox(height: AceSpace.sm),
          Wrap(
            spacing: AceSpace.xs,
            runSpacing: AceSpace.xs,
            children: [
              if (info.available)
                FilledButton(
                  key: const ValueKey<String>('android-download-update-button'),
                  onPressed: controller.openUpdateDownload,
                  child: Text(strings.downloadUpdate),
                ),
              OutlinedButton(
                key: const ValueKey<String>('android-dismiss-update-button'),
                onPressed: controller.clearUpdateInfo,
                child: Text(strings.close),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildPrimaryCard(AndroidController controller, AceStrings strings) {
    switch (controller.route) {
      case AndroidScreenRoute.confirmFirstSetup:
        return _buildFirstSetupConsentCard(controller, strings);
      case AndroidScreenRoute.confirmSetupUpdate:
      case AndroidScreenRoute.waitingForDownloads:
        return _buildSetupUpdateCard(controller, strings);
      case AndroidScreenRoute.sourceDownloadsWait:
        return _buildSourceDownloadsWaitCard(controller, strings);
      case AndroidScreenRoute.running:
        return _buildRunningCard(controller, strings);
      case AndroidScreenRoute.completed:
        return controller.workerRecord?.status == 'space_freed'
            ? _buildSpaceFreedCard(controller, strings)
            : _buildCompletedCard(controller, strings);
      case AndroidScreenRoute.stopCard:
        return _buildStopCard(controller, strings);
      case AndroidScreenRoute.storageWait:
        return _buildStorageWaitCard(controller, strings);
      case AndroidScreenRoute.redownloadConsent:
        return _buildRedownloadConsentCard(controller, strings);
      case AndroidScreenRoute.redownloadWait:
        return _buildRedownloadWaitCard(controller, strings);
      case AndroidScreenRoute.emergencyRestore:
        return _buildEmergencyRestoreCard(controller, strings);
      case AndroidScreenRoute.idle:
        return _buildReadyOrProviderCard(controller, strings);
    }
  }

  Widget _buildCompletedCard(AndroidController controller, AceStrings strings) {
    final record = controller.workerRecord;
    final isRemove = record?.action == 'remove';
    final heading = isRemove
        ? strings.translationRemoved
        : strings.translationAdded;
    final completionLines = formatAndroidCompletionText(
      record: record,
      provider: controller.provider,
      strings: strings,
    ).split('\n');
    final detail = completionLines.first;
    final metricLines = completionLines.length > 1
        ? completionLines.sublist(1)
        : const <String>[];
    final finished = strings.pcFinishedIn(
      elapsed: elapsedText(controller.resultDuration),
    );
    final detailWithElapsed = '$detail $finished';
    final note = isRemove ? strings.removedLoginNote : strings.addedLoginNote;
    final gameReady = record?.launchAllowed ?? true;

    return AceSurfaceCard(
      key: const ValueKey<String>('android-result-card'),
      sweep: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusDone,
            background: AceColors.successSurface,
            foreground: AceColors.success,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(heading, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            detailWithElapsed,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          if (metricLines.isNotEmpty) ...[
            const SizedBox(height: AceSpace.sm),
            for (final line in metricLines)
              AceMetricRow.fromLine(
                line,
                margin: const EdgeInsets.only(bottom: AceSpace.xxs),
              ),
          ],
          const SizedBox(height: AceSpace.sm),
          AceNoticeBanner(
            text: note,
            tone: AceTone.warning,
            bordered: false,
            foregroundColor: AceColors.ink,
          ),
          const SizedBox(height: AceSpace.md),
          if (gameReady) ...[
            FilledButton(
              key: const ValueKey<String>('android-result-open-game-button'),
              onPressed: controller.openGame,
              child: Text(strings.openGame),
            ),
            const SizedBox(height: AceSpace.xs),
          ],
          OutlinedButton(
            key: const ValueKey<String>('android-result-start-another-button'),
            onPressed: controller.endFlow,
            child: Text(strings.startAnotherPatch),
          ),
        ],
      ),
    );
  }

  Widget _buildSpaceFreedCard(AndroidController controller, AceStrings strings) {
    final record = controller.workerRecord;
    final summary = record?.removedSavedApks == true
        ? strings.freedRemovedApks
        : strings.freedKept;
    final amounts = strings
        .freedAmounts(
          freed: formatAndroidFreeSpaceLabel(record?.freedBytes ?? 0),
          free: formatAndroidFreeSpaceLabel(record?.freeBytes ?? 0),
        )
        .split('\n');

    return AceSurfaceCard(
      key: const ValueKey<String>('android-result-card'),
      sweep: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusDone,
            background: AceColors.successSurface,
            foreground: AceColors.success,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.spaceFreed, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            summary,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.sm),
          for (final line in amounts)
            AceMetricRow.fromLine(
              line,
              margin: const EdgeInsets.only(bottom: AceSpace.xxs),
            ),
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('android-result-start-button'),
            onPressed: controller.busy ? null : controller.startTranslate,
            child: Text(strings.start),
          ),
        ],
      ),
    );
  }

  Widget _buildStopCard(AndroidController controller, AceStrings strings) {
    final step = controller.reopenState?.decisionStep;
    final isManual = step == AndroidRouteStep.manual;
    final heading = isManual
        ? strings.recoveryNeedsAttention
        : strings.finishYourGameSafely;
    final detail = isManual
        ? strings.keepTheGameClosedSaveALogForHelp
        : strings.weWillCheckUnfinishedWorkAnd;

    return AceSurfaceCard(
      key: const ValueKey<String>('android-stop-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusNeedsAttention,
            background: AceColors.surface,
            foreground: AceColors.warning,
            borderColor: AceColors.warning,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(heading, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(detail, style: AceType.body.copyWith(color: AceColors.ink)),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          if (!isManual) ...[
            FilledButton(
              key: const ValueKey<String>('android-stop-card-recover-button'),
              onPressed: controller.busy ? null : controller.startRecover,
              child: Text(strings.restoreInterruptedPatch),
            ),
            const SizedBox(height: AceSpace.xs),
          ],
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('android-stop-card-stop-button'),
              onPressed: controller.stopping ? null : controller.requestStop,
              child: Text(strings.stopSafely),
            ),
          ),
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('android-stop-card-export-button'),
              onPressed: controller.exportBusy
                  ? null
                  : controller.exportDiagnosticLog,
              child: Text(strings.saveLogForHelp),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildStorageWaitCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final record = controller.workerRecord;
    final reclaimResult =
        record?.status == 'space_freed' && record?.storageWait == true;
    final detail = reclaimResult
        ? (record!.freedBytes > 0
            ? strings.storageWaitFreed(
                size: formatAndroidFreeSpaceLabel(record.freedBytes),
              )
            : strings.storageWaitNothingFreed)
        : strings.thePhoneDidNotReportHowMuchMore;
    return AceSurfaceCard(
      key: const ValueKey<String>('android-storage-wait-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusNeedsAttention,
            background: AceColors.surface,
            foreground: AceColors.warning,
            borderColor: AceColors.warning,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.freeUpSpace, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            detail,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('android-storage-free-button'),
            onPressed: controller.busy
                ? null
                : () => controller.launchFreeSpace(),
            child: Text(strings.freeSpace),
          ),
          const SizedBox(height: AceSpace.xs),
          OutlinedButton(
            key: const ValueKey<String>('android-storage-retry-button'),
            onPressed: controller.busy ? null : controller.resumeStorageWait,
            child: Text(strings.tryAgain),
          ),
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('android-storage-stop-button'),
              onPressed: controller.stopping ? null : controller.requestStop,
              child: Text(strings.stopSafely),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildRedownloadConsentCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final savedRun = controller.savedRun;
    final plan = savedRun?.redownload;
    final redownloaded = savedRun?.redownloadedPackages ?? const <String>[];
    final repeatReview =
        plan != null && plan.packages.any(redownloaded.contains);
    final scopeText = plan == null
        ? null
        : strings.redownloadReviewScope(
            files: '${plan.files}',
            packages: plan.packages.join(', '),
            size: formatAndroidBytes(plan.bytes),
          );
    return AceSurfaceCard(
      key: const ValueKey<String>('android-redownload-consent-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusNeedsAttention,
            background: AceColors.surface,
            foreground: AceColors.error,
            borderColor: AceColors.error,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.redownloadReviewTitle, style: AceType.heading),
          if (repeatReview) ...[
            const SizedBox(height: AceSpace.xs),
            Text(
              strings.redownloadRepeatReview,
              style: AceType.body.copyWith(color: AceColors.ink),
            ),
          ],
          if (scopeText != null) ...[
            const SizedBox(height: AceSpace.xs),
            Text(
              scopeText,
              style: AceType.label.copyWith(color: AceColors.ink),
            ),
          ],
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.redownloadReviewConsequences,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('android-redownload-approve-button'),
            style: FilledButton.styleFrom(
              backgroundColor: AceColors.error,
              foregroundColor: AceColors.onPanel,
            ),
            onPressed: controller.busy ? null : controller.approveRedownload,
            child: Text(strings.deleteAndRedownload),
          ),
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('android-redownload-decline-button'),
              onPressed: controller.busy ? null : controller.declineRedownload,
              child: Text(strings.notNow),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildSourceDownloadsWaitCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    return AceSurfaceCard(
      key: const ValueKey<String>('android-source-downloads-card'),
      sweep: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusNeedsAttention,
            background: AceColors.warningSurface,
            foreground: AceColors.warning,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.finishTheGameUpdate, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.openTheGameFinishUpdateThenStart,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          OutlinedButton(
            key: const ValueKey<String>(
              'android-source-downloads-open-game-button',
            ),
            onPressed: controller.busy ? null : controller.openGame,
            child: Text(strings.openGame),
          ),
          const SizedBox(height: AceSpace.xs),
          FilledButton(
            key: const ValueKey<String>(
              'android-source-downloads-confirm-button',
            ),
            onPressed: controller.busy
                ? null
                : controller.confirmSourceDownloads,
            child: Text(strings.downloadsFinished),
          ),
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('android-source-downloads-stop-button'),
              onPressed: controller.stopping ? null : controller.requestStop,
              child: Text(strings.stopSafely),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildRedownloadWaitCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    return AceSurfaceCard(
      key: const ValueKey<String>('android-redownload-wait-card'),
      sweep: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusNeedsAttention,
            background: AceColors.warningSurface,
            foreground: AceColors.warning,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.redownloadDownloadTitle, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.redownloadDownloadBody,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.md),
          OutlinedButton(
            key: const ValueKey<String>('android-redownload-open-game-button'),
            onPressed: controller.busy ? null : controller.openGame,
            child: Text(strings.openGame),
          ),
          const SizedBox(height: AceSpace.xs),
          FilledButton(
            key: const ValueKey<String>('android-redownload-finished-button'),
            onPressed: controller.busy
                ? null
                : controller.confirmRedownloadDownloads,
            child: Text(strings.downloadsFinished),
          ),
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('android-redownload-not-yet-button'),
              onPressed: controller.busy ? null : controller.refreshState,
              child: Text(strings.notYet),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildEmergencyRestoreCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final recoveryId = controller.recoveryApkId ?? '';
    return AceSurfaceCard(
      key: const ValueKey<String>('android-emergency-restore-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusNeedsAttention,
            background: AceColors.surface,
            foreground: AceColors.error,
            borderColor: AceColors.error,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.restoreNormalGameApk, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.afterReinstallingCheckTheGameApp,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('android-emergency-reinstall-button'),
            onPressed: controller.busy || recoveryId.isEmpty
                ? null
                : () => controller.openRecoveryApkInstaller(recoveryId),
            child: Text(strings.reinstallSavedGameApp),
          ),
          const SizedBox(height: AceSpace.xs),
          OutlinedButton(
            key: const ValueKey<String>('android-emergency-verify-button'),
            onPressed: controller.busy
                ? null
                : controller.verifyRestoredGameApp,
            child: Text(strings.checkRestoredGameApp),
          ),
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('android-emergency-export-button'),
              onPressed: controller.exportBusy
                  ? null
                  : controller.exportDiagnosticLog,
              child: Text(strings.saveLogForHelp),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildRecoveryCard(AndroidController controller, AceStrings strings) {
    final material =
        controller.reopenState?.recoveryMaterial ??
        const AndroidRecoveryMaterial();
    final recoveryId = controller.recoveryApkId ?? '';
    return AceSurfaceCard(
      key: const ValueKey<String>('android-recovery-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(strings.gameWontOpen, style: AceType.heading),
          const SizedBox(height: AceSpace.xxs),
          Text(
            strings.keepTheGameClosedUseRecoveryFirst,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.sm),
          OutlinedButton(
            key: const ValueKey<String>('android-recovery-toggle-button'),
            onPressed: () {
              setState(() {
                _recoveryExpanded = !_recoveryExpanded;
              });
            },
            child: Text(
              _recoveryExpanded
                  ? strings.hideRecoveryOptions
                  : strings.showRecoveryOptions,
            ),
          ),
          if (_recoveryExpanded) ...[
            const SizedBox(height: AceSpace.sm),
            if (material.patch) ...[
              FilledButton(
                key: const ValueKey<String>('android-recovery-patch-button'),
                onPressed: controller.busy ? null : controller.startRecover,
                child: Text(strings.restoreInterruptedPatch),
              ),
              const SizedBox(height: AceSpace.xs),
            ],
            if (material.setup) ...[
              OutlinedButton(
                key: const ValueKey<String>('android-recovery-setup-button'),
                onPressed: controller.busy ? null : controller.startRecover,
                child: Text(strings.finishOrRepairFirstSetup),
              ),
              const SizedBox(height: AceSpace.xs),
            ],
            if (material.savedApk) ...[
              OutlinedButton(
                key: const ValueKey<String>('android-recovery-apk-button'),
                onPressed: controller.busy || recoveryId.isEmpty
                    ? null
                    : () => controller.openRecoveryApkInstaller(recoveryId),
                child: Text(strings.reinstallSavedGameApp),
              ),
              const SizedBox(height: AceSpace.xs),
              OutlinedButton(
                key: const ValueKey<String>('android-recovery-verify-button'),
                onPressed: controller.busy
                    ? null
                    : controller.verifyRestoredGameApp,
                child: Text(strings.checkRestoredGameApp),
              ),
              const SizedBox(height: AceSpace.xs),
            ],
          ],
        ],
      ),
    );
  }

  Widget _buildRunningCard(AndroidController controller, AceStrings strings) {
    final liveMessages = controller.liveMessages;
    return AceSurfaceCard(
      key: const ValueKey<String>('android-status-card'),
      sweep: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusWorking,
            background: AceColors.surfaceSubtle,
            foreground: AceColors.ink,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.workingOnYourGame, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.checkingAndPreparingFiles,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.md),
          const AceProgressBar(
            minHeight: 8,
            backgroundColor: AceColors.surfaceSubtle,
            color: AceColors.panelBottom,
          ),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.pcElapsed(elapsed: elapsedText(controller.elapsed)),
            key: const ValueKey<String>('android-elapsed'),
            style: AceType.button,
          ),
          if (liveMessages.isNotEmpty) ...[
            const SizedBox(height: AceSpace.md),
            Text(strings.patchingActivity, style: AceType.label),
            const SizedBox(height: AceSpace.xs),
            AceLogBox(
              text: liveMessages.join('\n'),
              height: 180,
              scrollController: _logScrollController,
              showScrollbar: true,
              selectable: false,
              bordered: true,
            ),
          ],
          const SizedBox(height: AceSpace.md),
          OutlinedButton(
            key: const ValueKey<String>('android-stop-button'),
            onPressed: controller.stopping ? null : controller.requestStop,
            child: Text(
              controller.stopping ? strings.stoppingSafely : strings.stopSafely,
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildFirstSetupConsentCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final step = controller.lastStep;
    final preparationId = step?.preparationId ?? '';
    final runId = step?.runId ?? '';
    final canConfirm =
        _setupDataLossAccepted &&
        _setupScanLoginAccepted &&
        !controller.busy &&
        preparationId.isNotEmpty &&
        runId.isNotEmpty;

    return AceSurfaceCard(
      key: const ValueKey<String>('android-first-setup-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusNeedsAttention,
            background: AceColors.surface,
            foreground: AceColors.error,
            borderColor: AceColors.error,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.firstSetupDeletesLocalGameData, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.firstSetupConsent,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.sm),
          _buildConsentCheckboxRow(
            child: CheckboxListTile(
              key: const ValueKey<String>('setup-data-loss-checkbox'),
              contentPadding: EdgeInsets.zero,
              controlAffinity: ListTileControlAffinity.leading,
              value: _setupDataLossAccepted,
              onChanged: (value) {
                setState(() {
                  _setupDataLossAccepted = value ?? false;
                });
              },
              title: Text(
                strings.iAcceptDeletionOfTheGamesLocal,
                style: AceType.body,
              ),
            ),
          ),
          const SizedBox(height: AceSpace.xs),
          _buildConsentCheckboxRow(
            child: CheckboxListTile(
              key: const ValueKey<String>('setup-scan-login-checkbox'),
              contentPadding: EdgeInsets.zero,
              controlAffinity: ListTileControlAffinity.leading,
              value: _setupScanLoginAccepted,
              onChanged: (value) {
                setState(() {
                  _setupScanLoginAccepted = value ?? false;
                });
              },
              title: Text(strings.iWillUseScanToLogin, style: AceType.body),
            ),
          ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.xs),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('setup-confirm-button'),
            style: FilledButton.styleFrom(
              backgroundColor: AceColors.error,
              foregroundColor: AceColors.onPanel,
            ),
            onPressed: canConfirm
                ? () => controller.confirmFirstSetup(
                    preparationId: preparationId,
                    runId: runId,
                  )
                : null,
            child: Text(strings.deleteDataAndSetUp),
          ),
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('setup-cancel-button'),
              onPressed: controller.busy ? null : controller.requestStop,
              child: Text(strings.cancel),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildSetupUpdateCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final setupId =
        controller.lastStep?.setupId ??
        controller.reopenState?.decisionId ??
        '';
    final canConfirm =
        _setupUpdatesFinished && !controller.busy && setupId.isNotEmpty;

    return AceSurfaceCard(
      key: const ValueKey<String>('android-setup-update-card'),
      sweep: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceStatusPill(
            label: strings.statusNeedsAttention,
            background: AceColors.warningSurface,
            foreground: AceColors.warning,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.finishGameSetup, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.setupUpdate,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.md),
          OutlinedButton(
            key: const ValueKey<String>('setup-open-game-button'),
            onPressed: controller.busy ? null : controller.openGame,
            child: Text(strings.openGame),
          ),
          const SizedBox(height: AceSpace.sm),
          _buildConsentCheckboxRow(
            child: CheckboxListTile(
              key: const ValueKey<String>('setup-update-checkbox'),
              contentPadding: EdgeInsets.zero,
              controlAffinity: ListTileControlAffinity.leading,
              value: _setupUpdatesFinished,
              onChanged: (value) {
                setState(() {
                  _setupUpdatesFinished = value ?? false;
                });
              },
              title: Text(
                strings.everyFreshGameUpdateFinishedAndI,
                style: AceType.body,
              ),
            ),
          ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.xs),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('setup-update-confirm-button'),
            onPressed: canConfirm
                ? () => controller.confirmSetupUpdate(setupId: setupId)
                : null,
            child: Text(strings.confirmUpdates),
          ),
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey<String>('setup-update-cancel-button'),
              onPressed: controller.busy ? null : controller.requestStop,
              child: Text(strings.cancel),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildReadyOrProviderCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final readiness = projectAndroidProviderReadiness(
      provider: controller.provider,
      environment: controller.environment,
      strings: strings,
      onOpenShizuku: controller.openShizuku,
      onRequestShizukuPermission: controller.requestShizukuPermission,
      onPairWireless: controller.startWirelessPairing,
      onOpenWirelessSettings: controller.openWirelessSettings,
      onStartPatching: controller.startTranslate,
    );

    return AceSurfaceCard(
      key: const ValueKey<String>('android-status-card'),
      sweep: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            readiness.heading,
            style: AceType.heading.copyWith(
              color: readiness.needsAccess ? AceColors.warning : AceColors.ink,
            ),
          ),
          const SizedBox(height: AceSpace.xs),
          Text(
            readiness.detail,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('android-primary-action-button'),
            onPressed: controller.busy ? null : readiness.onPrimaryPressed,
            child: Text(readiness.primaryLabel),
          ),
        ],
      ),
    );
  }

  Widget _buildSetupCard(AndroidController controller, AceStrings strings) {
    final locked = controller.choicesLocked;

    return AceSurfaceCard(
      key: const ValueKey<String>('android-setup-card'),
      sweep: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(strings.translationLanguage, style: AceType.heading),
          const SizedBox(height: AceSpace.xxs),
          Text(
            locked
                ? strings.choicesLocked
                : controller.pristineDeltaHeld
                ? strings.languageNoteNoClear
                : strings.languageNoteClearFirst,
            key: const ValueKey<String>('android-language-note'),
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.sm),
          AceLanguageSelector(
            locale: widget.locale,
            onLocaleChanged: widget.onLocaleChanged,
            locked: locked,
            style: AceLanguageSelectorStyle.tile,
            itemKeyPrefix: 'android-language',
          ),
          const Divider(color: AceColors.cardEdge, height: AceSpace.lg),
          Text(strings.connectionMethod, style: AceType.heading),
          const SizedBox(height: AceSpace.sm),
          for (final provider in controller.availableProviders) ...[
            AceChoiceTile(
              key: ValueKey<String>('android-provider-${provider.key}'),
              title: androidProviderLabel(provider, strings),
              subtitle: androidProviderDescription(provider, strings),
              selected: controller.provider == provider,
              enabled: !locked,
              onTap: () => controller.selectProvider(provider),
            ),
            const SizedBox(height: AceSpace.xs),
          ],
          const SizedBox(height: AceSpace.xs),
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(
              key: const ValueKey<String>('android-guide-toggle'),
              onPressed: () {
                setState(() {
                  _guideExpanded = !_guideExpanded;
                });
              },
              child: Text(
                _guideExpanded
                    ? strings.hideConnectionGuide
                    : strings.showConnectionGuide,
              ),
            ),
          ),
          if (_guideExpanded) ...[
            const SizedBox(height: AceSpace.xs),
            AceNoticeBanner(
              key: const ValueKey<String>('android-provider-guide'),
              backgroundColor: AceColors.surface,
              borderColor: AceColors.cardEdge,
              bordered: true,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (final line in androidGuideLines(
                    provider: controller.provider,
                    sdkInt: controller.environment?.sdkInt,
                    strings: strings,
                  ))
                    Padding(
                      padding: const EdgeInsets.only(bottom: AceSpace.xs),
                      child: Text(
                        line,
                        style: AceType.body.copyWith(color: AceColors.ink),
                      ),
                    ),
                ],
              ),
            ),
          ],
        ],
      ),
    );
  }

}
