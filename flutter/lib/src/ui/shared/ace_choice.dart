import 'package:flutter/material.dart';

import '../../generated/strings.g.dart';
import '../../generated/tokens.g.dart';
import 'ace_tone.dart';

/// Outlined segmented button with the shared selected/disabled styling.
class AceSegmentedButton extends StatelessWidget {
  const AceSegmentedButton({
    super.key,
    required this.label,
    required this.selected,
    required this.onPressed,
    this.minHeight = 48,
    this.wrapSemantics = true,
  });

  final String label;
  final bool selected;
  final VoidCallback? onPressed;
  final double minHeight;
  final bool wrapSemantics;

  @override
  Widget build(BuildContext context) {
    Widget button = ConstrainedBox(
      constraints: BoxConstraints(minHeight: minHeight),
      child: OutlinedButton(
        onPressed: onPressed,
        style: OutlinedButton.styleFrom(
          backgroundColor: selected ? AceColors.panelBottom : AceColors.surface,
          foregroundColor: selected ? AceColors.onPanel : AceColors.ink,
        ),
        child: Text(label),
      ),
    );
    if (!wrapSemantics) {
      return button;
    }
    return Semantics(
      container: true,
      button: true,
      selected: selected,
      label: label,
      excludeSemantics: true,
      child: button,
    );
  }
}

/// Radio-style choice tile used by Android's language and provider pickers.
class AceChoiceTile extends StatelessWidget {
  const AceChoiceTile({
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

/// Two-choice language selector with the responsive two-column rule shared by
/// the PC, USB, and fallback shell cards.
class AceLanguageSelector extends StatelessWidget {
  const AceLanguageSelector({
    super.key,
    required this.locale,
    required this.onLocaleChanged,
    this.locked = false,
    this.minButtonHeight = 48,
    this.twoColumnBreakpoint = 360,
    this.maxTwoColumnTextScale = 1.15,
  });

  final AceLocale locale;
  final ValueChanged<AceLocale> onLocaleChanged;
  final bool locked;
  final double minButtonHeight;
  final double twoColumnBreakpoint;
  final double maxTwoColumnTextScale;

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    final textScale = media.textScaler.scale(14.0) / 14.0;
    // Read the viewport instead of using LayoutBuilder so this selector keeps
    // supporting intrinsic height queries used by equal-height card rows.
    // Card surfaces sit inside the shell gutter and their own padding.
    final contentWidth = media.size.width - 2 * AceSpace.md - 2 * AceSpace.lg;
    final twoColumns =
        contentWidth >= twoColumnBreakpoint &&
        textScale <= maxTwoColumnTextScale;
    Widget option(AceLocale choice) {
      return Expanded(
        child: AceSegmentedButton(
          label: aceLanguageLabels[choice]!,
          selected: locale == choice,
          minHeight: minButtonHeight,
          onPressed: locked ? null : () => onLocaleChanged(choice),
        ),
      );
    }

    if (twoColumns) {
      return Row(
        children: [
          option(AceLocale.en),
          const SizedBox(width: AceSpace.xs),
          option(AceLocale.id),
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        AceSegmentedButton(
          label: aceLanguageLabels[AceLocale.en]!,
          selected: locale == AceLocale.en,
          minHeight: minButtonHeight,
          onPressed: locked ? null : () => onLocaleChanged(AceLocale.en),
        ),
        const SizedBox(height: AceSpace.xs),
        AceSegmentedButton(
          label: aceLanguageLabels[AceLocale.id]!,
          selected: locale == AceLocale.id,
          minHeight: minButtonHeight,
          onPressed: locked ? null : () => onLocaleChanged(AceLocale.id),
        ),
      ],
    );
  }
}
