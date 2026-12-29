import 'package:flutter/material.dart';
import 'package:flutter_hbb/common/formatter/id_formatter.dart';
import 'package:flutter_hbb/mobile/widgets/mobile_assistance.dart';
import 'package:flutter_hbb/mobile/widgets/mobile_home.dart';
import 'package:flutter_hbb/mobile/widgets/mobile_palette.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Future<void> render(
    WidgetTester tester,
    Widget body, {
    Size size = const Size(390, 844),
    TargetPlatform platform = TargetPlatform.android,
    Brightness brightness = Brightness.light,
    double scale = 1,
    bool reduceMotion = false,
    Widget? navigation,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(MaterialApp(
      theme: ThemeData(platform: platform, brightness: brightness),
      home: Builder(
          builder: (context) => MediaQuery(
                data: MediaQuery.of(context).copyWith(
                  textScaler: TextScaler.linear(scale),
                  disableAnimations: reduceMotion,
                ),
                child: Scaffold(body: body, bottomNavigationBar: navigation),
              )),
    ));
  }

  for (final platform in [TargetPlatform.android, TargetPlatform.iOS]) {
    testWidgets(
        'native navigation on $platform respects taps and accessibility',
        (tester) async {
      var selected = 0;
      final nav = StatefulBuilder(
          builder: (_, update) => MobileNavigation(
                destinations: const [
                  BottomNavigationBarItem(
                      icon: Icon(Icons.devices), label: 'Devices'),
                  BottomNavigationBarItem(
                      icon: Icon(Icons.swap_horiz), label: 'Help'),
                  BottomNavigationBarItem(
                      icon: Icon(Icons.person_outline), label: 'Me'),
                ],
                selected: selected,
                onSelect: (value) => update(() => selected = value),
              ));
      await render(tester, const SizedBox(),
          platform: platform, navigation: nav, reduceMotion: true);
      expect(tester.getSize(find.byType(MobileNavigation)).height,
          platform == TargetPlatform.iOS ? 80 : 59);
      await tester.tap(find.text('Help'));
      await tester.pumpAndSettle();
      expect(selected, 1);
      expect(tester.widget<Text>(find.text('Help')).style!.color,
          const Color(0xff3378f6));
      await tester.tap(find.text('Me'));
      await tester.pumpAndSettle();
      expect(selected, 2);
      expect(tester.takeException(), isNull);
    });
  }

  for (final width in [320.0, 600.0, 1024.0]) {
    testWidgets('responsive device cards at $width', (tester) async {
      final columns = width >= 900
          ? 3
          : width >= 600
              ? 2
              : 1;
      var tapped = -1;
      await render(
        tester,
        CustomScrollView(slivers: [
          MobileDeviceGrid(
            count: 300,
            itemBuilder: (context, index, vertical) => MobileDeviceTile(
              name: 'Logistics desktop with a long device alias $index',
              subtitle: '123 456 789',
              seed: index,
              vertical: vertical,
              online: index == 0
                  ? 'Online'
                  : index == 1
                      ? ''
                      : null,
              favorite: true,
              onTap: () => tapped = index,
              platform: Icons.computer,
            ),
          ),
        ]),
        size: Size(width, 800),
        brightness: Brightness.dark,
      );
      final cards = find.byType(MobileDeviceTile);
      expect(cards.evaluate().length, lessThan(40));
      expect(find.text('Online'), findsOneWidget);
      final card = tester.getSize(cards.first);
      expect(card.width, closeTo((width - (columns - 1) * 10) / columns, .01));
      expect(
          card.height, closeTo(columns == 1 ? 72 : card.width * .6 + 48, .01));
      expect(tester.getTopLeft(cards.at(columns)).dy,
          closeTo(card.height + 10, .01));
      expect(MobilePalette.of(tester.element(cards.first)).dark, isTrue);
      await tester.tap(cards.at(1));
      await tester.pumpAndSettle();
      expect(tapped, 1);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('offline group can expand and collapse without losing siblings',
      (tester) async {
    await render(
        tester,
        const CustomScrollView(slivers: [
          MobileDeviceGroup(
            title: 'Online',
            count: 1,
            grid: SliverToBoxAdapter(child: Text('Studio')),
          ),
          MobileDeviceGroup(
            title: 'Offline',
            count: 1,
            initiallyExpanded: false,
            grid: SliverToBoxAdapter(child: Text('Laptop')),
          ),
        ]));
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('Laptop'), findsNothing);
    await tester.tap(find.text('Offline  1'));
    await tester.pumpAndSettle();
    expect(find.text('Laptop'), findsOneWidget);
    await tester.tap(find.text('Online  1'));
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsNothing);
    expect(find.text('Laptop'), findsOneWidget);
  });

  testWidgets(
      'device groups remember collapsed state only in their own directory',
      (tester) async {
    final directory = ValueNotifier('one');
    addTearDown(directory.dispose);
    await render(
        tester,
        ValueListenableBuilder<String>(
          valueListenable: directory,
          builder: (_, name, __) => CustomScrollView(
            key: PageStorageKey(name),
            slivers: const [
              MobileDeviceGroup(
                key: PageStorageKey('online'),
                title: 'Online',
                count: 1,
                grid: SliverToBoxAdapter(child: Text('Computer')),
              ),
            ],
          ),
        ));
    await tester.tap(find.text('Online  1'));
    await tester.pumpAndSettle();
    expect(find.text('Computer'), findsNothing);
    directory.value = 'two';
    await tester.pumpAndSettle();
    expect(find.text('Computer'), findsOneWidget);
    directory.value = 'one';
    await tester.pumpAndSettle();
    expect(find.text('Computer'), findsNothing);
  });

  testWidgets('large text stays inside narrow cards and header',
      (tester) async {
    await render(
        tester,
        Column(children: [
          const MobileHeader(title: 'My devices', actions: [
            Icon(Icons.grid_view),
            Icon(Icons.chat_bubble_outline),
          ]),
          Expanded(
              child: CustomScrollView(slivers: [
            MobileDeviceGrid(
                count: 1,
                itemBuilder: (_, __, vertical) => MobileDeviceTile(
                      name: 'Very long device name',
                      platform: Icons.desktop_windows,
                      onTap: () {},
                      seed: 0,
                      vertical: vertical,
                      online: 'Online',
                      subtitle: '123 456 789',
                      favorite: true,
                    )),
          ])),
        ]),
        size: const Size(320, 568),
        scale: 2);
    expect(tester.takeException(), isNull);
  });

  for (final width in [320.0, 1024.0]) {
    testWidgets(
        'computer entry explains modes and defers host consent at $width',
        (tester) async {
      var opened = 0;
      final phone = width < 600;
      await render(
        tester,
        ListView(padding: const EdgeInsets.all(16), children: [
          MobileComputerEntry(
            title: '连接电脑',
            modes: '操作、观看、用作副屏',
            transport: '局域网优先',
            signInHint: '登录与电脑相同的站点账号',
            receiveHint: phone ? '登录后可允许电脑连接手机' : null,
            onTap: () => opened++,
          ),
        ]),
        size: Size(width, 720),
        brightness: phone ? Brightness.dark : Brightness.light,
        scale: phone ? 2 : 1,
      );
      expect(find.text('登录后可允许电脑连接手机'), phone ? findsOneWidget : findsNothing);
      expect(find.text('局域网优先'), findsOneWidget);
      expect(opened, 0);
      await tester.tap(find.text('操作、观看、用作副屏'));
      await tester.pumpAndSettle();
      expect(opened, 1);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
      'inline suggestions fill the ID without submitting or covering controls',
      (tester) async {
    final controller = IDTextEditingController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    final submitted = <String>[];
    final field = MobilePartnerField(
      controller: controller,
      focusNode: focus,
      hint: 'Partner ID',
      clearLabel: 'Clear',
      matches: (value) => [
        (id: '123456789', name: 'Studio', online: true),
        (id: '123456780', name: 'Laptop', online: false),
      ],
      onSubmit: () => submitted.add(controller.id),
    );
    await render(
        tester,
        ListView(children: [
          field,
          const Text('Confirm'),
        ]),
        size: const Size(320, 568),
        scale: 1.5);
    await tester.enterText(find.byType(TextField), '123');
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(find.text('Confirm')).dy,
        greaterThan(tester.getBottomLeft(find.text('Studio')).dy));
    await tester.tap(find.text('Studio'));
    await tester.pumpAndSettle();
    expect(submitted, isEmpty);
    expect(focus.hasFocus, isFalse);
    expect(controller.text, '123 456 789');
    expect(find.text('Studio'), findsNothing);
    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();
    expect(focus.hasFocus, isTrue);
    expect(controller.id, isEmpty);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
    expect(submitted, isEmpty);
    await tester.enterText(find.byType(TextField), 'desktop.local:21118');
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
    expect(submitted, ['desktop.local:21118']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('assist keeps ID grouping and hostnames and rejects blanks',
      (tester) async {
    final controller = IDTextEditingController();
    addTearDown(controller.dispose);
    final focus = FocusNode();
    addTearDown(focus.dispose);
    final submitted = <String>[];
    await render(
        tester,
        ListView(children: [
          MobileAssistance(
            title: 'Control a partner device',
            description: 'Enter a device ID',
            label: 'Connect',
            controller: controller,
            field: MobilePartnerField(
                controller: controller,
                focusNode: focus,
                hint: 'Partner ID',
                clearLabel: 'Clear',
                matches: (_) => const [],
                onSubmit: () => submitted.add(controller.id)),
            onConnect: () => submitted.add(controller.id),
          ),
        ]),
        size: const Size(320, 568));
    final button = find.byType(FilledButton);
    expect(tester.getSize(button).height, 48);
    expect(tester.widget<FilledButton>(button).onPressed, isNull);
    for (final candidate in ['123456789', 'desktop.local:21118']) {
      await tester.enterText(find.byType(TextField), candidate);
      await tester.pumpAndSettle();
      if (candidate == '123456789') expect(controller.text, '123 456 789');
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(submitted.last, candidate);
    }
    controller.text = '   ';
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(button).onPressed, isNull);
    expect(tester.takeException(), isNull);
  });

  testWidgets('sharing and stop actions are distinct targets', (tester) async {
    var opened = 0;
    var stopped = 0;
    await render(
        tester,
        MobileAction(
          icon: Icons.mobile_screen_share,
          title: 'Share screen',
          subtitle: 'Service is running',
          onTap: () => opened++,
          trailing: IconButton(
              icon: const Icon(Icons.stop_circle_outlined),
              onPressed: () => stopped++),
        ),
        size: const Size(320, 568),
        scale: 1.5);
    await tester.tap(find.byIcon(Icons.stop_circle_outlined));
    await tester.pumpAndSettle();
    expect(stopped, 1);
    expect(opened, 0);
    await tester.tap(find.text('Share screen'));
    await tester.pumpAndSettle();
    expect(opened, 1);
    expect(tester.takeException(), isNull);
  });
}
