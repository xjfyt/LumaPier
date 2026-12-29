import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_transport.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

const _origin = 'https://station.example:8443';
const _local = '0000000001';
const _remote = '0000000002';
const _sid = '00000000-0000-4000-8000-000000000003';

class _Site extends ViewerTransport {
  @override
  String get platform => 'iOS';
  @override
  Future<String> installation(Uri site) async => _sid;

  final events = StreamController<dynamic>.broadcast(sync: true);
  final sent = <Map<String, dynamic>>[];
  final requests = <String>[];
  final loginBodies = <Map<String, dynamic>>[];
  bool requireCode = false;
  String owner = '1';
  String os = 'Windows';
  String loginGuid = '1';
  bool closed = false;
  Completer<void>? delayConnect;

  @override
  Future<Map<String, dynamic>> request(Uri uri,
      {String? bearer, Map<String, dynamic>? body}) async {
    expect(uri.origin, _origin);
    expect(uri.query, isEmpty);
    requests.add(uri.path);
    if (uri.path == '/api/login') {
      expect(bearer, isNull);
      loginBodies.add(body!);
      if (requireCode && loginBodies.length == 1) {
        return {
          'type': 'email_check',
          'tfa_type': 'tfa_check',
          'secret': 'fixture-challenge',
          'user': {'guid': '1'}
        };
      }
      return {
        'type': 'access_token',
        'access_token': 'fixture',
        'user': {'guid': loginGuid, 'name': 'test'}
      };
    }
    expect(bearer, 'fixture');
    switch (uri.path) {
      case '/api/desktop/register':
        expect(body, isEmpty);
        return {'code': 0, 'id': _local};
      case '/api/logout':
        return {};
      case '/api/desktop/devices':
        expect(body, isNull);
        return {
          'code': 0,
          'scope': 'owned',
          'local_id': _local,
          'total': 1,
          'data': [
            {
              'status': 1,
              'id': _remote,
              'owned': true,
              'owner_guid': owner,
              'online': true,
              'preference': {'id': _remote, 'alias': 'Desk'},
              'info': {'device_name': 'Test', 'os': os}
            }
          ]
        };
      default:
        fail('Unexpected endpoint');
    }
  }

  @override
  Future<ViewerLink> connect(Uri site, String bearer) async {
    expect(site.origin, _origin);
    expect(bearer, 'fixture');
    await delayConnect?.future;
    return ViewerLink(events.stream, (text) => sent.add(jsonDecode(text)),
        () async {
      closed = true;
      await events.close();
    });
  }

  void signal(Map<String, Object> data) => events.add(jsonEncode(data));

  void invite() {
    signal({'type': 'ready', 'id': _local, 'viewer': true});
    signal({'type': 'waiting', 'sid': _sid});
  }

  void start() {
    invite();
    signal({'type': 'started', 'sid': _sid, 'same': true, 'v': 2});
  }

  void frame({String sid = _sid}) {
    final bytes = img.encodeJpg(img.Image(width: 32, height: 20));
    events.add(Uint8List.fromList([...ascii.encode(sid), ...bytes]));
  }
}

