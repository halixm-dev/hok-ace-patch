import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:hokace_android/hokace_android.dart';

import '../android/android_controller.dart';
import '../android/android_models.dart';
import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';

const Map<AceLocale, String> _languageLabels = <AceLocale, String>{
  AceLocale.en: 'English',
  AceLocale.id: 'Bahasa Indonesia',
};

/// Android-native workspace for HOK ACE Language Patcher.
///
/// Slice 3 covers the Provider Picker (Wireless debugging with 6-digit pairing,
/// Shizuku, Root), localized connection guides, language selection, running
/// status/stop controls, and the First Setup confirmation & download-wait flows.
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

class _AndroidWorkspaceState extends State<AndroidWorkspace> {
  final TextEditingController _pairingCodeController = TextEditingController();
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
    _pairingCodeController.dispose();
    super.dispose();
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
        final showRecoveryCard = !hideSetupCard &&
            route != AndroidScreenRoute.emergencyRestore &&
            (controller.reopenState?.recoveryMaterial.any ?? false);

        return Column(
          key: const ValueKey<String>('android-workspace'),
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _buildToolsRow(controller, strings),
            if (controller.updateInfo != null) ...[
              const SizedBox(height: AceSpace.sm),
              _buildUpdatePromptCard(controller, strings),
            ],
            const SizedBox(height: AceSpace.sm),
            _buildPrimaryCard(controller, strings),
            if (showRecoveryCard) ...[
              const SizedBox(height: AceSpace.md),
              _buildRecoveryCard(controller, strings),
            ],
            if (!hideSetupCard) ...[
              const SizedBox(height: AceSpace.md),
              _buildSetupCard(controller, strings),
            ],
          ],
        );
      },
    );
  }

  Widget _buildToolsRow(AndroidController controller, AceStrings strings) {
    final updateAvailable = controller.updateInfo?.available ?? false;
    return Wrap(
      key: const ValueKey<String>('android-tools-row'),
      spacing: AceSpace.xs,
      runSpacing: AceSpace.xs,
      children: [
        OutlinedButton(
          key: const ValueKey<String>('android-check-updates-button'),
          onPressed: controller.updateChecking ? null : controller.checkForUpdates,
          child: Text(
            controller.updateChecking
                ? strings.checkingForUpdates
                : updateAvailable
                    ? strings.updateAvailable
                    : strings.checkForUpdates,
          ),
        ),
        OutlinedButton(
          key: const ValueKey<String>('android-remove-button'),
          onPressed: controller.choicesLocked
              ? null
              : () => _showRemoveConfirmationDialog(controller, strings),
          child: Text(strings.removeTranslation),
        ),
        OutlinedButton(
          key: const ValueKey<String>('android-free-space-button'),
          onPressed: controller.busy
              ? null
              : () => _showFreeSpaceConfirmationDialog(controller, strings),
          child: Text(strings.freeUpSpace),
        ),
        OutlinedButton(
          key: const ValueKey<String>('android-export-log-button'),
          onPressed: controller.exportBusy ? null : controller.exportDiagnosticLog,
          child: Text(strings.saveLogForHelp),
        ),
      ],
    );
  }

  Future<void> _showRemoveConfirmationDialog(
    AndroidController controller,
    AceStrings strings,
  ) async {
    final isRoot = controller.provider == ShellProviderKind.root;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) {
        return AlertDialog(
          backgroundColor: AceColors.cardSolid,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(AceRadius.card),
          ),
          title: Text(strings.removeTranslation, style: AceType.heading),
          content: Text(
            isRoot ? strings.removeConfirmationRoot : strings.removeConfirmation,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          actions: [
            OutlinedButton(
              key: const ValueKey<String>('remove-dialog-cancel'),
              onPressed: () => Navigator.of(dialogContext).pop(false),
              child: Text(strings.cancel),
            ),
            FilledButton(
              key: const ValueKey<String>('remove-dialog-confirm'),
              onPressed: () => Navigator.of(dialogContext).pop(true),
              child: Text(strings.removeTheTranslation),
            ),
          ],
        );
      },
    );
    if (confirmed == true && mounted) {
      await controller.startRemove();
    }
  }

  Future<void> _showFreeSpaceConfirmationDialog(
    AndroidController controller,
    AceStrings strings,
  ) async {
    final hasSavedApk = controller.reopenState?.recoveryMaterial.savedApk ?? false;
    var removeSavedApks = false;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) {
        return StatefulBuilder(
          builder: (context, setDialogState) {
            return AlertDialog(
              backgroundColor: AceColors.cardSolid,
              shape: RoundedRectangleBorder(
                borderRadius: BorderRadius.circular(AceRadius.card),
              ),
              title: Text(strings.freeUpSpaceQuestion, style: AceType.heading),
              content: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    strings.freeUpSpaceConfirmation,
                    style: AceType.body.copyWith(color: AceColors.textMuted),
                  ),
                  if (hasSavedApk) ...[
                    const SizedBox(height: AceSpace.sm),
                    CheckboxListTile(
                      key: const ValueKey<String>('free-space-remove-apks-checkbox'),
                      contentPadding: EdgeInsets.zero,
                      controlAffinity: ListTileControlAffinity.leading,
                      value: removeSavedApks,
                      onChanged: (value) {
                        setDialogState(() {
                          removeSavedApks = value ?? false;
                        });
                      },
                      title: Text(strings.savedApk, style: AceType.body),
                    ),
                  ],
                ],
              ),
              actions: [
                OutlinedButton(
                  key: const ValueKey<String>('free-space-dialog-cancel'),
                  onPressed: () => Navigator.of(dialogContext).pop(false),
                  child: Text(strings.cancel),
                ),
                FilledButton(
                  key: const ValueKey<String>('free-space-dialog-confirm'),
                  onPressed: () => Navigator.of(dialogContext).pop(true),
                  child: Text(strings.freeSpace),
                ),
              ],
            );
          },
        );
      },
    );
    if (confirmed == true && mounted) {
      await controller.launchFreeSpace(removeSavedApks: removeSavedApks);
    }
  }

  Widget _buildUpdatePromptCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final info = controller.updateInfo!;
    return _AceCard(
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
        return _buildCompletedCard(controller, strings);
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
    final isRoot = controller.provider == ShellProviderKind.root;
    final heading =
        isRemove ? strings.translationRemoved : strings.translationAdded;
    final detail = isRemove
        ? (isRoot ? strings.removalVerifiedRoot : strings.removalVerified)
        : (isRoot ? strings.completedNoCountsRoot : strings.completedNoCounts);
    final note = isRemove ? strings.removedLoginNote : strings.addedLoginNote;
    final gameReady = record?.launchAllowed ?? true;

    return _AceCard(
      key: const ValueKey<String>('android-result-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03Done,
            background: AceColors.successSurface,
            foreground: AceColors.success,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(heading, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            detail,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.sm),
          Container(
            padding: const EdgeInsets.all(AceSpace.sm),
            decoration: BoxDecoration(
              color: AceColors.warningSurface,
              borderRadius: BorderRadius.circular(AceRadius.field),
            ),
            child: Text(
              note,
              style: AceType.body.copyWith(color: AceColors.ink),
            ),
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

  Widget _buildStopCard(AndroidController controller, AceStrings strings) {
    final step = controller.reopenState?.decisionStep;
    final isManual = step == AndroidRouteStep.manual;
    final heading = isManual
        ? strings.recoveryNeedsAttention
        : strings.finishYourGameSafely;
    final detail = isManual
        ? strings.keepTheGameClosedSaveALogForHelp
        : strings.weWillCheckUnfinishedWorkAnd;

    return _AceCard(
      key: const ValueKey<String>('android-stop-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03NeedsAttention,
            background: AceColors.errorSurface,
            foreground: AceColors.error,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(heading, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(detail, style: AceType.body.copyWith(color: AceColors.ink)),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.sm),
            _InlineNotice(text: controller.lastError!, isError: true),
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
          OutlinedButton(
            key: const ValueKey<String>('android-stop-card-stop-button'),
            onPressed: controller.stopping ? null : controller.requestStop,
            child: Text(strings.stopSafely),
          ),
          const SizedBox(height: AceSpace.xs),
          OutlinedButton(
            key: const ValueKey<String>('android-stop-card-export-button'),
            onPressed:
                controller.exportBusy ? null : controller.exportDiagnosticLog,
            child: Text(strings.saveLogForHelp),
          ),
        ],
      ),
    );
  }

  Widget _buildStorageWaitCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    return _AceCard(
      key: const ValueKey<String>('android-storage-wait-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03NeedsAttention,
            background: AceColors.errorSurface,
            foreground: AceColors.error,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.freeUpSpace, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.thePhoneDidNotReportHowMuchMore,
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
          OutlinedButton(
            key: const ValueKey<String>('android-storage-stop-button'),
            onPressed: controller.stopping ? null : controller.requestStop,
            child: Text(strings.stopSafely),
          ),
        ],
      ),
    );
  }

  Widget _buildRedownloadConsentCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final plan = controller.savedRun?.redownload;
    final scopeText = plan == null
        ? null
        : strings.redownloadReviewScope(
            files: '${plan.files}',
            packages: plan.packages.join(', '),
            size: _formatBytes(plan.bytes),
          );
    return _AceCard(
      key: const ValueKey<String>('android-redownload-consent-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03NeedsAttention,
            background: AceColors.errorSurface,
            foreground: AceColors.error,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.redownloadReviewTitle, style: AceType.heading),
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
          OutlinedButton(
            key: const ValueKey<String>('android-redownload-decline-button'),
            onPressed: controller.busy ? null : controller.declineRedownload,
            child: Text(strings.notNow),
          ),
        ],
      ),
    );
  }

  Widget _buildSourceDownloadsWaitCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    return _AceCard(
      key: const ValueKey<String>('android-source-downloads-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03NeedsAttention,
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
            _InlineNotice(text: controller.lastError!, isError: true),
          ],
          const SizedBox(height: AceSpace.md),
          OutlinedButton(
            key: const ValueKey<String>('android-source-downloads-open-game-button'),
            onPressed: controller.busy ? null : controller.openGame,
            child: Text(strings.openGame),
          ),
          const SizedBox(height: AceSpace.xs),
          FilledButton(
            key: const ValueKey<String>('android-source-downloads-confirm-button'),
            onPressed:
                controller.busy ? null : controller.confirmSourceDownloads,
            child: Text(strings.downloadsFinished),
          ),
          const SizedBox(height: AceSpace.xs),
          OutlinedButton(
            key: const ValueKey<String>('android-source-downloads-stop-button'),
            onPressed: controller.stopping ? null : controller.requestStop,
            child: Text(strings.stopSafely),
          ),
        ],
      ),
    );
  }

  static String _formatBytes(int bytes) {
    if (bytes <= 0) {
      return '0 B';
    }
    const mb = 1024 * 1024;
    if (bytes >= mb) {
      return '${(bytes / mb).toStringAsFixed(1)} MB';
    }
    if (bytes >= 1024) {
      return '${(bytes / 1024).toStringAsFixed(1)} KB';
    }
    return '$bytes B';
  }

  Widget _buildRedownloadWaitCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    return _AceCard(
      key: const ValueKey<String>('android-redownload-wait-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03NeedsAttention,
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
          OutlinedButton(
            key: const ValueKey<String>('android-redownload-not-yet-button'),
            onPressed: controller.busy ? null : controller.refreshState,
            child: Text(strings.notYet),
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
    return _AceCard(
      key: const ValueKey<String>('android-emergency-restore-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03NeedsAttention,
            background: AceColors.errorSurface,
            foreground: AceColors.error,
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
            _InlineNotice(text: controller.lastError!, isError: true),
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
            onPressed:
                controller.busy ? null : controller.verifyRestoredGameApp,
            child: Text(strings.checkRestoredGameApp),
          ),
          const SizedBox(height: AceSpace.xs),
          OutlinedButton(
            key: const ValueKey<String>('android-emergency-export-button'),
            onPressed:
                controller.exportBusy ? null : controller.exportDiagnosticLog,
            child: Text(strings.saveLogForHelp),
          ),
        ],
      ),
    );
  }

  Widget _buildRecoveryCard(AndroidController controller, AceStrings strings) {
    final material = controller.reopenState?.recoveryMaterial ??
        const AndroidRecoveryMaterial();
    final recoveryId = controller.recoveryApkId ?? '';
    return _AceCard(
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
                onPressed:
                    controller.busy ? null : controller.verifyRestoredGameApp,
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
    return _AceCard(
      key: const ValueKey<String>('android-status-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03Working,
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
          const LinearProgressIndicator(
            minHeight: 8,
            backgroundColor: AceColors.surfaceSubtle,
            color: AceColors.panelBottom,
          ),
          if (liveMessages.isNotEmpty) ...[
            const SizedBox(height: AceSpace.md),
            Text(strings.patchingActivity, style: AceType.label),
            const SizedBox(height: AceSpace.xs),
            Container(
              padding: const EdgeInsets.all(AceSpace.sm),
              decoration: BoxDecoration(
                color: AceColors.surface,
                borderRadius: BorderRadius.circular(AceRadius.field),
                border: Border.all(color: AceColors.cardEdge),
              ),
              child: Text(
                liveMessages.join('\n'),
                style: AceType.log.copyWith(color: AceColors.ink),
              ),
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
    final canConfirm = _setupDataLossAccepted &&
        _setupScanLoginAccepted &&
        !controller.busy &&
        preparationId.isNotEmpty &&
        runId.isNotEmpty;

    return _AceCard(
      key: const ValueKey<String>('android-first-setup-card'),
      background: AceColors.warningSurface,
      borderColor: AceColors.warning,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03NeedsAttention,
            background: AceColors.errorSurface,
            foreground: AceColors.error,
          ),
          const SizedBox(height: AceSpace.sm),
          Text(strings.firstSetupDeletesLocalGameData, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.firstSetupConsent,
            style: AceType.body.copyWith(color: AceColors.ink),
          ),
          const SizedBox(height: AceSpace.sm),
          CheckboxListTile(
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
          CheckboxListTile(
            key: const ValueKey<String>('setup-scan-login-checkbox'),
            contentPadding: EdgeInsets.zero,
            controlAffinity: ListTileControlAffinity.leading,
            value: _setupScanLoginAccepted,
            onChanged: (value) {
              setState(() {
                _setupScanLoginAccepted = value ?? false;
              });
            },
            title: Text(
              strings.iWillUseScanToLogin,
              style: AceType.body,
            ),
          ),
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.xs),
            _InlineNotice(
              text: controller.lastError!,
              isError: true,
            ),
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
          OutlinedButton(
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
        controller.lastStep?.setupId ?? controller.reopenState?.decisionId ?? '';
    final canConfirm =
        _setupUpdatesFinished && !controller.busy && setupId.isNotEmpty;

    return _AceCard(
      key: const ValueKey<String>('android-setup-update-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: strings.s03NeedsAttention,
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
          CheckboxListTile(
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
          if (controller.lastError != null) ...[
            const SizedBox(height: AceSpace.xs),
            _InlineNotice(
              text: controller.lastError!,
              isError: true,
            ),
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
          OutlinedButton(
            key: const ValueKey<String>('setup-update-cancel-button'),
            onPressed: controller.busy ? null : controller.requestStop,
            child: Text(strings.cancel),
          ),
        ],
      ),
    );
  }

  Widget _buildReadyOrProviderCard(
    AndroidController controller,
    AceStrings strings,
  ) {
    final readiness = _resolveProviderReadiness(controller, strings);

    return _AceCard(
      key: const ValueKey<String>('android-status-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _StagePill(
            label: readiness.needsAccess
                ? strings.s03NeedsAccess
                : strings.s03ReadyToPlay,
            background: readiness.needsAccess
                ? AceColors.warningSurface
                : AceColors.successSurface,
            foreground:
                readiness.needsAccess ? AceColors.warning : AceColors.success,
          ),
          const SizedBox(height: AceSpace.sm),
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
            _InlineNotice(text: controller.lastError!, isError: true),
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

  _ProviderReadiness _resolveProviderReadiness(
    AndroidController controller,
    AceStrings strings,
  ) {
    final env = controller.environment;
    switch (controller.provider) {
      case ShellProviderKind.shizuku:
        if (env == null || !env.shizukuInstalled) {
          return _ProviderReadiness(
            needsAccess: true,
            heading: strings.installShizuku,
            detail: strings.shizukuIsRequiredInstallItFrom,
            primaryLabel: strings.getShizuku,
            onPrimaryPressed: controller.openShizuku,
          );
        }
        if (!env.shizukuAlive) {
          return _ProviderReadiness(
            needsAccess: true,
            heading: strings.startShizuku,
            detail: strings.shizukuMustBeRunningStartItThen,
            primaryLabel: strings.openShizuku,
            onPrimaryPressed: controller.openShizuku,
          );
        }
        if (!env.shizukuPermission) {
          return _ProviderReadiness(
            needsAccess: true,
            heading: strings.authorizeShizuku,
            detail: strings.openShizukuStartItAndAllowHokAce,
            primaryLabel: strings.authorizeShizuku,
            onPrimaryPressed: controller.requestShizukuPermission,
          );
        }
        return _ProviderReadiness(
          needsAccess: false,
          heading: strings.readyWhenYouAre,
          detail: strings.letsGetStarted,
          primaryLabel: strings.startPatching,
          onPrimaryPressed: controller.startTranslate,
        );

      case ShellProviderKind.wireless:
        if (env != null && env.sdkInt > 0 && env.sdkInt < 30) {
          return _ProviderReadiness(
            needsAccess: true,
            heading: strings.providerWireless,
            detail: strings.wirelessRequiresAndroid11,
            primaryLabel: strings.startPatching,
            onPrimaryPressed: null,
          );
        }
        if (env == null || !env.wifiConnected) {
          return _ProviderReadiness(
            needsAccess: true,
            heading: strings.connectToWifi,
            detail: strings.wirelessNoWifi,
            primaryLabel: strings.openWirelessDebuggingButton,
            onPrimaryPressed: controller.openWirelessSettings,
          );
        }
        if (!env.wirelessPaired) {
          return _ProviderReadiness(
            needsAccess: true,
            heading: strings.pairWirelessDebugging,
            detail: strings.pairWirelessInstruction,
            primaryLabel: strings.openWirelessDebuggingButton,
            onPrimaryPressed: controller.openWirelessSettings,
          );
        }
        if (!env.wirelessSwitchedOn) {
          return _ProviderReadiness(
            needsAccess: true,
            heading: strings.turnOnWirelessDebugging,
            detail: strings.wirelessOffIdle,
            primaryLabel: strings.openWirelessDebuggingButton,
            onPrimaryPressed: controller.openWirelessSettings,
          );
        }
        return _ProviderReadiness(
          needsAccess: false,
          heading: strings.readyWhenYouAre,
          detail: strings.letsGetStarted,
          primaryLabel: strings.startPatching,
          onPrimaryPressed: controller.startTranslate,
        );

      case ShellProviderKind.root:
        return _ProviderReadiness(
          needsAccess: false,
          heading: strings.readyWhenYouAre,
          detail: strings.letsGetStarted,
          primaryLabel: strings.startPatching,
          onPrimaryPressed: controller.startTranslate,
        );
    }
  }

  Widget _buildSetupCard(AndroidController controller, AceStrings strings) {
    final locked = controller.choicesLocked;
    final env = controller.environment;
    final showWirelessPairing =
        controller.provider == ShellProviderKind.wireless &&
            (env == null || env.sdkInt == 0 || env.sdkInt >= 30);

    return _AceCard(
      key: const ValueKey<String>('android-setup-card'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(strings.translationLanguage, style: AceType.heading),
          const SizedBox(height: AceSpace.xxs),
          Text(
            locked ? strings.choicesLocked : strings.languageNoteClearFirst,
            key: const ValueKey<String>('android-language-note'),
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.sm),
          for (final entry in _languageLabels.entries) ...[
            _ChoiceTile(
              key: ValueKey<String>('android-language-${entry.key.code}'),
              title: entry.value,
              selected: widget.locale == entry.key,
              enabled: !locked,
              onTap: () => widget.onLocaleChanged(entry.key),
            ),
            const SizedBox(height: AceSpace.xs),
          ],
          const Divider(color: AceColors.cardEdge, height: AceSpace.lg),
          Text(strings.connectionMethod, style: AceType.heading),
          const SizedBox(height: AceSpace.sm),
          for (final provider in controller.availableProviders) ...[
            _ChoiceTile(
              key: ValueKey<String>('android-provider-${provider.key}'),
              title: _providerLabel(provider, strings),
              subtitle: _providerDescription(provider, strings),
              selected: controller.provider == provider,
              enabled: !locked,
              onTap: () => controller.selectProvider(provider),
            ),
            const SizedBox(height: AceSpace.xs),
          ],
          if (showWirelessPairing) ...[
            const SizedBox(height: AceSpace.xs),
            _buildWirelessPairingPanel(controller, strings),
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
            Container(
              key: const ValueKey<String>('android-provider-guide'),
              padding: const EdgeInsets.all(AceSpace.sm),
              decoration: BoxDecoration(
                color: AceColors.surface,
                borderRadius: BorderRadius.circular(AceRadius.field),
                border: Border.all(color: AceColors.cardEdge),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (final line in _guideLines(controller, strings))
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

  Widget _buildWirelessPairingPanel(
    AndroidController controller,
    AceStrings strings,
  ) {
    final paired = controller.environment?.wirelessPaired ?? false;

    return Container(
      key: const ValueKey<String>('wireless-pairing-panel'),
      padding: const EdgeInsets.all(AceSpace.sm),
      decoration: BoxDecoration(
        color: AceColors.surface,
        borderRadius: BorderRadius.circular(AceRadius.field),
        border: Border.all(color: AceColors.cardEdge),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(strings.pairWirelessDebugging, style: AceType.label),
          const SizedBox(height: AceSpace.xs),
          Text(
            paired ? strings.pairingDoneText : strings.pairWirelessInstruction,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.sm),
          TextField(
            key: const ValueKey<String>('wireless-pairing-code-field'),
            controller: _pairingCodeController,
            enabled: !controller.pairingBusy && !controller.busy,
            keyboardType: TextInputType.number,
            maxLength: 6,
            inputFormatters: [FilteringTextInputFormatter.digitsOnly],
            decoration: InputDecoration(
              labelText: strings.pairingCode,
              hintText: '123456',
              counterText: '',
              filled: true,
              fillColor: AceColors.card,
              border: OutlineInputBorder(
                borderRadius: BorderRadius.circular(AceRadius.field),
              ),
            ),
          ),
          if (controller.pairingStatus != null) ...[
            const SizedBox(height: AceSpace.xs),
            _InlineNotice(
              text: controller.pairingStatus!,
              isError: false,
            ),
          ],
          if (controller.pairingError != null) ...[
            const SizedBox(height: AceSpace.xs),
            _InlineNotice(
              text: controller.pairingError!,
              isError: true,
            ),
          ],
          const SizedBox(height: AceSpace.sm),
          Wrap(
            spacing: AceSpace.xs,
            runSpacing: AceSpace.xs,
            children: [
              FilledButton(
                key: const ValueKey<String>('wireless-pair-submit-button'),
                onPressed: controller.pairingBusy || controller.busy
                    ? null
                    : () => controller.pairWireless(
                          _pairingCodeController.text,
                        ),
                child: Text(
                  controller.pairingBusy
                      ? strings.pairingInProgress
                      : strings.pair,
                ),
              ),
              OutlinedButton(
                key: const ValueKey<String>('wireless-ask-code-button'),
                onPressed: controller.pairingBusy || controller.busy
                    ? null
                    : controller.askForPairingCode,
                child: Text(strings.enterPairingCode),
              ),
              OutlinedButton(
                key: const ValueKey<String>('wireless-open-settings-button'),
                onPressed: controller.busy
                    ? null
                    : controller.openWirelessSettings,
                child: Text(strings.openWirelessDebuggingButton),
              ),
              if (paired)
                OutlinedButton(
                  key: const ValueKey<String>('wireless-forget-pairing-button'),
                  onPressed: controller.pairingBusy || controller.busy
                      ? null
                      : controller.forgetWirelessPairing,
                  child: Text(strings.forgetWirelessPairing),
                ),
            ],
          ),
        ],
      ),
    );
  }

  String _providerLabel(ShellProviderKind provider, AceStrings strings) {
    switch (provider) {
      case ShellProviderKind.wireless:
        return strings.providerWireless;
      case ShellProviderKind.shizuku:
        return strings.providerShizuku;
      case ShellProviderKind.root:
        return strings.providerRoot;
    }
  }

  String _providerDescription(ShellProviderKind provider, AceStrings strings) {
    switch (provider) {
      case ShellProviderKind.wireless:
        return strings.connectionWirelessDescription;
      case ShellProviderKind.shizuku:
        return strings.connectionShizukuDescription;
      case ShellProviderKind.root:
        return strings.connectionRootDescription;
    }
  }

  List<String> _guideLines(AndroidController controller, AceStrings strings) {
    final sdkInt = controller.environment?.sdkInt ?? 30;
    switch (controller.provider) {
      case ShellProviderKind.wireless:
        if (sdkInt > 0 && sdkInt < 30) {
          return <String>[strings.wirelessRequiresAndroid11];
        }
        return <String>[
          strings.wirelessGuideWifi,
          strings.wirelessGuideDeveloper,
          strings.wirelessGuideSwitch,
          strings.wirelessGuidePair,
          strings.wirelessGuideStart,
        ];
      case ShellProviderKind.root:
        return <String>[
          strings.rootGuideRoot,
          strings.rootGuideAllow,
          strings.rootGuideStart,
          strings.rootGuideHiding,
        ];
      case ShellProviderKind.shizuku:
        return <String>[
          strings.shizukuGuideInstall,
          if (sdkInt >= 30)
            strings.shizukuGuideStart
          else
            strings.shizukuGuideStartAndroid10,
          strings.shizukuGuideAllow,
        ];
    }
  }
}

class _ProviderReadiness {
  const _ProviderReadiness({
    required this.needsAccess,
    required this.heading,
    required this.detail,
    required this.primaryLabel,
    required this.onPrimaryPressed,
  });

  final bool needsAccess;
  final String heading;
  final String detail;
  final String primaryLabel;
  final VoidCallback? onPrimaryPressed;
}

class _AceCard extends StatelessWidget {
  const _AceCard({
    super.key,
    required this.child,
    this.background = AceColors.card,
    this.borderColor = AceColors.cardEdge,
  });

  final Widget child;
  final Color background;
  final Color borderColor;

  @override
  Widget build(BuildContext context) {
    return Material(
      color: background,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AceRadius.card),
        side: BorderSide(color: borderColor),
      ),
      clipBehavior: Clip.antiAlias,
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: child,
      ),
    );
  }
}

class _StagePill extends StatelessWidget {
  const _StagePill({
    required this.label,
    required this.background,
    required this.foreground,
  });

  final String label;
  final Color background;
  final Color foreground;

  @override
  Widget build(BuildContext context) {
    return Align(
      alignment: Alignment.centerLeft,
      child: Container(
        padding: const EdgeInsets.symmetric(
          horizontal: AceSpace.sm,
          vertical: AceSpace.xxs,
        ),
        decoration: BoxDecoration(
          color: background,
          borderRadius: BorderRadius.circular(AceRadius.field),
        ),
        child: Text(
          label,
          style: AceType.label.copyWith(color: foreground),
        ),
      ),
    );
  }
}

class _ChoiceTile extends StatelessWidget {
  const _ChoiceTile({
    super.key,
    required this.title,
    this.subtitle,
    required this.selected,
    required this.enabled,
    required this.onTap,
  });

  final String title;
  final String? subtitle;
  final bool selected;
  final bool enabled;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final fill = !enabled
        ? AceColors.disabledFill
        : selected
            ? AceColors.confirmRight
            : AceColors.surface;
    final foreground = enabled ? AceColors.ink : AceColors.disabledText;
    final border = selected && enabled ? AceColors.ink : AceColors.cardEdge;

    return Semantics(
      button: true,
      selected: selected,
      enabled: enabled,
      child: InkWell(
        onTap: enabled ? onTap : null,
        borderRadius: BorderRadius.circular(AceRadius.field),
        child: Container(
          padding: const EdgeInsets.symmetric(
            horizontal: AceSpace.sm,
            vertical: AceSpace.sm,
          ),
          decoration: BoxDecoration(
            color: fill,
            borderRadius: BorderRadius.circular(AceRadius.field),
            border: Border.all(color: border),
          ),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(
                selected
                    ? Icons.radio_button_checked
                    : Icons.radio_button_unchecked,
                size: 20,
                color: foreground,
              ),
              const SizedBox(width: AceSpace.sm),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      title,
                      style: AceType.button.copyWith(color: foreground),
                    ),
                    if (subtitle != null && subtitle!.isNotEmpty) ...[
                      const SizedBox(height: AceSpace.xxs),
                      Text(
                        subtitle!,
                        style: AceType.body.copyWith(
                          color: enabled
                              ? AceColors.textMuted
                              : AceColors.disabledText,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _InlineNotice extends StatelessWidget {
  const _InlineNotice({
    required this.text,
    required this.isError,
  });

  final String text;
  final bool isError;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(AceSpace.sm),
      decoration: BoxDecoration(
        color: isError ? AceColors.errorSurface : AceColors.successSurface,
        borderRadius: BorderRadius.circular(AceRadius.field),
        border: Border.all(
          color: isError ? AceColors.error : AceColors.success,
        ),
      ),
      child: Text(
        text,
        style: AceType.body.copyWith(
          color: isError ? AceColors.error : AceColors.success,
        ),
      ),
    );
  }
}
