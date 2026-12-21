import 'package:flutter/material.dart';
import 'package:flutter_hbb/desktop/widgets/settings_surface.dart';
import 'package:flutter_test/flutter_test.dart';

const destinations = ['常规', '安全', '网络', '显示', '键盘', '账户', '打印机', '关于'];
const content = Key('settings content');

Widget settingsExample({
  int selectedIndex = 0,
  bool reduceMotion = false,
  Brightness brightness = Brightness.light,
  VoidCallback? onBack,
}) {
  var index = selectedIndex;
  var running = true;
  return MaterialApp(
    theme: ThemeData(brightness: brightness),
    home: MediaQuery(
      data: MediaQueryData(disableAnimations: reduceMotion),
      child: StatefulBuilder(
        builder: (context, setState) => SettingsSurface(
          title: '设置',
          destinations: destinations,
          selectedIndex: index,
          onSelected: (next) => setState(() => index = next),
          onBack: onBack,
          child: ListView(
            key: content,
            children: [
              SettingsRow(
                icon: Icons.power_settings_new_rounded,
                title: '服务',
                description: running ? '服务正在运行' : '服务未运行',
                trailing: SettingsSwitch(
                  value: running,
                  label: running ? '开' : '关',
                  onChanged: (value) => setState(() => running = value),
                ),
              ),
              const SettingsRow(
                icon: Icons.palette_outlined,
                title: '主题',
                trailing: Text('跟随系统'),
              ),
              const TextField(),
            ],
          ),
        ),
      ),
    ),
  );
}

void main() {
  testWidgets('embedded 680px panel keeps tab labels and aligns rows',
      (tester) async {
    await tester.binding.setSurfaceSize(const Size(680, 632));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(settingsExample());
    final panel = tester.getRect(find.byKey(content));
    expect(panel.left, 40);
    expect(panel.width, 600);
    expect(panel.top, 128);
    expect(tester.getTopLeft(find.text('设置')).dy, 24);
    expect(find.text('关于').hitTestable(), findsOneWidget);
    final rows = find.byType(SettingsRow);
    expect(
        tester.getTopLeft(rows.last).dy - tester.getTopLeft(rows.first).dy, 76);
    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();
    expect(find.text('关'), findsOneWidget);
    expect(find.text('服务未运行'), findsOneWidget);
  });

  testWidgets('changing destinations preserves edits and animates the pane',
      (tester) async {
    await tester.pumpWidget(settingsExample());
    await tester.enterText(find.byType(TextField), 'unsaved');
    final original = tester.getTopLeft(find.byKey(content));
    await tester.tap(find.text('键盘'));
    await tester.pump();
    expect(tester.getTopLeft(find.byKey(content)).dy, greaterThan(original.dy));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(find.byKey(content)), original);
    expect(find.text('unsaved'), findsOneWidget);
    await tester.tap(find.text('网络'));
    await tester.pump();
    expect(tester.getTopLeft(find.byKey(content)).dy, lessThan(original.dy));
    await tester.pumpAndSettle();
  });

  testWidgets('dark narrow panel scrolls to a deep link with motion disabled',
      (tester) async {
    await tester.binding.setSurfaceSize(const Size(340, 420));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    var wentBack = false;
    await tester.pumpWidget(settingsExample(
      selectedIndex: destinations.length - 1,
      brightness: Brightness.dark,
      reduceMotion: true,
      onBack: () => wentBack = true,
    ));
    await tester.pumpAndSettle();
    expect(find.text('关于').hitTestable(), findsOneWidget);
    final original = tester.getTopLeft(find.byKey(content));
    await tester.tap(find.text('打印机'));
    await tester.pump();
    expect(tester.getTopLeft(find.byKey(content)), original);
    await tester.tap(find.byType(BackButton));
    expect(wentBack, isTrue);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
}
