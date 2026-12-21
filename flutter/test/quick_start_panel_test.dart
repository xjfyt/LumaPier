import 'package:flutter/material.dart';
import 'package:flutter_hbb/desktop/widgets/quick_start_panel.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late Map<String, String> saved;
  late List<String> launches;

  setUp(() {
    saved = {};
    launches = [];
  });

  Widget panel(String peer, {bool enabled = true, bool fail = false}) =>
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: SizedBox(
              width: 300,
              child: QuickStartPanel(
                peerId: peer,
                localize: (s) => s,
                read: (id) => saved[id] ?? '',
                write: (id, value) {
                  if (fail) throw StateError('save failed');
                  saved[id] = value;
                },
                actions: [
                  QuickStartAction(
                    id: 'desktop',
                    label: 'Desktop',
                    icon: Icons.desktop_windows,
                    onPressed: enabled ? () => launches.add(peer) : null,
                  ),
                  QuickStartAction(
                    id: 'files',
                    label: 'Files',
                    icon: Icons.folder,
                    onPressed: () => launches.add('files'),
                  ),
                ],
              ),
            ),
          ),
        ),
      );

  Future<void> tap(WidgetTester tester, String label) async {
    await tester.tap(find.text(label));
    await tester.pumpAndSettle();
  }

  testWidgets('empty panel centers the add tile in the dashed area',
      (tester) async {
    await tester.pumpWidget(panel('a'));
    final border = find.descendant(
        of: find.byType(QuickStartPanel), matching: find.byType(AnimatedSize));
    expect(tester.getSize(border), const Size(300, 170));
    expect(tester.getCenter(find.byType(PopupMenuButton<String>)),
        tester.getCenter(border));
  });

  testWidgets('resizing with animations disabled immediately reflows shortcuts',
      (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    saved['a'] = 'desktop,files';
    await tester.pumpWidget(panel('a'));
    final shortcuts = find.byType(QuickStartPanel);
    final height = tester.getSize(shortcuts).height;
    tester.view.physicalSize = const Size(180, 600);
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(tester.getSize(shortcuts).height, greaterThan(height));
    tester.view.physicalSize = const Size(800, 600);
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(tester.getSize(shortcuts).height, height);
  });

  testWidgets('a menu opened on another device cannot change this device',
      (tester) async {
    await tester.pumpWidget(panel('a'));
    final choose = tester
        .widget<PopupMenuButton<String>>(find.byType(PopupMenuButton<String>))
        .onSelected!;
    await tester.pumpWidget(panel('b'));
    choose('desktop');
    await tester.pumpAndSettle();
    expect(saved, isEmpty);
    expect(launches, isEmpty);
  });

  testWidgets('pinning and removing are separate from launching a session',
      (tester) async {
    await tester.pumpWidget(panel('a'));
    await tap(tester, 'Add');
    await tap(tester, 'Desktop');
    expect(saved, {'a': 'desktop'});
    expect(launches, isEmpty);

    await tester.pumpWidget(panel('b'));
    expect(find.text('Desktop'), findsNothing);
    await tester.pumpWidget(panel('a'));
    await tester.pumpAndSettle();
    await tap(tester, 'Desktop');
    expect(launches, ['a']);
    await tester.tap(find.byTooltip('Remove Desktop'));
    await tester.pumpAndSettle();
    expect(find.text('Desktop'), findsNothing);
    expect(saved['a'], isEmpty);
    expect(launches, ['a']);
  });

  testWidgets(
      'only current, enabled callbacks execute, including after rebuild',
      (tester) async {
    saved['a'] = 'unknown,desktop,desktop,files';
    await tester.pumpWidget(panel('a', enabled: false));
    await tester.pumpAndSettle();
    expect(find.text('unknown'), findsNothing);
    expect(find.text('Desktop'), findsOneWidget);
    expect(find.text('Add'), findsNothing);
    await tap(tester, 'Desktop');
    expect(launches, isEmpty);
    await tester.pumpWidget(panel('a'));
    await tap(tester, 'Desktop');
    expect(launches, ['a']);
  });

  testWidgets('failed writes retain the last saved shortcuts', (tester) async {
    await tester.pumpWidget(panel('a', fail: true));
    await tap(tester, 'Add');
    await tap(tester, 'Files');
    expect(find.text('Unable to save shortcuts'), findsOneWidget);
    expect(find.text('Files'), findsNothing);
    expect(saved, isEmpty);
    expect(launches, isEmpty);
  });
}
