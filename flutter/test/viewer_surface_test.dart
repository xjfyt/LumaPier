import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:flutter_hbb/desktop/widgets/viewer_surface.dart';

void main() {
  testWidgets('Viewer pans locally and never delivers input to the desktop',
      (tester) async {
    var input = 0;
    var fullscreen = false;
    var disconnected = false;
    await tester.pumpWidget(MaterialApp(
      theme: ThemeData(useMaterial3: false),
      home: Scaffold(
        body: StatefulBuilder(builder: (context, setState) {
          return ViewerSurface(
            translate: (label) => label,
            fullscreen: fullscreen,
            onFullscreen: () => setState(() => fullscreen = !fullscreen),
            onDisconnect: () => disconnected = true,
            child: Listener(
              onPointerDown: (_) => input++,
              onPointerMove: (_) => input++,
              child: const ColoredBox(color: Colors.blue),
            ),
          );
        }),
      ),
    ));
    Future<void> press(String tooltip) async {
      await tester.tap(find.byTooltip(tooltip));
      await tester.pumpAndSettle();
    }

    Matrix4 transform() => tester
        .widget<InteractiveViewer>(find.byType(InteractiveViewer))
        .transformationController!
        .value;

    expect(find.text('100%'), findsOneWidget);
    await tester.tapAt(const Offset(300, 200));
    await press('Zoom in');
    expect(find.text('125%'), findsOneWidget);
    final x = transform().getTranslation().x;
    await tester.dragFrom(const Offset(300, 200), const Offset(60, 20));
    await tester.pumpAndSettle();
    expect(transform().getTranslation().x, greaterThan(x));
    await press('Pan image');
    final locked = transform().clone();
    await tester.dragFrom(const Offset(300, 200), const Offset(-60, -20));
    await tester.pumpAndSettle();
    expect(transform(), locked);
    expect(input, 0);
    await press('Zoom out');
    expect(find.text('100%'), findsOneWidget);
    await press('Zoom in');
    await press('Scale adaptive');
    expect(transform(), Matrix4.identity());
    await press('Fullscreen');
    expect(fullscreen, isTrue);
    await press('Exit Fullscreen');
    expect(fullscreen, isFalse);
    await press('Disconnect');
    expect(disconnected, isTrue);
    expect(input, 0);
  });

  testWidgets('Floating controls fit narrow windows', (tester) async {
    await tester.pumpWidget(MaterialApp(
      home: Center(
        child: SizedBox(
          width: 220,
          height: 180,
          child: ViewerSurface(
            translate: (label) => label,
            fullscreen: false,
            onFullscreen: () {},
            onDisconnect: () {},
            child: const SizedBox.expand(),
          ),
        ),
      ),
    ));
    final bounds = tester.getRect(find.byType(ViewerSurface));
    expect(
        bounds.contains(tester.getCenter(find.byTooltip('Pan image'))), isTrue);
    expect(bounds.contains(tester.getCenter(find.byTooltip('Disconnect'))),
        isTrue);
    expect(tester.takeException(), isNull);
  });
}
