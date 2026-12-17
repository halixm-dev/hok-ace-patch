import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../android/android_controller.dart';
import '../bridge/bridge_client.dart';
import '../generated/strings.g.dart';
import '../generated/tokens.g.dart';
import '../pc/pc_controller.dart';
import '../settings/app_settings.dart';
import '../usb/usb_controller.dart';
import 'android_workspace.dart';
import 'pc_workspace.dart';
import 'usb_workspace.dart';

const _languageLabels = <AceLocale, String>{
  AceLocale.en: 'English',
  AceLocale.id: 'Bahasa Indonesia',
};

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
    final showTargetSwitch = !isAndroid &&
        widget.onTargetChanged != null &&
        widget.pcController != null;
    final showDesktopWorkspace = showTargetSwitch &&
        (widget.target == AppTarget.pc || widget.usbController != null);
    final shellDecoration = isAndroid
        ? const BoxDecoration(
            gradient: LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              colors: [
                AceColors.pageTop,
                AceColors.pageMid,
                AceColors.pageBottom,
              ],
            ),
          )
        : const BoxDecoration(color: AceColors.pageTop);

    return Scaffold(
      body: Container(
        decoration: shellDecoration,
        child: SafeArea(
          child: showDesktopWorkspace
              ? SingleChildScrollView(
                  padding: const EdgeInsets.all(AceSpace.md),
                  child: Center(
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 1040),
                      child: ListenableBuilder(
                        listenable: Listenable.merge([
                          widget.pcController!,
                          if (widget.usbController != null)
                            widget.usbController!,
                        ]),
                        builder: (context, _) {
                          final usb = widget.usbController;
                          final targetLocked = widget.pcController!.busy ||
                              (usb?.busy ?? false) ||
                              (usb?.pendingWork ?? false) ||
                              (usb?.driverBusy ?? false);
                          final showTargetLockedNote =
                              (usb?.pendingWork ?? false) &&
                              !(usb?.busy ?? false);
                          return Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              _Masthead(
                                strings: widget.strings,
                                coreVersion:
                                    widget.pcController!.environment.appVersion,
                                showTargetSwitch: true,
                                target: widget.target,
                                targetLocked: targetLocked,
                                showTargetLockedNote: showTargetLockedNote,
                                onTargetChanged: widget.onTargetChanged,
                              ),
                              const SizedBox(height: AceSpace.md),
                              if (widget.target == AppTarget.pc)
                                PcWorkspace(
                                  controller: widget.pcController!,
                                  strings: widget.strings,
                                  locale: widget.locale,
                                  onLocaleChanged: widget.onLocaleChanged,
                                )
                              else
                                UsbWorkspace(
                                  controller: usb!,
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
                            child: Center(
                              child: ConstrainedBox(
                                constraints: const BoxConstraints(maxWidth: 720),
                                child: Column(
                                  crossAxisAlignment:
                                      CrossAxisAlignment.stretch,
                                  children: [
                                    _Masthead(
                                      strings: widget.strings,
                                      coreVersion: widget
                                              .androidController!
                                              .appVersion
                                              .isNotEmpty
                                          ? widget.androidController!.appVersion
                                          : (widget.pcController?.environment
                                                  .appVersion ??
                                              '...'),
                                      showTargetSwitch: false,
                                      target: widget.target,
                                      targetLocked: false,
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
                              ),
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
        return LayoutBuilder(
          builder: (context, constraints) {
            final wide = constraints.maxWidth >= 740;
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
              child: Center(
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 1040),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      _Masthead(
                        strings: widget.strings,
                        coreVersion: status?.coreVersion ?? '...',
                        showTargetSwitch: showTargetSwitch,
                        target: widget.target,
                        targetLocked: widget.pcController?.busy ?? false,
                        onTargetChanged: widget.onTargetChanged,
                      ),
                      const SizedBox(height: AceSpace.md),
                      if (wide)
                        Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Expanded(flex: 3, child: statusCard),
                            const SizedBox(width: AceSpace.md),
                            Expanded(flex: 2, child: languageCard),
                          ],
                        )
                      else
                        Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            statusCard,
                            const SizedBox(height: AceSpace.md),
                            languageCard,
                          ],
                        ),
                    ],
                  ),
                ),
              ),
            );
          },
        );
      },
    );
  }
}

class _Masthead extends StatelessWidget {
  const _Masthead({
    required this.strings,
    required this.coreVersion,
    required this.showTargetSwitch,
    required this.target,
    required this.targetLocked,
    this.showTargetLockedNote = false,
    this.onTargetChanged,
  });

