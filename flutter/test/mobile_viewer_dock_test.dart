import 'package:flutter/material.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_page.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_picture.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_touch.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

class _Viewer extends DesktopViewerService {
  _Viewer({this.interactive = false, this.displayOnly = false}) {
    phase = ViewerPhase.watching;
    target = const ViewerDevice(id: '0000000001', name: 'Studio', online: true);
    latestFrame.value = img.encodeJpg(img.Image(width: 16, height: 8));
  }

  final bool interactive;
  final bool displayOnly;
  int releases = 0;
  int buttons = 0;

  @override
  bool get controlRequested => interactive;
  @override
  bool get displayRequested => displayOnly;
  @override
  bool get controlling => interactive && phase == ViewerPhase.watching;
  @override
  void release() => releases++;
  @override
  void button(double x, double y, int button, bool down) => buttons++;
}

Future<void> _start(WidgetTester tester, _Viewer service, Size size) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = size;
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetPhysicalSize);
  await tester.pumpWidget(MaterialApp(
    home: DesktopViewerPage(createService: () => service),
  ));
}

Future<void> _tap(WidgetTester tester, Finder target) async {
  await tester.tap(target);
  await tester.pumpAndSettle();
}

bool _enabled(WidgetTester tester) =>
    tester.widget<ViewerPicture>(find.byType(ViewerPicture)).inputEnabled;

