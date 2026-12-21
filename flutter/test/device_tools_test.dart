import 'package:flutter/material.dart';
import 'package:flutter_hbb/desktop/widgets/device_tools.dart';
import 'package:flutter_hbb/desktop/widgets/quick_start_panel.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late String saved;
  late List<String> launches;

  setUp(() {
    saved = '';
    launches = [];
  });

  Widget app(
          {String peer = 'a',
          bool fail = false,
          bool dark = false,
          bool enabled = true}) =>
      MaterialApp(
        theme: dark ? ThemeData.dark() : ThemeData.light(),
        home: Scaffold(
          body: DeviceToolsToolbar(
            key: ValueKey(peer),
            localize: (s) => s,
            read: () => saved,
            write: (s) async {
              if (fail) throw StateError('save failed');
              saved = s;
            },
            actions: [
              for (final id in [
                'files',
                'view',
                'terminal',
                'tunnel',
                'camera'
              ])
                QuickStartAction(
                  id: id,
                  label: id,
                  icon: Icons.apps,
                  onPressed: enabled ? () => launches.add('$peer.$id') : null,
                ),
            ],
            builder: (context, tools, open) => TextButton(
              onPressed: open,
              child: Text(tools.map((tool) => tool.id).join(',')),
            ),
          ),
        ),
      );

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  Future<void> open(WidgetTester tester) =>
      tap(tester, find.byType(TextButton));

  testWidgets('shows all permitted tools and invokes only the selected one',
      (tester) async {
    saved = 'unknown,camera,camera,view';
    await tester.pumpWidget(app());
    expect(find.text('camera,view,files,terminal'), findsOneWidget);
    await open(tester);
    expect(find.text('unknown'), findsNothing);
    expect(find.text('camera'), findsOneWidget);
    expect(find.byIcon(Icons.chevron_right), findsNWidgets(5));
    await tap(tester, find.text('tunnel'));
    expect(find.byType(Dialog), findsNothing);
    expect(launches, ['a.tunnel']);
  });

  testWidgets(
      'save updates the first four and retains hidden tools after reload',
      (tester) async {
    saved = 'files,hidden,view,terminal,tunnel,camera';
    await tester.pumpWidget(app());
    await open(tester);
    await tap(tester, find.text('Reorder'));
    await tap(tester, find.byTooltip('Move up').last);
    await tap(tester, find.text('Save'));
    expect(saved, 'files,hidden,view,terminal,camera,tunnel');
    expect(find.text('files,view,terminal,camera'), findsOneWidget);
    await tester.pumpWidget(app(peer: 'b'));
    expect(find.text('files,view,terminal,camera'), findsOneWidget);
    expect(launches, isEmpty);
  });

  testWidgets('dragging a tool reorders the draft without launching it',
      (tester) async {
    await tester.pumpWidget(app());
    await open(tester);
    await tap(tester, find.text('Reorder'));
    final handle = find.byIcon(Icons.drag_indicator).first;
    final gesture = await tester.startGesture(tester.getCenter(handle));
    await gesture.moveBy(const Offset(0, 20));
    await tester.pump();
    // Cross the neighboring tile in steps so it can animate into the gap.
    for (var i = 0; i < 5; i++) {
      await gesture.moveBy(const Offset(0, 12));
      await tester.pump(const Duration(milliseconds: 100));
    }
    await gesture.up();
    await tester.pumpAndSettle();
    expect(saved, isEmpty);
    await tap(tester, find.text('Save'));
    expect(saved, 'view,files,terminal,tunnel,camera');
    expect(launches, isEmpty);
  });

  testWidgets('narrow dark dialog allows cancel and shows failed saves',
      (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(280, 380);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(app(fail: true, dark: true));
    await open(tester);
    await tap(tester, find.text('Reorder'));
    await tap(tester, find.byTooltip('Move down').first);
    await tap(tester, find.text('Save'));
    expect(find.text('Unable to save tool order'), findsOneWidget);
    await tap(tester, find.text('Cancel'));
    expect(saved, isEmpty);
    expect(find.text('files,view,terminal,tunnel'), findsOneWidget);
    expect(launches, isEmpty);
  });

  testWidgets('a device or permission change cannot activate a stale action',
      (tester) async {
    await tester.pumpWidget(app());
    await open(tester);
    await tester.pumpWidget(app(enabled: false));
    await tap(tester, find.text('camera'));
    expect(launches, isEmpty);
    await tester.pumpWidget(app());
    await open(tester);
    await tester.pumpWidget(app(peer: 'b'));
    await tap(tester, find.text('camera'));
    expect(launches, isEmpty);
  });
}
