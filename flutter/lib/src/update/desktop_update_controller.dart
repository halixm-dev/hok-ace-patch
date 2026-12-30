import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:hokace_bridge/hokace_bridge.dart';

import '../bridge/bridge_client.dart';
import '../generated/strings.g.dart';
import '../platform/windows_host.dart';
import 'update_message.dart';

const String desktopUpdateApiUrl =
    'https://api.github.com/repos/halixm-dev/hok-ace-patch/releases/latest';
const String desktopReleaseDownloadRoot =
    'https://github.com/halixm-dev/hok-ace-patch/releases/download/';
const String desktopDiscordSupportUrl = 'https://discord.gg/GczA2RfVg';
const String desktopGitHubSourceUrl =
    'https://github.com/halixm-dev/hok-ace-patch';
const String desktopBootstrapExeEnv = 'HOKACE_BOOTSTRAP_EXE';
const String desktopApplyUpdateFlag = '--hokace-apply-update';

const int _maxApiResponseBytes = 1024 * 1024;
const int _maxAssetBytes = 1024 * 1024 * 1024;
const int _maxRedirects = 5;
const Duration _apiTimeout = Duration(seconds: 15);
const Duration _downloadConnectTimeout = Duration(seconds: 20);
const Duration _downloadInactivityTimeout = Duration(seconds: 60);

const Set<String> _allowedDownloadHosts = <String>{
  'github.com',
  'objects.githubusercontent.com',
  'release-assets.githubusercontent.com',
};

@immutable
class DesktopHttpResponse {
  const DesktopHttpResponse({required this.statusCode, required this.body});

  final int statusCode;
  final String body;
}

typedef DesktopReleaseFetcher = Future<DesktopHttpResponse> Function(Uri uri);
typedef DesktopDownloadProgress = void Function(int received, int? total);
typedef DesktopFileDownloader =
    Future<int> Function(
      Uri uri,
      File destination,
      int? expectedBytes,
      DesktopDownloadProgress onProgress,
    );
typedef DesktopHelperLauncher =
    Future<void> Function(String helperPath, List<String> args);
typedef DesktopEnvReader = String? Function(String key);

enum DesktopUpdatePhase {
  idle,
  checking,
  downloading,
  verifying,
  preparingRestart,
}

@immutable
class DesktopUpdateInfo {
  const DesktopUpdateInfo({
    required this.available,
    required this.isError,
    required this.message,
    this.latestVersion,
    this.downloadUrl,
    this.bytes,
    this.sha256,
    this.changelog = '',
  });

  final bool available;
  final bool isError;
  final UpdateMessage message;
  final String? latestVersion;
  final String? downloadUrl;
  final int? bytes;
  final String? sha256;
  final String changelog;

  DesktopUpdateInfo withError(UpdateMessage nextMessage) {
    return DesktopUpdateInfo(
      available: available,
      isError: true,
      message: nextMessage,
      latestVersion: latestVersion,
      downloadUrl: downloadUrl,
      bytes: bytes,
      sha256: sha256,
      changelog: changelog,
    );
  }
}

/// Manages Windows desktop update checks, self-replacement downloads, and
/// masthead support/source links.
class DesktopUpdateController extends ChangeNotifier {
  DesktopUpdateController({
    required BridgeClient bridge,
    required HostPlatform host,
    required String appVersion,
    required bool Function() isWorkBusy,
    AceLocale initialLocale = AceLocale.en,
    DesktopReleaseFetcher? fetchRelease,
    DesktopFileDownloader? downloadFile,
    DesktopHelperLauncher? launchHelper,
    DesktopEnvReader? readEnv,
    Directory? updatesDirOverride,
  }) : _bridge = bridge,
       _host = host,
       _appVersion = appVersion,
       _isWorkBusy = isWorkBusy,
       _locale = initialLocale,
       _fetchRelease = fetchRelease ?? _defaultFetchRelease,
       _downloadFile = downloadFile ?? _defaultDownloadFile,
       _launchHelper = launchHelper ?? _defaultLaunchHelper,
       _readEnv = readEnv ?? _defaultReadEnv,
       _updatesDirOverride = updatesDirOverride;

