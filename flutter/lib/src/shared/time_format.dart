/// Formats a non-negative duration as `M:SS` or `H:MM:SS` for live elapsed and
/// finished-in labels across PC and Android patchers.
String elapsedText(Duration duration) {
  final totalSeconds = duration.isNegative ? 0 : duration.inSeconds;
  final hours = totalSeconds ~/ 3600;
  final minutes = (totalSeconds % 3600) ~/ 60;
  final secs = totalSeconds % 60;
  String two(int value) => value.toString().padLeft(2, '0');
  return hours > 0
      ? '$hours:${two(minutes)}:${two(secs)}'
      : '$minutes:${two(secs)}';
}

final RegExp _liveLogTimestampPrefix = RegExp(r'^\d{2}:\d{2}:\d{2}  ');

/// Prefixes a raw live log line with local `HH:MM:SS  ` (matching persisted
/// `worker-state.json` messages) unless it already starts with that timestamp.
String formatLiveLogLine(String line, DateTime timestamp) {
  if (_liveLogTimestampPrefix.hasMatch(line)) {
    return line;
  }
  final local = timestamp.toLocal();
  String two(int value) => value.toString().padLeft(2, '0');
  final time = '${two(local.hour)}:${two(local.minute)}:${two(local.second)}';
  return '$time  $line';
}
