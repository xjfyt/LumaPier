import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart' show ListenableBuilder, MaterialApp;
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_page.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/mobile_lan.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_session.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_touch.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_transport.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

const _origin = 'https://station.example:8443';
const _local = '0000000001';
const _remote = '0000000002';
const _sid = '00000000-0000-4000-8000-000000000003';

class _Site extends ViewerTransport {
  @override
  String platform = 'iOS';
  @override
  bool supportsMobileLan = false;
  @override
  Future<String> installation(Uri site) async => _sid;

  var events = StreamController<dynamic>.broadcast(sync: true);
  final sent = <Map<String, dynamic>>[];
  final requests = <String>[];
  final loginBodies = <Map<String, dynamic>>[];
  bool requireCode = false;
  String owner = '1';
  String os = 'Windows';
  Map<String, Object>? capabilities;
  String loginGuid = '1';
  bool closed = false;
  bool online = true;
  String alias = 'Desk';
  int? rowId = 42;
  int connections = 0;
  Completer<void>? delayConnect;
  Completer<void>? delayDirectory;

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
        await delayDirectory?.future;
        return {
          'code': 0,
          'scope': 'owned',
          'local_id': _local,
          'total': 1,
          'data': [
            {
              'status': 1,
              'id': _remote,
              if (rowId != null) 'row_id': rowId,
              'owned': true,
              'owner_guid': owner,
              'online': online,
              if (capabilities != null) 'capabilities': capabilities,
              'preference': {'id': _remote, 'alias': alias},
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
    connections++;
    if (events.isClosed) {
      events = StreamController<dynamic>.broadcast(sync: true);
    }
    final socket = events;
    return ViewerLink(socket.stream, (text) => sent.add(jsonDecode(text)),
        () async {
      closed = true;
      await socket.close();
    });
  }

  @override
  Future<ViewerLink> connectAndroidHost(Uri site, String bearer) =>
      connect(site, bearer);

  void signal(Map<String, Object> data) => events.add(jsonEncode(data));

  void invite({bool modern = false}) {
    signal({
      'type': 'ready',
      'id': _local,
      'viewer': true,
      if (modern) 'mobile_control': true,
      if (modern) 'display': true,
      if (supportsMobileLan) 'mobile_lan': true
    });
    signal({'type': 'waiting', 'sid': _sid});
  }

  void start({bool control = false, bool display = false}) {
    invite(modern: control || display);
    signal({
      'type': 'started',
      'sid': _sid,
      'same': true,
      'v': 2,
      if (control || display) 'mobile': true,
      if (control) 'control': true,
      if (display) 'display': true,
      if (supportsMobileLan) 'mobile_lan': true
    });
  }

  void frame({String sid = _sid}) {
    final bytes = img.encodeJpg(img.Image(width: 32, height: 20));
    events.add(Uint8List.fromList([...ascii.encode(sid), ...bytes]));
  }
}

class _Direct extends MobileLan {
  _Direct(
      {required super.sid,
      required super.sendSignal,
      required super.onFrame,
      required super.onRoute});
  final inputs = <Map<String, Object>>[];
  @override
  bool input(Map<String, Object> message) {
    inputs.add(message);
    return true;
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

  test('directory blocks unsupported or busy modes but preserves watching',
      () async {
    site.capabilities = {
      'watch': true,
      'mobile_control': false,
      'display': false,
      'busy': true,
    };
    await login();
    await viewer.watch(viewer.devices.single);
    expect(viewer.phase, ViewerPhase.directory);
    site.capabilities!['busy'] = false;
    await viewer.refresh();
    final device = viewer.devices.single;
    await viewer.control(device);
    await viewer.display(device);
    expect(viewer.phase, ViewerPhase.directory);
    await viewer.watch(device);
    site.start();
    expect(site.sent.first, {'type': 'call', 'id': _remote, 'watch': true});
    viewer.stop();
  });

  test('a malformed capability snapshot cannot keep a stale target', () async {
    await login();
    expect(viewer.devices.single.mobileControl, isNull);
    site.capabilities = {'mobile_control': 'yes'};
    await viewer.refresh();
    expect(viewer.devices, isEmpty);
    expect(viewer.error, isNotEmpty);
  });

  test('view-only JPEG session clears immediately on background', () async {
    await watch();
    site.start();
    expect(site.sent.first, {'type': 'call', 'id': _remote, 'watch': true});
    expect(viewer.phase, ViewerPhase.watching);
    expect(viewer.frame, isNull);
    site.frame();
    expect(viewer.frame, isNotEmpty);
    viewer.key('a', true);
    viewer.move(.5, .5);
    expect(viewer.text('你好'), isFalse);
    viewer.background();
    expect(viewer.frame, isNull);
    expect(viewer.target, isNull);
    expect(viewer.phase, ViewerPhase.directory);
    expect(site.closed, isTrue);
    expect(site.sent.map((m) => m['type']), ['call', 'profile', 'end']);
  });

  test('old servers cannot turn a control call into a watch', () async {
    await login();
    await viewer.control(viewer.devices.single);
    site.signal({'type': 'ready', 'viewer': true, 'id': _local});
    expect(site.sent, isEmpty);
    expect(site.closed, isTrue);
    expect(viewer.phase, ViewerPhase.directory);
  });

  test('a control call needs host consent for the exact mode', () async {
    await login();
    await viewer.control(viewer.devices.single);
    site.invite(modern: true);
    site.signal(
        {'type': 'started', 'v': 2, 'same': true, 'mobile': true, 'sid': _sid});
    expect(viewer.controlling, isFalse);
    expect(site.sent.map((m) => m['type']), ['call', 'end']);
  });

  test('a display invite never falls back to viewing the primary screen',
      () async {
    await login();
    await viewer.display(viewer.devices.single);
    site.invite(modern: true);
    site.signal(
        {'type': 'started', 'v': 2, 'same': true, 'mobile': true, 'sid': _sid});
    expect(viewer.phase, ViewerPhase.directory);
    expect(site.sent.map((m) => m['type']), ['call', 'end']);
  });

  test('a missing display is not reported as a personal rejection', () async {
    await login();
    await viewer.display(viewer.devices.single);
    site.invite(modern: true);
    site.signal({'type': 'ended', 'sid': _sid, 'reason': 'declined'});
    expect(viewer.phase, ViewerPhase.directory);
    expect(viewer.error, contains('扩展屏'));
    expect(site.sent, hasLength(1));
  });

  test('secondary display requests watch and cannot submit input', () async {
    await login();
    await viewer.display(viewer.devices.single);
    site.start(display: true);
    site.frame();
    expect(viewer.displayRequested, isTrue);
    expect(viewer.frame, isNotEmpty);
    viewer.button(.5, .5, 0, true);
    viewer.scroll(.5, .5, 1);
    viewer.key('shift', true);
    expect(viewer.text('测试'), isFalse);
    expect(site.sent.first,
        {'type': 'call', 'id': _remote, 'watch': true, 'display': true});
    expect(site.sent.map((m) => m['type']), ['call', 'profile']);
  });

  test('control requires the first frame and releases held input on exit',
      () async {
    await login();
    await viewer.control(viewer.devices.single);
    site.start(control: true);
    expect(site.sent.first, {'type': 'call', 'id': _remote, 'watch': false});
    expect(viewer.controlling, isFalse);
    viewer.key('a', true);
    viewer.button(.5, .5, 0, true);
    expect(viewer.text('测试'), isFalse);
    site.frame();
    expect(viewer.controlling, isTrue);
    viewer.move(double.nan, 0);
    viewer.move(.5, 1);
    viewer.scroll(0, 1, -30);
    viewer.key('invalid', true);
    viewer.key('control', true);
    viewer.button(.5, .5, 1, true);
    viewer.background();
    viewer.move(1, 1);
    final inputs = site.sent.where((m) => m['type'] == 'input');
    expect(inputs.every((m) => m['sid'] == _sid), isTrue);
    expect(inputs.map((m) => m['event']), [
      {'kind': 'move', 'x': 32768, 'y': 65535},
      {'kind': 'scroll', 'x': 0, 'y': 65535, 'delta': -10},
      {'kind': 'key', 'key': 'control', 'down': true},
      {'kind': 'button', 'button': 1, 'down': true, 'x': 32768, 'y': 32768},
      {'kind': 'release'},
    ]);
    expect(site.sent.last, {'type': 'end', 'sid': _sid});
    expect(viewer.controlling, isFalse);
    expect(viewer.frame, isNull);
  });

  test('text uses UTF-8 length and a per-session limit without storing text',
      () async {
    await login();
    await viewer.control(viewer.devices.single);
    site.start(control: true);
    site.frame();
    for (final invalid in [
      '',
      'a\nb',
      '\u061c',
      '\u200e',
      '\u202e',
      '\ud800',
      '汉' * 86
    ]) {
      expect(viewer.text(invalid), isFalse);
    }
    expect(viewer.text('${'汉' * 85}a'), isTrue);
    for (int i = 0; i < 7; i++) {
      expect(viewer.text('你好'), isTrue);
    }
    expect(viewer.text('第九条'), isFalse);
    expect(site.sent.where((m) => m['type'] == 'text'), hasLength(8));
    expect(site.sent.last, {'type': 'text', 'sid': _sid, 'text': '你好'});
  });

  late _Direct lan;
  late void Function(bool, String?) route;
  late void Function(Uint8List) arrive;
  Future<void> startLan({bool display = false}) async {
    viewer.dispose();
    viewer = DesktopViewerService(
        transport: site,
        lanFactory: ({
          required sid,
          required sendSignal,
          required onFrame,
          required onRoute,
        }) {
          route = onRoute;
          arrive = onFrame;
          return lan = _Direct(
              sid: sid,
              sendSignal: sendSignal,
              onFrame: onFrame,
              onRoute: onRoute);
        });
    site.supportsMobileLan = true;
    await login();
    if (display) {
      await viewer.display(viewer.devices.single);
    } else {
      await viewer.control(viewer.devices.single);
    }
    site.start(control: !display, display: display);
  }

  test('a preview stays visible but read-only until the next route delivers',
      () async {
    await startLan();
    site.frame();
    final preview = viewer.frame;
    expect(viewer.negotiating, isTrue);
    expect(viewer.previewing, isTrue);
    viewer.key('shift', true);
    expect(viewer.text('等待'), isFalse);
    route(true, null);
    expect(viewer.negotiating, isFalse);
    expect(viewer.previewing, isTrue);
    expect(viewer.frame, same(preview));
    expect(viewer.controlling, isFalse);
    expect(lan.inputs, isEmpty);
    expect(site.sent.where((m) => m['type'] == 'input'), isEmpty);
    final jpeg = img.encodeJpg(img.Image(width: 16, height: 8));
    final packet = Uint8List.fromList([...ascii.encode(_sid), ...jpeg]);
    arrive(packet);
    final direct = viewer.frame;
    expect(direct, jpeg);
    expect(viewer.previewing, isFalse);
    expect(viewer.direct, isTrue);
    viewer.key('shift', true);
    expect(lan.inputs.single['event'],
        {'kind': 'key', 'key': 'shift', 'down': true});
    expect(viewer.text('你好'), isTrue);
    expect(site.sent.last['type'], 'text');
    expect(
        site.sent.where((m) => m['type'] == 'profile').single['height'], 720);
    site.signal({'type': 'relay', 'sid': _sid});
    expect(viewer.frame, same(direct));
    expect(viewer.controlling, isFalse);
    expect(viewer.direct, isFalse);
    arrive(packet);
    expect(viewer.frame, same(direct));
    site.frame();
    viewer.key('shift', false);
    viewer.move(0, 1);
    expect(site.sent.where((m) => m['type'] == 'input'), hasLength(1));
    await site.events.close();
    arrive(packet);
    route(true, null);
    expect(viewer.direct, isFalse);
    expect(viewer.frame, isNull);
    expect(viewer.controlling, isFalse);
  });

  testWidgets(
      'cutover keeps touch and keyboard locked until the new picture is shown',
      (tester) async {
    await startLan();
    site.frame();
    await tester.pumpWidget(MaterialApp(
        home: ListenableBuilder(
            listenable: viewer,
            builder: (_, __) => ViewerSession(service: viewer))));
    ViewerTouch canvas() =>
        tester.widget<ViewerTouch>(find.byType(ViewerTouch));
    Future<void> waitForWidth(double width) async {
      final wait = Stopwatch()..start();
      while (canvas().sourceSize.width != width && wait.elapsed.inSeconds < 5) {
        await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 5)));
        await tester.pump();
      }
      expect(canvas().sourceSize.width, width);
    }

    await waitForWidth(32);
    route(true, null);
    final jpeg = img.encodeJpg(img.Image(width: 16, height: 8));
    arrive(Uint8List.fromList([...ascii.encode(_sid), ...jpeg]));
    await tester.pump();
    expect(canvas().enabled, isFalse);
    expect(find.byTooltip('键盘与快捷键'), findsNothing);
    await waitForWidth(16);
    await tester.pump();
    expect(canvas().enabled, isTrue);
    expect(find.byTooltip('键盘与快捷键'), findsOneWidget);
    viewer.stop();
    await tester.pump();
  });