  final BridgeClient _bridge;
  final HostPlatform _host;
  final String _appVersion;
  final bool Function() _isWorkBusy;
  final DesktopReleaseFetcher _fetchRelease;
  final DesktopFileDownloader _downloadFile;
  final DesktopHelperLauncher _launchHelper;
  final DesktopEnvReader _readEnv;
  final Directory? _updatesDirOverride;

  AceLocale _locale;
  DesktopUpdatePhase _phase = DesktopUpdatePhase.idle;
  bool _silentChecking = false;
  DesktopUpdateInfo? _updateInfo;
  double? _downloadProgress;
  UpdateMessage? _progressMessage;
  UpdateMessage? _linkError;
  bool _disposed = false;

  DesktopUpdatePhase get phase => _phase;
  DesktopUpdateInfo? get updateInfo => _updateInfo;
  double? get downloadProgress => _downloadProgress;
  String? get progressMessage => _progressMessage?.call(AceStrings(_locale));
  String? get linkError => _linkError?.call(AceStrings(_locale));

  bool get checking => _phase == DesktopUpdatePhase.checking && !_silentChecking;
  bool get installing =>
      _phase == DesktopUpdatePhase.downloading ||
      _phase == DesktopUpdatePhase.verifying ||
      _phase == DesktopUpdatePhase.preparingRestart;
  bool get busy => _phase != DesktopUpdatePhase.idle;
  bool get updateAvailable => _updateInfo?.available ?? false;
  bool get hasVisibleCard => checking || installing || _updateInfo != null;
  bool get hasLinkError => _linkError != null;
  bool get isWorkBusy => _isWorkBusy();

  void syncLocale(AceLocale locale) {
    if (_locale == locale) {
      return;
    }
    _locale = locale;
    _safeNotify();
  }

  void clearUpdateInfo() {
    if (busy && !_silentChecking) {
      return;
    }
    _updateInfo = null;
    _safeNotify();
  }

  void clearLinkError() {
    if (_linkError == null) {
      return;
    }
    _linkError = null;
    _safeNotify();
  }

  Future<void> openDiscordSupport() async {
    _linkError = null;
    var opened = false;
    try {
      opened = await _host.openUrl(desktopDiscordSupportUrl);
    } catch (_) {
      opened = false;
    }
    if (!opened) {
      _linkError = (strings) => strings.helpLinkUnavailable;
    }
    _safeNotify();
  }

  Future<void> openGitHubSource() async {
    _linkError = null;
    var opened = false;
    try {
      opened = await _host.openUrl(desktopGitHubSourceUrl);
    } catch (_) {
      opened = false;
    }
    if (!opened) {
      _linkError = (strings) => strings.sourceLinkUnavailable;
    }
    _safeNotify();
  }

  Future<void> checkForUpdates({bool silent = false}) async {
    if (silent && updateAvailable) {
      return;
    }
    if (busy) {
      if (!silent && _silentChecking) {
        _silentChecking = false;
        _linkError = null;
        _safeNotify();
      }
      return;
    }
    _phase = DesktopUpdatePhase.checking;
    _silentChecking = silent;
    if (!silent) {
      _linkError = null;
    }
    _downloadProgress = null;
    _progressMessage = null;
    _safeNotify();

    try {
      final response = await _fetchRelease(Uri.parse(desktopUpdateApiUrl));
      if (response.statusCode == 200) {
        final parsed = await _bridge.parseWindowsUpdate(
          installed: _appVersion,
          body: response.body,
        );
        final mapped = _mapParseResult(parsed);
        if (!_silentChecking || mapped.available) {
          _updateInfo = mapped;
        }
      } else if (response.statusCode == 403 || response.statusCode == 429) {
        if (!_silentChecking) {
          _updateInfo = DesktopUpdateInfo(
            available: false,
            isError: true,
            message: (strings) => strings.githubIsLimitingUpdateChecksTry,
          );
        }
      } else if (response.statusCode == 404) {
        if (!_silentChecking) {
          _updateInfo = DesktopUpdateInfo(
            available: false,
            isError: true,
            message: (strings) => strings.noPublishedPatcherReleaseWasFound,
          );
        }
      } else {
        if (!_silentChecking) {
          _updateInfo = DesktopUpdateInfo(
            available: false,
            isError: true,
            message: (strings) => strings.githubCouldNotCheckForUpdatesTry,
          );
        }
      }
    } on TimeoutException {
      if (!_silentChecking) {
        _updateInfo = DesktopUpdateInfo(
          available: false,
          isError: true,
          message: (strings) => strings.updateCheckTimedOutTryAgain,
        );
      }
    } on SocketException {
      if (!_silentChecking) {
        _updateInfo = DesktopUpdateInfo(
          available: false,
          isError: true,
          message: (strings) => strings.cannotReachGithubCheckYourInternet,
        );
      }
    } on HandshakeException {
      if (!_silentChecking) {
        _updateInfo = DesktopUpdateInfo(
          available: false,
          isError: true,
          message: (strings) => strings.cannotReachGithubCheckYourInternet,
        );
      }
    } on HttpException {
      if (!_silentChecking) {
        _updateInfo = DesktopUpdateInfo(
          available: false,
          isError: true,
          message: (strings) => strings.cannotReachGithubCheckYourInternet,
        );
      }
    } catch (_) {
      if (!_silentChecking) {
        _updateInfo = DesktopUpdateInfo(
          available: false,
          isError: true,
          message: (strings) => strings.theReleaseInformationCouldNotBe,
        );
      }
    } finally {
      _phase = DesktopUpdatePhase.idle;
      _silentChecking = false;
      _safeNotify();
    }
  }

