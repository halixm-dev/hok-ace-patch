import 'time_format.dart';

/// How a run ended, as its last log line says it.
enum ActivityOutcome {
  finished('Finished', 'in'),
  failed('Failed', 'after'),
  stopped('Stopped', 'after');

  const ActivityOutcome(this._label, this._preposition);

  final String _label;
  final String _preposition;
}

/// What a run did, as its last log line says it.
String translationAddedDetail({
  required int textTables,
  required int appliedTextures,
  required int skippedTables,
  required int skippedTextures,
}) =>
    'translation added, $textTables text tables and $appliedTextures images applied, '
    '$skippedTables text tables and $skippedTextures images skipped';

String translationRemovedDetail(int files) =>
    'translation removed, $files original game files restored';

const String stoppedSafelyDetail = 'the game files and app are consistent';

/// The activity log of the PC, USB and Android patchers, and the clock of the run it tells about.
///
/// Every line reads `HH:MM:SS  message`, as `worker_service.rs` saves them in `worker-state.json`. The
/// log is in English in every interface language, because the people who help read it.
class ActivityLog {
  ActivityLog({this.onLine, this.limit, DateTime Function()? now})
    : _now = now ?? DateTime.now;

  /// Each message without its time, for the log kept on disk, which writes its own.
  final void Function(String message)? onLine;

  /// How many messages to keep. The oldest go first.
  final int? limit;
  final DateTime Function() _now;
  final List<String> _lines = <String>[];
  bool _active = false;
  ActivityOutcome? _outcome;

  /// The time worked before the last pause, and when the clock started again after it.
  Duration _worked = Duration.zero;
  DateTime? _since;

  /// The time of the paused run that waits behind the open one, such as a patch behind a check.
  Duration? _behind;

  static final RegExp _stamped = RegExp(r'^\d{2}:\d{2}:\d{2}  ');
  static final String _indent = ' ' * 'HH:MM:SS  '.length;

  List<String> get lines => List<String>.unmodifiable(_lines);
  String get text => _lines.join('\n');

  /// Whether a run is open, at work or paused.
  bool get active => _active;

  /// Whether the open run waits for the player. Its clock stands still.
  bool get paused => _active && _since == null;

  /// How the last run ended, or null while one is open.
  ActivityOutcome? get outcome => _outcome;

  /// How long the open run has worked, without its pauses.
  Duration get elapsed {
    final since = _since;
    final now = since == null ? Duration.zero : _now().difference(since);
    return now.isNegative ? _worked : _worked + now;
  }

  /// Add one message. Its further lines stay under the first, and one that has its time keeps it.
  void add(String message) {
    final body = message.replaceFirst(RegExp(r'^(?:[ \t]*\r?\n)+'), '').trimRight();
    if (body.isEmpty) {
      return;
    }
    final [first, ...rest] = body.split(RegExp(r'\r?\n'));
    _lines.add(
      [
        _stamped.hasMatch(first) ? first : '${clockText(_now())}  $first',
        for (final line in rest) '$_indent$line',
      ].join('\n'),
    );
    if (limit case final limit? when _lines.length > limit) {
      _lines.removeAt(0);
    }
    onLine?.call(body);
  }

  /// Add something only the log on disk needs, such as an error key.
  void note(String message) => onLine?.call(message);

  /// Say which run starts. [end] tells how long it took. A paused run is over then, unless the new
  /// one is [aside]: the paused one waits again after it.
  void start(String action, {bool aside = false}) {
    final behind = aside && paused ? _worked : null;
    _open(since: _now());
    _behind = behind;
    add('Started: $action');
  }

  /// Say what the run waits for, and stop its clock until [resume].
  void pause(String detail) {
    if (!_active || paused) {
      return;
    }
    _worked = elapsed;
    _since = null;
    add('Waiting after ${elapsedText(_worked)}: $detail');
  }

  /// Go on with the paused run.
  void resume(String action) {
    if (!paused) {
      return;
    }
    _since = _now();
    add('Continued: $action');
  }

  /// Take over a run whose [lines] another process saved. It is paused without [since], the time
  /// until which it had [worked].
  void restore(List<String> lines, {required Duration worked, DateTime? since}) {
    _lines
      ..clear()
      ..addAll(lines);
    _open(worked: worked, since: since);
  }

  /// Show the [lines] of a run that ended in another process.
  void show(List<String> lines, {ActivityOutcome? outcome}) {
    restore(lines, worked: Duration.zero);
    close();
    _outcome = outcome;
  }

  /// Say how the run ended, or how something outside a run did.
  void end(ActivityOutcome outcome, String detail) {
    final took = _active
        ? ' ${outcome._preposition} ${elapsedText(elapsed)}'
        : '';
    final behind = _behind;
    close();
    _outcome = outcome;
    if (behind != null) {
      _open(worked: behind);
    }
    add('${outcome._label}$took: $detail');
  }

  /// Forget the open run and keep its lines.
  void close() {
    _active = false;
    _worked = Duration.zero;
    _since = null;
    _behind = null;
  }

  void clear() {
    _lines.clear();
    _outcome = null;
    close();
  }

  void _open({Duration worked = Duration.zero, DateTime? since}) {
    _active = true;
    _outcome = null;
    _worked = worked;
    _since = since;
    _behind = null;
  }
}
