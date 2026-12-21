import 'package:flutter/material.dart';
import 'package:flutter_hbb/desktop/widgets/device_sidebar.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final devices = <SidebarDevice>[
    (id: '12', name: 'Office computer', platform: 'Windows', online: true),
    (id: '13', name: 'Office computer', platform: 'macOS', online: false),
  ];

  Widget page(
          {double width = 240,
          bool restricted = false,
          HomeSection section = HomeSection.device,
          bool dark = false,
          required void Function(HomeSection, [String?]) onSelect,
          VoidCallback? settings}) =>
      MaterialApp(
        theme: dark ? ThemeData.dark() : ThemeData.light(),
        home: Scaffold(
            body: MediaQuery(
          data: MediaQueryData(disableAnimations: dark),
          child: SizedBox(
              width: width,
              child: DeviceSidebar(
                devices: devices,
                translate: (label) => label,
                section: section,
                selectedId: '12',
                showAll: !restricted,
                showFavorites: !restricted,
                onSelect: onSelect,
                onSettings: settings,
              )),
        )),
      );

  testWidgets('selects duplicate names by ID, and routes every action',
      (tester) async {
    final selections = <(HomeSection, String?)>[];
    var openedSettings = false;
    await tester.pumpWidget(page(
      onSelect: (section, [id]) => selections.add((section, id)),
      settings: () => openedSettings = true,
    ));
    expect(find.text('Office computer'), findsNWidgets(2));
    expect(find.byTooltip('Office computer · 12 · Online'), findsOneWidget);
    expect(find.byTooltip('Office computer · 13 · Offline'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('device-13')));
    for (final label in [
      'All devices',
      'Start assistance',
      'Favorite devices',
      'Settings'
    ]) {
      await tester.tap(find.text(label));
    }
    expect(selections, [
      (HomeSection.device, '13'),
      (HomeSection.all, null),
      (HomeSection.assist, null),
      (HomeSection.favorites, null),
    ]);
    expect(openedSettings, isTrue);
    await tester.tap(find.text('My devices'));
    await tester.pumpAndSettle();
    expect(find.text('Office computer'), findsNothing);
    expect(find.text('Start assistance'), findsOneWidget);
    await tester.tap(find.text('My devices'));
    await tester.pumpAndSettle();
    expect(find.text('Office computer'), findsNWidgets(2));
  });

  testWidgets(
      'settings selection clears the device highlight and keeps the list mounted',
      (tester) async {
    Widget surface(HomeSection section) => page(
          section: section,
          onSelect: (_, [id]) {},
          settings: () {},
        );
    await tester.pumpWidget(surface(HomeSection.device));
    final row = find.byKey(const ValueKey('device-12'));
    final original = tester.element(row);
    expect(tester.widget<Semantics>(row).properties.selected, isTrue);
    await tester.pumpWidget(surface(HomeSection.settings));
    await tester.pumpAndSettle();
    expect(tester.element(row), same(original));
    expect(tester.widget<Semantics>(row).properties.selected, isFalse);
    await tester.pumpWidget(surface(HomeSection.all));
    await tester.tap(find.text('My devices'));
    await tester.pumpAndSettle();
    expect(row, findsNothing);
    await tester.pumpWidget(surface(HomeSection.device));
    await tester.pumpAndSettle();
    expect(tester.widget<Semantics>(row).properties.selected, isTrue);
  });

  testWidgets('compact dark sidebar respects hidden entries and reduced motion',
      (tester) async {
    await tester.pumpWidget(page(
      width: 60,
      restricted: true,
      dark: true,
      onSelect: (_, [id]) {},
    ));
    expect(tester.takeException(), isNull);
    expect(find.byTooltip('Settings'), findsNothing);
    expect(find.byTooltip('Favorite devices'), findsNothing);
    expect(find.byTooltip('All devices'), findsNothing);
    expect(find.byTooltip('Start assistance'), findsOneWidget);
    await tester.tap(find.byTooltip('Remote assistance'));
    await tester.pump();
    expect(find.byTooltip('Start assistance'), findsNothing);
    expect(tester.takeException(), isNull);
  });
}
