import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_heading.dart';
import 'ace_surface_card.dart';

/// Monospace log/activity box shared by PC, USB, and Android running cards.
///
/// A box with a height follows new lines, and stops while the player reads earlier ones.
class AceLogBox extends StatefulWidget {
  const AceLogBox({
    super.key,
    required this.text,
    this.height,
    this.maxHeight,
    this.showScrollbar = true,
    this.selectable = true,
    this.bordered = true,
    this.borderRadius = AceRadius.field,
  });

  final String text;
  final double? height;
  final double? maxHeight;
  final bool showScrollbar;
  final bool selectable;
  final bool bordered;
  final double borderRadius;

  @override
  State<AceLogBox> createState() => _AceLogBoxState();
}

class _AceLogBoxState extends State<AceLogBox> {
  final ScrollController _controller = ScrollController();

  /// False while the player reads earlier lines.
  bool _follow = true;

  @override
  void initState() {
    super.initState();
    _scrollToEnd();
  }

  @override
  void didUpdateWidget(covariant AceLogBox oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.text != widget.text && _follow) {
      _scrollToEnd();
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _scrollToEnd() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _controller.hasClients) {
        _controller.jumpTo(_controller.position.maxScrollExtent);
      }
    });
  }

  /// Only a scroll changes [_follow]; a resize moves the end of the log without one.
  bool _onScrolled(ScrollNotification notification) {
    // Selectable text scrolls inside the box and reports here too.
    if (notification.depth == 0) {
      _follow = notification.metrics.extentAfter <= 1;
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final style = AceType.log.copyWith(color: AceColors.ink);
    final height = widget.height;
    final maxHeight = widget.maxHeight;
    Widget content = widget.selectable
        ? SelectableText(widget.text, style: style)
        : Text(widget.text, style: style);
    if (height != null || maxHeight != null) {
      Widget scrollable = NotificationListener<ScrollNotification>(
        onNotification: _onScrolled,
        child: SingleChildScrollView(
          controller: _controller,
          primary: false,
          child: content,
        ),
      );
      if (widget.showScrollbar) {
        scrollable = Scrollbar(controller: _controller, child: scrollable);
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
        borderRadius: BorderRadius.circular(widget.borderRadius),
        border: widget.bordered ? Border.all(color: AceColors.cardEdge) : null,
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
    this.showSendLog = false,
    this.sendLogLabel = '',
    this.onSendLog,
    this.showScrollbar = true,
    this.logBorderRadius = AceRadius.field,
    this.maxHeight,
  });

  final String title;
  final String text;
  final bool showSendLog;
  final String sendLogLabel;
  final VoidCallback? onSendLog;
  final bool showScrollbar;
  final double logBorderRadius;
  final double? maxHeight;

  @override
  Widget build(BuildContext context) {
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
              AceHeading(title),
              if (showSendLog && onSendLog != null)
                OutlinedButton(onPressed: onSendLog, child: Text(sendLogLabel)),
            ],
          ),
          const SizedBox(height: AceSpace.xs),
          AceLogBox(
            text: text,
            height: maxHeight == null ? 170 : null,
            maxHeight: maxHeight,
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
