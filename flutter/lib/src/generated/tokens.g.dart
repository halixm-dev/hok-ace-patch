// GENERATED CODE - DO NOT MODIFY BY HAND.
// Source: resources/ui/theme.json (ADR-018)
// Regenerate: cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui

import 'package:flutter/material.dart';

abstract final class AceColors {
  static const Color pageTop = Color(0xFF3F459A);
  static const Color pageMid = Color(0xFF737CD9);
  static const Color pageBottom = Color(0xFFC4CCF7);
  static const Color card = Color(0xFFEEF1FF);
  static const Color cardSolid = Color(0xFFEEF1FF);
  static const Color cardEdge = Color(0xFFB8C0EE);
  static const Color surface = Color(0xFFFFFFFF);
  static const Color surfaceSubtle = Color(0xFFE2E6FD);
  static const Color ink = Color(0xFF161B4A);
  static const Color textMuted = Color(0xFF434978);
  static const Color outline = Color(0xFF6E74A3);
  static const Color panelTop = Color(0xFF343B8E);
  static const Color panelBottom = Color(0xFF262B73);
  static const Color onPanel = Color(0xFFFFFFFF);
  static const Color onPanelMuted = Color(0xFFEEF1FF);
  static const Color accentGold = Color(0xFFF2CF66);
  static const Color confirmLeft = Color(0xFFE2E6FD);
  static const Color confirmRight = Color(0xFFBFC6FF);
  static const Color success = Color(0xFF1B6B45);
  static const Color successSurface = Color(0xFFD6F5E3);
  static const Color warning = Color(0xFF7A5400);
  static const Color warningSurface = Color(0xFFFFEDCC);
  static const Color error = Color(0xFFBA1A1A);
  static const Color errorSurface = Color(0xFFFFDAD6);
  static const Color disabledFill = Color(0xFFE2E6FD);
  static const Color disabledText = Color(0xFF62678E);
}

abstract final class AceRadius {
  static const double card = 20.0;
  static const double button = 12.0;
  static const double field = 12.0;
}

abstract final class AceSpace {
  static const double xxs = 4.0;
  static const double xs = 8.0;
  static const double sm = 12.0;
  static const double md = 16.0;
  static const double lg = 20.0;
  static const double xl = 24.0;
  static const double section = 32.0;
}

abstract final class AceType {
  static const TextStyle title = TextStyle(
    fontFamily: 'Barlow Condensed',
    fontWeight: FontWeight.w800,
    fontSize: 32.0,
  );
  static const TextStyle heading = TextStyle(
    fontFamily: 'Ace Heading',
    fontWeight: FontWeight.w700,
    fontSize: 20.0,
  );
  static const TextStyle body = TextStyle(
    fontFamily: 'Commissioner',
    fontWeight: FontWeight.w400,
    fontSize: 14.0,
  );
  static const TextStyle label = TextStyle(
    fontFamily: 'Commissioner',
    fontWeight: FontWeight.w600,
    fontSize: 12.0,
    letterSpacing: 0.3,
  );
  static const TextStyle button = TextStyle(
    fontFamily: 'Commissioner',
    fontWeight: FontWeight.w600,
    fontSize: 14.0,
  );
  static const TextStyle log = TextStyle(
    fontFamily: 'Fragment Mono',
    fontWeight: FontWeight.w400,
    fontSize: 12.0,
  );
}

/// A button border that turns into a 2 px [color] ring on keyboard focus.
WidgetStateProperty<BorderSide?> aceFocusSide(Color color, {BorderSide? rest}) =>
    WidgetStateProperty.resolveWith(
      (states) => states.contains(WidgetState.focused)
          ? BorderSide(color: color, width: 2)
          : rest,
    );

ThemeData aceTheme() {
  const scheme = ColorScheme.light(
    primary: AceColors.panelBottom,
    onPrimary: AceColors.onPanel,
    secondary: AceColors.accentGold,
    onSecondary: AceColors.ink,
    surface: AceColors.surface,
    onSurface: AceColors.ink,
    surfaceContainerHighest: AceColors.card,
    onSurfaceVariant: AceColors.textMuted,
    outline: AceColors.outline,
    outlineVariant: AceColors.cardEdge,
    error: AceColors.error,
    onError: AceColors.onPanel,
  );
  return ThemeData(
    useMaterial3: true,
    colorScheme: scheme,
    scaffoldBackgroundColor: AceColors.pageTop,
    textTheme: const TextTheme(
      displaySmall: AceType.title,
      headlineSmall: AceType.heading,
      bodyMedium: AceType.body,
      labelMedium: AceType.label,
      labelLarge: AceType.button,
    ).apply(bodyColor: AceColors.ink, displayColor: AceColors.ink),
    cardTheme: CardThemeData(
      color: AceColors.card,
      elevation: 0,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AceRadius.card),
        side: const BorderSide(color: AceColors.cardEdge),
      ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        backgroundColor: AceColors.panelBottom,
        foregroundColor: AceColors.onPanel,
        disabledBackgroundColor: AceColors.disabledFill,
        disabledForegroundColor: AceColors.disabledText,
        textStyle: AceType.button,
        minimumSize: const Size(0, 48),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.button),
        ),
      ).copyWith(side: aceFocusSide(AceColors.accentGold)),
    ),
    textButtonTheme: TextButtonThemeData(
      style: TextButton.styleFrom(
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.button),
        ),
      ).copyWith(side: aceFocusSide(AceColors.ink)),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        backgroundColor: AceColors.surface,
        foregroundColor: AceColors.ink,
        textStyle: AceType.button,
        minimumSize: const Size(0, 48),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.button),
        ),
      ).copyWith(
        side: aceFocusSide(
          AceColors.ink,
          rest: const BorderSide(color: AceColors.outline),
        ),
      ),
    ),
  );
}
