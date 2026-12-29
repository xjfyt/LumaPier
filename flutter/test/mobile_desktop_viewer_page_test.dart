import 'package:flutter/material.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_page.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

class _Viewer extends DesktopViewerService {
  _Viewer() {
    devices = const [
      ViewerDevice(id: '0000000001', name: 'Office', online: false),
      ViewerDevice(id: '0000000002', name: 'Studio', online: true),
    ];
  }

  void show(ViewerPhase next, [String? notice]) {
    phase = next;
    error = notice;
    notifyListeners();
  }

  @override
  Future<void> signIn(String site, String account, String password) async {
    totp = true;
    show(ViewerPhase.verification);
  }

  @override
  Future<void> watch(ViewerDevice device) async {
    target = device;
    show(ViewerPhase.waiting);
  }
}

void main() {
  testWidgets('two-step verification clears the password on return',
      (tester) async {
    final viewer = _Viewer();
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(
          initialSite: 'https://example.test', createService: () => viewer),
    ));
    expect(find.text('https://example.test'), findsOneWidget);
    await tester.enterText(find.byType(TextField).last, 'sample');
    await tester.tap(find.text('登录'));
    await tester.pumpAndSettle();
    expect(find.text('两步验证'), findsOneWidget);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    final input = tester.widget<TextField>(find.byType(TextField).last);
    expect(input.obscureText, isTrue);
    expect(input.controller!.text, isEmpty);
  });

  testWidgets('only an online computer opens a cancellable viewer',
      (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final viewer = _Viewer()..phase = ViewerPhase.directory;
    await tester.pumpWidget(MaterialApp(
      theme: ThemeData.dark(),
      home: DesktopViewerPage(createService: () => viewer),
    ));
    await tester.tap(find.text('Office'));
    await tester.pump();
    expect(find.text('Studio'), findsOneWidget);
    await tester.tap(find.text('Studio'));
    await tester.pumpAndSettle();
    expect(find.text('等待电脑同意观看…'), findsOneWidget);
    await tester.tap(find.byTooltip('取消连接'));
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    await tester.tap(find.text('Studio'));
    viewer.show(ViewerPhase.watching);
    tester.view.physicalSize = const Size(640, 320);
    await tester.pumpAndSettle();
    expect(find.text('正在接收首帧…'), findsOneWidget);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('正在接收首帧…'), findsNothing);
    expect(find.byType(InteractiveViewer), findsNothing);
    viewer.show(ViewerPhase.directory, '对方已拒绝观看');
    await tester.pump();
    expect(find.text('对方已拒绝观看'), findsOneWidget);
    await tester.tap(find.byTooltip('退出观看账号'));
    await tester.pumpAndSettle();
    expect(find.text('密码'), findsOneWidget);
  });

  testWidgets('local zoom can be reset and back ends only the current view',
      (tester) async {
    final viewer = _Viewer()..phase = ViewerPhase.watching;
    viewer.target = viewer.devices.last;
    viewer.latestFrame.value = img.encodeJpg(img.Image(width: 16, height: 8));
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => viewer),
    ));
    final canvas =
        tester.widget<InteractiveViewer>(find.byType(InteractiveViewer));
    final zoom = canvas.transformationController!;
    zoom.value = Matrix4.diagonal3Values(2, 2, 1);
    await tester.tap(find.byTooltip('还原画面'));
    expect(zoom.value.isIdentity(), isTrue);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.byTooltip('结束观看'), findsNothing);
    expect(viewer.frame, isNull);
  });
}
