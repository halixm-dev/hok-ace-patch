/// Formats a non-negative duration as `M:SS` or `H:MM:SS` for live elapsed and
/// finished-in labels across PC and Android patchers.
String elapsedText(Duration duration) {
  final totalSeconds = duration.isNegative ? 0 : duration.inSeconds;
  final hours = totalSeconds ~/ 3600;
  final minutes = (totalSeconds % 3600) ~/ 60;
  final secs = totalSeconds % 60;
  return hours > 0
      ? '$hours:${_pad(minutes)}:${_pad(secs)}'
      : '$minutes:${_pad(secs)}';
}

/// Local `HH:MM:SS`, the time of a line in the activity log.
String clockText(DateTime time) {
  final local = time.toLocal();
  return '${_pad(local.hour)}:${_pad(local.minute)}:${_pad(local.second)}';
}

/// Local `yyyy-MM-dd HH:MM:SS.mmm +HHMM`, the time of a line in the log on disk. `DiagnosticTrace.kt`
/// and `DiagnosticReport.kt` write the same on Android.
String logStamp(DateTime time) {
  final local = time.toLocal();
  final offset = local.timeZoneOffset;
  final minutes = offset.inMinutes.abs();
  return '${_pad(local.year, 4)}-${_pad(local.month)}-${_pad(local.day)} '
      '${clockText(local)}.${_pad(local.millisecond, 3)} '
      '${offset.isNegative ? '-' : '+'}${_pad(minutes ~/ 60)}${_pad(minutes % 60)}';
}

String _pad(int value, [int width = 2]) => value.toString().padLeft(width, '0');
