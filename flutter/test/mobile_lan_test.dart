import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_hbb/mobile/desktop_viewer/mobile_lan.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

const _sid = '00000000-0000-4000-8000-000000000003';
final _nonce = Uint8List.fromList(List.generate(32, (i) => i));

class _Loopback extends MobileLanNetwork {
  int attempts = 0;

  @override
  Future<List<InternetAddress>> localIPv4() async =>
      [InternetAddress('192.168.1.10')];

  @override
  Future<ConnectionTask<RawSocket>> connect(
      InternetAddress local, InternetAddress peer, int port) {
    attempts++;
    return RawSocket.startConnect(InternetAddress.loopbackIPv4, port);
  }
}

Map<String, dynamic> _offer(String cert, String address) => {
      'type': 'mobile_lan',
      'sid': _sid,
      'cert': cert,
      'nonce': base64Encode(_nonce),
      'addrs': [address],
    };

// Keep both the certificate and its ephemeral key in memory.
Future<(SecureServerSocket, String)?> _server() async {
  const gitOpenSSL = 'C:/Program Files/Git/usr/bin/openssl.exe';
  final tool = Platform.isWindows && File(gitOpenSSL).existsSync()
      ? gitOpenSSL
      : 'openssl';
  final ProcessResult result;
  try {
    result = await Process.run(tool, [
      'req',
      '-x509',
      '-newkey',
      'ec',
      '-pkeyopt',
      'ec_paramgen_curve:prime256v1',
      '-nodes',
      '-subj',
      '/CN=localhost',
      '-days',
      '1',
      '-keyout',
      '-',
      '-out',
      '-'
    ]);
  } on ProcessException {
    markTestSkipped('OpenSSL is required for ephemeral loopback certificates');
    return null;
  }
  expect(result.exitCode, 0);
  final pem = result.stdout as String;
  final cert = pem.substring(pem.indexOf('-----BEGIN CERTIFICATE-----'));
  final pin = cert.split('-----')[2].replaceAll(RegExp(r'\s'), '');
  final context = SecurityContext()
    ..minimumTlsProtocolVersion = TlsProtocolVersion.tls1_3
    ..useCertificateChainBytes(ascii.encode(cert))
    ..usePrivateKeyBytes(ascii.encode(pem));
  final server =
      await SecureServerSocket.bind(InternetAddress.loopbackIPv4, 0, context);
  addTearDown(server.close);
  return (server, pin);
}

