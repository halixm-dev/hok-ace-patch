import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_surface_card.dart';
import 'ace_tone.dart';

/// Shared error details card with an optional Save log action.
class AceErrorCard extends StatelessWidget {
  const AceErrorCard({
    super.key,
    required this.title,
    required this.errorText,
    required this.saveLogLabel,
    required this.onSaveLog,
    this.showSaveLog = true,
  });

  final String title;
  final String errorText;
  final String saveLogLabel;
  final VoidCallback onSaveLog;
  final bool showSaveLog;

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
          if (showSaveLog) ...[
            const SizedBox(height: AceSpace.md),
            OutlinedButton(onPressed: onSaveLog, child: Text(saveLogLabel)),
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
    this.scrollController,
    this.showScrollbar = false,
    this.selectable = true,
    this.bordered = false,
    this.borderRadius = AceRadius.field,
  });

  final String text;
  final bool isPlaceholder;
  final double? height;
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
    if (height != null) {
      content = SizedBox(
        height: height,
        child: SingleChildScrollView(
          controller: scrollController,
          child: content,
        ),
      );
    }
    if (showScrollbar && scrollController != null) {
      content = Scrollbar(controller: scrollController, child: content);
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
    this.showSaveLog = false,
    this.saveLogLabel = '',
    this.onSaveLog,
    this.scrollController,
    this.showScrollbar = false,
    this.logBorderRadius = AceRadius.field,
  });

  final String title;
  final String text;
  final String? placeholder;
  final bool showSaveLog;
  final String saveLogLabel;
  final VoidCallback? onSaveLog;
  final ScrollController? scrollController;
  final bool showScrollbar;
  final double logBorderRadius;

  @override
  Widget build(BuildContext context) {
    final empty = text.isEmpty;
    final shownText = empty && placeholder != null ? placeholder! : text;
    return AceSurfaceCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(child: Text(title, style: AceType.heading)),
              if (showSaveLog)
                OutlinedButton(onPressed: onSaveLog, child: Text(saveLogLabel)),
            ],
          ),
          const SizedBox(height: AceSpace.xs),
          AceLogBox(
            text: shownText,
            isPlaceholder: empty && placeholder != null,
            height: 170,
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
    this.color = AceColors.ink,
    this.backgroundColor = AceColors.disabledFill,
    this.clipRadius,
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
    this.clipRadius,
    this.color = AceColors.ink,
    this.backgroundColor = AceColors.disabledFill,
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
