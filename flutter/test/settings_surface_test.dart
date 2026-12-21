import 'package:flutter/material.dart';
import 'package:flutter_hbb/desktop/widgets/settings_surface.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const destinations = [
    SettingsDestination('常规', Icons.tune_outlined, Icons.tune_rounded),
    SettingsDestination('网络', Icons.hub_outlined, Icons.hub_rounded),
    SettingsDestination('账户', Icons.person_outline, Icons.person),
  ];
  const content = Key('settings content');

  Widget surface({
    bool reduceMotion = false,
    Brightness brightness = Brightness.light,
    VoidCallback? onBack,
  }) {
    var index = 0;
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
            child: const SizedBox.expand(
              key: content,
              child: Column(children: [TextField()]),
            ),
          ),
        ),
      ),
    );
  }

  testWidgets('changing destinations preserves edits and animates the pane',
      (tester) async {
    await tester.pumpWidget(surface());
    await tester.enterText(find.byType(TextField), 'unsaved');
    final original = tester.getTopLeft(find.byKey(content));
    await tester.tap(find.text('账户'));
    await tester.pump();
    expect(tester.getTopLeft(find.byKey(content)).dy, greaterThan(original.dy));
    expect(find.byIcon(Icons.person), findsOneWidget);
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(find.byKey(content)), original);
    expect(find.text('unsaved'), findsOneWidget);
    await tester.tap(find.text('网络'));
    await tester.pump();
    expect(tester.getTopLeft(find.byKey(content)).dy, lessThan(original.dy));
    await tester.pumpAndSettle();
  });

  testWidgets('compact dark rail retains labels and back with motion disabled',
      (tester) async {
    await tester.binding.setSurfaceSize(const Size(420, 480));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    var wentBack = false;
    await tester.pumpWidget(surface(
      brightness: Brightness.dark,
      reduceMotion: true,
      onBack: () => wentBack = true,
    ));
    expect(find.text('网络'), findsNothing);
    final original = tester.getTopLeft(find.byKey(content));
    await tester.tap(find.byTooltip('网络'));
    await tester.pump();
    expect(tester.getTopLeft(find.byKey(content)), original);
    expect(find.byIcon(Icons.hub_rounded), findsOneWidget);
    await tester.tap(find.byType(BackButton));
    expect(wentBack, isTrue);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
}