  test('only a direct second display upgrades to 1080p once, then reverts',
      () async {
    await startLan(display: true);
    final profiles = site.sent.where((m) => m['type'] == 'profile');
    expect(profiles.single['height'], 720);
    route(true, null);
    route(true, null);
    expect(profiles, hasLength(2));
    expect(profiles.last, {
      'type': 'profile',
      'sid': _sid,
      'height': 1080,
      'quality': 80,
      'fps': 15,
      'mbps': 0,
      'auto': true
    });
    final jpeg =
        img.encodeJpg(img.Image(width: 1920, height: 1080), quality: 80);
    final packet = Uint8List.fromList([...ascii.encode(_sid), ...jpeg]);
    arrive(packet);
    site.frame(); // An old relay picture must not replace the direct picture.
    final codec = await ui.instantiateImageCodec(viewer.frame!);
    final image = (await codec.getNextFrame()).image;
    expect((image.width, image.height), (1920, 1080));
    image.dispose();
    codec.dispose();
    final direct = viewer.frame;
    site.signal({'type': 'relay', 'sid': _sid});
    expect(viewer.frame, same(direct));
    expect(profiles, hasLength(3));
    expect(profiles.last, profiles.first);
    route(true, null);
    arrive(packet);
    expect(viewer.frame, same(direct));
    expect(viewer.direct, isFalse);
    expect(profiles, hasLength(3));
    site.frame();
    expect(viewer.frame, isNot(same(direct)));
    expect(viewer.previewing, isFalse);
    expect(viewer.controlling, isFalse);
  });

