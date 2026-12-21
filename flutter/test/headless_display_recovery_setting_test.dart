import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/desktop/pages/desktop_setting_page.dart';
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_test/flutter_test.dart';

class _Host extends Fake implements RustdeskImpl {
  String stored = '';
  bool fixed = false;
  final writes = <String>[];

  @override
  bool mainIsOptionFixed({required String key, dynamic hint}) {
    expect(key, kOptionRecoverHeadlessDisplay);
    return fixed;
  }

  @override
  String mainGetOptionSync({required String key, dynamic hint}) {
    expect(key, 'recover-headless-display');
    return stored;
  }

  @override
  Future<void> mainSetOption({
    required String key,
    required String value,
    dynamic hint,
  }) async {
    expect(key, 'recover-headless-display');
    writes.add(value);
    stored = value;
  }

  @override
  String translate(
          {required String name, required String locale, dynamic hint}) =>
      name;
}

void main() {
  late _Host host;
  setUp(() {
    isTest = true;
    host = _Host();
    platformFFI.setBindingForTesting(host);
  });

  Widget setting({bool locked = false}) => MaterialApp(
        home: Scaffold(
          body: HeadlessDisplayRecoverySetting(locked: locked),
        ),
      );

  testWidgets('only an explicit Y enables display recovery', (tester) async {
    for (final stored in ['', 'N', 'y', 'true', '1', ' Y', 'Y']) {
      host.stored = stored;
      await tester.pumpWidget(setting());
      expect(tester.widget<Switch>(find.byType(Switch)).value, stored == 'Y');
    }
    expect(host.writes, isEmpty);
  });

  testWidgets('an unlocked user can enable and disable recovery',
      (tester) async {
    await tester.pumpWidget(setting());
    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(find.byType(Switch)).value, isTrue);
    await tester.tap(find.text('Recover display after monitor disconnect'));
    await tester.pumpAndSettle();
    expect(host.writes, ['Y', 'N']);
  });

  testWidgets('a fixed or locked option prevents both switch and row edits',
      (tester) async {
    for (final fixed in [true, false]) {
      host.fixed = fixed;
      await tester.pumpWidget(setting(locked: !fixed));
      expect(tester.widget<Switch>(find.byType(Switch)).onChanged, isNull);
      await tester.tap(find.byType(Switch));
      await tester.tap(find.text('Recover display after monitor disconnect'));
      await tester.pumpAndSettle();
    }
    expect(host.writes, isEmpty);
  });
}
