import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

const _maxFrame = 36 + 1024 * 1024;
const _maxInput = 1024;
const _heartbeat = Duration(seconds: 1);
const _idle = Duration(seconds: 5);

class MobileLanNetwork {
  const MobileLanNetwork();

  Future<List<InternetAddress>> localIPv4() async {
    final interfaces =
        await NetworkInterface.list(type: InternetAddressType.IPv4);
    return [
      for (final interface in interfaces)
        if (RegExp(r'^(wlan|swlan|wifi|eth|en|ap|bridge|br)[0-9]+$')
            .hasMatch(interface.name))
          ...interface.addresses,
    ];
  }

  Future<ConnectionTask<RawSocket>> connect(
          InternetAddress local, InternetAddress peer, int port) =>
      RawSocket.startConnect(peer, port, sourceAddress: local);
}

bool _private(InternetAddress address) {
  final b = address.rawAddress;
  return b.length == 4 &&
      b[3] != 0 &&
      b[3] != 255 &&
      (b[0] == 10 ||
          b[0] == 172 && b[1] >= 16 && b[1] <= 31 ||
          b[0] == 192 && b[1] == 168);
}

enum _Phase { initial, waiting, connecting, direct, relay, closed }

/// One attempt per accepted WSS session. WSS owns authorization throughout.
/// Both roles connect out to the desktop, which supplies the TLS pin via WSS.
class MobileLan {
  MobileLan({
    required String sid,
    required void Function(Map<String, Object>) sendSignal,
    required void Function(bool, String?) onRoute,
    required void Function(Uint8List) onFrame,
    MobileLanNetwork network = const MobileLanNetwork(),
  }) : this._(sid, sendSignal, onRoute, onFrame, null, network);

  MobileLan.host({
    required String sid,
    required void Function(Map<String, Object>) sendSignal,
    required void Function(bool, String?) onRoute,
    required void Function(Map<String, dynamic>) onInput,
    MobileLanNetwork network = const MobileLanNetwork(),
  }) : this._(sid, sendSignal, onRoute, null, onInput, network);

  MobileLan._(this._sid, this._sendSignal, this._onRoute, this._onFrame,
      this._onInput, this._network);

  static bool get supported => Platform.isAndroid || Platform.isIOS;

  final String _sid;
  final void Function(Map<String, Object>) _sendSignal;
  final void Function(bool, String?) _onRoute;
  final void Function(Uint8List)? _onFrame;
  final void Function(Map<String, dynamic>)? _onInput;
  final MobileLanNetwork _network;
  _Phase _phase = _Phase.initial;
  final _cancel = <void Function()>{};
  RawSocket? _tcp;
  RawSecureSocket? _socket;
  Timer? _deadline;
  Timer? _pulse;
  final _out = Queue<Uint8List>();
  int _written = 0;
  Uint8List _buffer = Uint8List(1); // TLS acknowledgement, then length/body.
  int _read = 0;
  bool _header = true;

  Future<void> start() async {
    if (_phase != _Phase.initial) return;
    _phase = _Phase.waiting;
    _deadline = Timer(const Duration(seconds: 4), _fallback);
  }

  void receive(Map<String, dynamic> message) {
    if (message['sid'] != _sid || _phase == _Phase.initial) return;
    if (message['type'] == 'relay') {
      _fallback(notifyPeer: false);
    } else if (message['type'] == 'mobile_lan' && _phase == _Phase.waiting) {
      _phase = _Phase.connecting;
      unawaited(_connect(message));
    }
  }

