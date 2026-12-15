import 'dart:convert';
import 'dart:io';

import '../generated/strings.g.dart';

enum AppTarget {
  pc('pc'),
  phone('phone');

  const AppTarget(this.code);
  final String code;

  static AppTarget fromCode(String? code) =>
      code == 'pc' ? AppTarget.pc : AppTarget.phone;
}

class AppSettingsSnapshot {
  const AppSettingsSnapshot({
    required this.target,
    required this.language,
    this.workDir,
    this.pcGame,
  });

  final AppTarget target;
  final AceLocale language;
  final String? workDir;
  final String? pcGame;
}

abstract interface class AppSettingsStore {
  Future<AppSettingsSnapshot> load();

  Future<void> save({
    AppTarget? target,
    AceLocale? language,
    String? workDir,
    String? pcGame,
  });
}

class FileAppSettingsStore implements AppSettingsStore {
  FileAppSettingsStore({File? settingsFile}) : _settingsFile = settingsFile;

  final File? _settingsFile;

  File _resolveFile() {
    if (_settingsFile != null) {
      return _settingsFile;
    }
    final appData = Platform.environment['APPDATA'];
    final home = Platform.environment['USERPROFILE'] ?? Directory.current.path;
    final base = (appData != null && appData.isNotEmpty) ? appData : home;
    final sep = Platform.pathSeparator;
    return File('$base${sep}HOKAceEnglishPatcher${sep}settings.json');
  }

  Future<Map<String, dynamic>> _readRaw(File file) async {
    try {
      if (!await file.exists()) {
        return <String, dynamic>{};
      }
      final decoded = jsonDecode(await file.readAsString());
      if (decoded is Map<String, dynamic>) {
        return decoded;
      }
    } catch (_) {
      // Ignore corrupt or unreadable settings and fall back to defaults.
    }
    return <String, dynamic>{};
  }

  @override
  Future<AppSettingsSnapshot> load() async {
    final data = await _readRaw(_resolveFile());
    final rawTarget = data['target'];
    final rawLang = data['language'];
    final rawWork = data['work_dir'];
    final rawPcGame = data['pc_game'];
    return AppSettingsSnapshot(
      target: AppTarget.fromCode(rawTarget is String ? rawTarget : null),
      language: rawLang is String ? AceLocale.fromCode(rawLang) : AceLocale.en,
      workDir: rawWork is String && rawWork.isNotEmpty ? rawWork : null,
      pcGame: rawPcGame is String && rawPcGame.isNotEmpty ? rawPcGame : null,
    );
  }

  @override
  Future<void> save({
    AppTarget? target,
    AceLocale? language,
    String? workDir,
    String? pcGame,
  }) async {
    final file = _resolveFile();
    try {
      final data = await _readRaw(file);
      if (target != null) {
        data['target'] = target.code;
      }
      if (language != null) {
        data['language'] = language.code;
      }
      if (workDir != null) {
        data['work_dir'] = workDir;
      }
      if (pcGame != null) {
        data['pc_game'] = pcGame;
      }
      await file.parent.create(recursive: true);
      final temp = File('${file.path}.tmp.$pid');
      await temp.writeAsString(
        const JsonEncoder.withIndent('  ').convert(data),
        flush: true,
      );
      if (await file.exists()) {
        await file.delete();
      }
      await temp.rename(file.path);
    } catch (_) {
      // Settings persistence is best-effort for the active session.
    }
  }
}

class AppEnvironment {
  const AppEnvironment({
    required this.defaultWorkDir,
    required this.resourcesDir,
    required this.supplementDir,
    required this.appVersion,
    this.stateDir = '',
    this.adbPathOverride,
  });

  final String defaultWorkDir;
  final String resourcesDir;
  final String supplementDir;
  final String appVersion;
  final String stateDir;
  final String? adbPathOverride;

  String get effectiveStateDir {
    if (stateDir.isNotEmpty) {
      return stateDir;
    }
    final appData = Platform.environment['APPDATA'];
    final home = Platform.environment['USERPROFILE'] ?? Directory.current.path;
    final base = (appData != null && appData.isNotEmpty) ? appData : home;
    final sep = Platform.pathSeparator;
    return '$base${sep}HOKAceEnglishPatcher';
  }

  static AppEnvironment detect() {
    final sep = Platform.pathSeparator;
    final exeDir = File(Platform.resolvedExecutable).parent.path;
    final defaultWorkDir = '$exeDir${sep}HOK ACE Patcher Data';

    final resourceCandidates = <String>[
      '$exeDir${sep}resources',
      '${Directory.current.path}${sep}resources',
      '${Directory.current.path}$sep..${sep}resources',
    ];
    var resourcesDir = resourceCandidates.first;
    for (final candidate in resourceCandidates) {
      if (Directory(candidate).existsSync()) {
        resourcesDir = Directory(candidate).resolveSymbolicLinksSync();
        break;
      }
    }
    final supplementDir = '$resourcesDir${sep}catalog_supplement';

    final versionCandidates = <String>[
      '$exeDir${sep}VERSION',
      '${Directory.current.path}${sep}VERSION',
      '${Directory.current.path}$sep..${sep}VERSION',
    ];
    var appVersion = '2.1.4.1';
    for (final candidate in versionCandidates) {
      final file = File(candidate);
      if (file.existsSync()) {
        final raw = file.readAsStringSync().trim();
        if (raw.isNotEmpty) {
          appVersion = raw;
          break;
        }
      }
    }

    final appData = Platform.environment['APPDATA'];
    final home = Platform.environment['USERPROFILE'] ?? Directory.current.path;
    final base = (appData != null && appData.isNotEmpty) ? appData : home;
    final stateDir = '$base${sep}HOKAceEnglishPatcher';

    return AppEnvironment(
      defaultWorkDir: defaultWorkDir,
      resourcesDir: resourcesDir,
      supplementDir: supplementDir,
      appVersion: appVersion,
      stateDir: stateDir,
    );
  }
}