  testWidgets('a preview does not mask a missing first frame after fallback',
      (tester) async {
    await startLan(display: true);
    await tester.pump(const Duration(milliseconds: 250));
    site.frame();
    final preview = viewer.frame;
    expect(preview, isNotNull);
    await tester.pump(const Duration(seconds: 4));
    expect(site.sent.last['type'], 'relay');
    expect(viewer.frame, same(preview));
    await tester.pump(const Duration(seconds: 15));
    expect(viewer.frame, isNull);
    expect(viewer.error, contains('切换连接'));
  });

  test('a failed direct negotiation never raises the relay budget', () async {
    await startLan(display: true);
    site.signal({'type': 'relay', 'sid': _sid});
    route(true, null);
    expect(
        site.sent.where((m) => m['type'] == 'profile').single['height'], 720);
    expect(viewer.direct, isFalse);
  });

  test('a direct display keeps the one MiB JPEG limit', () async {
    await startLan(display: true);
    route(true, null);
    final oversized = Uint8List(36 + 1024 * 1024 + 1);
    oversized.setRange(0, 36, ascii.encode(_sid));
    arrive(oversized);
    expect(viewer.phase, ViewerPhase.directory);
    expect(viewer.frame, isNull);
    expect(site.closed, isTrue);
  });

  test('Android receiving excludes outbound calls and ends on logout',
      () async {
    site.platform = 'Android';
    await login();
    final host = await viewer.connectAndroidHost();
    expect(viewer.hosting, isTrue);
    expect(viewer.localId, _local);
    viewer.background();
    expect(viewer.hosting, isTrue);
    await viewer.control(viewer.devices.single);
    expect(viewer.phase, ViewerPhase.directory);
    expect(site.sent, isEmpty);
    await viewer.signOut();
    expect(site.closed, isTrue);
    expect(viewer.hosting, isFalse);
    expect(viewer.localId, isNull);
    expect(() => host.send('{}'), throwsA(isA<ViewerFailure>()));
  });

