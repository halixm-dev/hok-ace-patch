import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';

/// A text box with its label above, in the look of the folder field.
class AceTextField extends StatefulWidget {
  const AceTextField({
    super.key,
    required this.label,
    required this.onChanged,
    required this.maxLength,
    this.initialText = '',
    this.lines = 1,
  });

  final String label;
  final String initialText;
  final int maxLength;

  /// How many lines show before the text scrolls.
  final int lines;
  final ValueChanged<String> onChanged;

  @override
  State<AceTextField> createState() => _AceTextFieldState();
}

class _AceTextFieldState extends State<AceTextField> {
  late final TextEditingController _text = TextEditingController(
    text: widget.initialText,
  );

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    OutlineInputBorder border(Color color, double width) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(AceRadius.field),
      borderSide: BorderSide(color: color, width: width),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ExcludeSemantics(
          child: Text(
            widget.label,
            style: AceType.label.copyWith(color: AceColors.textMuted),
          ),
        ),
        const SizedBox(height: AceSpace.xxs),
        Semantics(
          label: widget.label,
          child: TextField(
            controller: _text,
            onChanged: widget.onChanged,
            maxLength: widget.maxLength,
            minLines: widget.lines,
            maxLines: widget.lines,
            textCapitalization: TextCapitalization.sentences,
            style: AceType.body.copyWith(color: AceColors.ink),
            decoration: InputDecoration(
              isDense: true,
              filled: true,
              fillColor: AceColors.surface,
              counterText: '',
              contentPadding: const EdgeInsets.all(AceSpace.sm),
              enabledBorder: border(AceColors.outline, 1),
              focusedBorder: border(AceColors.ink, 2),
            ),
          ),
        ),
      ],
    );
  }
}
