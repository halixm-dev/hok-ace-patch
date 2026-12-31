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
    title: strings.removeTheTranslationQuestion,
    message: isRoot
        ? strings.removeConfirmationRoot
        : strings.removeConfirmation,
    confirmLabel: strings.removeTranslation,
    cancelLabel: strings.cancel,
    cancelKey: const ValueKey<String>('remove-dialog-cancel'),
    confirmKey: const ValueKey<String>('remove-dialog-confirm'),
  );
  if (confirmed == true && context.mounted) {
    await controller.startRemove();
  }
}

/// White rounded consent checkbox row shared by Android setup cards and dialogs.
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
    confirmLabel: strings.freeUpSpace,
    cancelLabel: strings.cancel,
    cancelKey: const ValueKey<String>('free-space-dialog-cancel'),
    confirmKey: const ValueKey<String>('free-space-dialog-confirm'),
    content: StatefulBuilder(
      builder: (dialogContext, setDialogState) {
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              strings.freeUpSpaceConfirmation,
              style: AceType.body.copyWith(color: AceColors.textMuted),
            ),
            if (showRemoveSavedApks) ...[
              const SizedBox(height: AceSpace.sm),
              AceConsentRow(
                checkboxKey: const ValueKey<String>('free-space-remove-apks-checkbox'),
                label: strings.removeSavedApks(
                      saved: formatAndroidFreeSpaceLabel(
                        recovery!.savedBytes,
                        nonBreaking: true,
                      ),
                      prepare: formatAndroidFreeSpaceLabel(
                        recovery.prepareBytes,
                        nonBreaking: true,
                      ),
                    ),
                value: removeSavedApks,
                onChanged: (next) => setDialogState(() => removeSavedApks = next),
              ),
            ],
          ],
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

Future<void> _showSendLog(
  BuildContext context,
  AndroidController controller,
  AceStrings strings,
) => showAceSendLogDialog(
  context,
  strings: strings,
  detail: strings.sendLogDetail,
  send: controller.sendDiagnosticLog,
);

