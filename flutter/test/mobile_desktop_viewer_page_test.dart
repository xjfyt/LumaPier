import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_page.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_touch.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

class _Viewer extends DesktopViewerService {
  String mode = 'watch';
  final texts = <String>[];
  int releases = 0;
  bool lan = false;
  @override
  bool get controlRequested => mode == 'control';
  @override
  bool get displayRequested => mode == 'display';
  @override
  bool get controlling =>
      controlRequested && phase == ViewerPhase.watching && frame != null;
  @override
  bool get direct => lan;
  @override
  bool text(String text) {
    texts.add(text);
    return true;
  }

  @override
  void release() => releases++;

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
    mode = 'watch';
    target = device;
    show(ViewerPhase.waiting);
  }

  @override
  Future<void> control(ViewerDevice device) async {
    mode = 'control';
    target = device;
    show(ViewerPhase.waiting);
  }

  @override
  Future<void> display(ViewerDevice device) async {
    mode = 'display';
    target = device;
    show(ViewerPhase.waiting);
  }

  void receivePicture() {
    latestFrame.value = img.encodeJpg(img.Image(width: 16, height: 8));
    show(ViewerPhase.watching);
  }
}

void main() {
  testWidgets(
      'search reveals folded matches without changing the group or inviting',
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
    await tester.tap(find.text('离线设备  1'));
    await tester.pumpAndSettle();
    expect(find.text('Office'), findsNothing);
    await tester.tap(find.byTooltip('搜索设备'));
    await tester.pumpAndSettle();
    final field = find.byType(TextField);
    await tester.enterText(field, '  OFFi  ');
    await tester.pumpAndSettle();
    expect(find.text('Office'), findsOneWidget);
    expect(find.text('Studio'), findsNothing);
    await tester.enterText(field, '000-000 0002');
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('Office'), findsNothing);
    await tester.enterText(field, 'other-0002');
    await tester.pumpAndSettle();
    expect(find.text('没有匹配的电脑'), findsOneWidget);
    await tester.tap(find.byTooltip('清空搜索'));
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('Office'), findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('我的电脑'), findsOneWidget);
    expect(viewer.target, isNull);
    await tester.tap(find.text('离线设备  1'));
    await tester.pumpAndSettle();
    expect(find.text('Office'), findsOneWidget);
  });

  testWidgets(
      'tablet columns reflow by available width and discard old account filters',
      (tester) async {
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final viewer = _Viewer()
      ..phase = ViewerPhase.directory
      ..devices = List.generate(4,
          (i) => ViewerDevice(id: '000000000$i', name: '电脑 $i', online: true));
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => viewer),
    ));
    for (final (width, columns) in [(1100.0, 3), (720.0, 2), (390.0, 1)]) {
      tester.view.physicalSize = Size(width, 720);
      await tester.pumpAndSettle();
      final y = tester.getTopLeft(find.text('电脑 0')).dy;
      for (var i = 1; i < 4; i++) {
        expect(tester.getTopLeft(find.text('电脑 $i')).dy == y, i < columns);
      }
      expect(tester.takeException(), isNull);
    }
    await tester.tap(find.byTooltip('搜索设备'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '电脑 2');
    await tester.pumpAndSettle();
    expect(find.text('电脑 0'), findsNothing);
    viewer.show(ViewerPhase.signedOut);
    await tester.pumpAndSettle();
    viewer.show(ViewerPhase.directory);
    await tester.pumpAndSettle();
    expect(find.byType(TextField), findsNothing);
    expect(find.text('电脑 0'), findsOneWidget);
  });

  testWidgets('the display holds one wake lock only while presenting frames',
      (tester) async {
    final viewer = _Viewer()..phase = ViewerPhase.directory;
    final calls = <bool>[];
    final keys = <UniqueKey>{};
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(
        createService: () => viewer,
        setAwake: (key, active) {
          keys.add(key);
          calls.add(active);
        },
      ),
    ));
    await viewer.display(viewer.devices.last);
    expect(calls, isEmpty);
    viewer.receivePicture();
    viewer.receivePicture();
    expect(calls, [true]);
    viewer.background();
    expect(calls, [true, false]);
    await viewer.display(viewer.devices.last);
    viewer.receivePicture();
    await tester.pumpWidget(const SizedBox.shrink());
    expect(calls, [true, false, true, false]);
    expect(keys, hasLength(1));
  });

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
    await tester.pumpAndSettle();
    expect(find.textContaining('电脑已离线'), findsOneWidget);
    await tester.tap(find.text('观看'));
    expect(viewer.target, isNull);
    await tester.tap(find.byTooltip('关闭详情'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Studio'));
    await tester.pumpAndSettle();
    expect(viewer.target, isNull);
    expect(find.text('ID  000 000 0002'), findsOneWidget);
    await tester.tap(find.text('观看'));
    await tester.pumpAndSettle();
    expect(find.text('等待电脑同意观看…'), findsOneWidget);
    await tester.tap(find.byTooltip('取消连接'));
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    await tester.tap(find.text('Studio'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('观看'));
    await tester.pumpAndSettle();
    viewer.show(ViewerPhase.watching);
    tester.view.physicalSize = const Size(640, 320);
    await tester.pumpAndSettle();
    expect(find.text('正在接收首帧…'), findsOneWidget);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('正在接收首帧…'), findsNothing);
    expect(find.byType(ViewerTouch), findsNothing);
    viewer.show(ViewerPhase.directory, '对方已拒绝观看');
    await tester.pump();
    expect(find.text('对方已拒绝观看'), findsOneWidget);
    await tester.tap(find.byTooltip('退出登录'));
    await tester.pumpAndSettle();
    expect(find.text('密码'), findsOneWidget);
  });

  testWidgets('device details explain unavailable modes without inviting',
      (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final viewer = _Viewer()
      ..phase = ViewerPhase.directory
      ..devices = const [
        ViewerDevice(id: '0000000001', name: 'Busy', online: true, busy: true),
        ViewerDevice(
            id: '0000000002',
            name: 'Legacy',
            online: true,
            mobileControl: false,
            display: false,
            watch: false),
      ];
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => viewer),
    ));
    expect(find.text('操作'), findsNothing);
    await tester.tap(find.text('Busy'));
    await tester.pumpAndSettle();
    expect(find.textContaining('电脑正在使用中'), findsOneWidget);
    await tester.tap(find.text('操作'));
    expect(viewer.target, isNull);
    await tester.tap(find.byTooltip('关闭详情'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Legacy'));
    await tester.pumpAndSettle();
    expect(find.textContaining('请检查电脑版本及站点配置'), findsOneWidget);
    expect(find.textContaining('暂不支持'), findsNWidgets(3));
    for (final mode in ['操作', '观看', '副屏']) {
      await tester.tap(find.text(mode));
      expect(viewer.target, isNull);
    }
    String? copied;
    tester.binding.defaultBinaryMessenger
        .setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied = call.arguments['text'];
      return null;
    });
    await tester.tap(find.text('复制 ID'));
    await tester.pumpAndSettle();
    expect(copied, '0000000002');
    expect(find.text('已复制'), findsOneWidget);
  });

  testWidgets('local zoom can be reset and back ends only the current view',
      (tester) async {
    final viewer = _Viewer()..phase = ViewerPhase.watching;
    viewer.target = viewer.devices.last;
    viewer.latestFrame.value = img.encodeJpg(img.Image(width: 16, height: 8));
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => viewer),
    ));
    final canvas = tester.widget<ViewerTouch>(find.byType(ViewerTouch));
    final zoom = canvas.transform;
    expect(canvas.enabled, isFalse);
    expect(find.byTooltip('键盘与快捷键'), findsNothing);
    zoom.value = Matrix4.diagonal3Values(2, 2, 1);
    await tester.tap(find.byTooltip('还原画面'));
    expect(zoom.value.isIdentity(), isTrue);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.byTooltip('结束观看'), findsNothing);
    expect(viewer.frame, isNull);
  });

  testWidgets(
      'control tools follow host approval, route, pause and text confirmation',
      (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final viewer = _Viewer()..phase = ViewerPhase.directory;
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => viewer),
    ));
    expect(find.text('操作'), findsOneWidget);
    await tester.tap(find.text('操作'));
    await tester.pumpAndSettle();
    expect(find.text('等待电脑同意操作…'), findsOneWidget);
    expect(find.byTooltip('键盘与快捷键'), findsNothing);
    viewer.lan = true;
    viewer.receivePicture();
    await tester.pumpAndSettle();
    expect(find.textContaining('局域网直连'), findsOneWidget);
    await tester.tap(find.byTooltip('暂停操作'));
    await tester.pumpAndSettle();
    expect(viewer.releases, greaterThan(0));
    expect(
        tester.widget<ViewerTouch>(find.byType(ViewerTouch)).enabled, isFalse);
    await tester.tap(find.byTooltip('恢复操作'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('键盘与快捷键'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('发送文本'));
    await tester.pumpAndSettle();
    tester.testTextInput.updateEditingValue(const TextEditingValue(
      text: 'nihao',
      selection: TextSelection.collapsed(offset: 5),
      composing: TextRange(start: 0, end: 5),
    ));
    await tester.pump();
    await tester.tap(find.text('发送'));
    await tester.pumpAndSettle();
    expect(viewer.texts, isEmpty);
    await tester.enterText(find.byType(TextField), '界' * 86);
    await tester.tap(find.text('发送'));
    await tester.pumpAndSettle();
    expect(viewer.texts, isEmpty);
    await tester.enterText(find.byType(TextField), '你好，世界');
    expect(viewer.texts, isEmpty);
    await tester.tap(find.text('发送'));
    await tester.pumpAndSettle();
    expect(viewer.texts, ['你好，世界']);
    expect(find.byType(TextField), findsNothing);
    viewer.lan = false;
    viewer.show(ViewerPhase.watching);
    await tester.pumpAndSettle();
    expect(find.textContaining('站点中转'), findsOneWidget);
    await tester.tap(find.byTooltip('结束操作'));
    await tester.pumpAndSettle();
    expect(viewer.frame, isNotNull);
    await tester.tap(find.text('确认结束'));
    await tester.pumpAndSettle();
    expect(viewer.frame, isNull);
    expect(find.text('我的电脑'), findsOneWidget);
  });

  testWidgets('covering a control session drops drafts and pauses input',
      (tester) async {
    final viewer = _Viewer()
      ..mode = 'control'
      ..receivePicture();
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => viewer),
    ));
    await tester.tap(find.byTooltip('键盘与快捷键'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('发送文本'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '未确认内容');
    final releases = viewer.releases;
    final dialog = showDialog<void>(
      context: tester.element(find.byType(DesktopViewerPage)),
      builder: (_) => const AlertDialog(title: Text('临时提示')),
    );
    await tester.pumpAndSettle();
    expect(viewer.releases, greaterThan(releases));
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await dialog;
    expect(viewer.texts, isEmpty);
    expect(find.byType(TextField), findsNothing);
    expect(find.byTooltip('恢复操作'), findsOneWidget);
    expect(
        tester.widget<ViewerTouch>(find.byType(ViewerTouch)).enabled, isFalse);
  });

  testWidgets(
      'second display stays view-only in landscape with a collapsible toolbar',
      (tester) async {
    final viewer = _Viewer()..phase = ViewerPhase.directory;
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => viewer),
    ));
    await tester.tap(find.text('Studio'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('副屏'));
    await tester.pumpAndSettle();
    expect(find.text('等待电脑同意副屏共享…'), findsOneWidget);
    viewer.receivePicture();
    await tester.pumpAndSettle();
    expect(find.textContaining('无线副屏'), findsOneWidget);
    expect(find.byTooltip('键盘与快捷键'), findsNothing);
    expect(
        tester.widget<ViewerTouch>(find.byType(ViewerTouch)).enabled, isFalse);
    await tester.tap(find.byTooltip('收起工具栏'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('结束副屏'), findsNothing);
    await tester.tap(find.byTooltip('展开工具栏'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('结束副屏'));
    await tester.pumpAndSettle();
    expect(viewer.frame, isNotNull);
    await tester.tap(find.text('确认结束'));
    await tester.pumpAndSettle();
    expect(viewer.releases, 0);
    expect(viewer.frame, isNull);
  });
}
