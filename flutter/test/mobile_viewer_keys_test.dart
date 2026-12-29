import 'package:flutter/material.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_keys.dart';
import 'package:flutter_test/flutter_test.dart';

class _Session extends DesktopViewerService {
  final sent = <String>[];
  bool allowed = true;

  @override
  bool get controlling => allowed;

  @override
  void key(String name, bool down) => sent.add((down ? '+' : '-') + name);

  @override
  void release() => sent.add('release');
}

void main() {
  late _Session session;
  setUp(() => session = _Session());
  tearDown(() => session.dispose());

  Widget panel({double width = 300, double height = 176}) => MaterialApp(
        home: Scaffold(
          body: Align(
            alignment: Alignment.bottomCenter,
            child: SizedBox(
              width: width,
              height: height,
              child: ViewerKeys(
                service: session,
                onClose: () => session.sent.add('close'),
                onSendText: () => session.sent.add('open'),
              ),
            ),
          ),
        ),
      );

  testWidgets('text composition opens separately and clears pending modifiers',
      (tester) async {
    await tester.pumpWidget(panel());
    expect(find.byType(TextField), findsNothing);
    await tester.tap(find.text('Shift'));
    await tester.pump();
    await tester.tap(find.text('发送文本'));
    expect(session.sent, ['release', 'open']);
    await tester.tap(find.text('ABC'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('A'));
    expect(session.sent, ['release', 'open', '+a', '-a']);
  });

  testWidgets('modifiers are local, one-shot and released in reverse order',
      (tester) async {
    await tester.pumpWidget(panel(width: 680));
    await tester.tap(find.text('Ctrl'));
    await tester.tap(find.text('Shift'));
    await tester.pumpAndSettle();
    expect(session.sent, isEmpty);
    await tester.tap(find.byTooltip('回车'));
    await tester.tap(find.byTooltip('退格'));
    await tester.tap(find.text('复制'));
    await tester.tap(find.text('Fn'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('F1'));
    expect(session.sent, [
      '+control',
      '+shift',
      '+enter',
      '-enter',
      '-shift',
      '-control',
      '+backspace',
      '-backspace',
      '+control',
      '+c',
      '-c',
      '-control',
      '+f1',
      '-f1',
    ]);
  });

  testWidgets('desktop shortcuts fit the phone and ignore pending modifiers',
      (tester) async {
    await tester.pumpWidget(panel());
    for (final label in ['复制', '粘贴', '显示桌面', '任务视图']) {
      expect(find.text(label).hitTestable(), findsOneWidget);
    }
    expect(find.text('Win + D'), findsOneWidget);
    expect(find.text('Win + Tab'), findsOneWidget);
    await tester.tap(find.text('Shift'));
    await tester.pump();
    await tester.tap(find.text('显示桌面'));
    await tester.tap(find.byTooltip('回车'));
    await tester.tap(find.text('任务视图'));
    expect(session.sent, [
      '+meta',
      '+d',
      '-d',
      '-meta',
      '+enter',
      '-enter',
      '+meta',
      '+tab',
      '-tab',
      '-meta',
    ]);
  });

  testWidgets('modifier stays visible while scrolling and can be cancelled',
      (tester) async {
    await tester.pumpWidget(panel());
    await tester.tap(find.text('Ctrl'));
    await tester.pump();
    await tester.drag(find.text('Esc'), const Offset(-800, 0));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Ctrl'));
    await tester.tap(find.text('Ins'));
    expect(session.sent, ['+insert', '-insert']);
  });

  testWidgets('numbers skip the alphabet and keep single-use modifiers',
      (tester) async {
    await tester.pumpWidget(panel(width: 260));
    await tester.tap(find.text('Shift'));
    await tester.tap(find.text('ABC'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('123'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('1'));
    await tester.tap(find.text('字母'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('A'));
    expect(session.sent, ['+shift', '+1', '-1', '-shift', '+a', '-a']);
  });

  testWidgets('Ctrl Alt Delete stays blocked even before the next frame',
      (tester) async {
    await tester.pumpWidget(panel(width: 680));
    await tester.tap(find.text('Ctrl'));
    await tester.tap(find.text('Alt'));
    await tester.tap(find.text('Del'));
    await tester.pumpAndSettle();
    expect(session.sent, isEmpty);
    expect(
        tester
            .widget<TextButton>(find.widgetWithText(TextButton, 'Del'))
            .onPressed,
        isNull);
    await tester.tap(find.text('Alt'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Del'));
    expect(session.sent, ['+control', '+delete', '-delete', '-control']);
  });

  testWidgets('reopening after view-only drops pending keys and letter mode',
      (tester) async {
    await tester.pumpWidget(panel());
    await tester.tap(find.text('Win'));
    await tester.tap(find.text('ABC'));
    await tester.pumpAndSettle();
    session.allowed = false;
    await tester.tap(find.text('A'));
    await tester.pumpWidget(panel());
    expect(find.byType(TextButton), findsNothing);
    session.allowed = true;
    await tester.pumpWidget(panel());
    expect(find.text('复制'), findsOneWidget);
    await tester.tap(find.byTooltip('回车'));
    expect(session.sent, ['+enter', '-enter']);
  });

  testWidgets('large text keeps full keys reachable on compact and wide panels',
      (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    for (final width in [240.0, 260.0, 300.0, 390.0, 680.0]) {
      await tester.pumpWidget(panel(width: width));
      await tester.pumpAndSettle();
      for (final label in ['发送文本', 'Ctrl', 'Shift', 'Fn', 'ABC', '复制', '粘贴']) {
        expect(find.text(label).hitTestable(), findsOneWidget,
            reason: '$width $label');
      }
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('short panel closes safely and view-only sends nothing',
      (tester) async {
    await tester.pumpWidget(panel(width: 260, height: 72));
    await tester.tap(find.byTooltip('收起键盘'));
    expect(session.sent, ['release', 'close']);
    session.allowed = false;
    await tester.tap(find.byTooltip('回车'));
    await tester.tap(find.text('发送文本'));
    await tester.pumpWidget(panel());
    expect(find.byType(IconButton), findsNothing);
    expect(session.sent, ['release', 'close']);
  });
}
