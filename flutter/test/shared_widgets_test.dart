import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:hokace_patcher/src/generated/strings.g.dart';
import 'package:hokace_patcher/src/generated/tokens.g.dart';
import 'package:hokace_patcher/src/ui/shared/ace_widgets.dart';

void main() {
  for (final selected in [false, true]) {
    testWidgets('choice tile shows press and focus, selected: $selected', (
      tester,
    ) async {
      final key = GlobalKey();
      var taps = 0;
      await tester.pumpWidget(
        MaterialApp(
          theme: aceTheme(),
          home: Scaffold(
            body: Center(
              child: RepaintBoundary(
                key: key,
                child: AceSurfaceCard(
                  child: AceChoiceTile(
                    title: 'Shizuku',
                    selected: selected,
                    enabled: true,
                    onTap: () => taps++,
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // A point on the tile's own fill: the ripple also leaks at its corners.
      final point =
          tester.getRect(find.byType(AceChoiceTile)).centerRight -
          const Offset(20, 0) -
          tester.getTopLeft(find.byKey(key));
      Future<int> fill() async {
        final boundary =
            key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final color = await tester.runAsync(() async {
          final image = await boundary.toImage();
          final bytes = await image.toByteData(
            format: ui.ImageByteFormat.rawRgba,
          );
          final offset =
              (point.dy.floor() * image.width + point.dx.floor()) * 4;
          image.dispose();
          return bytes!.getUint32(offset);
        });
        return color!;
      }

      final rest = await fill();
      final gesture = await tester.startGesture(
        tester.getCenter(find.text('Shizuku')),
      );
      await tester.pump(const Duration(milliseconds: 150));
      await tester.pump(const Duration(milliseconds: 200));
      expect(await fill(), isNot(equals(rest)), reason: 'pressed');
      await gesture.up();
      await tester.pumpAndSettle();
      expect(taps, 1);
      expect(await fill(), equals(rest), reason: 'released');

      FocusManager.instance.highlightStrategy =
          FocusHighlightStrategy.alwaysTraditional;
      addTearDown(
        () => FocusManager.instance.highlightStrategy =
            FocusHighlightStrategy.automatic,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(await fill(), isNot(equals(rest)), reason: 'focused');
    });
  }

  testWidgets('dialogs scroll to the end of a message that does not fit', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(360, 640);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        theme: aceTheme(),
        home: Builder(
          builder: (c) {
            context = c;
            return const SizedBox.expand();
          },
        ),
      ),
    );
    final message = List<String>.filled(30, 'Read this line first.').join('\n');

    Future<void> expectReadable() async {
      await tester.pumpAndSettle();
      final text = find.text(message);
      final button = find.byType(FilledButton);
      final paragraph = tester.renderObject<RenderParagraph>(text);
      expect(
        paragraph.size.height,
        greaterThanOrEqualTo(
          paragraph.getMaxIntrinsicHeight(paragraph.size.width),
        ),
      );
      expect(button.hitTestable(), findsOneWidget);
      expect(
        tester.getBottomLeft(text).dy,
        greaterThan(tester.getTopLeft(button).dy),
      );
      await tester.drag(find.byType(AlertDialog), const Offset(0, -5000));
      await tester.pumpAndSettle();
      expect(
        tester.getBottomLeft(text).dy,
        lessThanOrEqualTo(tester.getTopLeft(button).dy),
      );
      expect(button.hitTestable(), findsOneWidget);
      Navigator.of(context).pop();
      await tester.pumpAndSettle();
    }

    showAceConfirmDialog(
      context,
      title: 'Remove the translation?',
      message: message,
      confirmLabel: 'Remove',
      cancelLabel: 'Cancel',
    );
    await expectReadable();

    showAceMessageDialog(
      context: context,
      title: 'Please wait',
      message: message,
      confirmLabel: 'OK',
    );
    await expectReadable();
  });

  // DESIGN.md: focus changes the border. 3:1 against the fill it sits on.
  testWidgets('every button shows keyboard focus as a clear border', (
    tester,
  ) async {
    void none() {}
    final error = FilledButton.styleFrom(backgroundColor: AceColors.error);
    final buttons = <(String, Widget, Color)>[
      (
        'filled',
        FilledButton(onPressed: none, child: const Text('A')),
        AceColors.panelBottom,
      ),
      (
        'destructive',
        FilledButton(onPressed: none, style: error, child: const Text('A')),
        AceColors.error,
      ),
      (
        'outlined',
        OutlinedButton(onPressed: none, child: const Text('A')),
        AceColors.surface,
      ),
      (
        'text',
        TextButton(onPressed: none, child: const Text('A')),
        AceColors.card,
      ),
      (
        'choice',
        AceSegmentedButton(label: 'A', selected: false, onPressed: none),
        AceColors.surface,
      ),
      (
        'selected choice',
        AceSegmentedButton(label: 'A', selected: true, onPressed: none),
        AceColors.panelBottom,
      ),
    ];
    for (final (name, button, fill) in buttons) {
      await tester.pumpWidget(
        MaterialApp(
          key: ValueKey<String>(name),
          theme: aceTheme(),
          home: Scaffold(body: Center(child: button)),
        ),
      );
      BorderSide side() {
        final material = tester.widget<Material>(
          find
              .descendant(
                of: find.byWidget(button),
                matching: find.byType(Material),
              )
              .first,
        );
        return (material.shape! as OutlinedBorder).side;
      }

      final rest = side();
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      final focused = side();
      expect(focused.width, 2, reason: name);
      expect(focused, isNot(rest), reason: name);
      expect(_contrast(focused.color, fill), greaterThan(3), reason: name);
    }
  });

  testWidgets('the target switch shows keyboard focus as a clear border', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: aceTheme(),
        home: Scaffold(
          body: AceMasthead(
            strings: const AceStrings(AceLocale.en),
            coreVersion: '1',
            showTargetSwitch: true,
            onTargetChanged: (_) {},
          ),
        ),
      ),
    );
    Finder rings() => find.byWidgetPredicate(
      (widget) =>
          widget is DecoratedBox &&
          widget.position == DecorationPosition.foreground &&
          widget.decoration is BoxDecoration &&
          (widget.decoration as BoxDecoration).border?.top.width == 2,
    );
    expect(rings(), findsNothing);
    for (final label in ['PC', 'Android USB']) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      expect(rings(), findsOneWidget);
      expect(
        find.descendant(of: rings(), matching: find.text(label)),
        findsOneWidget,
      );
    }
  });

  testWidgets(
    'the activity log follows new lines until the player reads back',
    (tester) async {
      Future<void> show(int lines) async {
        await tester.pumpWidget(
          MaterialApp(
            theme: aceTheme(),
            home: Scaffold(
              body: AceActivityCard(
                title: 'Patching activity',
                text: [for (var i = 0; i < lines; i++) 'Line $i'].join('\n'),
              ),
            ),
          ),
        );
        await tester.pump();
      }

      await show(40);
      final position = tester
          .state<ScrollableState>(
            find
                .descendant(
                  of: find.byType(AceLogBox),
                  matching: find.byType(Scrollable),
                )
                .first,
          )
          .position;
      expect(position.maxScrollExtent, greaterThan(100));
      expect(position.pixels, position.maxScrollExtent);
      await show(41);
      expect(position.pixels, position.maxScrollExtent);

      position.jumpTo(50);
      await show(42);
      expect(position.pixels, 50);
    },
  );
}

double _contrast(Color a, Color b) {
  final (x, y) = (a.computeLuminance(), b.computeLuminance());
  return x > y ? (x + 0.05) / (y + 0.05) : (y + 0.05) / (x + 0.05);
}
