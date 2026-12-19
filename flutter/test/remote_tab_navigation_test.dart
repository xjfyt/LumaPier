import 'package:flutter/widgets.dart';
import 'package:flutter_hbb/desktop/widgets/tabbar_widget.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late DesktopTabController controller;

  setUp(() {
    controller = DesktopTabController(tabType: DesktopTabType.remoteScreen);
    for (final id in ['A', 'B', 'C', 'D']) {
      controller.state.value.tabs
          .add(TabInfo(key: id, label: id, page: Text(id)));
    }
  });

  testWidgets('closing background tabs keeps the active remote peer',
      (tester) async {
    final selected = <String>[];
    controller.onSelected = selected.add;
    controller.jumpTo(1);
    controller.remove(3);
    controller.remove(0);
    expect(controller.state.value.selectedTabInfo.key, 'B');
    expect(selected, everyElement('B'));
    controller.remove(0);
    expect(controller.state.value.selectedTabInfo.key, 'C');
    controller.remove(0);
    expect(controller.length, 0);
    expect(controller.jumpTo(0), isFalse);
    await tester.pump();
  });

  testWidgets('reopening an existing remote tab activates its session',
      (tester) async {
    final selected = <String>[];
    controller.onSelected = selected.add;
    controller.add(controller.state.value.tabs[2]);
    expect(controller.length, 4);
    expect(selected, ['C']);
    expect(controller.jumpTo(4), isFalse);
    controller.clear();
    await tester.pump();
    expect(tester.takeException(), isNull);
  });

  testWidgets('rapid remote switches show only the latest peer after layout',
      (tester) async {
    final tabState = controller.state.value;
    final shown = <int>[];
    await tester.pumpWidget(Directionality(
      textDirection: TextDirection.ltr,
      child: PageView(
        controller: tabState.pageController,
        onPageChanged: shown.add,
        children: tabState.tabs.map((tab) => tab.page).toList(),
      ),
    ));
    controller.jumpTo(3);
    controller.jumpTo(1);
    await tester.pump();
    expect(tabState.pageController.page, 1);
    await tester.pump(const Duration(milliseconds: 120));
    expect(shown, [1]);
    expect(find.text('B'), findsOneWidget);
  });
}
