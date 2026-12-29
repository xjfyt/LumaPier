import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/mobile/widgets/profile_overview.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Future<void> show(
    WidgetTester tester,
    ProfileOverview profile, {
    Size size = const Size(360, 800),
    double scale = 1,
    bool dark = false,
  }) async {
    await tester.binding.setSurfaceSize(size);
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(
      MaterialApp(
        theme: dark ? ThemeData.dark() : ThemeData.light(),
        home: MediaQuery(
          data: MediaQueryData(
            size: size,
            textScaler: TextScaler.linear(scale),
          ),
          child: profile,
        ),
      ),
    );
  }

  testWidgets('profile, server QR and settings have independent tap targets',
      (tester) async {
    final taps = <String>[];
    await show(
      tester,
      ProfileOverview(
        name: 'Sign in',
        subtitle: 'RustDesk · ID',
        accountHint: 'Sign in separately to connect to a PC',
        onAccount: () => taps.add('login'),
        scan: IconButton(
          icon: const Icon(Icons.qr_code_scanner),
          onPressed: () => taps.add('scan'),
        ),
        groups: [
          [
            ProfileAction(
                Icons.dns_outlined, 'Server', () => taps.add('server')),
            ProfileAction(Icons.contrast, 'Theme', () => taps.add('theme'),
                value: 'Light'),
          ],
          [
            ProfileAction(
                Icons.settings, 'Settings', () => taps.add('settings')),
          ],
        ],
      ),
    );
    final avatar = find.byType(CircleAvatar);
    expect(tester.getSize(avatar), const Size.square(64));
    expect(tester.getTopLeft(avatar), const Offset(16, 20));
    expect(tester.getSize(find.byType(IconButton)), const Size.square(44));
    expect(find.text('Sign in separately to connect to a PC'), findsOneWidget);
    await tester.tap(find.text('Sign in separately to connect to a PC'));
    expect(taps, isEmpty);
    expect(find.byType(Divider), findsOneWidget);
    expect(
        tester.getCenter(find.text('Theme')).dy -
            tester.getCenter(find.text('Server')).dy,
        closeTo(52.5, .1));
    await tester.tap(avatar);
    await tester.tap(find.byIcon(Icons.qr_code_scanner));
    await tester.tap(find.text('Server'));
    await tester.tap(find.text('Light'));
    await tester.tap(find.byIcon(Icons.settings));
    await tester.pumpAndSettle();
    expect(taps, ['login', 'scan', 'server', 'theme', 'settings']);
  });

  testWidgets('disabled account and empty shortcut group leave no dead row',
      (tester) async {
    var opens = 0;
    await show(
      tester,
      ProfileOverview(
        name: 'LumaPier',
        subtitle: 'Version 1',
        accountHint: 'Sign in separately to connect to a PC',
        groups: [
          [],
          [ProfileAction(Icons.settings, 'Settings', () => opens++)],
        ],
      ),
      size: const Size(1024, 768),
      dark: true,
    );
    expect(tester.getSize(find.byType(ListView)).width, 640);
    expect(find.byIcon(Icons.chevron_right_rounded), findsOneWidget);
    expect(find.byType(IconButton), findsNothing);
    expect(find.text('Sign in separately to connect to a PC'), findsNothing);
    expect(find.byType(Divider), findsNothing);
    expect(tester.widget<Text>(find.text('Settings')).style?.color,
        const Color(0xfff2f3f5));
    expect(
        tester.getCenter(find.text('Settings')).dy -
            tester.getBottomLeft(find.byType(CircleAvatar)).dy,
        closeTo(42, .1));
    await tester.tap(find.text('LumaPier'));
    expect(opens, 0);
    await tester.tap(find.text('Settings'));
    expect(opens, 1);
  });

  testWidgets('long account, large text and narrow phone stay scrollable',
      (tester) async {
    var settingsOpened = false;
    var scans = 0;
    const scope = 'RustDesk · ID connection account · Log out';
    const hint = 'Sign in separately to connect to a PC';
    await show(
      tester,
      ProfileOverview(
        name: 'A very long display name (@a-very-long-handle)',
        subtitle: scope,
        accountHint: hint,
        onAccount: () => fail('Scan must not activate the ID account'),
        scan: IconButton(
          icon: const Icon(Icons.qr_code_scanner),
          onPressed: () => scans++,
        ),
        groups: [
          [
            ProfileAction(Icons.contrast, 'Dark and light appearance', () {},
                value: 'Follow the system appearance'),
            ProfileAction(Icons.keyboard, 'Keyboard shortcuts', () {}),
          ],
          [
            ProfileAction(
                Icons.settings, 'Settings', () => settingsOpened = true),
          ],
        ],
      ),
      size: const Size(320, 460),
      scale: 2,
    );
    final account = find.text('A very long display name (@a-very-long-handle)');
    expect(tester.getTopLeft(account).dy,
        greaterThan(tester.getBottomLeft(find.byType(CircleAvatar)).dy));
    expect(tester.widget<Text>(find.text(scope)).maxLines, isNull);
    expect(tester.widget<Text>(find.text(hint)).maxLines, isNull);
    await tester.tap(find.byIcon(Icons.qr_code_scanner));
    expect(scans, 1);
    const value = 'Follow the system appearance';
    await tester.scrollUntilVisible(find.text(value), 140);
    expect(
        tester.getTopLeft(find.text(value)).dy,
        greaterThan(
            tester.getBottomLeft(find.text('Dark and light appearance')).dy));
    expect(tester.widget<Text>(find.text(value)).maxLines, isNull);
    await tester.scrollUntilVisible(find.text('Settings'), 180);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Settings'));
    expect(settingsOpened, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('external keyboard can reach scanner and profile shortcuts',
      (tester) async {
    final taps = <String>[];
    await show(
      tester,
      ProfileOverview(
        name: 'Sign in',
        subtitle: 'RustDesk · ID connection account',
        accountHint: 'Sign in separately to connect to a PC',
        onAccount: () => taps.add('login'),
        scan: IconButton(
          icon: const Icon(Icons.qr_code_scanner),
          onPressed: () => taps.add('scan'),
        ),
        groups: [
          [
            ProfileAction(
                Icons.settings, 'Settings', () => taps.add('settings')),
          ],
        ],
      ),
      size: const Size(844, 390),
      dark: true,
    );
    for (var i = 0; i < 3; i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
    }
    expect(taps, ['login', 'scan', 'settings']);
    expect(tester.takeException(), isNull);
  });
}
