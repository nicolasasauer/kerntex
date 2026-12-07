import 'package:flutter/material.dart';

/// KernTeX's design tokens, the same values as `src/app.css` (DESIGN.md,
/// rule 5: every colour comes from the tokens, in both themes).
@immutable
class KernColors extends ThemeExtension<KernColors> {
  const KernColors({
    required this.bg,
    required this.surface,
    required this.surface2,
    required this.editorBg,
    required this.pdfBg,
    required this.border,
    required this.text,
    required this.textMuted,
    required this.textFaint,
    required this.accent,
    required this.accentSoft,
    required this.onAccent,
    required this.danger,
    required this.dangerSoft,
    required this.warning,
    required this.warningSoft,
    required this.info,
    required this.infoSoft,
    required this.success,
    required this.successSoft,
  });

  static const light = KernColors(
    bg: Color(0xFFF6F7F9),
    surface: Color(0xFFFFFFFF),
    surface2: Color(0xFFF1F3F6),
    editorBg: Color(0xFFFFFFFF),
    pdfBg: Color(0xFFE9ECF1),
    border: Color(0xFFE2E5EA),
    text: Color(0xFF1D2330),
    textMuted: Color(0xFF5B6474),
    textFaint: Color(0xFF98A0AE),
    accent: Color(0xFF3B5BDB),
    accentSoft: Color(0xFFE7ECFD),
    onAccent: Color(0xFFFFFFFF),
    danger: Color(0xFFD6336C),
    dangerSoft: Color(0xFFFDE8EF),
    warning: Color(0xFFD9822B),
    warningSoft: Color(0xFFFDF1E3),
    info: Color(0xFF1C7ED6),
    infoSoft: Color(0xFFE5F1FC),
    success: Color(0xFF2F9E44),
    successSoft: Color(0xFFE6F5E9),
  );

  static const dark = KernColors(
    bg: Color(0xFF13161C),
    surface: Color(0xFF1A1E26),
    surface2: Color(0xFF20252F),
    editorBg: Color(0xFF171B22),
    pdfBg: Color(0xFF0F1216),
    border: Color(0xFF2A303B),
    text: Color(0xFFE3E7EE),
    textMuted: Color(0xFF9AA3B2),
    textFaint: Color(0xFF636C7B),
    accent: Color(0xFF7B93F6),
    accentSoft: Color(0xFF27304D),
    onAccent: Color(0xFF0F1322),
    danger: Color(0xFFF06595),
    dangerSoft: Color(0xFF3A1F2B),
    warning: Color(0xFFF5A65B),
    warningSoft: Color(0xFF3A2B1C),
    info: Color(0xFF5CB3F5),
    infoSoft: Color(0xFF1B2D3D),
    success: Color(0xFF69DB7C),
    successSoft: Color(0xFF1C3322),
  );

  final Color bg, surface, surface2, editorBg, pdfBg, border;
  final Color text, textMuted, textFaint;
  final Color accent, accentSoft, onAccent;
  final Color danger, dangerSoft, warning, warningSoft, info, infoSoft, success, successSoft;

  /// Colour and soft background for a diagnostic's severity.
  (Color, Color) severity(String severity) => switch (severity) {
    'error' => (danger, dangerSoft),
    'warning' => (warning, warningSoft),
    _ => (info, infoSoft),
  };

  @override
  KernColors copyWith() => this;

  @override
  KernColors lerp(KernColors? other, double t) => t < 0.5 ? this : other ?? this;
}

extension KernTheme on BuildContext {
  KernColors get kern => Theme.of(this).extension<KernColors>()!;
}

const monoFont = 'monospace';

/// `--dur` and `--ease`: short, and only where an animation orients.
const kernDuration = Duration(milliseconds: 180);
const kernCurve = Cubic(0.2, 0.7, 0.2, 1);

ThemeData kernTheme(Brightness brightness) {
  final c = brightness == Brightness.dark ? KernColors.dark : KernColors.light;
  final scheme = ColorScheme(
    brightness: brightness,
    primary: c.accent,
    onPrimary: c.onAccent,
    primaryContainer: c.accentSoft,
    onPrimaryContainer: c.text,
    secondary: c.accent,
    onSecondary: c.onAccent,
    secondaryContainer: c.accentSoft,
    onSecondaryContainer: c.text,
    error: c.danger,
    onError: c.onAccent,
    errorContainer: c.dangerSoft,
    onErrorContainer: c.text,
    surface: c.surface,
    onSurface: c.text,
    onSurfaceVariant: c.textMuted,
    surfaceContainerLowest: c.surface,
    surfaceContainerLow: c.surface,
    surfaceContainer: c.surface2,
    surfaceContainerHigh: c.surface2,
    surfaceContainerHighest: c.surface2,
    outline: c.border,
    outlineVariant: c.border,
  );
  final radius = BorderRadius.circular(8);
  return ThemeData(
    useMaterial3: true,
    brightness: brightness,
    colorScheme: scheme,
    scaffoldBackgroundColor: c.bg,
    extensions: [c],
    dividerTheme: DividerThemeData(color: c.border, thickness: 1, space: 1),
    appBarTheme: AppBarTheme(
      backgroundColor: c.surface,
      foregroundColor: c.text,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      scrolledUnderElevation: 0,
      shape: Border(bottom: BorderSide(color: c.border)),
      titleTextStyle: TextStyle(color: c.text, fontSize: 17, fontWeight: FontWeight.w600),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: c.surface,
      surfaceTintColor: Colors.transparent,
      indicatorColor: c.accentSoft,
      height: 64,
      labelTextStyle: WidgetStatePropertyAll(TextStyle(fontSize: 12, color: c.textMuted)),
    ),
    navigationRailTheme: NavigationRailThemeData(backgroundColor: c.surface, indicatorColor: c.accentSoft),
    cardTheme: CardThemeData(
      color: c.surface,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      margin: EdgeInsets.zero,
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(color: c.border),
      ),
    ),
    dialogTheme: DialogThemeData(backgroundColor: c.surface, surfaceTintColor: Colors.transparent),
    bottomSheetTheme: BottomSheetThemeData(backgroundColor: c.surface, surfaceTintColor: Colors.transparent, showDragHandle: true),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: brightness == Brightness.dark ? c.bg : c.surface,
      border: OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(color: c.border),
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(color: c.border),
      ),
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        shape: RoundedRectangleBorder(borderRadius: radius),
        minimumSize: const Size(48, 44),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        shape: RoundedRectangleBorder(borderRadius: radius),
        side: BorderSide(color: c.border),
        foregroundColor: c.text,
        minimumSize: const Size(48, 44),
      ),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      shape: RoundedRectangleBorder(borderRadius: radius),
    ),
    listTileTheme: ListTileThemeData(iconColor: c.textMuted),
    progressIndicatorTheme: ProgressIndicatorThemeData(color: c.accent, linearTrackColor: c.accentSoft),
  );
}