  Future<void> downloadAndInstallUpdate() async {
    if (busy) {
      return;
    }
    if (_isWorkBusy()) {
      _linkError = (strings) => strings.finishPatchingOrRecoveryBefore;
      _safeNotify();
      return;
    }
    final info = _updateInfo;
    final rawUrl = info?.downloadUrl;
    if (info == null || !info.available || rawUrl == null) {
      return;
    }
    final uri = _validateInitialDownloadUrl(rawUrl);
    if (uri == null) {
      _updateInfo = info.withError((strings) => strings.selfUpdateDownloadFailed);
      _safeNotify();
      return;
    }

    final bootstrapEnv = _readEnv(desktopBootstrapExeEnv)?.trim();
    if (bootstrapEnv == null ||
        bootstrapEnv.isEmpty ||
        !File(bootstrapEnv).existsSync()) {
      _linkError = null;
      var opened = false;
      try {
        opened = await _host.openUrl(uri.toString());
      } catch (_) {
        opened = false;
      }
      if (!opened) {
        _linkError = (strings) => strings.selfUpdateDownloadFailed;
      }
      _safeNotify();
      return;
    }

    final targetBootstrap = File(bootstrapEnv);
    File? downloadTemp;
    File? siblingTemp;
    File? helperExe;

    try {
      final updatesDir = _resolveUpdatesDir();
      await updatesDir.create(recursive: true);
      final nonce = DateTime.now().microsecondsSinceEpoch;
      final sep = Platform.pathSeparator;
      downloadTemp = File(
        '${updatesDir.path}${sep}download-$pid-$nonce.exe.part',
      );

      _phase = DesktopUpdatePhase.downloading;
      _linkError = null;
      _downloadProgress = 0;
      _progressMessage = (strings) => strings.downloadingUpdate;
      _safeNotify();

      var lastReportedPercent = -1;
      final receivedBytes = await _downloadFile(
        uri,
        downloadTemp,
        info.bytes,
        (received, total) {
          final effectiveTotal = (total != null && total > 0)
              ? total
              : info.bytes;
          if (effectiveTotal != null && effectiveTotal > 0) {
            final ratio = (received / effectiveTotal).clamp(0.0, 1.0);
            final percent = (ratio * 100).round();
            if (percent != lastReportedPercent) {
              lastReportedPercent = percent;
              _downloadProgress = ratio;
              _progressMessage = (strings) =>
                  strings.downloadingUpdateProgress(percent: '$percent');
              _safeNotify();
            }
          }
        },
      );

      if (receivedBytes <= 0 || receivedBytes > _maxAssetBytes) {
        throw const FormatException('invalid download size');
      }

      _phase = DesktopUpdatePhase.verifying;
      _downloadProgress = null;
      _progressMessage = (strings) => strings.verifyingUpdate;
      _safeNotify();

      final actualSize = await downloadTemp.length();
      if (info.bytes != null && actualSize != info.bytes) {
        _deleteQuietly(downloadTemp);
        _phase = DesktopUpdatePhase.idle;
        _progressMessage = null;
        _updateInfo = info.withError((strings) => strings.windowsUpdateVerifyFailed);
        _safeNotify();
        return;
      }

      final expectedSha = info.sha256?.trim().toLowerCase();
      if (expectedSha != null && expectedSha.isNotEmpty) {
        final actualSha = (await _bridge.sha256File(
          downloadTemp.path,
        )).trim().toLowerCase();
        if (actualSha != expectedSha) {
          _deleteQuietly(downloadTemp);
          _phase = DesktopUpdatePhase.idle;
          _progressMessage = null;
          _updateInfo = info.withError((strings) => strings.windowsUpdateVerifyFailed);
          _safeNotify();
          return;
        }
      }

      _phase = DesktopUpdatePhase.preparingRestart;
      _downloadProgress = null;
      _progressMessage = (strings) => strings.preparingUpdateRestart;
      _safeNotify();

      final targetDir = targetBootstrap.parent.path;
      final targetName = targetBootstrap.uri.pathSegments.isNotEmpty
          ? targetBootstrap.uri.pathSegments.last
          : 'hok-ace-patch-windows-x64.exe';
      siblingTemp = File(
        '$targetDir$sep.$targetName.update-$pid-$nonce.tmp',
      );
      await downloadTemp.copy(siblingTemp.path);
      _deleteQuietly(downloadTemp);
      downloadTemp = null;

      helperExe = File(
        '${updatesDir.path}${sep}update-helper-$pid-$nonce.exe',
      );
      await targetBootstrap.copy(helperExe.path);

      await _launchHelper(helperExe.path, <String>[
        desktopApplyUpdateFlag,
        siblingTemp.path,
        targetBootstrap.path,
      ]);

      await _host.setPreventClose(false);
      await _host.closeWindow();
    } catch (_) {
      _deleteQuietly(downloadTemp);
      _deleteQuietly(siblingTemp);
      _deleteQuietly(helperExe);
      final failedDuringDownload = _phase == DesktopUpdatePhase.downloading;
      _phase = DesktopUpdatePhase.idle;
      _downloadProgress = null;
      _progressMessage = null;
      _updateInfo = info.withError(
        failedDuringDownload
            ? (strings) => strings.selfUpdateDownloadFailed
            : (strings) => strings.windowsUpdateInstallFailed,
      );
      _safeNotify();
    }
  }

