import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_surface_card.dart';
import 'ace_tone.dart';

/// Shared error details card with an optional Send log action.
class AceErrorCard extends StatelessWidget {
  const AceErrorCard({
    super.key,
    required this.title,
    required this.errorText,
    required this.sendLogLabel,
    this.onSendLog,
    this.showSendLog = true,
  });

  final String title;
  final String errorText;
  final String sendLogLabel;

  /// Null in a build that cannot send logs, which then shows no button.
  final VoidCallback? onSendLog;
  final bool showSendLog;

  @override
  Widget build(BuildContext context) {
    return AceSurfaceCard(
      tone: AceTone.error,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(title, style: AceType.heading),
          const SizedBox(height: AceSpace.xxs),
          Text(errorText, style: AceType.body),
          if (showSendLog && onSendLog != null) ...[
            const SizedBox(height: AceSpace.md),
            OutlinedButton(onPressed: onSendLog, child: Text(sendLogLabel)),
          ],
        ],
      ),
    );
  }
}

/// Monospace log/activity box shared by PC, USB, and Android running cards.
class AceLogBox extends StatelessWidget {
  const AceLogBox({
    super.key,
    required this.text,
    this.isPlaceholder = false,
    this.height,
    this.maxHeight,
    this.scrollController,
    this.showScrollbar = true,
    this.selectable = true,
    this.bordered = true,
    this.borderRadius = AceRadius.field,
  });

  final String text;
  final bool isPlaceholder;
  final double? height;
  final double? maxHeight;
  final ScrollController? scrollController;
  final bool showScrollbar;
  final bool selectable;
  final bool bordered;
  final double borderRadius;

  @override
  Widget build(BuildContext context) {
    final style = AceType.log.copyWith(
      color: isPlaceholder ? AceColors.textMuted : AceColors.ink,
    );
    Widget content = selectable
        ? SelectableText(text, style: style)
        : Text(text, style: style);
    if (height != null || maxHeight != null) {
      Widget scrollable = SingleChildScrollView(
        controller: scrollController,
        primary: false,
        child: content,
      );
      if (showScrollbar && scrollController != null) {
        scrollable = Scrollbar(
          controller: scrollController,
          child: scrollable,
        );
      }
      content = height != null
          ? SizedBox(height: height, child: scrollable)
          : ConstrainedBox(
              constraints: BoxConstraints(maxHeight: maxHeight!),
              child: scrollable,
            );
    }
    return Container(
      padding: const EdgeInsets.all(AceSpace.sm),
      decoration: BoxDecoration(
        color: AceColors.surface,
        borderRadius: BorderRadius.circular(borderRadius),
        border: bordered ? Border.all(color: AceColors.cardEdge) : null,
      ),
      child: content,
    );
  }
}

/// Shared activity log card used by the PC and USB workspaces.
class AceActivityCard extends StatelessWidget {
  const AceActivityCard({
    super.key,
    required this.title,
    required this.text,
    this.placeholder,
    this.showSendLog = false,
    this.sendLogLabel = '',
    this.onSendLog,
    this.scrollController,
    this.showScrollbar = true,
    this.logBorderRadius = AceRadius.field,
    this.maxHeight,
  });

  final String title;
  final String text;
  final String? placeholder;
  final bool showSendLog;
  final String sendLogLabel;
  final VoidCallback? onSendLog;
  final ScrollController? scrollController;
  final bool showScrollbar;
  final double logBorderRadius;
  final double? maxHeight;

  @override
  Widget build(BuildContext context) {
    final empty = text.isEmpty;
    final shownText = empty && placeholder != null ? placeholder! : text;
    return AceSurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Wrap(
            spacing: AceSpace.xs,
            runSpacing: AceSpace.xs,
            crossAxisAlignment: WrapCrossAlignment.center,
            alignment: WrapAlignment.spaceBetween,
            children: [
              Text(title, style: AceType.heading),
              if (showSendLog && onSendLog != null)
                OutlinedButton(onPressed: onSendLog, child: Text(sendLogLabel)),
            ],
          ),
          const SizedBox(height: AceSpace.xs),
          AceLogBox(
            text: shownText,
            isPlaceholder: empty && placeholder != null,
            height: maxHeight == null ? 170 : null,
            maxHeight: maxHeight,
            scrollController: scrollController,
            showScrollbar: showScrollbar,
            borderRadius: logBorderRadius,
          ),
        ],
      ),
    );
  }
}

/// Shared indeterminate/determinate progress bar with optional clip radius.
class AceProgressBar extends StatelessWidget {
  const AceProgressBar({
    super.key,
    this.value,
    this.minHeight = 8,
    this.color = AceColors.panelBottom,
    this.backgroundColor = AceColors.surfaceSubtle,
    this.clipRadius = 999,
  });

  final double? value;
  final double minHeight;
  final Color color;
  final Color backgroundColor;
  final double? clipRadius;

  @override
  Widget build(BuildContext context) {
    final Widget bar = LinearProgressIndicator(
      value: value,
      minHeight: minHeight,
      color: color,
      backgroundColor: backgroundColor,
    );
    if (clipRadius == null) {
      return bar;
    }
    return ClipRRect(
      borderRadius: BorderRadius.circular(clipRadius!),
      child: bar,
    );
  }
}

/// Shared progress section: progress bar, primary/secondary lines, optional Stop.
class AceProgressSection extends StatelessWidget {
  const AceProgressSection({
    super.key,
    this.value,
    this.minHeight = 8,
    this.clipRadius = 999,
    this.color = AceColors.panelBottom,
    this.backgroundColor = AceColors.surfaceSubtle,
    required this.primaryLine,
    this.secondaryLine = '',
    this.stopLabel,
    this.stopButtonKey,
    this.stopEnabled = true,
    this.onStop,
  });

  final double? value;
  final double minHeight;
  final double? clipRadius;
  final Color color;
  final Color backgroundColor;
  final String primaryLine;
  final String secondaryLine;
  final String? stopLabel;
  final Key? stopButtonKey;
  final bool stopEnabled;
  final VoidCallback? onStop;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        AceProgressBar(
          value: value,
          minHeight: minHeight,
          clipRadius: clipRadius,
          color: color,
          backgroundColor: backgroundColor,
        ),
        const SizedBox(height: AceSpace.xs),
        Text(primaryLine, style: AceType.button),
        if (secondaryLine.isNotEmpty) ...[
          const SizedBox(height: AceSpace.xxs),
          Text(
            secondaryLine,
            style: AceType.body.copyWith(color: AceColors.textMuted),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
          ),
        ],
        if (stopLabel != null) ...[
          const SizedBox(height: AceSpace.md),
          SizedBox(
            width: double.infinity,
            child: OutlinedButton(
              key: stopButtonKey,
              onPressed: stopEnabled ? onStop : null,
              child: Text(stopLabel!),
            ),
          ),
        ],
      ],
    );
  }
}
