import 'package:flutter/material.dart';
import 'package:flutter_hbb/mobile/widgets/session_controls.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Future<List<String>> showControls(
    WidgetTester tester,
    Size size, {
    FakeViewPadding padding = const FakeViewPadding(),
    bool viewOnly = false,
    bool android = false,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    tester.view.padding = padding;
    tester.view.viewPadding = padding;
    addTearDown(tester.view.reset);
    final events = <String>[];
    var expanded = true;
    await tester.pumpWidget(MaterialApp(
      home: Material(
        child: Stack(children: [
          Positioned.fill(
            child: Listener(
              behavior: HitTestBehavior.opaque,
              onPointerDown: (_) => events.add('canvas'),
            ),
          ),
          Positioned.fill(
            child: StatefulBuilder(
              builder: (_, setState) => MobileSessionControls(
                expanded: expanded,
                viewOnly: viewOnly,
                label: (s) => s,
                onToggle: () => setState(() => expanded = !expanded),
                onDisconnect: () => events.add('exit'),
                onMore: () => events.add('more'),
                onQuality: () => events.add('quality'),
                onKeyboard: () => events.add('keyboard'),
                onGestures: android ? null : () => events.add('gestures'),
                onAndroidActions: android ? () => events.add('android') : null,
                onChat: () => events.add('chat'),
              ),
            ),
          ),
        ]),
      ),
    ));
    return events;
  }

  testWidgets('portrait toolbar taps never reach the remote canvas',
      (tester) async {
    final events = await showControls(tester, const Size(430, 850),
        padding: const FakeViewPadding(bottom: 34));
    for (final title in ['Image Quality', 'Keyboard', 'More', 'Hide Toolbar']) {
      final action = find.byTooltip(title);
      expect(tester.getCenter(action).dy, greaterThan(425));
      expect(tester.getBottomRight(action).dy, lessThanOrEqualTo(816));
      await tester.tap(action);
      await tester.pumpAndSettle();
    }
    expect(find.byTooltip('Keyboard'), findsNothing);
    await tester.tapAt(const Offset(210, 240));
    await tester.tap(find.byTooltip('Show Toolbar'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Keyboard'), findsOneWidget);
    expect(events, ['quality', 'keyboard', 'more', 'canvas']);
  });

  testWidgets('short landscape rail keeps exit and collapse inside safe area',
      (tester) async {
    final events = await showControls(tester, const Size(640, 260),
        padding: const FakeViewPadding(right: 44, bottom: 20), android: true);
    expect(tester.takeException(), isNull);
    expect(find.byTooltip('Mouse mode'), findsNothing);
    final mobile = find.byTooltip('Mobile Actions');
    await tester.ensureVisible(mobile);
    await tester.pumpAndSettle();
    await tester.tap(mobile);
    final more = find.byTooltip('More');
    await tester.ensureVisible(more);
    await tester.pumpAndSettle();
    await tester.tap(more);
    for (final title in ['Disconnect', 'Hide Toolbar']) {
      final action = find.byTooltip(title);
      final bounds = tester.getRect(action);
      expect(bounds.left, greaterThan(320));
      expect(bounds.right, lessThanOrEqualTo(596));
      expect(bounds.top, greaterThanOrEqualTo(0));
      expect(bounds.bottom, lessThanOrEqualTo(240));
      await tester.tap(action);
      await tester.pumpAndSettle();
    }
    expect(find.byTooltip('Show Toolbar'), findsOneWidget);
    expect(events, ['android', 'more', 'exit']);

    // Keep the collapsed handle available across an in-session rotation.
    tester.view.physicalSize = const Size(260, 640);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Show Toolbar'));
    await tester.pumpAndSettle();
    expect(tester.getCenter(find.byTooltip('Disconnect')).dy, greaterThan(320));
    expect(tester.takeException(), isNull);
  });

  testWidgets('view mode keeps display tools and removes remote input',
      (tester) async {
    final events =
        await showControls(tester, const Size(390, 810), viewOnly: true);
    expect(
        find.byWidgetPredicate((w) =>
            (w is Text && w.data == 'View Mode') ||
            (w is Tooltip && w.message == 'View Mode')),
        findsWidgets);
    for (final name in ['Keyboard', 'Mouse mode', 'Touch mode']) {
      expect(find.byTooltip(name), findsNothing);
    }
    await tester.tap(find.byTooltip('Image Quality'));
    await tester.tap(find.byTooltip('Disconnect'));
    await tester.tap(find.byTooltip('Hide Toolbar'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('View Mode'), findsOneWidget);
    expect(events, ['quality', 'exit']);
  });
}
