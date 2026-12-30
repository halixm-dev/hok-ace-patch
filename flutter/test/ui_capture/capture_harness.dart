import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:hokace_patcher/src/android/android_controller.dart';
import 'package:hokace_patcher/src/app/hok_ace_app.dart';
import 'package:hokace_patcher/src/bridge/bridge_client.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/generated/tokens.g.dart';
import 'package:hokace_patcher/src/platform/windows_host.dart';
import 'package:hokace_patcher/src/settings/app_settings.dart';
import 'package:hokace_patcher/src/support/desktop_log.dart';
import 'package:hokace_patcher/src/support/patcher_log.dart';
import 'package:hokace_patcher/src/ui/status_shell_screen.dart';
import 'package:hokace_patcher/src/usb/adb_driver.dart';

const bool kCaptureEnabled = bool.fromEnvironment('HOKACE_UI_CAPTURE');
const String kCaptureOutOverride = String.fromEnvironment(
  'HOKACE_UI_CAPTURE_OUT',
);

const List<String> kCaptureFolders = <String>['pc', 'usb', 'android', 'shell'];

const Map<String, List<String>> _kFontFamilies = <String, List<String>>{
  'Barlow Condensed': <String>[
    'BarlowCondensed-Bold.ttf',
    'BarlowCondensed-ExtraBold.ttf',
  ],
  'Barlow': <String>[
    'Barlow-Regular.ttf',
    'Barlow-Medium.ttf',
    'Barlow-SemiBold.ttf',
    'Barlow-Bold.ttf',
  ],
  'Ace Heading': <String>[
    'AceHeading-Bold.ttf',
  ],
  'Commissioner': <String>[
    'Commissioner-Regular.ttf',
    'Commissioner-SemiBold.ttf',
  ],
  'Fragment Mono': <String>[
    'FragmentMono-Regular.ttf',
  ],
};

class CaptureShot {
  const CaptureShot({
    required this.id,
    required this.title,
    required this.description,
    required this.platform,
    required this.locale,
    required this.routeState,
    required this.logicalWidth,
    required this.logicalHeight,
    required this.pixelWidth,
    required this.pixelHeight,
    required this.relativePath,
    this.isFullPage = false,
  });

  final String id;
  final String title;
  final String description;
  final String platform;
  final String locale;
  final String routeState;
  final double logicalWidth;
  final double logicalHeight;
  final int pixelWidth;
  final int pixelHeight;
  final String relativePath;
  final bool isFullPage;

  Map<String, dynamic> toJson() => <String, dynamic>{
        'id': id,
        'title': title,
        'description': description,
        'platform': platform,
        'locale': locale,
        'routeState': routeState,
        'logicalSize': <String, num>{
          'width': logicalWidth,
          'height': logicalHeight,
        },
        'pixelSize': <String, int>{
          'width': pixelWidth,
          'height': pixelHeight,
        },
        'file': relativePath,
        'isFullPage': isFullPage,
      };
}

class CaptureSession {
  static Directory? _outputDir;
  static final List<CaptureShot> _shots = <CaptureShot>[];
  static bool _fontsLoaded = false;

  static Directory get outputDir {
    final existing = _outputDir;
    if (existing != null) {
      return existing;
    }
    final raw = kCaptureOutOverride.trim().isNotEmpty
        ? kCaptureOutOverride.trim()
        : 'build/ui_screenshots';
    final dir = Directory(raw);
    _outputDir = dir;
    return dir;
  }

  static void prepareOutputDir() {
    _shots.clear();
    final dir = outputDir;
    if (!dir.existsSync()) {
      dir.createSync(recursive: true);
    }
    for (final name in const <String>['manifest.json', 'index.html']) {
      final file = File('${dir.path}${Platform.pathSeparator}$name');
      if (file.existsSync()) {
        file.deleteSync();
      }
    }
    for (final folder in kCaptureFolders) {
      final sub = Directory('${dir.path}${Platform.pathSeparator}$folder');
      if (sub.existsSync()) {
        for (final entry in sub.listSync()) {
          if (entry is File && entry.path.toLowerCase().endsWith('.png')) {
            entry.deleteSync();
          }
        }
      } else {
        sub.createSync(recursive: true);
      }
    }
  }

