import 'dart:async';

import 'package:flutter/material.dart';

import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import '../update/desktop_update_controller.dart';
import 'shared/ace_widgets.dart';

enum _DesktopOverflowAction {
  checkUpdates,
  sendLog,
  reportDiscord,
  githubSource,
}

/// Masthead kebab overflow menu for Windows desktop update & support actions.
class DesktopOverflowMenuButton extends StatelessWidget {
  const DesktopOverflowMenuButton({
    super.key,
    required this.controller,
    required this.strings,
    this.onSendLog,
  });

  final DesktopUpdateController controller;
  final AceStrings strings;
  final VoidCallback? onSendLog;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: controller,
      builder: (context, _) {
        final updateAvailable = controller.updateAvailable;
        final tooltip = updateAvailable
            ? strings.overflowMenuUpdateAvailable
            : strings.overflowMenu;
        return AceFocusRing(
          color: AceColors.accentGold,
          borderRadius: BorderRadius.circular(AceRadius.button),
          child: PopupMenuButton<_DesktopOverflowAction>(
            key: const ValueKey<String>('desktop-overflow-menu-button'),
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
                case _DesktopOverflowAction.checkUpdates:
                  unawaited(controller.checkForUpdates());
                case _DesktopOverflowAction.sendLog:
                  onSendLog?.call();
                case _DesktopOverflowAction.reportDiscord:
                  unawaited(controller.openDiscordSupport());
                case _DesktopOverflowAction.githubSource:
                  unawaited(controller.openGitHubSource());
              }
            },
            itemBuilder: (menuContext) {
              final isChecking = controller.checking;
              final isUpdateAvailable = controller.updateAvailable;
              final updateLabel = isChecking
                  ? strings.checkingForUpdates
                  : isUpdateAvailable
                  ? strings.updateAvailable
                  : strings.checkForUpdates;
              return <PopupMenuEntry<_DesktopOverflowAction>>[
                PopupMenuItem<_DesktopOverflowAction>(
                  key: const ValueKey<String>('desktop-check-updates-button'),
                  value: _DesktopOverflowAction.checkUpdates,
                  enabled: !controller.installing && !isChecking,
                  child: Text(
                    updateLabel,
                    style: isUpdateAvailable && !isChecking
                        ? const TextStyle(color: AceColors.warning)
                        : null,
                  ),
                ),
                if (onSendLog != null)
                  PopupMenuItem<_DesktopOverflowAction>(
                    key: const ValueKey<String>('desktop-log-button'),
                    value: _DesktopOverflowAction.sendLog,
                    child: Text(strings.sendLog),
                  ),
                PopupMenuItem<_DesktopOverflowAction>(
                  key: const ValueKey<String>('desktop-report-discord-button'),
                  value: _DesktopOverflowAction.reportDiscord,
                  child: Text(strings.reportToDiscord),
                ),
                PopupMenuItem<_DesktopOverflowAction>(
                  key: const ValueKey<String>('desktop-github-source-button'),
                  value: _DesktopOverflowAction.githubSource,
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
                              'desktop-overflow-menu-badge',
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

/// Update status card and link-failure notice banner shown below the desktop
/// masthead for both Windows PC and Android USB targets.
class DesktopUpdateSection extends StatelessWidget {
  const DesktopUpdateSection({
    super.key,
    required this.controller,
    required this.strings,
    required this.workBusy,
  });

  final DesktopUpdateController controller;
  final AceStrings strings;
  final bool workBusy;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: controller,
      builder: (context, _) {
        if (!controller.hasLinkError && !controller.hasVisibleCard) {
          return const SizedBox.shrink();
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (controller.hasLinkError) ...[
              const SizedBox(height: AceSpace.md),
              AceNoticeBanner(
                key: const ValueKey<String>('desktop-link-error-banner'),
                tone: AceTone.error,
                width: double.infinity,
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        controller.linkError!,
                        style: AceType.body.copyWith(color: AceColors.error),
                      ),
                    ),
                    IconButton(
                      key: const ValueKey<String>('desktop-link-error-dismiss'),
                      tooltip: strings.close,
                      onPressed: controller.clearLinkError,
                      icon: const Icon(
                        Icons.close,
                        size: 18,
                        color: AceColors.error,
                      ),
                    ),
                  ],
                ),
              ),
            ],
            if (controller.hasVisibleCard) ...[
              const SizedBox(height: AceSpace.md),
              _buildUpdateCard(),
            ],
          ],
        );
      },
    );
  }

  Widget _buildUpdateCard() {
    final info = controller.updateInfo;
    final isChecking = controller.checking;
    final isInstalling = controller.installing;
    final isError = !isChecking && !isInstalling && (info?.isError ?? false);
    final isAvailable =
        !isChecking && !isInstalling && (info?.available ?? false);

    return AceSurfaceCard(
      key: const ValueKey<String>('desktop-update-card'),
      background: isError
          ? AceColors.errorSurface
          : isAvailable
          ? AceColors.warningSurface
          : AceColors.card,
      borderColor: isError
          ? AceColors.error
          : isAvailable
          ? AceColors.warning
          : AceColors.cardEdge,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AceHeading(strings.patcherUpdates),
          const SizedBox(height: AceSpace.xs),
          if (isChecking)
            Row(
              children: [
                const SizedBox(
                  width: 16,
                  height: 16,
                  child: CircularProgressIndicator(strokeWidth: 2),
                ),
                const SizedBox(width: AceSpace.xs),
                Expanded(
                  child: Text(
                    strings.checkingForUpdates,
                    style: AceType.body,
                  ),
                ),
              ],
            )
          else if (isInstalling) ...[
            Text(
              controller.progressMessage ?? strings.downloadingUpdate,
              style: AceType.body,
            ),
            const SizedBox(height: AceSpace.xs),
            AceProgressBar(value: controller.downloadProgress),
          ] else if (info != null) ...[
            Text(
              !info.isError &&
                      info.latestVersion != null &&
                      info.latestVersion!.isNotEmpty
                  ? '${strings.availableVersion}: ${info.latestVersion}'
                  : info.message(strings),
              style: AceType.body.copyWith(
                color: info.isError ? AceColors.error : AceColors.ink,
              ),
            ),
            if (info.isError &&
                info.available &&
                info.latestVersion != null &&
                info.latestVersion!.isNotEmpty) ...[
              const SizedBox(height: AceSpace.xxs),
              Text(
                '${strings.availableVersion}: ${info.latestVersion}',
                style: AceType.body.copyWith(color: AceColors.textMuted),
              ),
            ],
            if (info.available) ...[
              const SizedBox(height: AceSpace.xs),
              Text(strings.whatsNew, style: AceType.label),
              const SizedBox(height: AceSpace.xxs),
              Text(
                info.changelog.isNotEmpty
                    ? info.changelog
                    : strings.releaseHasNoChangelog,
                style: AceType.body.copyWith(color: AceColors.textMuted),
              ),
              if (workBusy) ...[
                const SizedBox(height: AceSpace.xs),
                Text(
                  strings.finishPatchingOrRecoveryBefore,
                  style: AceType.body.copyWith(color: AceColors.warning),
                ),
              ],
            ],
            const SizedBox(height: AceSpace.sm),
            Wrap(
              spacing: AceSpace.xs,
              runSpacing: AceSpace.xs,
              children: [
                if (info.available)
                  OutlinedButton(
                    key: const ValueKey<String>(
                      'desktop-download-update-button',
                    ),
                    onPressed: workBusy
                        ? null
                        : controller.downloadAndInstallUpdate,
                    child: Text(strings.downloadUpdate),
                  ),
                OutlinedButton(
                  key: const ValueKey<String>('desktop-dismiss-update-button'),
                  onPressed: controller.clearUpdateInfo,
                  child: Text(strings.close),
                ),
              ],
            ),
          ],
        ],
      ),
    );
  }
}
