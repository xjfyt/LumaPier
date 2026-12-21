import 'package:flutter_hbb/models/account_directory.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const actor = {'name': 'alice', 'guid': '7', 'status': 1};
  const owner = {
    'id': 'office',
    'user_name': 'alice',
    'status': 1,
    'row_id': 20,
    'owned': true,
    'owner_guid': '7',
  };
  AccountDirectory directory(DirectoryGet get) => AccountDirectory(
        server: 'https://example.invalid/prefix/',
        account: 'alice',
        guid: '7',
        localId: 'self',
        get: get,
      );

  test('membership requires explicit scope and consistent account identity',
      () async {
    final devices = await directory((uri) async {
      expect(uri.path, '/prefix/api/peers');
      expect(uri.queryParameters, {
        'accessible': '',
        'scope': 'accessible',
        'current': '1',
        'pageSize': '100',
        'status': '1',
      });
      return {
        'scope': 'accessible',
        'total': 7,
        'data': [
          owner,
          {...owner, 'id': 'self'},
          {...owner, 'id': 'unverified', 'owner_guid': '8'},
          {...owner, 'id': 'disabled', 'status': 0},
          {...owner, 'id': 'renamed', 'user_name': 'other'},
          {'id': 'shared', 'user_name': 'bob', 'owned': false, 'status': 1},
          {'id': 'unknown', 'user_name': 'alice', 'status': 1},
        ]
      };
    }).load();
    expect(devices.map((d) => (d.row['id'], d.owned)),
        [('office', true), ('shared', false)]);
  });

  test('unscoped legacy visibility only shows matching usernames', () async {
    final devices = await directory((_) async => {
          'total': 3,
          'data': [
            {'id': 'a', 'user_name': 'alice', 'status': 1},
            {'id': 'b', 'user_name': 'Alice', 'status': 1},
            owner,
          ]
        }).load();
    expect(devices.single.row['id'], 'a');
  });

  test('loads all pages and rejects partial or shifted snapshots', () async {
    final rows = List.generate(101, (i) => {...owner, 'id': '$i'});
    AccountDirectory page(DirectoryJson last) =>
        directory((uri) async => uri.queryParameters['current'] == '1'
            ? {
                'scope': 'accessible',
                'total': 101,
                'data': rows.take(100).toList()
              }
            : {
                'scope': 'accessible',
                'total': 101,
                'data': [rows.last],
                ...last
              });
    expect(await page({}).load(), hasLength(101));
    for (final mutation in <DirectoryJson>[
      {'scope': 'owned'},
      {'total': 102},
      {'data': []},
      {
        'data': [rows.first]
      },
    ]) {
      await expectLater(page(mutation).load(), throwsFormatException);
    }
  });

  test('handoff insists on a fresh, unique, enabled row on the same account',
      () async {
    Future<bool> verify(
            {DirectoryJson user = actor,
            DirectoryJson row = owner,
            DirectoryJson result = const {}}) =>
        directory((uri) async {
          expect(uri.queryParameters, {
            'scope': 'owned',
            'exact_id': 'office',
            'current': '1',
            'pageSize': '2',
            'status': '1',
          });
          return {
            'scope': 'owned',
            'total': 1,
            'data': [row],
            ...result
          };
        }).verifyTarget(user, 'office', 20);
    expect(await verify(), isTrue);
    expect(await verify(user: {...actor, 'guid': '8'}), isFalse);
    expect(await verify(user: {...actor, 'status': 0}), isFalse);
    for (final mutation in <DirectoryJson>[
      {'owner_guid': '8'},
      {'owned': false},
      {'status': 0},
      {'id': 'another'},
      {'row_id': 21},
      {'row_id': '20'},
    ]) {
      expect(await verify(row: {...owner, ...mutation}), isFalse);
    }
    for (final mutation in <DirectoryJson>[
      {'scope': null},
      {'scope': 'accessible'},
      {'total': 2},
      {
        'data': [owner, owner]
      },
    ]) {
      expect(await verify(result: mutation), isFalse);
    }
  });
}
