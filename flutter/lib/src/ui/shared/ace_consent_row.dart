import 'package:flutter/material.dart';

import '../../generated/tokens.g.dart';
import 'ace_focus_ring.dart';

/// One consent checkbox in its own white row.
class AceConsentRow extends StatelessWidget {
  const AceConsentRow({
    super.key,
    this.checkboxKey,
    required this.label,
    required this.value,
    required this.onChanged,
  });

  final Key? checkboxKey;
  final String label;
  final bool value;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    return AceFocusRing(
      color: AceColors.ink,
      borderRadius: BorderRadius.circular(AceRadius.field),
      child: Material(
        color: AceColors.surface,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.field),
          side: const BorderSide(color: AceColors.cardEdge),
        ),
        clipBehavior: Clip.antiAlias,
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: AceSpace.xs,
            vertical: AceSpace.xxs,
          ),
          child: CheckboxListTile(
            key: checkboxKey,
            contentPadding: EdgeInsets.zero,
            controlAffinity: ListTileControlAffinity.leading,
            value: value,
            onChanged: (next) => onChanged(next ?? false),
            title: Text(label, style: AceType.body),
          ),
        ),
      ),
    );
  }
}
