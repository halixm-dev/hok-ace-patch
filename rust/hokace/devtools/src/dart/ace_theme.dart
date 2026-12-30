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
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        backgroundColor: AceColors.surface,
        foregroundColor: AceColors.ink,
        side: const BorderSide(color: AceColors.outline),
        textStyle: AceType.button,
        minimumSize: const Size(0, 48),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AceRadius.button),
        ),
      ),
    ),
  );
}