  final AceStrings strings;
  final String coreVersion;
  final bool showTargetSwitch;
  final AppTarget target;
  final bool targetLocked;
  final bool showTargetLockedNote;
  final ValueChanged<AppTarget>? onTargetChanged;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      header: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      strings.communityPatcherHokAce,
                      style: AceType.label.copyWith(
                        color: AceColors.accentGold,
                      ),
                    ),
                    const SizedBox(height: AceSpace.xxs),
                    Text(
                      '${strings.patcherVersion}: $coreVersion',
                      style: AceType.title.copyWith(color: AceColors.onPanel),
                    ),
                  ],
                ),
              ),
              if (showTargetSwitch) ...[
                const SizedBox(width: AceSpace.sm),
                Wrap(
                  spacing: AceSpace.xs,
                  children: [
                    _TargetButton(
                      label: strings.targetPcShort,
                      selected: target == AppTarget.pc,
                      locked: targetLocked,
                      onTap: () => onTargetChanged?.call(AppTarget.pc),
                    ),
                    _TargetButton(
                      label: strings.targetAndroidShort,
                      selected: target == AppTarget.phone,
                      locked: targetLocked,
                      onTap: () => onTargetChanged?.call(AppTarget.phone),
                    ),
                  ],
                ),
              ],
            ],
          ),
          if (showTargetLockedNote) ...[
            const SizedBox(height: AceSpace.xs),
            Text(
              strings.targetLocked,
              style: AceType.body.copyWith(color: AceColors.onPanelMuted),
            ),
          ],
        ],
      ),
    );
  }
}

class _TargetButton extends StatelessWidget {
  const _TargetButton({
    required this.label,
    required this.selected,
    required this.locked,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final bool locked;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return OutlinedButton(
      onPressed: locked ? null : onTap,
      style: OutlinedButton.styleFrom(
        backgroundColor: selected ? AceColors.panelBottom : AceColors.surface,
        foregroundColor: selected ? AceColors.onPanel : AceColors.ink,
      ),
      child: Text(label),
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
    final chipBg = loading
        ? AceColors.surfaceSubtle
        : ready
        ? AceColors.successSurface
        : AceColors.warningSurface;
    final chipFg = loading
        ? AceColors.ink
        : ready
        ? AceColors.success
        : AceColors.warning;
    final chipText = loading
        ? strings.checkingAndPreparingFiles
        : ready
        ? strings.readyWhenYouAre
        : strings.workCouldNotStartCheckProvider(provider: 'hokace-bridge');

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Semantics(
              container: true,
              liveRegion: true,
              label: chipText,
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
                  chipText,
                  style: AceType.label.copyWith(color: chipFg),
                ),
              ),
            ),
            const SizedBox(height: AceSpace.sm),
            Text(strings.s02ReadyToPlay, style: AceType.heading),
            const SizedBox(height: AceSpace.xs),
            if (status?.errorDetail != null)
              Container(
                width: double.infinity,
                padding: const EdgeInsets.all(AceSpace.sm),
                decoration: BoxDecoration(
                  color: AceColors.errorSurface,
                  borderRadius: BorderRadius.circular(AceRadius.field),
                ),
                child: Text(
                  status!.errorDetail!,
                  style: AceType.log.copyWith(color: AceColors.error),
                ),
              )
            else if (status != null)
              Container(
                width: double.infinity,
                padding: const EdgeInsets.all(AceSpace.sm),
                decoration: BoxDecoration(
                  color: AceColors.surface,
                  borderRadius: BorderRadius.circular(AceRadius.field),
                ),
                child: Text(
                  '${strings.patcherVersion}: ${status!.coreVersion}',
                  style: AceType.body,
                ),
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
    final textScale = MediaQuery.textScalerOf(context).scale(14.0) / 14.0;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(AceSpace.lg),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final twoColumns =
                constraints.maxWidth >= 360 && textScale <= 1.15;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(strings.language, style: AceType.heading),
                const SizedBox(height: AceSpace.xs),
                Text(
                  strings.languageNoteNoClear,
                  style: AceType.body.copyWith(color: AceColors.textMuted),
                ),
                const SizedBox(height: AceSpace.md),
                if (twoColumns)
                  Row(
                    children: [
                      Expanded(
                        child: _LanguageOption(
                          option: AceLocale.en,
                          selected: locale == AceLocale.en,
                          onSelect: onLocaleChanged,
                        ),
                      ),
                      const SizedBox(width: AceSpace.xs),
                      Expanded(
                        child: _LanguageOption(
                          option: AceLocale.id,
                          selected: locale == AceLocale.id,
                          onSelect: onLocaleChanged,
                        ),
                      ),
                    ],
                  )
                else
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      _LanguageOption(
                        option: AceLocale.en,
                        selected: locale == AceLocale.en,
                        onSelect: onLocaleChanged,
                      ),
                      const SizedBox(height: AceSpace.xs),
                      _LanguageOption(
                        option: AceLocale.id,
                        selected: locale == AceLocale.id,
                        onSelect: onLocaleChanged,
                      ),
                    ],
                  ),
              ],
            );
          },
        ),
      ),
    );
  }
}

class _LanguageOption extends StatelessWidget {
  const _LanguageOption({
    required this.option,
    required this.selected,
    required this.onSelect,
  });

  final AceLocale option;
  final bool selected;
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
        constraints: const BoxConstraints(minHeight: 48),
        child: OutlinedButton(
          onPressed: () => onSelect(option),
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