  Future<void> _connect(Map<String, dynamic> message) async {
    try {
      final cert = message['cert'];
      final challenge = message['nonce'];
      final addresses = message['addrs'];
      if (cert is! String ||
          cert.isEmpty ||
          cert.length > 900 ||
          challenge is! String ||
          challenge.length != 44 ||
          addresses is! List ||
          addresses.isEmpty ||
          addresses.length > 4 ||
          utf8.encode(jsonEncode(message)).length > 1280) {
        return _fallback();
      }
      final nonce = base64.decode(challenge);
      if (nonce.length != 32 ||
          base64.encode(nonce) != challenge ||
          base64.encode(base64.decode(cert)) != cert) return _fallback();
      final locals = await _network.localIPv4();
      if (_phase != _Phase.connecting) return;
      final candidates = <(InternetAddress, InternetAddress, int)>{};
      for (final value in addresses) {
        final parts = (value as String).split(':');
        if (parts.length != 2) return _fallback();
        final peer =
            InternetAddress(parts.first, type: InternetAddressType.IPv4);
        final port = int.parse(parts.last);
        if (!_private(peer) ||
            port < 1024 ||
            port > 65535 ||
            value != '${peer.address}:$port') return _fallback();
        // dart:io does not expose the netmask. Limit probing to the same
        // private /24 and bind the socket to that specific local interface.
        if (locals.contains(peer)) continue;
        for (final local in locals.where(_private)) {
          final a = local.rawAddress;
          final b = peer.rawAddress;
          if (a[0] == b[0] && a[1] == b[1] && a[2] == b[2]) {
            candidates.add((local, peer, port));
            break;
          }
        }
      }
      await Future.wait([
        for (final (local, peer, port) in candidates)
          _dial(local, peer, port, cert, nonce),
      ]);
      if (_socket == null) _fallback();
    } catch (_) {
      _fallback();
    }
  }

  Future<void> _dial(InternetAddress local, InternetAddress peer, int port,
      String pin, Uint8List nonce) async {
    RawSocket? raw;
    ConnectionTask<RawSocket>? task;
    var selected = false;
    void cancel() {
      if (raw == null) {
        task?.cancel();
      } else {
        unawaited(raw.close());
      }
    }

    bool pinned(X509Certificate cert) => base64.encode(cert.der) == pin;
    bool pending() => _phase == _Phase.connecting && _socket == null;
    _cancel.add(cancel);
    try {
      task = await _network.connect(local, peer, port);
      if (!pending()) task.cancel();
      final socket = raw = await task.socket;
      if (!pending()) {
        unawaited(socket.close());
        return;
      }
      socket.setOption(SocketOption.tcpNoDelay, true);
      final tls = await RawSecureSocket.secure(socket,
          host: 'mobile.lumapier.invalid',
          context: SecurityContext(withTrustedRoots: false)
            ..minimumTlsProtocolVersion = TlsProtocolVersion.tls1_3,
          onBadCertificate: pinned);
      // A platform-trusted certificate can skip onBadCertificate. Always
      // verify the actual peer again before releasing the per-session nonce.
      final cert = tls.peerCertificate;
      if (!pending() || cert == null || !pinned(cert)) {
        unawaited(tls.close());
        return;
      }
      _tcp = socket;
      _socket = tls;
      selected = true;
      _cancel.remove(cancel);
      _cancelDials();
      tls.listen(_event, onError: (Object _) => _fallback(), onDone: _fallback);
      _out.add(nonce);
      _flush();
    } catch (_) {
      // Another matching interface may still succeed before the deadline.
      if (selected) _fallback();
    } finally {
      if (_cancel.remove(cancel)) cancel();
    }
  }

  void _cancelDials() {
    for (final cancel in _cancel) {
      cancel();
    }
    _cancel.clear();
  }

  void _event(RawSocketEvent event) {
    final socket = _socket;
    if (socket == null) return;
    try {
      if (event == RawSocketEvent.write) {
        _flush();
      } else if (event == RawSocketEvent.read) {
        while (_socket != null) {
          final chunk = socket.read(_buffer.length - _read);
          if (chunk == null || chunk.isEmpty) break;
          _buffer.setAll(_read, chunk);
          _read += chunk.length;
          if (_read == _buffer.length) {
            _read = 0;
            _complete();
          }
        }
      } else {
        _fallback();
      }
    } catch (_) {
      _fallback();
    }
  }

