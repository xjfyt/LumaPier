import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/android_host/android_host_session.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_transport.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

const _sid = '00000000-0000-4000-8000-000000000001';
const _channel = MethodChannel('lumapier/android_host');
const _tap = {'kind': 'button', 'x': 0, 'y': 65535, 'button': 0, 'down': true};

class _Viewer extends DesktopViewerService {
  final events = StreamController<String>(sync: true);
  final sent = <Map<String, dynamic>>[];
  final frames = <Uint8List>[];
  @override
  String get localId => '0000000001';
  @override
  Future<ViewerLink> connectAndroidHost() async => ViewerLink(
      events.stream, (data) => sent.add(jsonDecode(data)), events.close,
      sendBinary: (bytes) async => frames.add(bytes));

  void signal(String type, [Map<String, dynamic> data = const {}]) =>
      events.add(jsonEncode({
        'type': type,
        if (type != 'ready') 'sid': _sid,
        ...data,
      }));

  void invite({bool watch = false, bool same = true, bool lan = false}) {
    signal('ready', {'id': localId, 'android_host': true, 'mobile_lan': true});
    signal('offer', {
      'same': same,
      'mobile': true,
      if (lan) 'mobile_lan': true,
      'id': '0000000002',
      'name': 'Studio',
      'watch': watch,
    });
  }

  void started({bool control = true, bool lan = false}) {
    signal('started', {
      'same': true,
      'mobile': true,
      'v': 2,
      if (control) 'control': true,
      if (lan) 'mobile_lan': true,
    });
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final jpeg = img.encodeJpg(img.Image(width: 12, height: 15));
  late _Viewer viewer;
  late AndroidHostSession host;
  late List<MethodCall> calls;
  late bool enabled;
  Completer<bool>? authorization;

  Future<bool?> fromNative(String method, {String sid = _sid}) async {
    final call =
        MethodCall(method, {'sid': sid, if (method == 'frame') 'jpeg': jpeg});
    final result = await messenger.handlePlatformMessage(
        _channel.name, _channel.codec.encodeMethodCall(call), null);
    return result == null
        ? null
        : _channel.codec.decodeEnvelope(result) as bool;
  }

  setUp(() async {
    calls = [];
    enabled = true;
    authorization = null;
    messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add(call);
      if (call.method == 'isControlEnabled') return enabled;
      if (call.method == 'start') return authorization?.future ?? true;
      return null;
    });
    viewer = _Viewer();
    host = AndroidHostSession(viewer);
    await host.start();
  });
  tearDown(() {
    host.dispose();
    viewer.dispose();
    messenger.setMockMethodCallHandler(_channel, null);
  });

  test('other accounts cannot trigger projection or accept', () async {
    viewer.invite(same: false);
    await host.accept();
    expect(host.phase, AndroidHostPhase.stopped);
    expect(viewer.events.isClosed, isTrue);
    expect(viewer.sent, isEmpty);
    expect(calls.map((call) => call.method), isNot(contains('start')));
  });

  test('control rechecks accessibility just before requesting capture',
      () async {
    viewer.invite();
    enabled = false;
    await host.accept();
    expect(host.phase, AndroidHostPhase.stopped);
    expect(viewer.sent.single['type'], 'end');
    expect(calls.map((call) => call.method), isNot(contains('start')));
  });

  test('a cancelled system dialog cannot authorize a late session', () async {
    viewer.invite(watch: true);
    authorization = Completer<bool>();
    final pending = host.accept();
    host.background();
    expect(viewer.sent, isEmpty);
    viewer.signal('ended', {'reason': 'timeout'});
    authorization!.complete(true);
    await pending;
    await fromNative('frame');
    expect(viewer.sent, isEmpty);
    expect(viewer.frames, isEmpty);
    expect(calls.last.method, 'stop');
    expect(host.phase, AndroidHostPhase.stopped);
  });

  test('a server cannot upgrade a view-only invitation to control', () async {
    viewer.invite(watch: true);
    await host.accept();
    viewer.started();
    expect(viewer.events.isClosed, isTrue);
    expect(calls.last.method, 'stop');
    expect(host.phase, AndroidHostPhase.stopped);
  });

  test('only the granted session sends complete JPEGs, never watch input',
      () async {
    viewer.invite(watch: true);
    await host.accept();
    expect(viewer.sent.single, {'type': 'accept', 'sid': _sid});
    expect(await fromNative('frame'), isFalse);
    viewer.started(control: false);
    expect(await fromNative('frame', sid: 'stale'), isFalse);
    expect(await fromNative('frame'), isTrue);
    viewer.signal('input', {'event': _tap});
    await fromNative('stopped');
    await fromNative('frame');
    expect(calls.map((call) => call.method), isNot(contains('input')));
    expect(viewer.frames.single, [...ascii.encode(_sid), ...jpeg]);
    expect(viewer.sent.last, {'type': 'end', 'sid': _sid});
    expect(viewer.events.isClosed, isTrue);
  });

  for (final direct in [true, false]) {
    test('started must match the mobile LAN offer ($direct)', () async {
      viewer.invite(lan: direct);
      await host.accept();
      viewer.started(lan: !direct);
      expect(host.phase, AndroidHostPhase.stopped);
      expect(calls.last.method, 'stop');
      expect(viewer.frames, isEmpty);
    });
  }

  test('LAN negotiation pauses both directions, relay validates control input',
      () async {
    viewer.invite(lan: true);
    await host.accept();
    viewer.started(lan: true);
    viewer.signal('input', {'event': _tap});
    expect(await fromNative('frame'), isFalse);
    expect(viewer.frames, isEmpty);
    viewer.signal('relay');
    expect(await fromNative('frame'), isTrue);
    expect(viewer.frames, hasLength(1));
    for (final event in [
      {..._tap, 'x': -1},
      {..._tap, 'y': 65536},
      {..._tap, 'down': 1},
      {..._tap, 'button': 3},
      {..._tap, 'extra': true},
      {'kind': 'key', 'key': 'meta', 'down': true},
      {'kind': 'scroll', 'x': 0, 'y': 1, 'delta': 0},
      {'kind': 'paste', 'text': 'ignored'},
    ]) {
      viewer.signal('input', {'event': event});
    }
    final valid = [
      _tap,
      {'kind': 'move', 'x': 3, 'y': 2},
      {'kind': 'key', 'key': 'escape', 'down': true},
      {'kind': 'scroll', 'x': 0, 'y': 65535, 'delta': -10},
      {'kind': 'release'}
    ];
    for (final event in valid) {
      viewer.signal('input', {'event': event});
    }
    expect(
        calls
            .where((call) => call.method == 'input')
            .map((call) => call.arguments['event']),
        valid);
    viewer.signal('probe', {'seq': 7});
    expect(viewer.sent.last, {'type': 'echo', 'sid': _sid, 'seq': 7});
    viewer.signal(
        'profile', {'height': 720, 'quality': 72, 'fps': 15, 'auto': true});
    expect(calls.last.arguments['profile']['mbps'], 0);
    viewer.events.addError(StateError('offline'));
    expect(host.phase, AndroidHostPhase.stopped);
    expect(calls.last.method, 'stop');
  });
}
