import 'package:flutter/material.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_touch.dart';
import 'package:flutter_test/flutter_test.dart';

class _Desktop extends DesktopViewerService {
  final events = <String>[];
  final positions = <Offset>[];
  bool _allowed = true;

  @override
  bool get controlling => _allowed;

  void allow(bool value) {
    _allowed = value;
    notifyListeners();
  }

  @override
  void move(double x, double y) {
    positions.add(Offset(x, y));
    events.add('move');
  }

  @override
  void button(double x, double y, int button, bool down) {
    positions.add(Offset(x, y));
    events.add('$button ${down ? 'down' : 'up'}');
  }

  @override
  void scroll(double x, double y, int delta) => events.add('wheel $delta');

  @override
  void release() => events.add('release');
}

void main() {
  late _Desktop desktop;
  late TransformationController transform;
  setUp(() {
    desktop = _Desktop();
    transform = TransformationController();
  });
  tearDown(() {
    desktop.dispose();
    transform.dispose();
  });

  Widget canvas(
          {bool enabled = true,
          Size source = const Size(1920, 960),
          double width = 400}) =>
      MediaQuery(
        data: const MediaQueryData(devicePixelRatio: 2),
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: width,
            height: 400,
            child: ViewerTouch(
              service: desktop,
              sourceSize: source,
              transform: transform,
              enabled: enabled,
              child: const ColoredBox(color: Colors.black),
            ),
          ),
        ),
      );

  testWidgets(
      'contain fit ignores black bars and reaches the last physical pixel',
      (tester) async {
    await tester.pumpWidget(canvas());
    await tester.tapAt(const Offset(0, 99.9));
    await tester.tapAt(const Offset(200, 300));
    final edge = await tester.startGesture(const Offset(10, 100));
    await tester.pumpWidget(canvas(source: const Size(1920, 959)));
    await edge.moveTo(const Offset(10, 120));
    await edge.up();
    await tester.pumpWidget(canvas());
    expect(desktop.events, isEmpty);
    await tester.tapAt(const Offset(0, 100));
    await tester.tapAt(const Offset(399.5, 299.5));
    expect(desktop.positions,
        [Offset.zero, Offset.zero, const Offset(1, 1), const Offset(1, 1)]);
    transform.value = Matrix4.identity()
      ..translate(-100.0, -200.0)
      ..scale(2.0);
    await tester.pump();
    await tester.tapAt(const Offset(100, 160));
    expect(desktop.positions.last.dx, closeTo(200 / 799.5, 1e-8));
    expect(desktop.positions.last.dy, closeTo(160 / 399.5, 1e-8));
    expect(
        desktop.events, ['0 down', '0 up', '0 down', '0 up', '0 down', '0 up']);
    await tester.pumpWidget(canvas(source: const Size(1440, 720)));
    expect(transform.value.getMaxScaleOnAxis(), 2);
    await tester.pumpWidget(canvas(width: 600));
    expect(transform.value.isIdentity(), isTrue);
    transform.value = Matrix4.diagonal3Values(2, 2, 1);
    await tester.pumpWidget(canvas(width: 600, source: const Size(720, 1440)));
    expect(transform.value.isIdentity(), isTrue);
  });

  testWidgets('hold, drag and interrupted gestures never leave a button down',
      (tester) async {
    await tester.pumpWidget(canvas());
    const start = Offset(100, 160);
    final hold = await tester.startGesture(start);
    await tester.pump(const Duration(milliseconds: 550));
    await hold.up();
    expect(desktop.events, ['1 down', '1 up']);
    final revoked = await tester.startGesture(start);
    desktop.allow(false);
    desktop.allow(true);
    await tester.pump(const Duration(milliseconds: 550));
    await revoked.up();
    expect(desktop.events, ['1 down', '1 up']);

    for (final interrupt in [
      'up',
      'cancel',
      'bar',
      'second',
      'revoke',
      'overlay',
      'background'
    ]) {
      desktop.events.clear();
      await tester.pumpWidget(canvas());
      final drag = await tester.startGesture(start);
      await drag.moveBy(const Offset(20, 20));
      await tester.pumpWidget(canvas()); // A new frame must not stop the drag.
      switch (interrupt) {
        case 'cancel':
          await drag.cancel();
        case 'bar':
          await drag.moveTo(const Offset(180, 305));
        case 'second':
          final second = await tester.startGesture(const Offset(270, 190));
          await second.up();
        case 'revoke':
          desktop.allow(false);
          desktop.allow(true);
        case 'overlay':
          await tester.pumpWidget(canvas(enabled: false));
        case 'background':
          tester.binding
              .handleAppLifecycleStateChanged(AppLifecycleState.inactive);
          tester.binding
              .handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      }
      if (interrupt != 'cancel') await drag.up();
      expect(desktop.events,
          ['0 down', 'move', interrupt == 'up' ? '0 up' : 'release'],
          reason: interrupt);
    }
  });

  testWidgets('two-finger scroll and local zoom stay separate from clicks',
      (tester) async {
    await tester.pumpWidget(canvas());
    final a = await tester.startGesture(const Offset(100, 150), pointer: 1);
    final b = await tester.startGesture(const Offset(300, 150), pointer: 2);
    await a.moveBy(const Offset(0, 60));
    await b.moveBy(const Offset(0, 60));
    await tester.pump();
    await a.moveBy(const Offset(0, -100));
    await b.moveBy(const Offset(0, -100));
    await b.up();
    await a.up();
    expect(desktop.events, ['wheel 1', 'wheel -1']);
    expect(transform.value.isIdentity(), isTrue);

    for (final granted in [true, false]) {
      desktop.events.clear();
      desktop.allow(granted);
      transform.value = Matrix4.identity();
      await tester.pump();
      final left =
          await tester.startGesture(const Offset(150, 200), pointer: 1);
      final right =
          await tester.startGesture(const Offset(250, 200), pointer: 2);
      await left.moveBy(const Offset(-50, 0));
      await right.moveBy(const Offset(50, 0));
      await tester.pump();
      expect(transform.value.getMaxScaleOnAxis(), 2);
      expect(transform.toScene(const Offset(200, 200)), const Offset(200, 200));
      await left.up();
      await right.up();
      if (!granted) {
        await tester.tapAt(const Offset(100, 200));
        await tester.dragFrom(const Offset(110, 200), const Offset(50, 0));
        expect(transform.toScene(const Offset(200, 200)).dx, lessThan(200));
      }
      expect(desktop.events, isEmpty);
    }
  });
}