void main() {
  late _Loopback network;
  late MobileLan lan;
  final signals = <Map<String, Object>>[];
  late Completer<bool> route;
  late Completer<Uint8List> frame;
  setUp(() {
    network = _Loopback();
    signals.clear();
    route = Completer();
    frame = Completer();
    lan = MobileLan(
      network: network,
      sid: _sid,
      sendSignal: signals.add,
      onRoute: (direct, _) => route.complete(direct),
      onFrame: frame.complete,
    );
    addTearDown(lan.close);
  });

  for (final address in ['203.0.113.3:12345', '192.168.2.11:12345']) {
    test('rejects $address before opening a socket', () async {
      await lan.start();
      lan.receive(_offer(base64Encode(Uint8List(320)), address));
      expect(await route.future, isFalse);
      expect(network.attempts, 0);
      expect(signals, [
        {'type': 'relay', 'sid': _sid}
      ]);
    });
  }

  testWidgets('a late offer cannot reopen a timed-out session', (tester) async {
    await lan.start();
    await tester.pump(const Duration(seconds: 4));
    expect(route.isCompleted, isTrue);
    lan.receive(_offer(base64Encode(Uint8List(320)), '192.168.1.11:12345'));
    await tester.pump();
    expect(network.attempts, 0);
    expect(signals, [
      {'type': 'relay', 'sid': _sid}
    ]);
  });

  test('a mismatched certificate never receives the session nonce', () async {
    final fixture = await _server();
    if (fixture == null) return;
    final (server, pin) = fixture;
    final altered = base64Decode(pin);
    altered.last ^= 1;
    await lan.start();
    lan.receive(_offer(base64Encode(altered), '192.168.1.11:${server.port}'));
    var received = 0;
    try {
      final peer = await server.first;
      addTearDown(peer.destroy);
      await for (final chunk in peer) {
        received += chunk.length;
      }
    } on TlsException {
      // A rejected pin can also terminate the TLS handshake itself.
    } on SocketException {
      // The client closed the raw socket.
    }
    expect(await route.future, isFalse);
    expect(received, 0);
    expect(signals, [
      {'type': 'relay', 'sid': _sid}
    ]);
  });

  test('pinned TLS authenticates before enabling direct frames and input',
      () async {
    final fixture = await _server();
    if (fixture == null) return;
    final (server, pin) = fixture;
    final stalled = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(stalled.close);
    await lan.start();
    lan.receive(_offer(pin, '192.168.1.11:${server.port}')
      ..['addrs'] = [
        '192.168.1.12:${stalled.port}',
        '192.168.1.11:${server.port}'
      ]);
    final peer = await server.first;
    addTearDown(peer.destroy);
    final bytes = peer.expand((part) => part).asBroadcastStream();
    expect(await bytes.take(32).toList(), _nonce);
    expect(signals, isEmpty);

    final packet = [
      ...ascii.encode(_sid),
      ...img.encodeJpg(img.Image(width: 16, height: 16))
    ];
    final length = ByteData(4)..setUint32(0, packet.length);
    // ACK, heartbeat and a fragmented frame length can share TLS records.
    peer.add([1, 0, 0, 0, 0, 0, 0]);
    await peer.flush();
    peer.add([...length.buffer.asUint8List(2), ...packet]);
    expect(await route.future, isTrue);
    expect(signals, [
      {'type': 'mobile_connected', 'sid': _sid}
    ]);
    expect(await frame.future, packet);

    const input = {
      'type': 'input',
      'sid': _sid,
      'event': {'kind': 'release'}
    };
    final encoded = utf8.encode(jsonEncode(input));
    final received = bytes.take(4 + encoded.length).toList();
    expect(lan.input(input), isTrue);
    expect(await received, [0, 0, 0, encoded.length, ...encoded]);
    route = Completer();
    lan.receive({'type': 'relay', 'sid': _sid});
    expect(await route.future, isFalse);
    expect(lan.input(input), isFalse);
    expect(signals, hasLength(1));
  });

  test('host sends a large frame, accepts input and rejects a stale SID',
      () async {
    final fixture = await _server();
    if (fixture == null) return;
    final (server, pin) = fixture;
    final inputs = <Map<String, dynamic>>[];
    final host = MobileLan.host(
      network: network,
      sid: _sid,
      sendSignal: signals.add,
      onRoute: (direct, _) => route.complete(direct),
      onInput: inputs.add,
    );
    addTearDown(host.close);
    await host.start();
    host.receive(_offer(pin, '192.168.1.11:${server.port}'));
    final peer = await server.first;
    addTearDown(peer.destroy);
    final bytes = peer.expand((part) => part).asBroadcastStream();
    expect(await bytes.take(32).toList(), _nonce);
    peer.add([1]);
    expect(await route.future, isTrue);
    route = Completer();
    final packet = Uint8List(128 * 1024)..setAll(0, ascii.encode(_sid));
    final received = bytes.take(4 + packet.length).toList();
    expect(host.frame(packet), isTrue);
    expect(await received, [0, 2, 0, 0, ...packet]);

    const input = {
      'type': 'input',
      'sid': _sid,
      'event': {'kind': 'release'}
    };
    for (final sid in [_sid, '00000000-0000-4000-8000-000000000004']) {
      final data = utf8.encode(jsonEncode({...input, 'sid': sid}));
      peer.add([0, 0, 0, data.length, ...data]);
    }
    expect(await route.future, isFalse);
    expect(inputs, [input]);
    expect(signals.last, {'type': 'relay', 'sid': _sid});
    expect(host.frame(packet), isFalse);
  });

  test('ending the session while waiting for TLS acknowledgement is final',
      () async {
    final fixture = await _server();
    if (fixture == null) return;
    final (server, pin) = fixture;
    await lan.start();
    lan.receive(_offer(pin, '192.168.1.11:${server.port}'));
    final peer = await server.first;
    addTearDown(peer.destroy);
    final bytes = peer.expand((part) => part).asBroadcastStream();
    expect(await bytes.take(32).toList(), _nonce);
    peer.add([1]);
    lan.close();
    lan.receive(_offer(pin, '192.168.1.11:${server.port}'));
    await bytes.drain<void>();
    expect(signals, isEmpty);
    expect(route.isCompleted, isFalse);
    expect(network.attempts, 1);
  });
}
