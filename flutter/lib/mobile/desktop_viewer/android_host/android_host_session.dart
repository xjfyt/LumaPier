import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../desktop_viewer_service.dart';
import '../mobile_lan.dart';
import '../viewer_transport.dart';

enum AndroidHostPhase {
  idle,
  connecting,
  waiting,
  offered,
  confirming,
  authorizing,
  accepting,
  sharing,
  stopped,
}

const _channel = MethodChannel('lumapier/android_host');
const _disconnected = '连接已断开，请重新开启接听';
final _deviceId = RegExp(r'^[0-9]{10}$');
final _sessionId = RegExp(
    r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$');

/// One foreground invitation, one explicit system grant and one live link.
/// MediaProjection may outlive the foreground page only while it stays mounted.
class AndroidHostSession extends ChangeNotifier {
  AndroidHostSession(this._service) {
    _service.addListener(_checkLogin);
  }

  final DesktopViewerService _service;
  AndroidHostPhase phase = AndroidHostPhase.idle;
  String? get localId => _service.localId;
  String? peerId;
  String? peerName;
  String? message;
  bool control = false;
  bool controlEnabled = false;
  bool direct = false;
  int remainingSeconds = 0;
  bool get negotiating => _lan != null && !direct;

  ViewerLink? _link;
  StreamSubscription<dynamic>? _events;
  String? _sid;
  Timer? _deadline;
  Timer? _heartbeat;
  final _sincePong = Stopwatch();
  MobileLan? _lan;
  bool _lanSupported = false;
  bool _separateAuthorization = false;
  bool _sending = false;
  bool _disposed = false;
  int _epoch = 0;

  void _checkLogin() {
    if (_link != null && (!_service.hosting || localId == null)) {
      _end('接听已结束，请检查登录状态');
    }
  }

  Future<void> start() async {
    if (_disposed ||
        _service.hosting ||
        (phase != AndroidHostPhase.idle && phase != AndroidHostPhase.stopped)) {
      return;
    }
    final epoch = ++_epoch;
    message = null;
    phase = AndroidHostPhase.connecting;
    notifyListeners();
    try {
      final link = await _service.connectAndroidHost();
      if (epoch != _epoch) {
        await link.close();
        return;
      }
      _link = link;
      _limit(12, '站点未响应，请检查网络和服务端版本');
      final enabled = await _channel.invokeMethod<bool>('isControlEnabled');
      if (epoch != _epoch) return;
      controlEnabled = enabled == true;
      _events = link.events.listen((data) {
        if (epoch != _epoch) return;
        try {
          if (data is! String || data.length > 4096) throw invalidResponse;
          _signal(jsonDecode(data) as Map<String, dynamic>);
        } catch (_) {
          _end('连接信息无效，请检查站点版本后重试');
        }
      }, onError: (Object _) {
        if (epoch == _epoch) _end(_disconnected);
      }, onDone: () {
        if (epoch == _epoch) _end(_disconnected);
      });
    } catch (e) {
      if (epoch == _epoch) {
        _end(e is ViewerFailure ? e.message : '无法开启接听，请检查网络和应用版本');
      }
    }
  }

  void _limit(int seconds, String reason) {
    _deadline?.cancel();
    _deadline = Timer(Duration(seconds: seconds), () => _end(reason));
  }

  void _countdown(int seconds, String reason) {
    _deadline?.cancel();
    remainingSeconds = seconds;
    _deadline = Timer.periodic(const Duration(seconds: 1), (timer) {
      remainingSeconds = seconds - timer.tick;
      if (remainingSeconds <= 0) {
        _end(reason);
      } else {
        notifyListeners();
      }
    });
  }

  void _send(Map<String, Object> data) {
    try {
      _link?.send(jsonEncode(data));
    } catch (_) {
      _end(_disconnected, sendEnd: false);
    }
  }

  void _signal(Map<String, dynamic> data) {
    final type = data['type'];
    final sid = data['sid'];
    if (phase == AndroidHostPhase.connecting) {
      if (type != 'ready' ||
          data['android_host'] != true ||
          data['viewer'] == true ||
          data['id'] != localId ||
          !_deviceId.hasMatch(localId ?? '')) {
        throw invalidResponse;
      }
      _lanSupported = data['mobile_lan'] == true;
      _separateAuthorization = data['android_authorizing'] == true;
      _deadline?.cancel();
      _sincePong
        ..reset()
        ..start();
      _heartbeat = Timer.periodic(const Duration(seconds: 5), (_) {
        if (_sincePong.elapsed >= const Duration(seconds: 15)) {
          _end(_disconnected);
        } else {
          _send({'type': 'ping'});
        }
      });
      phase = AndroidHostPhase.waiting;
      notifyListeners();
      return;
    }
    if (type == 'pong') {
      _sincePong.reset();
      return;
    }
    if (type == 'offer') {
      final id = data['id'];
      final name = data['name'];
      if (phase != AndroidHostPhase.waiting ||
          sid is! String ||
          !_sessionId.hasMatch(sid) ||
          id is! String ||
          !_deviceId.hasMatch(id) ||
          id == localId ||
          name is! String ||
          name.trim().isEmpty ||
          name.length > 256 ||
          RegExp(r'[\x00-\x1F\x7F-\x9F\u202A-\u202E\u2066-\u2069]')
              .hasMatch(name) ||
          data['same'] != true ||
          data['mobile'] != true ||
          (data['mobile_lan'] == true && !_lanSupported) ||
          data['display'] == true ||
          data['watch'] is! bool) {
        throw invalidResponse;
      }
      // ready describes the socket. Only the offer identifies the agreed
      // path for this invitation. A later change requires a new invitation.
      _lanSupported = data['mobile_lan'] == true;
      _sid = sid;
      peerId = id;
      peerName = name.trim();
      control = data['watch'] == false;
      phase = AndroidHostPhase.offered;
      _countdown(35, '邀请已过期，请让电脑重新发起连接');
      notifyListeners();
      return;
    }
    if (_sid == null || sid != _sid) throw invalidResponse;
    if (type == 'authorizing') {
      if (phase != AndroidHostPhase.confirming) throw invalidResponse;
      _countdown(45, '系统授权已超时，请让电脑重新发起连接');
      unawaited(_requestProjection());
      return;
    }
    if (type == 'ended') {
      final timeout = phase == AndroidHostPhase.authorizing
          ? '系统授权已超时，请让电脑重新发起连接'
          : '邀请已过期，请让电脑重新发起连接';
      _end(data['reason'] == 'timeout' ? timeout : '电脑已结束连接', sendEnd: false);
      return;
    }
    if (type == 'started') {
      if (phase != AndroidHostPhase.accepting ||
          data['v'] != 2 ||
          data['same'] != true ||
          data['mobile'] != true ||
          (data['control'] == true) != control ||
          data['display'] == true ||
          data['avc'] == true ||
          data['regions'] == true ||
          (data['mobile_lan'] == true) != _lanSupported) {
        throw invalidResponse;
      }
      _deadline?.cancel();
      phase = AndroidHostPhase.sharing;
      if (data['mobile_lan'] == true) _beginLan();
      notifyListeners();
      return;
    }
    if (phase != AndroidHostPhase.sharing) throw invalidResponse;
    switch (type) {
      case 'input':
        if (_lan == null) _input(data);
      case 'profile':
        final profile = _profile(data);
        if (profile != null) {
          _native('profile', {'sid': _sid!, 'profile': profile});
        }
      case 'probe':
        final seq = data['seq'];
        if (seq is int && seq >= 0 && seq <= 0xffffffff) {
          _send({'type': 'echo', 'sid': _sid!, 'seq': seq});
        }
      case 'mobile_lan':
      case 'relay':
        _lan?.receive(data);
      default:
        throw invalidResponse;
    }
  }

  Future<void> openControlSettings() async {
    if (_disposed ||
        (phase != AndroidHostPhase.waiting &&
            phase != AndroidHostPhase.offered)) return;
    _end('完成设置后请重新开启接听');
    final epoch = _epoch;
    try {
      await _channel.invokeMethod<void>('openControlSettings');
    } catch (_) {
      if (!_disposed && epoch == _epoch) {
        message = '无法打开设置，请在系统无障碍设置中启用控制服务';
        notifyListeners();
      }
    }
  }

  Future<void> accept() async {
    if (_disposed || phase != AndroidHostPhase.offered) return;
    // Keep the original deadline until this invitation's extension is confirmed.
    if (_separateAuthorization) {
      phase = AndroidHostPhase.confirming;
      _send({'type': 'authorizing', 'sid': _sid!});
      notifyListeners();
      return;
    }
    await _requestProjection();
  }

  Future<void> _requestProjection() async {
    final epoch = _epoch;
    final sid = _sid!;
    phase = AndroidHostPhase.authorizing;
    notifyListeners();
    try {
      if (control) {
        final enabled = await _channel.invokeMethod<bool>('isControlEnabled');
        if (epoch != _epoch) return;
        if (enabled != true) {
          _end('无障碍控制服务未开启，请先授权再重新接听');
          return;
        }
      }
      _channel.setMethodCallHandler(_capture);
      final granted = await _channel
          .invokeMethod<bool>('start', {'sid': sid, 'control': control});
      if (epoch != _epoch) {
        if (granted == true) _stopProjection(sid);
        return;
      }
      if (granted != true) {
        _end('未开启屏幕共享，请先结束其他共享并检查通知和录屏权限');
        return;
      }
      phase = AndroidHostPhase.accepting;
      _limit(12, '电脑未响应，已停止共享');
      _send({'type': 'accept', 'sid': sid});
      notifyListeners();
    } catch (_) {
      if (epoch == _epoch) _end('无法共享屏幕，请检查系统权限后重试');
    }
  }

  void _beginLan() {
    final sid = _sid!;
    final epoch = _epoch;
    bool active() => _epoch == epoch && _lan != null;
    void route(bool connected, String? reason) {
      if (!active()) return;
      if (!connected) {
        _lan?.close();
        _lan = null;
      }
      if (direct && control) {
        _input({
          'type': 'input',
          'sid': sid,
          'event': {'kind': 'release'}
        });
      }
      direct = connected;
      message = reason;
      notifyListeners();
    }

    final lan = MobileLan.host(
        sid: sid,
        sendSignal: (data) {
          if (active() &&
              data['sid'] == sid &&
              const {'mobile_connected', 'relay'}.contains(data['type'])) {
            _send(data);
          }
        },
        onRoute: route,
        onInput: (data) {
          if (active() && direct) _input(data);
        });
    _lan = lan;
    unawaited(lan.start().catchError((Object _) {
      if (!active()) return;
      _send({'type': 'relay', 'sid': sid});
      route(false, '无法建立直连，已切换到中转');
    }));
  }

  void _input(Map<String, dynamic> data) {
    if (phase == AndroidHostPhase.sharing &&
        control &&
        data.length == 3 &&
        data['type'] == 'input' &&
        data['sid'] == _sid &&
        _validInput(data['event'])) {
      _native('input', data);
    }
  }

  void _native(String method, Map<String, dynamic> args) {
    final epoch = _epoch;
    unawaited(_channel.invokeMethod<void>(method, args).catchError((Object _) {
      if (_epoch == epoch) _end('手机共享服务不可用，已停止共享');
    }));
  }

  // The native service enables gestures for this screen size only after
  // a frame has reached the negotiated transport.
  Future<bool> _capture(MethodCall call) async {
    final args = call.arguments;
    final sid = _sid;
    if (sid == null || args is! Map || args['sid'] != sid) return false;
    if (call.method == 'stopped') {
      _end('手机已停止共享');
      return false;
    }
    if (call.method != 'frame' ||
        phase != AndroidHostPhase.sharing ||
        negotiating ||
        _sending) {
      return false;
    }
    final jpeg = args['jpeg'];
    if (jpeg is! Uint8List ||
        jpeg.length < 4 ||
        jpeg.length > 1024 * 1024 ||
        jpeg[0] != 0xff ||
        jpeg[1] != 0xd8 ||
        jpeg[jpeg.length - 2] != 0xff ||
        jpeg.last != 0xd9) {
      _end('手机画面格式异常，已停止共享');
      return false;
    }
    final packet = Uint8List(36 + jpeg.length)
      ..setRange(0, 36, sid.codeUnits)
      ..setRange(36, 36 + jpeg.length, jpeg);
    final epoch = _epoch;
    _sending = true;
    try {
      if (direct) {
        _lan!.frame(packet);
        return direct && epoch == _epoch;
      }
      await _link!.sendBinary(packet);
      return epoch == _epoch;
    } catch (_) {
      if (epoch == _epoch) _end(_disconnected);
      return false;
    } finally {
      if (epoch == _epoch) _sending = false;
    }
  }

  void background() {
    if (phase == AndroidHostPhase.connecting ||
        phase == AndroidHostPhase.waiting ||
        phase == AndroidHostPhase.offered ||
        phase == AndroidHostPhase.confirming) {
      _end('已退出接听，返回后请重新开启');
    }
  }

  void stop() => _end(phase == AndroidHostPhase.offered ? '已拒绝邀请' : '连接已关闭');

  void _stopProjection(String sid) {
    final epoch = _epoch;
    unawaited(_channel
        .invokeMethod<void>('stop', {'sid': sid}).catchError((Object _) {
      if (!_disposed && epoch == _epoch && phase == AndroidHostPhase.stopped) {
        message = '连接已关闭。请在通知栏确认系统录屏已停止';
        notifyListeners();
      }
    }));
  }

  void _end(String reason, {bool sendEnd = true}) {
    if (phase == AndroidHostPhase.idle || phase == AndroidHostPhase.stopped) {
      return;
    }
    ++_epoch;
    _deadline?.cancel();
    _heartbeat?.cancel();
    _sincePong.stop();
    final sid = _sid;
    final link = _link;
    final previous = phase;
    phase = AndroidHostPhase.stopped;
    _sid = null;
    _link = null;
    _lan?.close();
    _lan = null;
    if (sid != null &&
        previous != AndroidHostPhase.offered &&
        previous != AndroidHostPhase.confirming) {
      _channel.setMethodCallHandler(null);
      _stopProjection(sid);
    }
    if (link != null) {
      if (sendEnd && sid != null) {
        try {
          link.send(jsonEncode({'type': 'end', 'sid': sid}));
        } catch (_) {
          // A broken link also terminates the invitation server-side.
        }
      }
      unawaited(_events?.cancel().catchError((Object _) {}));
      unawaited(link.close().catchError((Object _) {}));
    } else {
      _service.endAndroidHost();
    }
    _events = null;
    _sending = direct = control = controlEnabled = _lanSupported = false;
    peerId = peerName = null;
    message = reason;
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _service.removeListener(_checkLogin);
    stop();
    super.dispose();
  }
}

bool _range(dynamic value, int min, int max) =>
    value is int && value >= min && value <= max;

bool _validInput(dynamic event) {
  if (event is! Map<String, dynamic>) return false;
  final kind = event['kind'];
  if (kind == 'release') return event.length == 1;
  if (kind == 'key') {
    return event.length == 3 &&
        event['down'] is bool &&
        const {'escape', 'home', 'end'}.contains(event['key']);
  }
  if (!_range(event['x'], 0, 65535) || !_range(event['y'], 0, 65535)) {
    return false;
  }
  return switch (kind) {
    'move' => event.length == 3,
    'button' => event.length == 5 &&
        _range(event['button'], 0, 2) &&
        event['down'] is bool,
    'scroll' => event.length == 4 &&
        _range(event['delta'], -10, 10) &&
        event['delta'] != 0,
    _ => false,
  };
}

Map<String, dynamic>? _profile(Map<String, dynamic> data) {
  final mbps = data['mbps'] ?? 0;
  if (data['height'] is! int ||
      !const {540, 720, 900, 1080, 1440, 2160}.contains(data['height']) ||
      !_range(data['quality'], 30, 95) ||
      !_range(data['fps'], 5, 60) ||
      data['auto'] is! bool ||
      !_range(mbps, 0, 100)) return null;
  return {
    'height': data['height'],
    'quality': data['quality'],
    'fps': data['fps'],
    'auto': data['auto'],
    'mbps': mbps,
  };
}