  static Future<void> loadCaptureFonts() async {
    if (_fontsLoaded) {
      return;
    }
    for (final entry in _kFontFamilies.entries) {
      final loader = FontLoader(entry.key);
      for (final fileName in entry.value) {
        final file = _findFontFile(fileName);
        if (file == null) {
          throw StateError(
            'Could not find font file $fileName in ../resources/fonts/ or assets/fonts/.',
          );
        }
        final bytes = file.readAsBytesSync();
        loader.addFont(
          Future<ByteData>.value(ByteData.sublistView(bytes)),
        );
      }
      await loader.load();
    }

    final materialIconsFile = _findMaterialIconsFont();
    if (materialIconsFile == null) {
      throw StateError(
        'Could not locate MaterialIcons-Regular.otf in the Flutter SDK '
        '(checked FLUTTER_ROOT and ancestors of Platform.resolvedExecutable: '
        '${Platform.resolvedExecutable}).',
      );
    }
    final iconBytes = materialIconsFile.readAsBytesSync();
    final iconLoader = FontLoader('MaterialIcons')
      ..addFont(Future<ByteData>.value(ByteData.sublistView(iconBytes)));
    await iconLoader.load();

    _fontsLoaded = true;
  }

  static File? _findFontFile(String fileName) {
    final candidates = <String>[
      '../resources/fonts/$fileName',
      'assets/fonts/$fileName',
    ];
    for (final candidate in candidates) {
      final file = File(candidate);
      if (file.existsSync()) {
        return file;
      }
    }
    return null;
  }

  static File? _findMaterialIconsFont() {
    const relativePaths = <String>[
      'bin/cache/artifacts/material_fonts/materialicons-regular.otf',
      'bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
    ];

    final roots = <Directory>[];
    final envRoot = Platform.environment['FLUTTER_ROOT'];
    if (envRoot != null && envRoot.trim().isNotEmpty) {
      roots.add(Directory(envRoot.trim()));
    }

    var current = File(Platform.resolvedExecutable).parent;
    for (var i = 0; i < 8; i++) {
      roots.add(current);
      final parent = current.parent;
      if (parent.path == current.path) {
        break;
      }
      current = parent;
    }

    for (final root in roots) {
      for (final rel in relativePaths) {
        final file = File('${root.path}${Platform.pathSeparator}$rel');
        if (file.existsSync()) {
          return file;
        }
      }
    }
    return null;
  }

  static void record(CaptureShot shot) {
    _shots.add(shot);
  }

  static Future<void> writeManifestAndGallery() async {
    final dir = outputDir;
    if (!dir.existsSync()) {
      dir.createSync(recursive: true);
    }

    final manifest = <String, dynamic>{
      'generatedAt': DateTime.now().toUtc().toIso8601String(),
      'count': _shots.length,
      'shots': _shots.map((s) => s.toJson()).toList(),
    };
    final manifestFile = File('${dir.path}${Platform.pathSeparator}manifest.json');
    await manifestFile.writeAsString(
      const JsonEncoder.withIndent('  ').convert(manifest),
    );

    final htmlFile = File('${dir.path}${Platform.pathSeparator}index.html');
    await htmlFile.writeAsString(_buildGalleryHtml(_shots));
  }
}

Widget buildCaptureHokAceApp({
  required BridgeClient bridge,
  required HostPlatform host,
  required AppSettingsStore settings,
  required AppEnvironment environment,
  required AppTarget initialTarget,
  AceLocale initialLocale = AceLocale.en,
  AdbDriverInstaller? usbDriverInstaller,
  AndroidHostClient? androidHost,
  DesktopLog? desktopLog,
}) {
  return HokAceApp(
    bridge: bridge,
    host: host,
    settings: settings,
    environment: environment,
    usbDriverInstaller: usbDriverInstaller,
    androidHost: androidHost,
    // Released builds know the relay, so the scenes show Send log; nothing is written or sent.
    desktopLog:
        desktopLog ??
        DesktopLog(
          stateDir: r'\\?\none',
          appVersion: environment.appVersion,
          relay: const LogRelay(address: 'https://relay.test/'),
        ),
    initialLocale: initialLocale,
    initialTarget: initialTarget,
  );
}

Widget buildCaptureShellApp({
  required BridgeClient bridge,
  required AceLocale locale,
  AndroidController? androidController,
  AppTarget target = AppTarget.phone,
  ValueChanged<AceLocale>? onLocaleChanged,
}) {
  final strings = AceStrings(locale);
  return MaterialApp(
    debugShowCheckedModeBanner: false,
    title: strings.communityPatcherHokAce,
    theme: aceTheme(),
    locale: Locale(locale.code),
    supportedLocales: const <Locale>[Locale('en'), Locale('id')],
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    home: StatusShellScreen(
      bridge: bridge,
      strings: strings,
      locale: locale,
      onLocaleChanged: onLocaleChanged ?? (_) {},
      target: target,
      androidController: androidController,
    ),
  );
}

