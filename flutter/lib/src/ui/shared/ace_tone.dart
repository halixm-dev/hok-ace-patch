import 'package:flutter/material.dart';

import '../../generated/strings.g.dart';
import '../../generated/tokens.g.dart';

/// Interface language labels shared by every workspace and the fallback shell.
const Map<AceLocale, String> aceLanguageLabels = <AceLocale, String>{
  AceLocale.en: 'English',
  AceLocale.id: 'Bahasa Indonesia',
};

/// Semantic surface tones shared by cards, pills, notices, and controls.
enum AceTone { neutral, subtle, success, warning, error, disabled }

extension AceToneColors on AceTone {
  Color get background => switch (this) {
    AceTone.neutral => AceColors.card,
    AceTone.subtle => AceColors.surfaceSubtle,
    AceTone.success => AceColors.successSurface,
    AceTone.warning => AceColors.warningSurface,
    AceTone.error => AceColors.errorSurface,
    AceTone.disabled => AceColors.surfaceSubtle,
  };

  Color get foreground => switch (this) {
    AceTone.neutral => AceColors.ink,
    AceTone.subtle => AceColors.ink,
    AceTone.success => AceColors.success,
    AceTone.warning => AceColors.warning,
    AceTone.error => AceColors.error,
    AceTone.disabled => AceColors.disabledText,
  };

  Color get border => switch (this) {
    AceTone.neutral => AceColors.cardEdge,
    AceTone.subtle => AceColors.cardEdge,
    AceTone.success => AceColors.success,
    AceTone.warning => AceColors.warning,
    AceTone.error => AceColors.error,
    AceTone.disabled => AceColors.cardEdge,
  };
}
