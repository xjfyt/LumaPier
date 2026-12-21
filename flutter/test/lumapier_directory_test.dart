import 'package:flutter/material.dart';
import 'package:flutter_hbb/desktop/widgets/lumapier_directory.dart';
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/models/peer_model.dart';
import 'package:flutter_hbb/models/peer_tab_model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client extends Fake implements RustdeskImpl {
  List<String> favorites = ['600'];
  int refreshes = 0;
  @override
  bool isOutgoingOnly({dynamic hint}) => false;
  @override
  Future<String> mainGetMyId({dynamic hint}) async => '700';
  @override
  Future<List<String>> mainGetFav({dynamic hint}) async => favorites;
  @override
  Future<void> mainStoreFav({required List<String> favs, dynamic hint}) async {
    favorites = favs;
  }

  @override
  Future<void> mainLoadFavPeers({dynamic hint}) async {
    refreshes++;
  }

  @override
  String translate(
          {required String name, required String locale, dynamic hint}) =>
      name;
}

void main() {
  final first = Peer.fromJson({'id': '600', 'alias': 'Office'});
  final second =
      Peer.fromJson({'id': '500100', 'alias': 'Studio', 'platform': 'Android'});
  final book = Peer.fromJson({'id': '600', 'alias': 'Home'});
  late _Client client;
  Peer? selected;
  bool opened = false;
  setUp(() {
    client = _Client();
    platformFFI.setBindingForTesting(client);
    opened = false;
    selected = null;
  });

  Widget page(
          {bool favorites = false,
          bool restricted = false,
          double width = 680}) =>
      MaterialApp(
        theme: ThemeData.dark(),
        home: Scaffold(
            body: SizedBox(
          width: width,
          child: LumaPierDirectory(
            sources: {
              if (!restricted)
                PeerTabIndex.recent: [first, second, Peer.loading()],
              PeerTabIndex.fav: [first],
              PeerTabIndex.ab: [book],
            },
            favoritesOnly: favorites,
            onSelect: (peer) => selected = peer,
            onOpenLibrary: () => opened = true,
          ),
        )),
      );

  testWidgets(
      'account view separates owned, shared, recent and favorite devices',
      (tester) async {
    final shared = Peer.fromJson({'id': '501', 'alias': 'Shared'});
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
      body: LumaPierDirectory(
        ownedIds: const {'600'},
        accountFavoriteIds: const {'600'},
        sources: {
          PeerTabIndex.group: [book, shared],
          PeerTabIndex.recent: [second],
          PeerTabIndex.fav: [first],
          PeerTabIndex.ab: [second],
        },
        favoritesOnly: false,
        inlineFavorites: true,
        onSelect: (peer) => selected = peer,
        onOpenLibrary: () {},
      ),
    )));
    await tester.pumpAndSettle();
    for (final entry in {
      'My devices': 'Home',
      'Accessible devices': 'Shared',
      'Recent sessions': 'Studio',
      'Favorite devices': 'Office',
    }.entries) {
      final chip = find.widgetWithText(ChoiceChip, entry.key);
      await tester.ensureVisible(chip);
      await tester.tap(chip);
      await tester.pumpAndSettle();
      expect(find.byTooltip('Account · Favorite devices'),
          entry.key == 'My devices' ? findsOneWidget : findsNothing);
      for (final name in ['Home', 'Shared', 'Studio', 'Office']) {
        expect(find.text(name),
            name == entry.value ? findsOneWidget : findsNothing);
      }
    }
  });

  testWidgets('deduplicates by ID and keeps address book context',
      (tester) async {
    await tester.pumpWidget(page());
    await tester.pumpAndSettle();
    expect(find.textContaining('This device'), findsOneWidget);
    expect(find.text('Office'), findsNothing);
    await tester.tap(find.text('Home'));
    expect(selected, same(book));
    await tester.tap(find.byTooltip('Device library'));
    expect(opened, isTrue);
    await tester.tap(find.text('Computers  2'));
    await tester.pumpAndSettle();
    expect(find.text('Home'), findsNothing);
    expect(find.text('Studio'), findsOneWidget);
    await tester.tap(find.byTooltip('Search'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '500 100');
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('Home'), findsNothing);
  });

  testWidgets('switching sections clears search and protects local device',
      (tester) async {
    await tester.pumpWidget(page());
    await tester.pumpAndSettle();
    await tester.tap(find.text('This device'));
    await tester.pumpAndSettle();
    expect(selected, isNull);
    await tester.tap(find.widgetWithText(TextButton, 'Close'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Search'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'missing');
    await tester.pumpAndSettle();
    expect(find.text('No matching devices'), findsOneWidget);
    await tester.pumpWidget(page(favorites: true, width: 200));
    await tester.pumpAndSettle();
    expect(find.byType(TextField), findsNothing);
    expect(find.text('Office'), findsOneWidget);
    await tester.pumpWidget(page(width: 200));
    await tester.pumpAndSettle();
    expect(find.text('This device'), findsOneWidget);
  });

  testWidgets('favorites can be added from recent entries and removed',
      (tester) async {
    await tester.pumpWidget(page(favorites: true));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add favorite device'));
    await tester.pumpAndSettle();
    expect(find.text('Office'), findsNothing);
    await tester.tap(find.text('Studio'));
    await tester.pumpAndSettle();
    expect(client.favorites, ['600', '500100']);
    expect(client.refreshes, 1);
    expect(selected, isNull);
    await tester.tap(find.byTooltip('More'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove from Favorites'));
    await tester.pumpAndSettle();
    expect(client.favorites, ['500100']);
    expect(client.refreshes, 2);
  });

  testWidgets('narrow window respects hidden recent list and exposes details',
      (tester) async {
    await tester
        .pumpWidget(page(favorites: true, restricted: true, width: 200));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Add favorite device'), findsNothing);
    expect(find.text('Studio'), findsNothing);
    expect(find.byTooltip('Connect'), findsOneWidget);
    await tester.tap(find.byTooltip('More'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Device details'));
    await tester.pumpAndSettle();
    expect(find.textContaining('ID   600'), findsOneWidget);
    expect(selected, isNull);
  });
}