Future<void> captureScenario({
  required WidgetTester tester,
  required String id,
  required String folder,
  required String title,
  required String description,
  required TargetPlatform platform,
  required AceLocale locale,
  required String routeState,
  required Size logicalSize,
  double dpr = 2.0,
  required Widget Function() builder,
  Future<void> Function(WidgetTester tester)? act,
  Duration settleDuration = const Duration(milliseconds: 200),
  bool captureFullPage = false,
  Future<void> Function(WidgetTester tester)? beforeUnmount,
  Future<void> Function()? onCleanup,
}) async {
  final boundaryKey = GlobalKey();
  final recordedErrors = <FlutterErrorDetails>[];
  final previousOnError = FlutterError.onError;

  debugDefaultTargetPlatformOverride = platform;
  tester.view.devicePixelRatio = dpr;
  tester.view.physicalSize = logicalSize * dpr;

  FlutterError.onError = (FlutterErrorDetails details) {
    recordedErrors.add(details);
  };

  try {
    await tester.pumpWidget(
      RepaintBoundary(
        key: boundaryKey,
        child: builder(),
      ),
    );
    await tester.pump();
    await tester.pump(settleDuration);

    if (act != null) {
      await act(tester);
      await tester.pump();
      // Let route/dialog entrance animations finish without pumpAndSettle(),
      // which would time out on busy screens with indeterminate progress.
      await tester.pump(const Duration(milliseconds: 500));
    }

    _assertNoErrors(id, tester, recordedErrors);

    await _captureBoundaryToFile(
      tester: tester,
      boundaryKey: boundaryKey,
      id: id,
      folder: folder,
      title: title,
      description: description,
      platform: folder,
      locale: locale.code,
      routeState: routeState,
      logicalSize: logicalSize,
      dpr: dpr,
      isFullPage: false,
    );

    if (captureFullPage) {
      final maxExtent = _maxVerticalScrollExtent(tester);
      if (maxExtent > 1.0) {
        final fullSize = Size(
          logicalSize.width,
          (logicalSize.height + maxExtent).ceilToDouble(),
        );
        tester.view.physicalSize = fullSize * dpr;
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 100));
        _assertNoErrors('${id}_full', tester, recordedErrors);

        await _captureBoundaryToFile(
          tester: tester,
          boundaryKey: boundaryKey,
          id: '${id}_full',
          folder: folder,
          title: '$title (full page)',
          description: description,
          platform: folder,
          locale: locale.code,
          routeState: routeState,
          logicalSize: fullSize,
          dpr: dpr,
          isFullPage: true,
        );
      }
    }
  } finally {
    try {
      if (beforeUnmount != null) {
        await beforeUnmount(tester);
      }
    } finally {
      try {
        // Unmount widget tree before resetting view so periodic timers cancel cleanly.
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump();
        if (onCleanup != null) {
          await tester.runAsync(onCleanup);
        }
      } finally {
        FlutterError.onError = previousOnError;
        tester.view.resetPhysicalSize();
        tester.view.resetDevicePixelRatio();
        debugDefaultTargetPlatformOverride = null;
      }
    }
  }
}

void _assertNoErrors(
  String id,
  WidgetTester tester,
  List<FlutterErrorDetails> recordedErrors,
) {
  final dynamic caught = tester.takeException();
  if (caught != null) {
    throw TestFailure('[$id] Unexpected exception during capture: $caught');
  }
  if (recordedErrors.isNotEmpty) {
    final summary = recordedErrors
        .map((e) => e.exceptionAsString())
        .join('\n---\n');
    recordedErrors.clear();
    throw TestFailure('[$id] FlutterError(s) during capture:\n$summary');
  }
}

double _maxVerticalScrollExtent(WidgetTester tester) {
  var maxExtent = 0.0;
  for (final element in find.byType(Scrollable).evaluate()) {
    final state = (element as StatefulElement).state;
    if (state is ScrollableState) {
      final pos = state.position;
      if (pos.axis == Axis.vertical && pos.hasContentDimensions) {
        if (pos.maxScrollExtent > maxExtent) {
          maxExtent = pos.maxScrollExtent;
        }
      }
    }
  }
  return maxExtent;
}