  void _complete() {
    final data = _buffer;
    if (_phase == _Phase.connecting) {
      if (data.single != 1 || _out.isNotEmpty) return _fallback();
      _buffer = Uint8List(4);
      _sendSignal({'type': 'mobile_connected', 'sid': _sid});
      if (_phase != _Phase.connecting) return;
      _phase = _Phase.direct;
      _renewDeadline();
      _pulse = Timer.periodic(_heartbeat, (_) {
        if (_out.isEmpty) _send(Uint8List(0));
      });
      _onRoute(true, null);
      return;
    }
    if (_header) {
      final size = ByteData.sublistView(data).getUint32(0);
      if (size == 0) {
        _renewDeadline();
        return;
      }
      if (size > (_onFrame != null ? _maxFrame : _maxInput)) return _fallback();
      _buffer = Uint8List(size);
      _header = false;
      return;
    }
    _renewDeadline();
    _header = true;
    _buffer = Uint8List(4);
    final onFrame = _onFrame;
    if (onFrame != null) {
      if (!_frameForSession(data)) return _fallback();
      onFrame(data);
    } else {
      final message = jsonDecode(utf8.decode(data)) as Map<String, dynamic>;
      if (!_inputForSession(message)) return _fallback();
      _onInput!(message);
    }
  }

  void _renewDeadline() {
    _deadline?.cancel();
    _deadline = Timer(_idle, _fallback);
  }

  bool _frameForSession(Uint8List data) =>
      data.length > 36 &&
      data.length <= _maxFrame &&
      String.fromCharCodes(data, 0, 36) == _sid;

  bool _inputForSession(Map<String, dynamic> message) =>
      message['type'] == 'input' &&
      message['sid'] == _sid &&
      message['event'] is Map;

  // False permits WSS for a new packet only. Drop events during negotiation
  // and never replay a packet that was partially sent on a failed connection.
  bool input(Map<String, Object> message) {
    if (_onFrame == null || !_inputForSession(message)) return true;
    if (_phase != _Phase.direct) return _phase != _Phase.relay;
    final data = utf8.encode(jsonEncode(message));
    if (data.length > _maxInput || _out.length >= 64) {
      _fallback();
    } else {
      _send(data);
    }
    return true;
  }

  bool frame(Uint8List packet) {
    if (_onInput == null || !_frameForSession(packet)) return true;
    if (_phase != _Phase.direct) return _phase != _Phase.relay;
    // Keep a partially written JPEG intact and only the latest waiting one.
    if (_out.length >= 2) _out.removeLast();
    _send(packet);
    return true;
  }

  void _send(Uint8List data) {
    final packet = Uint8List(data.length + 4);
    ByteData.sublistView(packet).setUint32(0, data.length);
    packet.setAll(4, data);
    _out.add(packet);
    try {
      _flush();
    } catch (_) {
      _fallback();
    }
  }

  void _flush() {
    final socket = _socket!;
    while (_out.isNotEmpty) {
      final packet = _out.first;
      _written += socket.write(packet, _written);
      if (_written != packet.length) {
        socket.writeEventsEnabled = true;
        return;
      }
      _written = 0;
      _out.removeFirst();
    }
  }

  void _fallback({bool notifyPeer = true}) {
    if (_phase == _Phase.closed || _phase == _Phase.relay) return;
    final direct = _phase == _Phase.direct;
    _phase = _Phase.relay;
    _stop();
    if (notifyPeer) {
      try {
        _sendSignal({'type': 'relay', 'sid': _sid});
      } catch (_) {
        // WSS owns the session and handles a failed send.
      }
    }
    if (_phase == _Phase.relay) {
      _onRoute(false, direct ? '直连已中断，已切换至中转' : '局域网直连不可用，已切换至中转');
    }
  }

  void _stop() {
    _deadline?.cancel();
    _pulse?.cancel();
    _cancelDials();
    final socket = _socket;
    _socket = null;
    unawaited(socket?.close());
    // TLS close may still try to flush buffered input after revocation.
    unawaited(_tcp?.close());
    _tcp = null;
    _out.clear();
    _buffer = Uint8List(0);
  }

  void close() {
    _phase = _Phase.closed;
    _stop();
  }
}
