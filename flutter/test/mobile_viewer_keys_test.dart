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
