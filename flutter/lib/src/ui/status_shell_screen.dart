import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../android/android_controller.dart';
import '../bridge/bridge_client.dart';
import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import '../pc/pc_controller.dart';
import '../settings/app_settings.dart';
import '../update/desktop_update_controller.dart';
import '../usb/usb_controller.dart';
import 'android_workspace.dart';
import 'desktop_update_widgets.dart';
import 'pc_workspace.dart';
import 'shared/ace_widgets.dart';
import 'usb_workspace.dart';

class StatusShellScreen extends StatefulWidget {
  const StatusShellScreen({
    super.key,
    required this.bridge,
    required this.strings,
    required this.locale,
    required this.onLocaleChanged,
    this.target = AppTarget.phone,
    this.onTargetChanged,
    this.pcController,
    this.usbController,
    this.androidController,
    this.desktopUpdateController,
    this.sendDesktopLog,
  });

  final BridgeClient bridge;
  final AceStrings strings;
  final AceLocale locale;
  final ValueChanged<AceLocale> onLocaleChanged;
  final AppTarget target;
  final ValueChanged<AppTarget>? onTargetChanged;
  final PcController? pcController;
  final UsbController? usbController;
  final AndroidController? androidController;
  final DesktopUpdateController? desktopUpdateController;

  /// Sends the Windows log; null on Android and in a build that does not know the log relay.
  final Future<String?> Function()? sendDesktopLog;

  @override
  State<StatusShellScreen> createState() => _StatusShellScreenState();
}

class _StatusShellScreenState extends State<StatusShellScreen> {
  late Future<BridgeStatus> _statusFuture = widget.bridge.loadStatus();

  void _refresh() {
    setState(() {
      _statusFuture = widget.bridge.loadStatus();
    });
  }

  @override
  Widget build(BuildContext context) {
    final isAndroid = defaultTargetPlatform == TargetPlatform.android;
    final showTargetSwitch =
        !isAndroid &&
        widget.onTargetChanged != null &&
        widget.pcController != null;
    final showDesktopWorkspace =
        showTargetSwitch &&
        (widget.target == AppTarget.pc || widget.usbController != null);
    return Scaffold(
      body: AceShellBackdrop(
        child: SafeArea(
          child: showDesktopWorkspace
              ? SingleChildScrollView(
                  padding: const EdgeInsets.all(AceSpace.md),
                  child: Center(
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 1200),
                      child: ListenableBuilder(
                        listenable: Listenable.merge([
                          widget.pcController!,
                          if (widget.usbController != null)
                            widget.usbController!,
                          if (widget.desktopUpdateController != null)
                            widget.desktopUpdateController!,
                        ]),
                        builder: (context, _) {
                          final usb = widget.usbController;
                          final workBusy =
                              widget.pcController!.busy ||
                              (usb?.busy ?? false) ||
                              (usb?.pendingWork ?? false) ||
                              (usb?.driverBusy ?? false);
                          final targetLocked =
                              workBusy ||
                              (widget.desktopUpdateController?.installing ??
                                  false);
                          final showTargetLockedNote =
                              (usb?.pendingWork ?? false) &&
                              !(usb?.busy ?? false);
                          final send = widget.sendDesktopLog;
                          final onSendLog = send == null
                              ? null
                              : () => unawaited(
                                  showAceSendLogDialog(
                                    context,
                                    strings: widget.strings,
                                    detail: widget.strings.sendLogDetailPc,
                                    send: send,
                                  ),
                                );
                          return Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              AceMasthead(
                                strings: widget.strings,
                                coreVersion: widget
                                    .pcController!
                                    .environment
                                    .appVersion,
                                showTargetSwitch: true,
                                target: widget.target,
                                targetLocked: targetLocked,
                                showTargetLockedNote: showTargetLockedNote,
                                onTargetChanged: widget.onTargetChanged,
                                trailingAction:
                                    widget.desktopUpdateController != null
                                    ? DesktopOverflowMenuButton(
                                        controller:
                                            widget.desktopUpdateController!,
                                        strings: widget.strings,
                                        onSendLog: onSendLog,
                                      )
                                    : null,
                              ),
                              if (widget.desktopUpdateController != null)
                                DesktopUpdateSection(
                                  controller: widget.desktopUpdateController!,
                                  strings: widget.strings,
                                  workBusy: workBusy,
                                ),
                              const SizedBox(height: AceSpace.md),
                              if (widget.target == AppTarget.pc)
                                PcWorkspace(
                                  controller: widget.pcController!,
                                  onSendLog: onSendLog,
                                  strings: widget.strings,
                                  locale: widget.locale,
                                  onLocaleChanged: widget.onLocaleChanged,
                                )
                              else
                                UsbWorkspace(
                                  controller: usb!,
                                  onSendLog: onSendLog,
                                  strings: widget.strings,
                                  locale: widget.locale,
                                  onLocaleChanged: widget.onLocaleChanged,
                                ),
                            ],
                          );
                        },
                      ),
                    ),
                  ),
                )
              : isAndroid && widget.androidController != null
              ? ListenableBuilder(
                  listenable: widget.androidController!,
                  builder: (context, _) {
                    if (widget.androidController!.rustReady) {
                      return SingleChildScrollView(
                        padding: const EdgeInsets.all(AceSpace.md),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            AceMasthead(
                              strings: widget.strings,
                              coreVersion:
                                  widget
                                      .androidController!
                                      .appVersion
                                      .isNotEmpty
                                  ? widget.androidController!.appVersion
                                  : (widget
                                            .pcController
                                            ?.environment
                                            .appVersion ??
                                        '...'),
                              showTargetSwitch: false,
                              target: widget.target,
                              targetLocked: false,
                              trailingAction: AndroidOverflowMenuButton(
                                controller: widget.androidController!,
                                strings: widget.strings,
                              ),
                            ),
                            const SizedBox(height: AceSpace.md),
                            AndroidWorkspace(
                              controller: widget.androidController!,
                              strings: widget.strings,
                              locale: widget.locale,
                              onLocaleChanged: widget.onLocaleChanged,
                            ),
                          ],
                        ),
                      );
                    }
                    return _buildFallbackShell(showTargetSwitch);
                  },
                )
              : _buildFallbackShell(showTargetSwitch),
        ),
      ),
    );
  }

  Widget _buildFallbackShell(bool showTargetSwitch) {
    return FutureBuilder<BridgeStatus>(
      future: _statusFuture,
      builder: (context, snapshot) {
        final status = snapshot.data;
        final loading = snapshot.connectionState == ConnectionState.waiting;
        final statusCard = _StatusCard(
          strings: widget.strings,
          status: status,
          loading: loading,
          onRefresh: _refresh,
        );
        final languageCard = _LanguageCard(
          strings: widget.strings,
          locale: widget.locale,
          onLocaleChanged: widget.onLocaleChanged,
        );

        return SingleChildScrollView(
          padding: const EdgeInsets.all(AceSpace.md),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              AceMasthead(
                strings: widget.strings,
                coreVersion: status?.coreVersion ?? '...',
                showTargetSwitch: showTargetSwitch,
                target: widget.target,
                targetLocked: widget.pcController?.busy ?? false,
                onTargetChanged: widget.onTargetChanged,
              ),
              const SizedBox(height: AceSpace.md),
              AceResponsiveTwoColumn(
                primary: statusCard,
                secondary: languageCard,
              ),
            ],
          ),
        );
      },
    );
  }
}