enum _AndroidOverflowAction {
  freeSpace,
  checkUpdates,
  remove,
  log,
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
        return AceFocusRing(
          color: AceColors.accentGold,
          borderRadius: BorderRadius.circular(AceRadius.button),
          child: PopupMenuButton<_AndroidOverflowAction>(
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
                case _AndroidOverflowAction.log:
                  unawaited(_showSendLog(context, controller, strings));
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
                  enabled: !isChecking && !controller.updateBusy,
                  child: Text(
                    updateLabel,
                    style: isUpdateAvailable && !isChecking && !controller.updateBusy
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
                if (controller.canSendLog)
                  PopupMenuItem<_AndroidOverflowAction>(
                    key: const ValueKey<String>('android-log-button'),
                    value: _AndroidOverflowAction.log,
                    enabled: !controller.logBusy,
                    child: Text(strings.sendLog),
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
  Timer? _pollTimer;
  bool _guideExpanded = false;
  bool _recoveryExpanded = false;

  /// Null until the player opens or closes the log of this card.
  bool? _activityExpanded;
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
      }
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    _pollTimer = null;
    widget.controller.removeListener(_onControllerChanged);
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  /// A held step starts before the refresh reads the service state.
  Future<void> _applyLifecycle(AppLifecycleState state) async {
    // Inactive is still on screen, for example behind a permission dialog.
    await widget.controller.setAppVisible(
      state == AppLifecycleState.resumed || state == AppLifecycleState.inactive,
    );
    if (state == AppLifecycleState.resumed) {
      await widget.controller.refreshState();
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    unawaited(_applyLifecycle(state));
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
      final sendLog =
          widget.controller.pendingShortcut == AndroidShortcutAction.sendLog;
      unawaited(widget.controller.dispatchPendingShortcut());
      if (sendLog && widget.controller.canSendLog) {
        unawaited(_showSendLog(context, widget.controller, widget.strings));
      }
    });
  }

  void _onControllerChanged() {
    final nextRoute = widget.controller.route;
    if (nextRoute != _lastRoute) {
      _lastRoute = nextRoute;
      _activityExpanded = null;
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
    final hasVersion =
        info.latestVersion != null && info.latestVersion!.isNotEmpty;
    final phase = controller.updatePhase;
    final isBusy = controller.updateBusy;
    final isAwaitingPermission =
        phase == AndroidUpdatePhase.awaitingInstallPermission;
    final blockedByWork = controller.updateBlockedByWork;

    final List<Widget> bodyChildren;
    if (isBusy) {
      final progressText = phase == AndroidUpdatePhase.verifying
          ? strings.verifyingUpdate
          : (controller.updateDownloadPercent != null
                ? strings.downloadingUpdateProgress(
                    percent: '${controller.updateDownloadPercent!}',
                  )
                : strings.downloadingUpdate);
      bodyChildren = <Widget>[
        if (hasVersion) ...[
          Text(
            '${strings.availableVersion}: ${info.latestVersion}',
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.xs),
        ],
        Text(
          progressText,
          style: AceType.body.copyWith(color: AceColors.textMuted),
        ),
        const SizedBox(height: AceSpace.xs),
        AceProgressBar(value: controller.updateDownloadProgress),
        const SizedBox(height: AceSpace.sm),
        Wrap(
          spacing: AceSpace.xs,
          runSpacing: AceSpace.xs,
          children: [
            OutlinedButton(
              key: const ValueKey<String>('android-cancel-update-button'),
              onPressed: controller.cancelUpdateDownload,
              child: Text(strings.cancel),
            ),
          ],
        ),
      ];
    } else if (isAwaitingPermission) {
      bodyChildren = <Widget>[
        if (hasVersion) ...[
          Text(
            '${strings.availableVersion}: ${info.latestVersion}',
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.xs),
        ],
        Text(
          strings.selfUpdateAllowInstall,
          style: AceType.body.copyWith(color: AceColors.textMuted),
        ),
        const SizedBox(height: AceSpace.sm),
        Wrap(
          spacing: AceSpace.xs,
          runSpacing: AceSpace.xs,
          children: [
            FilledButton(
              key: const ValueKey<String>(
                'android-open-install-settings-button',
              ),
              onPressed: controller.openUnknownAppSourcesForUpdate,
              child: Text(strings.selfUpdateOpenSettings),
            ),
            OutlinedButton(
              key: const ValueKey<String>('android-cancel-update-button'),
              onPressed: controller.cancelUpdateDownload,
              child: Text(strings.cancel),
            ),
          ],
        ),
      ];
    } else if (info.available) {
      bodyChildren = <Widget>[
        if (hasVersion) ...[
          Text(
            '${strings.availableVersion}: ${info.latestVersion}',
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.xs),
        ],
        Text(strings.whatsNew, style: AceType.label),
        const SizedBox(height: AceSpace.xxs),
        Text(
          info.changelog.isNotEmpty
              ? info.changelog
              : strings.releaseHasNoChangelog,
          style: AceType.body.copyWith(color: AceColors.textMuted),
        ),
        if (info.isError) ...[
          const SizedBox(height: AceSpace.xs),
          Semantics(
            container: true,
            liveRegion: true,
            child: Text(
              info.message(strings),
              style: AceType.body.copyWith(color: AceColors.error),
            ),
          ),
        ],
        if (blockedByWork) ...[
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.finishPatchingOrRecoveryBefore,
            style: AceType.body.copyWith(color: AceColors.warning),
          ),
        ],
        const SizedBox(height: AceSpace.sm),
        Wrap(
          spacing: AceSpace.xs,
          runSpacing: AceSpace.xs,
          children: [
            OutlinedButton(
              key: const ValueKey<String>('android-download-update-button'),
              onPressed: blockedByWork ? null : controller.openUpdateDownload,
              child: Text(
                info.isError ? strings.tryAgain : strings.downloadUpdate,
              ),
            ),
            if (info.isError && !blockedByWork && info.downloadUrl != null)
              OutlinedButton(
                key: const ValueKey<String>('android-browser-update-button'),
                onPressed: controller.openUpdateInBrowser,
                child: Text(strings.downloadInBrowser),
              ),
            OutlinedButton(
              key: const ValueKey<String>('android-dismiss-update-button'),
              onPressed: controller.clearUpdateInfo,
              child: Text(strings.close),
            ),
          ],
        ),
      ];
    } else {
      bodyChildren = <Widget>[
        Semantics(
          container: true,
          liveRegion: true,
          child: Text(
            info.message(strings),
            style: AceType.body.copyWith(
              color: info.isError ? AceColors.error : AceColors.ink,
            ),
          ),
        ),
        const SizedBox(height: AceSpace.sm),
        Wrap(
          spacing: AceSpace.xs,
          runSpacing: AceSpace.xs,
          children: [
            OutlinedButton(
              key: const ValueKey<String>('android-dismiss-update-button'),
              onPressed: controller.clearUpdateInfo,
              child: Text(strings.close),
            ),
          ],
        ),
      ];
    }

    return AceSurfaceCard(
      key: const ValueKey<String>('android-update-card'),
      background: info.isError && !isBusy && !isAwaitingPermission
          ? AceColors.errorSurface
          : info.available
          ? AceColors.warningSurface
          : AceColors.card,
      borderColor: info.isError && !isBusy && !isAwaitingPermission
          ? AceColors.error
          : info.available
          ? AceColors.warning
          : AceColors.cardEdge,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(strings.patcherUpdates),
          const SizedBox(height: AceSpace.xs),
          ...bodyChildren,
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
    final metricLines = completionLines.length > 1
        ? completionLines.sublist(1)
        : const <String>[];
    final finished = strings.pcFinishedIn(
      elapsed: elapsedText(controller.resultDuration),
    );
    // The heading already states a counted or removed result.
    final detail = metricLines.isEmpty && !isRemove
        ? '${completionLines.first} $finished'
        : finished;
    final baseNote = isRemove ? strings.removedLoginNote : strings.addedLoginNote;
    final foreignNote = record?.foreignBase == true
        ? (isRemove
              ? strings.mobileForeignRemoveNote
              : strings.mobileForeignInstalledNote)
        : '';
    final note = foreignNote.isEmpty
        ? baseNote
        : (baseNote.isEmpty ? foreignNote : '$baseNote\n$foreignNote');
    final gameReady = record?.launchAllowed ?? true;

    return AceSurfaceCard(
      key: const ValueKey<String>('android-result-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(heading, color: AceColors.success, liveRegion: true),
          const SizedBox(height: AceSpace.xs),
          Text(
            detail,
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
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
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
          ..._activityRow(controller, strings),
        ],
      ),
    );
  }

  Widget _buildSpaceFreedCard(AndroidController controller, AceStrings strings) {
    final record = controller.workerRecord;
    final amounts = strings
        .freedAmounts(
          freed: formatAndroidFreeSpaceLabel(record?.freedBytes ?? 0),
          free: formatAndroidFreeSpaceLabel(record?.freeBytes ?? 0),
        )
        .split('\n');

    return AceSurfaceCard(
      key: const ValueKey<String>('android-result-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(
            strings.spaceFreed,
            color: AceColors.success,
            liveRegion: true,
          ),
          if (record?.removedSavedApks == true) ...[
            const SizedBox(height: AceSpace.xs),
            Text(
              strings.freedRemovedApks,
              style: AceType.body.copyWith(color: AceColors.textMuted),
            ),
          ],
          const SizedBox(height: AceSpace.sm),
          for (final line in amounts)
            AceMetricRow.fromLine(
              line,
              margin: const EdgeInsets.only(bottom: AceSpace.xxs),
            ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('android-result-start-button'),
            onPressed: controller.busy ? null : controller.startTranslate,
            child: Text(strings.start),
          ),
          ..._activityRow(controller, strings),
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
        : strings.keepTheGameClosed;
    // The saved record still names a blocked install after the app restarts.
    final installBlocked = controller.installBlocked;
    final error =
        controller.lastError ??
        (installBlocked ? strings.thePhoneBlockedInstallationUnlockIt : null);

    return AceSurfaceCard(
      key: const ValueKey<String>('android-stop-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(heading, liveRegion: true),
          const SizedBox(height: AceSpace.xs),
          Text(detail, style: AceType.body.copyWith(color: AceColors.ink)),
          if (error != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: error, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          if (!isManual) ...[
            // Recovery installs the game app again, then continues the saved patch.
            FilledButton(
              key: const ValueKey<String>('android-stop-card-recover-button'),
              onPressed: controller.busy ? null : controller.startRecover,
              child: Text(
                installBlocked
                    ? strings.tryInstallationAgain
                    : strings.restoreInterruptedPatch,
              ),
            ),
            const SizedBox(height: AceSpace.xs),
          ],
          TextButton(
            key: const ValueKey<String>('android-stop-card-stop-button'),
            onPressed: controller.stopping ? null : controller.requestStop,
            child: Text(strings.stopSafely),
          ),
          if (controller.canSendLog) ...[
            const SizedBox(height: AceSpace.xs),
            TextButton(
              key: const ValueKey<String>('android-stop-card-log-button'),
              onPressed: controller.logBusy
                  ? null
                  : () => _showSendLog(context, controller, strings),
              child: Text(strings.sendLog),
            ),
          ],
          ..._activityRow(controller, strings),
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
          AceHeading(strings.freeUpSpace, liveRegion: true),
          const SizedBox(height: AceSpace.xs),
          Text(
            detail,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
          const SizedBox(height: AceSpace.md),
          FilledButton(
            key: const ValueKey<String>('android-storage-free-button'),
            onPressed: controller.busy
                ? null
                : () => controller.launchFreeSpace(),
            child: Text(strings.freeUpSpace),
          ),
          const SizedBox(height: AceSpace.xs),
          OutlinedButton(
            key: const ValueKey<String>('android-storage-retry-button'),
            onPressed: controller.busy ? null : controller.resumeStorageWait,
            child: Text(strings.tryAgain),
          ),
          const SizedBox(height: AceSpace.xs),
          TextButton(
            key: const ValueKey<String>('android-storage-stop-button'),
            onPressed: controller.stopping ? null : controller.requestStop,
            child: Text(strings.stopSafely),
          ),
          ..._activityRow(controller, strings),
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
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(
            strings.finishTheGameUpdate,
            color: AceColors.warning,
            liveRegion: true,
          ),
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
          TextButton(
            key: const ValueKey<String>('android-source-downloads-stop-button'),
            onPressed: controller.stopping ? null : controller.requestStop,
            child: Text(strings.stopSafely),
          ),
          ..._activityRow(controller, strings),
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
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(
            strings.redownloadDownloadTitle,
            color: AceColors.warning,
            liveRegion: true,
          ),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.redownloadDownloadBody,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            AceNoticeBanner(text: controller.lastError!, tone: AceTone.error),
          ],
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
          TextButton(
            key: const ValueKey<String>('android-redownload-not-yet-button'),
            onPressed: controller.busy ? null : controller.refreshState,
            child: Text(strings.notYet),
          ),
          ..._activityRow(controller, strings),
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
          AceHeading(strings.restoreNormalGameApk, liveRegion: true),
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
          if (controller.canSendLog) ...[
            const SizedBox(height: AceSpace.xs),
            TextButton(
              key: const ValueKey<String>('android-emergency-log-button'),
              onPressed: controller.logBusy
                  ? null
                  : () => _showSendLog(context, controller, strings),
              child: Text(strings.sendLog),
            ),
          ],
          ..._activityRow(controller, strings),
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
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(strings.gameWontOpen),
          const SizedBox(height: AceSpace.xxs),
          Text(
            strings.keepTheGameClosed,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          _DisclosureButton(
            key: const ValueKey<String>('android-recovery-toggle-button'),
            expanded: _recoveryExpanded,
            onPressed: () {
              setState(() {
                _recoveryExpanded = !_recoveryExpanded;
              });
            },
            label: _recoveryExpanded
                ? strings.hideRecoveryOptions
                : strings.showRecoveryOptions,
          ),
          if (_recoveryExpanded) ...[
            const SizedBox(height: AceSpace.xs),
            if (material.patch) ...[
              OutlinedButton(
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

  /// The log of the run on the cards that follow it, closed unless the run failed.
  List<Widget> _activityRow(AndroidController controller, AceStrings strings) {
    final logText = controller.logText;
    if (logText.isEmpty) {
      return const <Widget>[];
    }
    final expanded = _activityExpanded ?? controller.runFailed;
    return <Widget>[
      const SizedBox(height: AceSpace.xs),
      _DisclosureButton(
        key: const ValueKey<String>('android-activity-toggle-button'),
        expanded: expanded,
        onPressed: () => setState(() => _activityExpanded = !expanded),
        label: strings.patchingActivity,
      ),
      if (expanded)
        AceLogBox(
          key: const ValueKey<String>('android-activity-log'),
          text: logText,
          maxHeight: 180,
        ),
    ];
  }

  Widget _buildRunningCard(AndroidController controller, AceStrings strings) {
    final logText = controller.logText;
    final stepLine = androidStepLine(strings, controller.runningRecord);
    return AceSurfaceCard(
      key: const ValueKey<String>('android-status-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(strings.workingOnYourGame, liveRegion: true),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.keepTheGameClosed,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.md),
          const AceProgressBar(
            minHeight: 8,
            backgroundColor: AceColors.surfaceSubtle,
            color: AceColors.panelBottom,
          ),
          const SizedBox(height: AceSpace.xs),
          if (stepLine != null) ...[
            Semantics(
              key: const ValueKey<String>('android-step'),
              container: true,
              liveRegion: true,
              child: Text(stepLine, style: AceType.button),
            ),
            const SizedBox(height: AceSpace.xxs),
          ],
          Text(
            strings.pcElapsed(elapsed: elapsedText(controller.elapsed)),
            key: const ValueKey<String>('android-elapsed'),
            style: stepLine == null
                ? AceType.button
                : AceType.body.copyWith(color: AceColors.textMuted),
          ),
          if (logText.isNotEmpty) ...[
            const SizedBox(height: AceSpace.md),
            AceLogBox(
              text: logText,
              height: 180,
              selectable: false,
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
          AceHeading(strings.firstSetupDeletesLocalGameData, liveRegion: true),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.firstSetupConsent,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.sm),
          AceConsentRow(
            checkboxKey: const ValueKey<String>('setup-data-loss-checkbox'),
            label: strings.iAcceptDeletionOfTheGamesLocal,
            value: _setupDataLossAccepted,
            onChanged: (next) => setState(() => _setupDataLossAccepted = next),
          ),
          const SizedBox(height: AceSpace.xs),
          AceConsentRow(
            checkboxKey: const ValueKey<String>('setup-scan-login-checkbox'),
            label: strings.iWillUseScanToLogin,
            value: _setupScanLoginAccepted,
            onChanged: (next) => setState(() => _setupScanLoginAccepted = next),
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
          TextButton(
            key: const ValueKey<String>('setup-cancel-button'),
            onPressed: controller.busy ? null : controller.requestStop,
            child: Text(strings.cancel),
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
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(
            strings.finishGameSetup,
            color: AceColors.warning,
            liveRegion: true,
          ),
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
          AceConsentRow(
            checkboxKey: const ValueKey<String>('setup-update-checkbox'),
            label: strings.everyFreshGameUpdateFinishedAndI,
            value: _setupUpdatesFinished,
            onChanged: (next) => setState(() => _setupUpdatesFinished = next),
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
          TextButton(
            key: const ValueKey<String>('setup-update-cancel-button'),
            onPressed: controller.busy ? null : controller.requestStop,
            child: Text(strings.cancel),
          ),
          ..._activityRow(controller, strings),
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
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(
            readiness.heading,
            color: readiness.needsAccess ? AceColors.warning : AceColors.ink,
            liveRegion: true,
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
          ..._activityRow(controller, strings),
        ],
      ),
    );
  }

  Widget _buildSetupCard(AndroidController controller, AceStrings strings) {
    final locked = controller.choicesLocked;

    return AceSurfaceCard(
      key: const ValueKey<String>('android-setup-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(strings.translationLanguage),
          if (locked) ...[
            const SizedBox(height: AceSpace.xxs),
            Text(
              strings.choicesLocked,
              key: const ValueKey<String>('android-language-note'),
              style: AceType.body.copyWith(color: AceColors.textMuted),
            ),
          ],
          const SizedBox(height: AceSpace.sm),
          AceLanguageSelector(
            locale: widget.locale,
            onLocaleChanged: widget.onLocaleChanged,
            locked: locked,
            style: AceLanguageSelectorStyle.tile,
            itemKeyPrefix: 'android-language',
          ),
          const Divider(color: AceColors.cardEdge, height: AceSpace.lg),
          AceHeading(strings.connectionMethod),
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
          _DisclosureButton(
            key: const ValueKey<String>('android-guide-toggle'),
            expanded: _guideExpanded,
            onPressed: () {
              setState(() {
                _guideExpanded = !_guideExpanded;
              });
            },
            label: _guideExpanded
                ? strings.hideConnectionGuide
                : strings.showConnectionGuide,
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
  }}

/// Text toggle for optional content, lined up with the card's text edge.
class _DisclosureButton extends StatelessWidget {
  const _DisclosureButton({
    super.key,
    required this.label,
    required this.expanded,
    required this.onPressed,
  });

  final String label;
  final bool expanded;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      expanded: expanded,
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        child: TextButton.icon(
          onPressed: onPressed,
          style: TextButton.styleFrom(
            padding: EdgeInsets.zero,
            minimumSize: const Size(0, 48),
          ),
          iconAlignment: IconAlignment.end,
          icon: Icon(expanded ? Icons.expand_less : Icons.expand_more),
          label: Text(label),
        ),
      ),
    );
  }
}