  test('receiving is Android only and delayed connections cannot revive it',
      () async {
    await login();
    await expectLater(
        viewer.connectAndroidHost(), throwsA(isA<ViewerFailure>()));
    expect(viewer.hosting, isFalse);
    site.platform = 'Android';
    site.delayConnect = Completer<void>();
    final pending = viewer.connectAndroidHost();
    expect(viewer.hosting, isTrue);
    viewer.endAndroidHost();
    site.delayConnect!.complete();
    await expectLater(pending, throwsA(isA<ViewerFailure>()));
    expect(site.closed, isTrue);
    expect(viewer.hosting, isFalse);
    expect(site.sent, isEmpty);
  });

  test('a conflicting host role cannot start a viewer call', () async {
    await watch();
    site.signal(
        {'type': 'ready', 'viewer': true, 'id': _local, 'android_host': true});
    expect(site.sent, isEmpty);
    expect(site.closed, isTrue);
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

  test(
      'a manual control retry refreshes once and requires fresh consent and pixels',
      () async {
    await login();
    await viewer.control(viewer.devices.single);
    site.start(control: true);
    site.frame();
    expect(viewer.controlling, isTrue);
    final previous = viewer.target;
    await site.events.close();
    expect(viewer.retryTarget, (name: 'Desk', id: _remote, mode: '操作'));
    expect(viewer.target, isNull);
    expect(viewer.controlling, isFalse);
    expect(viewer.frame, isNull);
    expect(site.connections, 1);
    await Future.wait([viewer.reinvite(), viewer.reinvite()]);
    expect(site.requests.where((p) => p.endsWith('/devices')), hasLength(2));
    expect(site.connections, 2);
    expect(viewer.target, isNot(same(previous)));
    expect(viewer.target, same(viewer.devices.single));
    expect(viewer.controlRequested, isTrue);
    expect(viewer.retryTarget, isNull);
    expect(viewer.controlling, isFalse);
    expect(viewer.text('test'), isFalse);
    site.invite(modern: true);
    expect(site.sent.last, {'type': 'call', 'id': _remote, 'watch': false});
    expect(viewer.phase, ViewerPhase.waiting);
    expect(viewer.controlling, isFalse);
    site.signal({'type': 'ended', 'sid': _sid, 'reason': 'declined'});
    expect(viewer.retryTarget, isNull);
    await viewer.reinvite();
    expect(site.connections, 2);
  });

  testWidgets(
      'a dropped second display only sends a fresh display request on tap',
      (tester) async {
    final page = DesktopViewerService(transport: site);
    await page.signIn(_origin, 'test', 'sample');
    await page.display(page.devices.single);
    site.start(display: true);
    site.frame();
    site.events.addError(StateError('lost'));
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => page),
    ));
    await tester.pumpAndSettle();
    expect(find.text('需电脑重新确认'), findsOneWidget);
    expect(find.textContaining('· 副屏'), findsOneWidget);
    expect(site.connections, 1);
    await tester.tap(find.text('重新邀请'));
    await tester.pump();
    expect(site.connections, 2);
    site.invite(modern: true);
    expect(site.sent.last,
        {'type': 'call', 'id': _remote, 'watch': true, 'display': true});
    expect(page.frame, isNull);
    expect(page.controlling, isFalse);
    await tester.pump();
    expect(find.text('等待电脑同意副屏共享…'), findsOneWidget);
  });

  testWidgets(
      'back cancels a pending retry and blocks the late directory result',
      (tester) async {
    final page = DesktopViewerService(transport: site);
    await page.signIn(_origin, 'test', 'sample');
    await page.watch(page.devices.single);
    await site.events.close();
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => page),
    ));
    site.delayDirectory = Completer<void>();
    await tester.tap(find.text('重新邀请'));
    await tester.pump();
    expect(find.text('取消重邀'), findsOneWidget);
    await tester.tap(find.byTooltip('搜索设备'));
    await tester.pump();
    expect(find.text('我的电脑'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(page.busy, isFalse);
    site.delayDirectory!.complete();
    await tester.pumpAndSettle();
    expect(page.target, isNull);
    expect(page.retryTarget, isNull);
    expect(site.connections, 1);
  });

  testWidgets('a retry outage never turns into an empty directory in search',
      (tester) async {
    final page = DesktopViewerService(transport: site);
    await page.signIn(_origin, 'test', 'sample');
    await page.watch(page.devices.single);
    await site.events.close();
    await tester.pumpWidget(MaterialApp(
      home: DesktopViewerPage(createService: () => page),
    ));
    site.delayDirectory = Completer<void>();
    await tester.tap(find.text('重新邀请'));
    await tester.pump();
    site.delayDirectory!.completeError(const ViewerFailure('站点暂时不可用'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('搜索设备'));
    await tester.pumpAndSettle();
    expect(find.text('站点暂时不可用'), findsOneWidget);
    expect(find.text('还没有 Windows 电脑'), findsNothing);
    expect(site.connections, 1);
  });

  test('a legacy directory can watch but cannot shortcut an unbound retry',
      () async {
    site.rowId = null;
    await watch();
    site.start();
    site.frame();
    expect(viewer.frame, isNotNull);
    await site.events.close();
    expect(viewer.retryTarget, isNull);
    expect(viewer.phase, ViewerPhase.directory);
    await viewer.reinvite();
    expect(site.connections, 1);
  });

  for (final change in [
    'offline',
    'busy',
    'mode',
    'owner',
    'alias',
    'rebound'
  ]) {
    test('manual retry stops when the directory changes ($change)', () async {
      await watch();
      site.start();
      await site.events.close();
      expect(viewer.retryTarget?.mode, '观看');
      if (change == 'offline') site.online = false;
      if (change == 'owner') site.owner = '2';
      if (change == 'alias') site.alias = 'New name';
      if (change == 'rebound') site.rowId = 43;
      site.capabilities = {
        'watch': change != 'mode',
        'mobile_control': true,
        'display': true,
        'busy': change == 'busy',
      };
      await viewer.reinvite();
      expect(viewer.phase, ViewerPhase.directory);
      expect(viewer.error, isNotNull);
      expect(viewer.target, isNull);
      expect(site.connections, 1);
    });
  }

  for (final action in ['background', 'logout']) {
    test('leaving while checking retry cancels the request ($action)',
        () async {
      await watch();
      await site.events.close();
      site.delayDirectory = Completer<void>();
      final retry = viewer.reinvite();
      expect(viewer.busy, isTrue);
      if (action == 'background') {
        viewer.background();
      } else {
        await viewer.signOut();
      }
      site.delayDirectory!.complete();
      await retry;
      expect(viewer.retryTarget, isNull);
      expect(viewer.target, isNull);
      expect(site.connections, 1);
      expect(viewer.busy, isFalse);
    });
  }

  test('refresh dismisses retry and intentional stops do not offer it',
      () async {
    await watch();
    await site.events.close();
    expect(viewer.retryTarget, isNotNull);
    await viewer.refresh();
    expect(viewer.retryTarget, isNull);
    await viewer.watch(viewer.devices.single);
    site.start();
    viewer.stop();
    expect(viewer.retryTarget, isNull);
    await viewer.reinvite();
    expect(site.connections, 2);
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
