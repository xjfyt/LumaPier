import 'dart:async';
import 'dart:convert';

import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/hbbs/hbbs.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_test/flutter_test.dart';

const _actor = {'name': 'alice', 'guid': '7', 'status': 1};
const _row = {
  'id': 'other',
  'user_name': 'alice',
  'owner_guid': '7',
  'owned': true,
  'row_id': 12,
  'online': true,
  'status': 1,
  'password': 'ignored',
  'hash': 'ignored',
};

class _Bridge extends Fake implements RustdeskImpl {
  bool favorite = true;
  String server = 'https://example.invalid/';
  final options = <String, String>{};
  final calls = <Uri>[];
  final started = Completer<void>();
  final release = Completer<void>();

  @override
  Future<String> mainGetMyId({dynamic hint}) async => 'self';
  @override
  Future<String> mainGetUuid({dynamic hint}) async => 'uuid';
  @override
  Future<String> mainGetApiServer({dynamic hint}) async => server;
  @override
  Future<void> mainSetLocalOption(
      {required String key, required String value, dynamic hint}) async {
    options[key] = value;
  }

  @override
  String mainGetLocalOption({required String key, dynamic hint}) =>
      key == kOptionEnableFlutterHttpOnRust ? 'Y' : options[key] ?? '';
  @override
  String getLocalFlutterOption({required String k, dynamic hint}) => '';
  @override
  String mainGetBuildinOption({required String key, dynamic hint}) => '';
  @override
  String translate(
          {required String name, required String locale, dynamic hint}) =>
      name;
  @override
  bool isDisableAb({dynamic hint}) => false;
  @override
  bool isDisableAccount({dynamic hint}) => false;
  @override
  bool isDisableGroupPanel({dynamic hint}) => false;
  @override
  Future<void> mainHttpRequest(
      {required String url,
      required String method,
      String? body,
      required String header,
      dynamic hint}) async {
    calls.add(Uri.parse(url));
    if (!started.isCompleted) started.complete();
    await release.future;
  }

  @override
  Future<String?> mainGetHttpStatus({required String url, dynamic hint}) async {
    final uri = Uri.parse(url);
    return jsonEncode({
      'headers': {},
      'status_code': 200,
      'body': jsonEncode(uri.path == '/api/currentUser'
          ? _actor
          : {
              'scope': uri.queryParameters['scope'],
              'total': 1,
              'data': [
                {
                  ..._row,
                  'preference': {'alias': 'Office', 'favorite': favorite}
                }
              ],
            })
    });
  }
}

void main() {
  // On Linux, constructing InputModel registers a mouse MethodChannel.
  TestWidgetsFlutterBinding.ensureInitialized();
  late _Bridge bridge;
  setUpAll(() async {
    isTest = true;
    platformFFI.setBindingForTesting(_Bridge());
    await initGlobalFFI();
  });
  setUp(() async {
    bridge = _Bridge();
    platformFFI.setBindingForTesting(bridge);
    await gFFI.userModel.completeLogin(LoginResponse(
      type: HttpType.kAuthResTypeToken,
      access_token: 'demo',
      user: UserPayload.fromJson(_actor),
    ));
  });
  test('loads only the peers endpoint and rechecks a handoff independently',
      () async {
    bridge.release.complete();
    final group = gFFI.groupModel;
    await group.pull();
    final peer = group.ownedPeers.single;
    expect(peer.alias, 'Office');
    expect(group.accountFavoriteIds.single, 'other');
    expect(peer.online, isTrue);
    expect(peer.password, isEmpty);
    expect(peer.hash, isEmpty);
    expect(bridge.calls.single.path, '/api/peers');
    expect(
        await group.canLaunchOwnedDevice(
            apiServer: 'https://example.invalid',
            account: 'alice',
            accountGuid: '7',
            deviceId: 'other',
            rowId: 12),
        isTrue);
    expect(bridge.calls.map((uri) => uri.path),
        ['/api/peers', '/api/currentUser', '/api/peers']);
    expect(bridge.calls.last.queryParameters['exact_id'], 'other');
    bridge.favorite = false;
    await group.pull();
    expect(group.accountFavoriteIds, isEmpty);
  });

  for (final change in ['logout', 'site', 'token']) {
    test('discards the old directory response after $change', () async {
      final group = gFFI.groupModel;
      final pending = group.pull();
      await bridge.started.future;
      switch (change) {
        case 'logout':
          await gFFI.userModel.reset();
        case 'site':
          bridge.server = 'https://other.invalid';
        case 'token':
          bridge.options['access_token'] = 'replacement';
      }
      bridge.release.complete();
      await pending;
      expect(group.peers, isEmpty);
      expect(group.groupLoading.value, isFalse);
      expect(bridge.calls, hasLength(1));
    });
  }
}
