import 'package:flutter/material.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_session.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_touch.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

class _Desktop extends DesktopViewerService {
  final events = <String>[];
  final positions = <Offset>[];
  bool _allowed = true;

  @override
  bool get controlRequested => true;
  @override
  bool negotiating = false;
  @override
  bool get previewing => negotiating && frame != null;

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
          bool touchpad = false,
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
              touchpad: touchpad,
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

  testWidgets('touchpad moves without pressing and clicks at the local pointer',
      (tester) async {
    await tester.pumpWidget(canvas(touchpad: true));
    final swipe = await tester.startGesture(const Offset(20, 150));
    await swipe.moveBy(const Offset(40, 20));
    await swipe.up();
    expect(desktop.events, ['move']);
    final point = desktop.positions.single;
    expect(point.dx, closeTo(.6, .001));
    expect(point.dy, closeTo(.6, .001));
    await tester.tapAt(const Offset(360, 240));
    final hold = await tester.startGesture(const Offset(120, 200));
    await tester.pump(const Duration(milliseconds: 550));
    await hold.up();
    expect(desktop.events, ['move', '0 down', '0 up', '1 down', '1 up']);
    expect(desktop.positions, everyElement(point));

    // Pan to the far right, taking the old click target off screen.
    transform.value = Matrix4.identity()
      ..translate(-1200.0, -600.0)
      ..scale(4.0);
    await tester.pump();
    await tester.tapAt(const Offset(360, 240));
    expect(desktop.positions.last.dx, closeTo(1200 / 1599.5, 1e-8));
  });

  testWidgets('preview has no input tools until the control path is ready',
      (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    desktop.phase = ViewerPhase.watching;
    desktop.negotiating = true;
    desktop.latestFrame.value = img.encodeJpg(img.Image(width: 16, height: 8));
    Widget session() => MaterialApp(home: ViewerSession(service: desktop));
    await tester.pumpWidget(session());
    expect(find.text('中转预览 · 尝试直连'), findsOneWidget);
    expect(find.byTooltip('操作方式'), findsNothing);
    expect(find.byTooltip('键盘与快捷键'), findsNothing);
    desktop.negotiating = false;
    await tester.pumpWidget(session());
    await tester.tap(find.byTooltip('操作方式'));
    await tester.pumpAndSettle();
    expect(find.textContaining('双指轻点在两指中间右击'), findsOneWidget);
    await tester.tap(find.text('触控板'));
    await tester.pumpAndSettle();
    expect(find.textContaining('双指轻点在指针处右击'), findsOneWidget);
    await tester.tap(find.byTooltip('关闭详情'));
    await tester.pumpAndSettle();
    expect(find.text('触控板 · 站点中转'), findsOneWidget);
    await tester.tap(find.byTooltip('暂停操作'));
    await tester.pumpAndSettle();
    expect(find.text('操作已暂停 · 站点中转'), findsOneWidget);
    expect(
        tester.widget<ViewerTouch>(find.byType(ViewerTouch)).enabled, isFalse);
  });

  testWidgets(
      'touchpad drag releases on mode change and cannot outlive control',
      (tester) async {
    await tester.pumpWidget(canvas(touchpad: true));
    final drag = await tester.startGesture(const Offset(20, 150));
    await tester.pump(const Duration(milliseconds: 550));
    await drag.moveBy(const Offset(30, 0));
    expect(desktop.events, ['0 down', 'move']);
    expect(desktop.positions.first, const Offset(.5, .5));
    await tester.pumpWidget(canvas());
    await drag.up();
    expect(desktop.events.last, 'release');
    desktop.events.clear();
    await tester.pumpWidget(canvas(touchpad: true));
    final hold = await tester.startGesture(const Offset(120, 200));
    desktop.allow(false);
    await tester.pump(const Duration(milliseconds: 550));
    await hold.up();
    await tester.tapAt(const Offset(200, 190));
    expect(desktop.events, isEmpty);
  });

  testWidgets(
      'two fingers click only after both lift at the midpoint or cursor',
      (tester) async {
    for (final touchpad in [false, true]) {
      await tester.pumpWidget(canvas(touchpad: touchpad));
      if (touchpad) {
        final pointer = await tester.startGesture(const Offset(20, 160));
        await pointer.moveBy(const Offset(36, 16));
        await pointer.up();
      }
      final target = touchpad
          ? desktop.positions.last
          : const Offset(150 / 399.5, 80 / 199.5);
      desktop.events.clear();
      desktop.positions.clear();
      final a = await tester.startGesture(const Offset(100, 160));
      final b = await tester.startGesture(const Offset(200, 200));
      await a.moveBy(const Offset(1, 1));
      await (touchpad ? a : b).up();
      await tester.pump();
      expect(desktop.events, isEmpty);
      await (touchpad ? b : a).up(timeStamp: const Duration(milliseconds: 170));
      expect(desktop.events, ['1 down', '1 up']);
      expect(desktop.positions, [target, target]);
    }
  });

  testWidgets('zoomed two-finger tap uses the transformed desktop',
      (tester) async {
    await tester.pumpWidget(canvas());
    transform.value = Matrix4.identity()
      ..translate(-100.0, -200.0)
      ..scale(2.0);
    await tester.pump();
    final a = await tester.startGesture(const Offset(80, 150));
    final b = await tester.startGesture(const Offset(120, 170));
    await a.up();
    await b.up();
    expect(desktop.events, ['1 down', '1 up']);
    expect(desktop.positions.first, const Offset(200 / 799.5, 160 / 399.5));
  });

  testWidgets('two-finger context clicks cannot outlive a cancelled gesture',
      (tester) async {
    for (final scenario in [
      'cancel',
      'withdraw',
      'pause',
      'third',
      'replace',
      'bar',
      'drift',
      'timeout',
      'half-scroll',
      'move-back',
      'view-only',
      'refit'
    ]) {
      await tester.pumpWidget(canvas(enabled: scenario != 'view-only'));
      final a = await tester.startGesture(const Offset(120, 160));
      final b =
          await tester.startGesture(Offset(220, scenario == 'bar' ? 80 : 160));
      if (scenario == 'third') {
        final extra = await tester.startGesture(const Offset(160, 210));
        await extra.up();
      }
      if (scenario == 'half-scroll') {
        await a.moveBy(const Offset(0, 20));
        await b.moveBy(const Offset(0, 20));
      }
      if (scenario == 'move-back') {
        await b.moveBy(const Offset(12, 0));
        await b.moveBy(const Offset(-12, 0));
      }
      if (scenario == 'cancel') {
        await a.cancel();
      } else {
        await a.up();
      }
      switch (scenario) {
        case 'withdraw':
          desktop.allow(false);
          desktop.allow(true);
        case 'pause':
          await tester.pumpWidget(canvas(enabled: false));
          await tester.pumpWidget(canvas());
        case 'replace':
          final extra = await tester.startGesture(const Offset(140, 160));
          await extra.up();
        case 'drift':
          await b.moveBy(const Offset(14, 5));
        case 'refit':
          await tester.pumpWidget(canvas(width: 500));
      }
      await b.up(
          timeStamp: Duration(milliseconds: scenario == 'timeout' ? 400 : 90));
      await tester.pump();
      expect(desktop.events, isEmpty, reason: scenario);
      expect(tester.takeException(), isNull, reason: scenario);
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
