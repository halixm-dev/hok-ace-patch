import 'package:flutter/material.dart';

import '../../generated/strings.g.dart';
import '../../generated/tokens.g.dart';
import '../../settings/app_settings.dart';

/// Shared indigo gradient shell backdrop with top-right logo watermark.
class AceShellBackdrop extends StatelessWidget {
  const AceShellBackdrop({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      key: const ValueKey<String>('ace-shell-backdrop'),
      decoration: const BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [
            AceColors.pageTop,
            AceColors.pageMid,
            AceColors.pageBottom,
          ],
        ),
      ),
      child: Stack(
        fit: StackFit.expand,
        children: [
          Positioned(
            top: 0,
            right: 0,
            child: IgnorePointer(
              child: ExcludeSemantics(
                child: Opacity(
                  opacity: 0.15,
                  child: Image.asset(
                    'assets/branding/hok_ace_logo_white.png',
                    key: const ValueKey<String>('ace-backdrop-watermark'),
                    width: 208,
                    height: 208,
                    fit: BoxFit.contain,
                    excludeFromSemantics: true,
                  ),
                ),
              ),
            ),
          ),
          child,
        ],
      ),
    );
  }
}

/// Shared masthead with wordmark, localized subtitle/version, optional target
/// switch (Windows PC/USB), optional locked note, and optional trailing action
/// (Android overflow menu).
class AceMasthead extends StatelessWidget {
  const AceMasthead({
    super.key,
    required this.strings,
    required this.coreVersion,
    this.showTargetSwitch = false,
    this.target = AppTarget.phone,
    this.targetLocked = false,
    this.showTargetLockedNote = false,
    this.onTargetChanged,
    this.trailingAction,
  });

  final AceStrings strings;
  final String coreVersion;
  final bool showTargetSwitch;
  final AppTarget target;
  final bool targetLocked;
  final bool showTargetLockedNote;
  final ValueChanged<AppTarget>? onTargetChanged;
  final Widget? trailingAction;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      header: true,
      child: LayoutBuilder(
        builder: (context, constraints) {
          final textScale = MediaQuery.textScalerOf(context).scale(14.0) / 14.0;
          final stackTargetSwitch =
              showTargetSwitch &&
              (constraints.maxWidth < 460 || textScale > 1.15);
          final segmentMinHeight = stackTargetSwitch ? 44.0 : 36.0;
          final targetSwitch = showTargetSwitch
              ? DecoratedBox(
                  decoration: BoxDecoration(
                    color: AceColors.panelBottom.withValues(alpha: 0.55),
                    borderRadius: BorderRadius.circular(AceRadius.button),
                    border: Border.all(
                      color: AceColors.onPanel.withValues(alpha: 0.2),
                    ),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.all(3),
                    child: Wrap(
                      spacing: 3,
                      runSpacing: 3,
                      children: [
                        _TargetSegment(
                          label: strings.targetPcShort,
                          selected: target == AppTarget.pc,
                          locked: targetLocked,
                          minHeight: segmentMinHeight,
                          onTap: () => onTargetChanged?.call(AppTarget.pc),
                        ),
                        _TargetSegment(
                          label: strings.targetAndroidShort,
                          selected: target == AppTarget.phone,
                          locked: targetLocked,
                          minHeight: segmentMinHeight,
                          onTap: () => onTargetChanged?.call(AppTarget.phone),
                        ),
                      ],
                    ),
                  ),
                )
              : null;

          final brand = Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 34, maxWidth: 260),
                child: Image.asset(
                  'assets/branding/honor_of_kings_ace_wordmark.png',
                  key: const ValueKey<String>('ace-masthead-wordmark'),
                  fit: BoxFit.scaleDown,
                  alignment: Alignment.centerLeft,
                  excludeFromSemantics: true,
                ),
              ),
              const SizedBox(height: AceSpace.xxs),
              Text(
                strings.communityPatcherVersion(version: coreVersion),
                style: AceType.label.copyWith(color: AceColors.accentGold),
              ),
            ],
          );

          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(child: brand),
                  if (targetSwitch != null && !stackTargetSwitch) ...[
                    const SizedBox(width: AceSpace.sm),
                    Flexible(child: targetSwitch),
                  ],
                  if (trailingAction != null) ...[
                    const SizedBox(width: AceSpace.xs),
                    trailingAction!,
                  ],
                ],
              ),
              if (targetSwitch != null && stackTargetSwitch) ...[
                const SizedBox(height: AceSpace.xs),
                Align(alignment: Alignment.centerLeft, child: targetSwitch),
              ],
              if (showTargetLockedNote) ...[
                const SizedBox(height: AceSpace.xs),
                Text(
                  strings.targetLocked,
                  style: AceType.body.copyWith(color: AceColors.onPanelMuted),
                ),
              ],
            ],
          );
        },
      ),
    );
  }
}

class _TargetSegment extends StatelessWidget {
  const _TargetSegment({
    required this.label,
    required this.selected,
    required this.locked,
    required this.minHeight,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final bool locked;
  final double minHeight;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final radius = BorderRadius.circular(AceRadius.button - 3);
    final backgroundColor = selected ? AceColors.surface : Colors.transparent;
    final foregroundColor = selected ? AceColors.ink : AceColors.onPanelMuted;
    final hoverColor = selected
        ? AceColors.ink.withValues(alpha: 0.06)
        : AceColors.onPanel.withValues(alpha: 0.12);
    final focusColor = selected
        ? AceColors.ink.withValues(alpha: 0.10)
        : AceColors.onPanel.withValues(alpha: 0.16);

    return Semantics(
      container: true,
      button: true,
      selected: selected,
      enabled: !locked,
      child: Material(
        color: backgroundColor,
        borderRadius: radius,
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: locked ? null : onTap,
          borderRadius: radius,
          hoverColor: hoverColor,
          focusColor: focusColor,
          highlightColor: hoverColor,
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: minHeight),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AceSpace.sm,
                vertical: AceSpace.xs,
              ),
              child: Center(
                widthFactor: 1.0,
                child: Text(
                  label,
                  style: AceType.button.copyWith(
                    color: locked
                        ? foregroundColor.withValues(alpha: 0.65)
                        : foregroundColor,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
