// Companion to the ignored Rust integration test dart_mobile_loopback.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import '../../flutter/lib/mobile/desktop_viewer/mobile_lan.dart';

class _Local extends MobileLanNetwork {
  @override
  Future<List<InternetAddress>> localIPv4() async =>
      [InternetAddress('192.168.1.10')];

  @override
  Future<ConnectionTask<RawSocket>> connect(
      InternetAddress local, InternetAddress peer, int port) {
    if (local.address != '192.168.1.10' || peer.address != '192.168.1.11') {
      throw StateError('unexpected test interface');
    }
    return RawSocket.startConnect(InternetAddress.loopbackIPv4, port);
  }
}

Future<void> main() async {
  final request = jsonDecode(await stdin.transform(utf8.decoder).join());
  final offer = request['offer'] as Map<String, dynamic>;
  final sid = offer['sid'] as String;
  final host = request['phoneHost'] as bool;
  final frame = base64Decode(request['frame']);
  final received = Completer<bool>();
  final fallback = Completer<void>();
  void signal(Map<String, Object> message) {
    if (message['type'] == 'mobile_connected') stdout.writeln(message['sid']);
  }

  void route(bool direct, String? reason) {
    if (!direct) {
      if (!received.isCompleted) received.complete(false);
      fallback.complete();
    }
  }

  final link = host
      ? MobileLan.host(
          sid: sid,
          network: _Local(),
          sendSignal: signal,
          onRoute: route,
          onInput: (data) => received.complete(data['type'] == 'input' &&
              data['sid'] == sid &&
              data['event']['kind'] == 'release'))
      : MobileLan(
          sid: sid,
          network: _Local(),
          sendSignal: signal,
          onRoute: route,
          onFrame: (bytes) =>
              received.complete(base64Encode(bytes) == request['frame']));
  try {
    await link.start();
    link.receive(offer);
    if (!await received.future.timeout(const Duration(seconds: 8))) {
      throw StateError('missing or mismatched test packet');
    }
    // Exercise an idle heartbeat before responding.
    await Future<void>.delayed(const Duration(milliseconds: 1200));
    final sent = host
        ? link.frame(frame)
        : link.input({
            'type': 'input',
            'sid': sid,
            'event': {'kind': 'release'}
          });
    if (!sent) throw StateError('failed to send test reply');
    await fallback.future.timeout(const Duration(seconds: 8));
  } finally {
    link.close();
  }
}
