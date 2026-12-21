import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_hbb/desktop/widgets/main_window.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Widget pages(int index, {bool reduceMotion = false}) {
    return MaterialApp(
      home: MediaQuery(
        data: MediaQueryData(disableAnimations: reduceMotion),
        child: Scaffold(
          body: MainWindowPages(
            selected: index,
            pages: [
              const TextField(key: ValueKey('home')),
              if (index == 1) const SizedBox.expand(key: ValueKey('settings')),
            ],
          ),
        ),
      ),
    );
  }

  testWidgets('settings return preserves home input and excludes hidden focus',
      (tester) async {
    await tester.pumpWidget(pages(0));
    await tester.enterText(find.byType(TextField), '123456789');
    final home = tester.state(find.byType(TextField));
    final focus =
        tester.widget<EditableText>(find.byType(EditableText)).focusNode;
    await tester.pumpWidget(pages(1));
    await tester.pumpAndSettle();
    expect(focus.canRequestFocus, isFalse);
    expect(focus.hasFocus, isFalse);
    await tester.pumpWidget(pages(0));
    await tester.pumpAndSettle();
    expect(tester.state(find.byType(TextField)), same(home));
    expect(find.text('123456789'), findsOneWidget);
    expect(focus.canRequestFocus, isTrue);
  });

  testWidgets('rapid switches follow the latest selection', (tester) async {
    final settings = find.byKey(const ValueKey('settings'));
    await tester.pumpWidget(pages(0));
    await tester.pumpWidget(pages(1));
    await tester.pump(const Duration(milliseconds: 30));
    expect(tester.getTopLeft(settings).dx, greaterThan(0));
    await tester.pumpWidget(pages(0));
    await tester.pump(const Duration(milliseconds: 30));
    expect(tester.getTopLeft(find.byType(TextField)).dx, lessThan(0));
    await tester.pumpWidget(pages(1));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(settings), Offset.zero);
  });

  testWidgets('reduced motion also stops a transition already in progress',
      (tester) async {
    await tester.pumpWidget(pages(0));
    await tester.pumpWidget(pages(1));
    await tester.pumpWidget(pages(1, reduceMotion: true));
    expect(
        tester.getTopLeft(find.byKey(const ValueKey('settings'))), Offset.zero);
    await tester.pumpWidget(pages(0, reduceMotion: true));
    expect(tester.getTopLeft(find.byType(TextField)), Offset.zero);
  });

  testWidgets('narrow title keeps a working back button under a long name',
      (tester) async {
    var count = 0;
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: SizedBox(
          height: mainWindowBarHeight,
          width: 126,
          child: MainWindowTitle(
            logo: const SizedBox.square(dimension: 18),
            title: 'LumaPier custom desktop client',
            backLabel: '主页',
            onBack: () => count++,
          ),
        ),
      ),
    ));
    final back = find.byTooltip('主页');
    expect(tester.getSize(back), const Size.square(mainWindowBarHeight));
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(back));
    await tester.pumpAndSettle();
    await tester.tap(back);
    await mouse.removePointer();
    await tester.pumpAndSettle();
    expect(count, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hover highlights close without activating it', (tester) async {
    var count = 0;
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: MainWindowButton(
          icon: Icons.close,
          label: '关闭',
          isClose: true,
          onPressed: () => count++,
        ),
      ),
    ));
    final button = find.byType(MainWindowButton);
    final surface =
        find.descendant(of: button, matching: find.byType(Material));
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: const Offset(200, 200));
    await mouse.moveTo(tester.getCenter(button));
    await tester.pumpAndSettle();
    expect(tester.widget<Material>(surface).color, const Color(0xFFC42B1C));
    expect(count, 0);
    await mouse.moveTo(const Offset(200, 200));
    await tester.pumpAndSettle();
    expect(tester.widget<Material>(surface).color, Colors.transparent);
    await mouse.removePointer();
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(count, 1);
  });

  testWidgets('device navigation dismisses only the right settings panel',
      (tester) async {
    var settingsOpen = false;
    var dismissals = 0;
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: StatefulBuilder(builder: (context, setState) {
          return MainWindowPanelScope(
            panel: settingsOpen ? const Text('账户设置') : null,
            onDismiss: () => setState(() {
              dismissals++;
              settingsOpen = false;
            }),
            child: Builder(builder: (context) {
              final panel = MainWindowPanelScope.maybeOf(context);
              return Row(children: [
                TextButton(
                  onPressed: () => MainWindowPanelScope.dismiss(context),
                  child: const Text('我的设备'),
                ),
                TextButton(
                  onPressed: () => setState(() => settingsOpen = true),
                  child: const Text('设置'),
                ),
                Expanded(
                  child: MainWindowPages(
                    selected: panel == null ? 0 : 1,
                    pages: [const TextField(), if (panel != null) panel],
                  ),
                ),
              ]);
            }),
          );
        }),
      ),
    ));
    await tester.enterText(find.byType(TextField), '123456');
    await tester.tap(find.text('设置'));
    await tester.pumpAndSettle();
    expect(find.text('账户设置'), findsOneWidget);
    await tester.tap(find.text('我的设备'));
    await tester.pumpAndSettle();
    expect(find.text('账户设置'), findsNothing);
    expect(find.text('123456'), findsOneWidget);
    await tester.tap(find.text('我的设备'));
    await tester.pumpAndSettle();
    expect(dismissals, 1);
  });

  testWidgets('session menu shows only available windows and picks by ID',
      (tester) async {
    int? selected;
    Widget sessions(List<int> ids) => MaterialApp(
          home: Scaffold(
            body: MainWindowMenu<int>(
              label: '会话窗口',
              icon: Icons.devices_rounded,
              items: [
                for (final id in ids)
                  (value: id, label: '窗口 $id', icon: Icons.desktop_windows),
              ],
              onSelected: (id) => selected = id,
            ),
          ),
        );
    await tester.pumpWidget(sessions([]));
    expect(find.byTooltip('会话窗口'), findsNothing);
    await tester.pumpWidget(sessions([2, 8]));
    await tester.tap(find.byTooltip('会话窗口'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('窗口 8'));
    await tester.pumpAndSettle();
    expect(selected, 8);
  });
}