Future<void> _captureBoundaryToFile({
  required WidgetTester tester,
  required GlobalKey boundaryKey,
  required String id,
  required String folder,
  required String title,
  required String description,
  required String platform,
  required String locale,
  required String routeState,
  required Size logicalSize,
  required double dpr,
  required bool isFullPage,
}) async {
  final relPath = '$folder/$id.png';
  final outPath =
      '${CaptureSession.outputDir.path}${Platform.pathSeparator}$folder${Platform.pathSeparator}$id.png';

  final boundary =
      boundaryKey.currentContext?.findRenderObject() as RenderRepaintBoundary?;
  if (boundary == null) {
    throw TestFailure('[$id] Could not find RenderRepaintBoundary to capture.');
  }

  final bytes = await tester.runAsync<Uint8List>(() async {
    final image = await boundary.toImage(pixelRatio: dpr);
    try {
      final byteData = await image.toByteData(format: ui.ImageByteFormat.png);
      if (byteData == null) {
        throw StateError('[$id] toByteData returned null.');
      }
      return byteData.buffer.asUint8List();
    } finally {
      image.dispose();
    }
  });

  if (bytes == null || bytes.isEmpty) {
    throw TestFailure('[$id] Captured PNG bytes were empty.');
  }

  final file = File(outPath);
  if (!file.parent.existsSync()) {
    file.parent.createSync(recursive: true);
  }
  file.writeAsBytesSync(bytes, flush: true);

  CaptureSession.record(
    CaptureShot(
      id: id,
      title: title,
      description: description,
      platform: platform,
      locale: locale,
      routeState: routeState,
      logicalWidth: logicalSize.width,
      logicalHeight: logicalSize.height,
      pixelWidth: (logicalSize.width * dpr).round(),
      pixelHeight: (logicalSize.height * dpr).round(),
      relativePath: relPath,
      isFullPage: isFullPage,
    ),
  );
}

String _escapeHtml(String value) => const HtmlEscape(HtmlEscapeMode.element)
    .convert(value)
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');