  DesktopUpdateInfo _mapParseResult(UpdateReleaseParse parsed) {
    switch (parsed.outcome) {
      case 'available':
        return DesktopUpdateInfo(
          available: true,
          isError: false,
          message: (strings) => strings.aNewerPatcherVersionIsAvailable,
          latestVersion: parsed.latestVersion,
          downloadUrl: parsed.downloadUrl,
          bytes: parsed.bytes,
          sha256: parsed.sha256,
          changelog: parsed.changelog,
        );
      case 'up_to_date':
        return DesktopUpdateInfo(
          available: false,
          isError: false,
          message: (strings) => strings.youHaveTheLatestPatcherVersion,
        );
      case 'newer_installed':
        return DesktopUpdateInfo(
          available: false,
          isError: false,
          message: (strings) => strings.yourPatcherVersionIsNewerThanThe,
        );
      case 'no_apk':
        return DesktopUpdateInfo(
          available: false,
          isError: true,
          message: (strings) => strings.aNewerReleaseHasNoDownloadableWindows,
        );
      default:
        return DesktopUpdateInfo(
          available: false,
          isError: true,
          message: (strings) => strings.theReleaseInformationCouldNotBe,
        );
    }
  }

  Directory _resolveUpdatesDir() {
    if (_updatesDirOverride != null) {
      return _updatesDirOverride;
    }
    final sep = Platform.pathSeparator;
    final localAppData = _readEnv('LOCALAPPDATA')?.trim();
    if (localAppData != null && localAppData.isNotEmpty) {
      return Directory(
        '$localAppData${sep}HOK ACE Language Patcher${sep}updates',
      );
    }
    final userProfile = _readEnv('USERPROFILE')?.trim();
    if (userProfile != null && userProfile.isNotEmpty) {
      return Directory(
        '$userProfile${sep}AppData${sep}Local${sep}HOK ACE Language Patcher${sep}updates',
      );
    }
    return Directory('${Directory.systemTemp.path}${sep}hok-ace-updates');
  }