class _StatusCard extends StatelessWidget {
  const _StatusCard({
    required this.strings,
    required this.status,
    required this.loading,
    required this.onRefresh,
  });

  final AceStrings strings;
  final BridgeStatus? status;
  final bool loading;
  final VoidCallback onRefresh;

  @override
  Widget build(BuildContext context) {
    final ready = status?.bridgeReady ?? false;
    final tone = loading
        ? AceTone.subtle
        : ready
        ? AceTone.success
        : AceTone.warning;
    final chipText = loading
        ? strings.checkingAndPreparingFiles
        : ready
        ? strings.readyWhenYouAre
        : strings.workCouldNotStartCheckProvider(provider: 'hokace-bridge');

    return AceSurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          AceStatusPill(label: chipText, tone: tone, liveRegion: true),
          const SizedBox(height: AceSpace.sm),
          Text(strings.statusReady, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          if (status?.errorDetail != null)
            AceNoticeBanner(
              text: status!.errorDetail!,
              tone: AceTone.error,
              bordered: false,
              textStyle: AceType.log,
              width: double.infinity,
            )
          else if (status != null)
            AceNoticeBanner(
              text: '${strings.patcherVersion}: ${status!.coreVersion}',
              backgroundColor: AceColors.surface,
              foregroundColor: AceColors.ink,
              borderColor: AceColors.cardEdge,
              bordered: false,
              textStyle: AceType.body,
              width: double.infinity,
            ),
          const SizedBox(height: AceSpace.md),
          Semantics(
            container: true,
            button: true,
            label: strings.tryAgain,
            excludeSemantics: true,
            child: FilledButton(
              onPressed: loading ? null : onRefresh,
              child: Text(strings.tryAgain),
            ),
          ),
        ],
      ),
    );
  }
}

class _LanguageCard extends StatelessWidget {
  const _LanguageCard({
    required this.strings,
    required this.locale,
    required this.onLocaleChanged,
  });

  final AceStrings strings;
  final AceLocale locale;
  final ValueChanged<AceLocale> onLocaleChanged;

  @override
  Widget build(BuildContext context) {
    return AceSurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(strings.language, style: AceType.heading),
          const SizedBox(height: AceSpace.xs),
          Text(
            strings.languageNoteNoClear,
            style: AceType.body.copyWith(color: AceColors.textMuted),
          ),
          const SizedBox(height: AceSpace.md),
          AceLanguageSelector(locale: locale, onLocaleChanged: onLocaleChanged),
        ],
      ),
    );
  }
}