String _buildGalleryHtml(List<CaptureShot> shots) {
  final buffer = StringBuffer();
  buffer.writeln('<!DOCTYPE html>');
  buffer.writeln('<html lang="en">');
  buffer.writeln('<head>');
  buffer.writeln('<meta charset="utf-8">');
  buffer.writeln(
    '<meta name="viewport" content="width=device-width, initial-scale=1">',
  );
  buffer.writeln('<title>HOK ACE Patcher — UI Screenshot Gallery</title>');
  buffer.writeln('<style>');
  buffer.writeln('''
:root {
  color-scheme: dark;
  --bg: #0f1116;
  --card: #181c24;
  --border: #2a3140;
  --text: #eef1f6;
  --muted: #9aa4b2;
  --accent: #f0b949;
  --badge-bg: #232a38;
}
* { box-sizing: border-box; }
body {
  margin: 0;
  padding: 24px;
  font-family: system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
  background: var(--bg);
  color: var(--text);
}
header {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 20px;
  padding-bottom: 16px;
  border-bottom: 1px solid var(--border);
}
h1 { margin: 0; font-size: 20px; letter-spacing: 0.02em; }
.meta-count { color: var(--muted); font-size: 13px; margin-top: 4px; }
.controls {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  align-items: center;
}
select, input[type="search"] {
  background: var(--card);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 8px 12px;
  font-size: 13px;
}
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
  gap: 18px;
}
.card {
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 12px;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}
.card.hidden { display: none; }
.thumb-wrap {
  background: #090b0f;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 10px;
  border-bottom: 1px solid var(--border);
  max-height: 360px;
  overflow: hidden;
}
.thumb-wrap a {
  display: block;
  max-width: 100%;
  max-height: 340px;
}
.thumb-wrap img {
  max-width: 100%;
  max-height: 340px;
  object-fit: contain;
  display: block;
  border-radius: 4px;
}
.info { padding: 14px; display: flex; flex-direction: column; gap: 6px; }
.title { font-weight: 600; font-size: 14px; margin: 0; }
.desc { color: var(--muted); font-size: 12px; margin: 0; line-height: 1.4; }
.badges { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 4px; }
.badge {
  background: var(--badge-bg);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 2px 7px;
  font-size: 11px;
  color: var(--text);
}
.badge.platform { color: var(--accent); border-color: rgba(240,185,73,0.35); }
.badge.full { color: #8fd3ff; border-color: rgba(143,211,255,0.35); }
.toggle { display: flex; align-items: center; gap: 6px; color: var(--muted); font-size: 13px; }
.dim { color: var(--muted); font-size: 11px; margin-top: 2px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
''');
  buffer.writeln('</style>');
  buffer.writeln('</head>');
  buffer.writeln('<body>');
  buffer.writeln('<header>');
  buffer.writeln('<div>');
  buffer.writeln('<h1>HOK ACE Patcher — UI Screenshot Gallery</h1>');
  buffer.writeln(
    '<div class="meta-count" id="visible-count">${shots.length} screenshots captured</div>',
  );
  buffer.writeln('</div>');
  buffer.writeln('<div class="controls">');
  buffer.writeln('<select id="platform-filter" aria-label="Platform">');
  buffer.writeln('<option value="all">All platforms</option>');
  buffer.writeln('<option value="pc">PC (Windows)</option>');
  buffer.writeln('<option value="usb">USB (Windows)</option>');
  buffer.writeln('<option value="android">Android</option>');
  buffer.writeln('<option value="shell">Fallback Shell</option>');
  buffer.writeln('</select>');
  buffer.writeln('<select id="locale-filter" aria-label="Locale">');
  buffer.writeln('<option value="all">All locales</option>');
  buffer.writeln('<option value="en">EN</option>');
  buffer.writeln('<option value="id">ID</option>');
  buffer.writeln('</select>');
  buffer.writeln(
    '<input type="search" id="search-input" placeholder="Filter by title or route...">',
  );
  buffer.writeln(
    '<label class="toggle"><input type="checkbox" id="full-filter"> Full page only</label>',
  );
  buffer.writeln('</div>');
  buffer.writeln('</header>');
  buffer.writeln('<main class="grid" id="gallery">');

  for (final shot in shots) {
    final safeId = _escapeHtml(shot.id);
    final safeTitle = _escapeHtml(shot.title);
    final safeDesc = _escapeHtml(shot.description);
    final safePlatform = _escapeHtml(shot.platform);
    final safeLocale = _escapeHtml(shot.locale);
    final safeRoute = _escapeHtml(shot.routeState);
    final safePath = _escapeHtml(shot.relativePath);
    final logicalLabel =
        '${shot.logicalWidth.round()}x${shot.logicalHeight.round()}';
    final pixelLabel = '${shot.pixelWidth}x${shot.pixelHeight}px';

    buffer.writeln(
      '<article class="card" data-platform="$safePlatform" data-locale="$safeLocale" data-full="${shot.isFullPage}" data-search="${_escapeHtml('${shot.id} ${shot.title} ${shot.description} ${shot.routeState}'.toLowerCase())}">',
    );
    buffer.writeln('<div class="thumb-wrap">');
    buffer.writeln(
      '<a href="$safePath" target="_blank" rel="noopener"><img src="$safePath" alt="$safeTitle" loading="lazy"></a>',
    );
    buffer.writeln('</div>');
    buffer.writeln('<div class="info">');
    buffer.writeln('<h2 class="title">$safeTitle</h2>');
    buffer.writeln('<p class="desc">$safeDesc</p>');
    buffer.writeln('<div class="badges">');
    buffer.writeln('<span class="badge platform">$safePlatform</span>');
    buffer.writeln('<span class="badge">${safeLocale.toUpperCase()}</span>');
    buffer.writeln('<span class="badge">$safeRoute</span>');
    if (shot.isFullPage) {
      buffer.writeln('<span class="badge full">full page</span>');
    }
    buffer.writeln('</div>');
    buffer.writeln(
      '<div class="dim">$safeId &middot; $logicalLabel &middot; $pixelLabel</div>',
    );
    buffer.writeln('</div>');
    buffer.writeln('</article>');
  }

  buffer.writeln('</main>');
  buffer.writeln('<script>');
  buffer.writeln('''
(function () {
  var pf = document.getElementById('platform-filter');
  var lf = document.getElementById('locale-filter');
  var si = document.getElementById('search-input');
  var ff = document.getElementById('full-filter');
  var cards = Array.prototype.slice.call(document.querySelectorAll('.card'));
  var countEl = document.getElementById('visible-count');
  function apply() {
    var p = pf.value;
    var l = lf.value;
    var q = si.value.trim().toLowerCase();
    var fullOnly = ff.checked;
    var shown = 0;
    cards.forEach(function (card) {
      var match = (p === 'all' || card.dataset.platform === p) &&
                  (l === 'all' || card.dataset.locale === l) &&
                  (!fullOnly || card.dataset.full === 'true') &&
                  (!q || (card.dataset.search || '').indexOf(q) !== -1);
      card.classList.toggle('hidden', !match);
      if (match) shown += 1;
    });
    countEl.textContent = shown + ' of ' + cards.length + ' screenshots shown';
  }
  pf.addEventListener('change', apply);
  lf.addEventListener('change', apply);
  ff.addEventListener('change', apply);
  si.addEventListener('input', apply);
})();
''');
  buffer.writeln('</script>');
  buffer.writeln('</body>');
  buffer.writeln('</html>');
  return buffer.toString();
}