  static Uri? _validateInitialDownloadUrl(String rawUrl) {
    if (!rawUrl.startsWith(desktopReleaseDownloadRoot)) {
      return null;
    }
    final uri = Uri.tryParse(rawUrl);
    if (uri == null ||
        uri.scheme != 'https' ||
        uri.host.toLowerCase() != 'github.com') {
      return null;
    }
    return uri;
  }

  static bool isAllowedDownloadUri(Uri uri) {
    return uri.scheme == 'https' &&
        _allowedDownloadHosts.contains(uri.host.toLowerCase());
  }

  static void _deleteQuietly(File? file) {
    if (file == null) {
      return;
    }
    try {
      if (file.existsSync()) {
        file.deleteSync();
      }
    } catch (_) {}
  }

  void _safeNotify() {
    if (!_disposed) {
      notifyListeners();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  static String? _defaultReadEnv(String key) => Platform.environment[key];

  static Future<void> _defaultLaunchHelper(
    String helperPath,
    List<String> args,
  ) async {
    await Process.start(
      helperPath,
      args,
      mode: ProcessStartMode.detached,
    );
  }

  static Future<DesktopHttpResponse> _defaultFetchRelease(Uri uri) async {
    final client = HttpClient()..connectionTimeout = _apiTimeout;
    try {
      final request = await client.getUrl(uri).timeout(_apiTimeout);
      request.headers.set(HttpHeaders.acceptHeader, 'application/vnd.github+json');
      request.headers.set(HttpHeaders.userAgentHeader, 'hok-ace-patch-windows');
      final response = await request.close().timeout(_apiTimeout);
      final bytes = <int>[];
      await for (final chunk in response.timeout(_apiTimeout)) {
        if (bytes.length + chunk.length > _maxApiResponseBytes) {
          throw const FormatException('release response too large');
        }
        bytes.addAll(chunk);
      }
      return DesktopHttpResponse(
        statusCode: response.statusCode,
        body: utf8.decode(bytes),
      );
    } finally {
      client.close(force: true);
    }
  }

  static Future<int> _defaultDownloadFile(
    Uri uri,
    File destination,
    int? expectedBytes,
    DesktopDownloadProgress onProgress,
  ) async {
    final client = HttpClient()
      ..connectionTimeout = _downloadConnectTimeout
      ..autoUncompress = false;
    try {
      var currentUri = uri;
      HttpClientResponse? response;
      for (var redirects = 0; redirects <= _maxRedirects; redirects++) {
        if (!isAllowedDownloadUri(currentUri)) {
          throw const HttpException('disallowed download host');
        }
        final request = await client
            .getUrl(currentUri)
            .timeout(_downloadConnectTimeout);
        request.followRedirects = false;
        request.headers.set(
          HttpHeaders.userAgentHeader,
          'hok-ace-patch-windows',
        );
        final candidate = await request
            .close()
            .timeout(_downloadConnectTimeout);
        if (candidate.isRedirect &&
            candidate.statusCode >= 300 &&
            candidate.statusCode < 400) {
          final location = candidate.headers.value(HttpHeaders.locationHeader);
          await candidate.drain<void>();
          if (location == null || location.isEmpty) {
            throw const HttpException('empty redirect location');
          }
          currentUri = currentUri.resolve(location);
          continue;
        }
        response = candidate;
        break;
      }
      if (response == null || response.statusCode != HttpStatus.ok) {
        throw HttpException(
          'unexpected download status ${response?.statusCode}',
        );
      }
      final contentLength = response.contentLength > 0
          ? response.contentLength
          : expectedBytes;
      if (contentLength != null && contentLength > _maxAssetBytes) {
        throw const FormatException('download exceeds size cap');
      }

      final sink = destination.openWrite();
      var received = 0;
      try {
        await for (final chunk in response.timeout(
          _downloadInactivityTimeout,
        )) {
          received += chunk.length;
          if (received > _maxAssetBytes) {
            throw const FormatException('download exceeds size cap');
          }
          sink.add(chunk);
          onProgress(received, contentLength);
        }
        await sink.flush();
      } finally {
        await sink.close();
      }
      return received;
    } finally {
      client.close(force: true);
    }
  }
}