void main() {
  late _Site site;
  late DesktopViewerService viewer;
  Future<void> login() => viewer.signIn(_origin, 'test', 'sample');
  Future<void> watch() async {
    await login();
    await viewer.watch(viewer.devices.single);
  }

  setUp(() {
    site = _Site();
    viewer = DesktopViewerService(transport: site);
  });
  tearDown(() => viewer.dispose());

  test('only an HTTPS origin can receive credentials', () async {
    for (final invalid in [
      'http://example.test',
      'https://example.test/../',
      'https://user@example.test',
      'https://example.test?token=x',
      'https://example.test:0',
      'https://example.test:65536',
      'https://example.test/#fragment',
    ]) {
      await viewer.signIn(invalid, 'test', 'sample');
      expect(viewer.error, isNotNull);
    }
    expect(site.requests, isEmpty);
    expect(viewerSite('HTTPS://STATION.EXAMPLE:8443/').origin, _origin);
  });

  test('verification uses the challenge only, then registers a mobile viewer',
      () async {
    site.requireCode = true;
    await login();
    expect(viewer.phase, ViewerPhase.verification);
    expect(viewer.totp, isTrue);
    expect(site.loginBodies.single['id'], 'lumapier-viewer:iOS');
    await viewer.verify('123456');
    expect(site.loginBodies.last,
        {'secret': 'fixture-challenge', 'tfaCode': '123456'});
    expect(viewer.devices.single.name, 'Desk');
    await viewer.signOut();
    expect(viewer.devices, isEmpty);
    expect(site.requests.last, '/api/logout');
  });

  test('mismatched second factor identity cannot enter the directory',
      () async {
    site.requireCode = true;
    await login();
    site.loginGuid = '2';
    await viewer.verify('111111');
    expect(site.requests, isNot(contains('/api/desktop/register')));
    expect(viewer.devices, isEmpty);
    expect(site.requests.last, '/api/logout');
  });

  test('drops stale devices on ownership or platform changes', () async {
    await login();
    final device = viewer.devices.single;
    site.owner = '2';
    await viewer.refresh();
    expect(viewer.devices, isEmpty);
    await viewer.watch(device);
    expect(viewer.phase, ViewerPhase.directory);
    site.owner = '1';
    site.os = 'macOS';
    await viewer.refresh();
    expect(viewer.devices, isEmpty);
  });

  test('view-only JPEG session clears immediately on background', () async {
    await watch();
    site.start();
    expect(site.sent.first, {'type': 'call', 'id': _remote, 'watch': true});
    expect(viewer.phase, ViewerPhase.watching);
    expect(viewer.frame, isNull);
    site.frame();
    expect(viewer.frame, isNotEmpty);
    viewer.background();
    expect(viewer.frame, isNull);
    expect(viewer.target, isNull);
    expect(viewer.phase, ViewerPhase.directory);
    expect(site.closed, isTrue);
    expect(site.sent.map((m) => m['type']), ['call', 'profile', 'end']);
  });

  test('a declined invitation closes without entering the viewer', () async {
    await watch();
    site.invite();
    site.signal({'type': 'ended', 'sid': _sid, 'reason': 'declined'});
    expect(viewer.phase, ViewerPhase.directory);
    expect(viewer.error, contains('拒绝'));
    expect(site.sent, hasLength(1));
  });

  test('a non-viewer registration must never issue a call', () async {
    await watch();
    site.signal({'type': 'ready', 'id': _local, 'tools': true});
    expect(site.sent, isEmpty);
    expect(site.closed, isTrue);
  });

  test('an unexpected cross-account start cannot receive pixels', () async {
    await watch();
    site.invite();
    site.signal({'type': 'started', 'sid': _sid, 'same': false, 'v': 2});
    expect(viewer.frame, isNull);
    expect(site.sent.map((m) => m['type']), ['call', 'end']);
    expect(site.closed, isTrue);
  });

  test('a small packet with oversized decoded dimensions is rejected',
      () async {
    await watch();
    site.start();
    site.events.add([
      ...ascii.encode(_sid),
      0xff,
      0xd8,
      0xff,
      0xc0,
      0,
      8,
      8,
      0xff,
      0xff,
      0xff,
      0xff,
      3,
      0xff,
      0xd9
    ]);
    expect(viewer.frame, isNull);
    expect(viewer.error, contains('画面格式'));
    expect(site.closed, isTrue);
  });

  test('a frame from another session invalidates displayed pixels', () async {
    await watch();
    site.start();
    site.frame();
    expect(viewer.frame, isNotNull);
    site.frame(sid: '00000000-0000-4000-8000-000000000004');
    expect(viewer.frame, isNull);
    expect(site.closed, isTrue);
  });

  test('revocation ends the active session without replaying its invitation',
      () async {
    await watch();
    site.start();
    site.frame();
    await site.events.close();
    expect(viewer.frame, isNull);
    expect(viewer.phase, ViewerPhase.directory);
    expect(site.sent.where((m) => m['type'] == 'call'), hasLength(1));
  });

  test('leaving during connection closes a late socket without sending a call',
      () async {
    await login();
    site.delayConnect = Completer<void>();
    final connection = viewer.watch(viewer.devices.single);
    viewer.stop();
    site.delayConnect!.complete();
    await connection;
    expect(site.sent, isEmpty);
    expect(site.closed, isTrue);
    expect(viewer.phase, ViewerPhase.directory);
  });
}
