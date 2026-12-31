import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_patcher/src/shared/activity_log.dart';
import 'package:hokace_patcher/src/shared/time_format.dart';

void main() {
  late DateTime clock;
  late List<String> kept;
  setUp(() {
    clock = DateTime(2026, 12, 31, 8, 4, 9);
    kept = <String>[];
  });

  ActivityLog log({int? limit}) =>
      ActivityLog(onLine: kept.add, limit: limit, now: () => clock);

  test('a run reads the same on every route', () {
    final activity = log()..start('add translation');
    clock = clock.add(const Duration(minutes: 1, seconds: 2));
    activity
      ..add('  pulled 3.1 MB instead of the whole layer')
      ..end(ActivityOutcome.finished, 'translation added');
    expect(activity.lines, [
      '08:04:09  Started: add translation',
      '08:05:11    pulled 3.1 MB instead of the whole layer',
      '08:05:11  Finished in 1:02: translation added',
    ]);
    // The log on disk writes its own time.
    expect(kept, [
      'Started: add translation',
      '  pulled 3.1 MB instead of the whole layer',
      'Finished in 1:02: translation added',
    ]);
  });

  test('every way to end a run says how long it took, once', () {
    final activity = log();
    for (final outcome in ActivityOutcome.values) {
      activity
        ..start('check')
        ..end(outcome, 'reason');
    }
    // Nothing runs now, so there is no time to tell.
    activity.end(ActivityOutcome.failed, 'reason');
    expect(activity.lines.where((line) => !line.contains('Started')), [
      '08:04:09  Finished in 0:00: reason',
      '08:04:09  Failed after 0:00: reason',
      '08:04:09  Stopped after 0:00: reason',
      '08:04:09  Failed: reason',
    ]);
  });

  test('a run that waits for the player pauses its clock and goes on', () {
    final activity = log()..start('add translation');
    clock = clock.add(const Duration(seconds: 40));
    activity.pause('the game must download its deleted files again');
    clock = clock.add(const Duration(minutes: 20));
    // Only the first pause counts.
    activity.pause('again');
    expect(activity.paused, isTrue);
    expect(activity.elapsed, const Duration(seconds: 40));
    activity.resume('add translation');
    clock = clock.add(const Duration(seconds: 25));
    expect(activity.elapsed, const Duration(seconds: 65));
    activity
      ..resume('again')
      ..end(ActivityOutcome.finished, 'translation added');
    expect(activity.lines, [
      '08:04:09  Started: add translation',
      '08:04:49  Waiting after 0:40: the game must download its deleted files again',
      '08:24:49  Continued: add translation',
      '08:25:14  Finished in 1:05: translation added',
    ]);
    expect(activity.active, isFalse);
    expect(activity.outcome, ActivityOutcome.finished);
  });

  test('a run aside leaves the paused one waiting', () {
    final activity = log()..start('add translation');
    clock = clock.add(const Duration(seconds: 40));
    activity
      ..pause('downloads')
      ..start('check', aside: true);
    clock = clock.add(const Duration(seconds: 3));
    expect(activity.elapsed, const Duration(seconds: 3));
    activity.end(ActivityOutcome.finished, 'redownload_waiting');
    expect(activity.lines.last, endsWith('Finished in 0:03: redownload_waiting'));
    expect(activity.paused, isTrue);
    expect(activity.elapsed, const Duration(seconds: 40));
    // The outcome of the run aside is not that of the open one.
    expect(activity.outcome, isNull);
    activity
      ..start('check', aside: true)
      ..end(ActivityOutcome.failed, 'no report');
    expect(activity.paused, isTrue);
    expect(activity.outcome, isNull);
    // Any other new run ends the paused one.
    activity
      ..start('remove translation')
      ..end(ActivityOutcome.finished, 'translation removed');
    expect(activity.active, isFalse);
  });

  test('a saved run goes on where another process left it', () {
    final activity = log()
      ..restore(['08:00:00  Applying package files'],
          worked: const Duration(seconds: 40));
    expect(activity.paused, isTrue);
    activity.resume('add translation');
    clock = clock.add(const Duration(seconds: 5));
    expect(activity.elapsed, const Duration(seconds: 45));
    expect(activity.lines, hasLength(2));
  });

  test('the log of a run that ended elsewhere shows how, and no run is open', () {
    final activity = log()
      ..show(['08:00:00  Phone disconnected'], outcome: ActivityOutcome.failed);
    expect(activity.lines, ['08:00:00  Phone disconnected']);
    expect(activity.active, isFalse);
    expect(activity.outcome, ActivityOutcome.failed);
    expect(activity.elapsed, Duration.zero);
  });

  test('a message of several lines has one time, and an empty one is left out', () {
    final activity = log()
      ..add('\nfirst\r\n  second\nthird\n')
      ..add(' \n');
    expect(activity.text, '08:04:09  first\n            second\n          third');
    expect(kept, ['first\r\n  second\nthird']);
  });

  test('a line that has its time keeps it', () {
    final activity = log()..add('14:23:05  Already timestamped');
    expect(activity.text, '14:23:05  Already timestamped');
  });

  test('the oldest message goes first, and a note is only for the disk', () {
    final activity = log(limit: 2)
      ..add('one')
      ..add('two')
      ..note('failed with error_x')
      ..add('three');
    expect(activity.lines, ['08:04:09  two', '08:04:09  three']);
    expect(kept, ['one', 'two', 'failed with error_x', 'three']);
  });

  test('the time on disk reads as Android writes it', () {
    final time = DateTime(2026, 1, 2, 3, 4, 5, 6);
    expect(
      logStamp(time),
      matches(RegExp(r'^2026-01-02 03:04:05\.006 [+-]\d{4}$')),
    );
    final offset = time.timeZoneOffset.inMinutes;
    final written = logStamp(time).split(' ').last;
    expect(
      (int.parse(written.substring(1, 3)) * 60 + int.parse(written.substring(3))) *
          (written.startsWith('-') ? -1 : 1),
      offset,
    );
  });
}
