import 'package:flutter/material.dart';
import 'package:flutter_hbb/common/widgets/keyboard_shortcuts/shortcut_actions.dart';
import 'package:flutter_hbb/desktop/widgets/keyboard_settings.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final events = <String>[];
  setUp(events.clear);

  Widget editor({double width = 600, bool pass = false, bool locked = false}) {
    return MaterialApp(
      theme: width < 400 ? ThemeData.dark() : ThemeData.light(),
      home: Scaffold(
        body: SingleChildScrollView(
          child: SizedBox(
            width: width,
            child: KeyboardSettings(
              groups: const [
                KeyboardShortcutActionGroup('Monitor', [
                  KeyboardShortcutActionEntry('next', 'Next display'),
                  KeyboardShortcutActionSubgroup('Display', [
                    KeyboardShortcutActionEntry('fit', 'Fit'),
                  ]),
                ]),
              ],
              passThrough: pass,
              readOnly: locked,
              localize: (key) => key,
              bindingFor: (id) => id == 'next' ? 'Ctrl+Alt+Right' : null,
              onEdit: (entry) => events.add('edit/${entry.id}'),
              onClear: (entry) => events.add('clear/${entry.id}'),
              onReset: () => events.add('reset'),
            ),
          ),
        ),
      ),
    );
  }

  testWidgets('uses keycaps and routes nested, clear and reset actions',
      (tester) async {
    await tester.pumpWidget(editor());
    for (final key in ['Ctrl', 'Alt', 'Right', 'local-shortcuts-tip']) {
      expect(find.text(key), findsOneWidget);
    }
    expect(find.byIcon(Icons.clear), findsOneWidget);
    await tester.tap(find.byTooltip('Edit · Fit'));
    await tester.tap(find.byTooltip('Clear · Next display'));
    await tester.tap(find.text('Restore default shortcuts'));
    expect(events, ['edit/fit', 'clear/next', 'reset']);
  });

  testWidgets('narrow pass-through view explains local matching is suspended',
      (tester) async {
    await tester.pumpWidget(editor(width: 220, pass: true));
    expect(tester.takeException(), isNull);
    expect(find.text('shortcut-passthrough-tip'), findsOneWidget);
    expect(find.text('local-shortcuts-tip'), findsNothing);
    await tester.pumpWidget(editor());
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });

  testWidgets('locked shortcuts cannot be reset, edited or cleared',
      (tester) async {
    await tester.pumpWidget(editor(locked: true));
    await tester.tap(find.byIcon(Icons.edit_outlined).first);
    await tester.tap(find.byIcon(Icons.clear));
    await tester.tap(find.text('Restore default shortcuts'));
    expect(events, isEmpty);
  });
}
