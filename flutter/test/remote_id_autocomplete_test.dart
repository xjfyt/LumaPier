import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/peers_view.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/desktop/pages/connection_page.dart';
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/models/peer_model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/peer_tab_model.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';

class _OutgoingClient extends Fake implements RustdeskImpl {
  final previousId = Completer<String>();
  @override
  bool isOutgoingOnly({dynamic hint}) => true;
  @override
  bool isDisableAb({dynamic hint}) => true;
  @override
  bool isDisableGroupPanel({dynamic hint}) => true;
  @override
  bool mainIsOptionFixed({required String key, dynamic hint}) => false;
  @override
  String mainGetLocalOption({required String key, dynamic hint}) => '';
  @override
  String getLocalFlutterOption({required String k, dynamic hint}) =>
      k == kOptionPeerTabVisible ? '[false,false,false,false,false]' : '';
  @override
  Future<void> setLocalFlutterOption(
      {required String k, required String v, dynamic hint}) async {}
  @override
  String translate(
      {required String name, required String locale, dynamic hint}) {
    if (name == 'Control Remote Desktop') {
      return 'Eine Verbindung zum entfernten Desktop herstellen';
    }
    return name == 'Connect' ? 'Verbinden' : name;
  }

  @override
  Future<String> mainGetLastRemoteId({dynamic hint}) => previousId.future;
  @override
  Future<void> mainLoadRecentPeers({dynamic hint}) async {}
  @override
  Future<void> mainLoadLanPeers({dynamic hint}) async {}
}

void main() {
  testWidgets('remote ID keeps its caret across peer refresh and window resize',
      (tester) async {
    isTest = true;
    final client = _OutgoingClient();
    platformFFI.setBindingForTesting(client);
    await initGlobalFFI();
    Widget page(ThemeData theme) => MaterialApp(
          theme: theme,
          home: ChangeNotifierProvider.value(
            value: gFFI.peerTabModel,
            child: const Scaffold(body: ConnectionPage()),
          ),
        );

    await tester.pumpWidget(page(MyTheme.lightTheme));
    final field = find.descendant(
        of: find.byType(RawAutocomplete<Peer>),
        matching: find.byType(TextField));
    await tester.showKeyboard(field);
    await tester.pumpAndSettle();
    await tester.enterText(field, 'lhb');
    // A slow restore must never replace a freshly entered destination.
    client.previousId.complete('998877');
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(field).controller!.text, 'lhb');
    await platformFFI.tryHandle({'name': LoadEvent.recent, 'peers': '[]'});
    await tester.pumpAndSettle();

    expect(tester.widget<TextField>(field).controller!.selection,
        const TextSelection.collapsed(offset: 3));
    final connect = find.widgetWithText(ElevatedButton, 'Verbinden');
    expect(tester.getRect(field).right, lessThan(tester.getRect(connect).left));

    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(360, 640);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(page(MyTheme.darkTheme));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(tester.getRect(field).bottom, lessThan(tester.getRect(connect).top));
    expect(tester.widget<TextField>(field).controller!.selection,
        const TextSelection.collapsed(offset: 3));
  }, variant: TargetPlatformVariant.only(TargetPlatform.windows));

  testWidgets(
      'assistance shortcuts only fill the ID and respect hidden history',
      (tester) async {
    isTest = true;
    final client = _OutgoingClient();
    platformFFI.setBindingForTesting(client);
    await initGlobalFFI();
    gFFI.recentPeersModel.peers = [
      Peer.fromJson({'id': '123456789', 'alias': 'Studio'}),
    ];
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(680, 632);
    addTearDown(tester.view.reset);
    final field = find.byType(TextField);
    final connect = find.widgetWithText(ElevatedButton, 'Verbinden');
    await tester.pumpWidget(MaterialApp(
      theme: MyTheme.lightTheme,
      home: const Scaffold(body: ConnectionPage(localDevice: Text('Local'))),
    ));
    await tester.pumpAndSettle();
    expect(find.text('Remote assistance'), findsOneWidget);
    expect(find.text('Studio'), findsNothing);
    expect(tester.widget<ElevatedButton>(connect).onPressed, isNull);
    expect(tester.getRect(field).right, lessThan(tester.getRect(connect).left));

    gFFI.peerTabModel.setTabVisible(PeerTabIndex.recent.index, true);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Studio'));
    await tester.pumpAndSettle();
    client.previousId.complete('999999');
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(field).controller!.text, '123 456 789');
    expect(tester.widget<ElevatedButton>(connect).onPressed, isNotNull);

    tester.view.physicalSize = const Size(300, 450);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(tester.getRect(field).bottom, lessThan(tester.getRect(connect).top));
    gFFI.peerTabModel.setTabVisible(PeerTabIndex.recent.index, false);
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsNothing);
    expect(tester.widget<TextField>(field).controller!.text, '123 456 789');
  }, variant: TargetPlatformVariant.only(TargetPlatform.windows));
}