void main() {
  final hide = find.byTooltip('收起工具栏');
  final show = find.byTooltip('展开工具栏');

  testWidgets('handle docks within safe edges without moving the picture',
      (tester) async {
    tester.view.padding =
        const FakeViewPadding(left: 20, right: 12, top: 24, bottom: 18);
    addTearDown(tester.view.resetPadding);
    final viewer = _Viewer(interactive: true);
    await _start(tester, viewer, const Size(360, 720));
    final canvas = find.byType(ViewerTouch);
    final rect = tester.getRect(canvas);
    final zoom = tester.widget<ViewerTouch>(canvas).transform;
    zoom.value = Matrix4.diagonal3Values(2, 2, 1);
    await _tap(tester, hide);
    expect(tester.getRect(show).right, rect.right);
    expect(tester.getSize(show), const Size(48, 48));
    expect(find.byTooltip('结束操作'), findsNothing);
    final drag = await tester.startGesture(tester.getCenter(show));
    await drag.moveBy(const Offset(-210, -160));
    await tester.pump();
    expect(_enabled(tester), isFalse);
    expect(tester.getCenter(show).dx, lessThan(rect.center.dx));
    await tester.tapAt(rect.center);
    await drag.up();
    await tester.pumpAndSettle();
    expect(tester.getRect(show).left, rect.left);
    expect(tester.getCenter(show).dy, closeTo(rect.center.dy - 160, 1));
    expect(tester.getRect(canvas), rect);
    expect(zoom.value.getMaxScaleOnAxis(), 2);
    expect(viewer.buttons, 0);
    expect(_enabled(tester), isTrue);

    tester.view.physicalSize = const Size(720, 360);
    await tester.pumpAndSettle();
    expect(tester.getRect(show).left, 20);
    expect(tester.getRect(show).top, greaterThanOrEqualTo(24));
    await _tap(tester, show);
    expect(tester.getCenter(hide).dx, lessThan(80));
    expect(tester.getCenter(find.textContaining('远程操作')).dx, greaterThan(360));
    await _tap(tester, hide);
    await tester.drag(show, const Offset(610, 550));
    await tester.pumpAndSettle();
    expect(tester.getRect(show).right, 708);
    expect(tester.getRect(show).bottom, lessThanOrEqualTo(342));
  });

  testWidgets('cancelled drags and side switching never enable display input',
      (tester) async {
    final viewer = _Viewer(displayOnly: true);
    await _start(tester, viewer, const Size(640, 280));
    await _tap(tester, find.textContaining('无线副屏'));
    expect(tester.getCenter(find.text('Studio')).dx, greaterThan(320));
    await _tap(tester, find.text('移至左侧'));
    expect(tester.getCenter(find.text('Studio')).dx, lessThan(320));
    await _tap(tester, find.byTooltip('关闭详情'));
    expect(tester.getCenter(hide).dx, lessThan(80));
    await _tap(tester, hide);
    final drag = await tester.startGesture(tester.getCenter(show));
    await drag.moveBy(const Offset(500, 20));
    await tester.pump();
    await drag.cancel();
    await tester.pumpAndSettle();
    expect(tester.getRect(show).left, 0);
    tester.view.viewInsets = const FakeViewPadding(bottom: 140);
    addTearDown(tester.view.resetViewInsets);
    await tester.pumpAndSettle();
    expect(tester.getRect(show).bottom, lessThanOrEqualTo(140));
    await _tap(tester, show);
    expect(_enabled(tester), isFalse);
    expect(find.byTooltip('键盘与快捷键'), findsNothing);
    expect(find.byTooltip('操作方式'), findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('结束副屏？'), findsOneWidget);
    await _tap(tester, find.text('保持连接'));
    expect(viewer.frame, isNotNull);
    expect(viewer.releases, 0);
    expect(viewer.buttons, 0);
  });

  testWidgets('watch confirmation closes when the host ends the session',
      (tester) async {
    final viewer = _Viewer();
    await _start(tester, viewer, const Size(320, 600));
    await _tap(tester, find.byTooltip('结束观看'));
    expect(find.text('结束观看？'), findsOneWidget);
    expect(_enabled(tester), isFalse);
    viewer.stop();
    await tester.pumpAndSettle();
    expect(find.text('确认结束'), findsNothing);
    expect(find.byType(ViewerPicture), findsNothing);
    expect(viewer.releases, 0);
  });

  testWidgets('a tool finger cancels pending clicks before the next frame',
      (tester) async {
    final viewer = _Viewer(interactive: true);
    await _start(tester, viewer, const Size(320, 640));
    final canvas = find.byType(ViewerTouch);
    final wait = Stopwatch()..start();
    while (!tester.widget<ViewerTouch>(canvas).enabled &&
        wait.elapsed.inSeconds < 5) {
      await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)));
      await tester.pump();
    }
    final center = tester.getCenter(canvas);
    await tester.tapAt(center);
    expect(viewer.buttons, 2);
    viewer.buttons = 0;
    final end = tester.getCenter(find.byTooltip('结束操作'));

    // None of these pointer sequences gets a rebuild between down and up.
    final first = await tester.startGesture(center);
    final tool = await tester.startGesture(end);
    await first.up();
    await tool.up();
    expect(viewer.buttons, 0);
    await tester.pumpAndSettle();
    await _tap(tester, find.text('保持连接'));

    final second = await tester.startGesture(end);
    await tester.tapAt(center);
    await second.up();
    expect(viewer.buttons, 0);
    await tester.pumpAndSettle();
    await _tap(tester, find.text('保持连接'));

    final held = await tester.startGesture(center);
    await tester.tapAt(end);
    await held.up();
    expect(viewer.buttons, 0);
    await tester.pumpAndSettle();
    await _tap(tester, find.text('保持连接'));
    await tester.tapAt(center);
    expect(viewer.buttons, 2);
  });

  testWidgets('control confirmation blocks input and leaves with the session',
      (tester) async {
    final viewer = _Viewer(interactive: true);
    await _start(tester, viewer, const Size(320, 640));
    await _tap(tester, find.byTooltip('结束操作'));
    expect(_enabled(tester), isFalse);
    expect(find.text('结束操作？'), findsOneWidget);
    expect(viewer.releases, greaterThan(0));
    await tester.tapAt(const Offset(160, 200));
    await tester.pumpAndSettle();
    expect(viewer.buttons, 0);
    expect(_enabled(tester), isTrue);
    await _tap(tester, hide);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('确认结束'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(show, findsOneWidget);
    expect(_enabled(tester), isTrue);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    viewer.background();
    await tester.pumpAndSettle();
    expect(find.text('确认结束'), findsNothing);
    expect(find.byType(ViewerPicture), findsNothing);
  });
}
