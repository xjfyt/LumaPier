import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'mobile_lan.dart';
import 'viewer_transport.dart';

part 'viewer_input.dart';

enum ViewerPhase {
  signedOut,
  verification,
  directory,
  connecting,
  waiting,
  watching
}

class ViewerDevice {
  const ViewerDevice({
    required this.id,
    required this.name,
    required this.online,
    this.rowId,
    this.watch,
    this.mobileControl,
    this.display,
    this.busy = false,
  });
  final String id;
  final int? rowId;
  final String name;
  final bool online;
  // Older sites only publish presence. A missing capability is unknown.
  final bool? watch;
  final bool? mobileControl;
  final bool? display;
  final bool busy;
}

String _field(dynamic value) {
  if (value is! String || value.trim().isEmpty) throw invalidResponse;
  return value;
}

String _id(dynamic value) {
  if (!RegExp(r'^[0-9]{10}$').hasMatch(_field(value))) throw invalidResponse;
  return value;
}

enum _Mode { watch, control, display }

typedef ViewerLanFactory = MobileLan Function({
  required String sid,
  required void Function(Map<String, Object>) sendSignal,
  required void Function(Uint8List) onFrame,
  required void Function(bool, String?) onRoute,
});

/// Registration is shared by two mutually exclusive live roles. Neither
/// role reuses the RustDesk identity or persists its bearer token.
class DesktopViewerService extends ChangeNotifier with _ViewerInput {
  DesktopViewerService(
      {ViewerTransport? transport, ViewerLanFactory? lanFactory})
      : _transport = transport ?? ViewerTransport(),
        _lanFactory = lanFactory ?? MobileLan.new;
  final ViewerTransport _transport;
  final ViewerLanFactory _lanFactory;
  final latestFrame = ValueNotifier<Uint8List?>(null);
  Uint8List? get frame => latestFrame.value;
  int get generation => _epoch;
  int _epoch = 0;
  bool _disposed = false;
  ViewerPhase phase = ViewerPhase.signedOut;
  String site = '';
  String account = '';
  String? error;
  bool busy = false;
  bool totp = false;
  List<ViewerDevice> devices = const [];
  ViewerDevice? target;

  String? _token;
  String? _secret;
  String? _guid;
  String? _local;
  String? get localId => _local;
  int _hostEpoch = 0;
  ViewerLink? _host;
  bool _hosting = false;
  bool get hosting => _hosting;
  _Mode _mode = _Mode.watch;
  // Retain only the destination and requested mode, never a grant or SID.
  ({String id, int rowId, String name, _Mode mode})? _retry;
  ({String id, String name, String mode})? get retryTarget {
    final retry = _retry;
    if (retry == null) return null;
    final mode = switch (retry.mode) {
      _Mode.watch => '观看',
      _Mode.control => '操作',
      _Mode.display => '副屏',
    };
    return (id: retry.id, name: retry.name, mode: mode);
  }

  bool get controlRequested => _mode == _Mode.control;
  bool get displayRequested => _mode == _Mode.display;
  bool _controlGranted = false;
  @override
  bool get controlling =>
      _controlGranted &&
      controlRequested &&
      phase == ViewerPhase.watching &&
      frame != null &&
      !previewing &&
      _sid != null &&
      _link != null &&
      !_disposed;
  MobileLan? _lan;
  bool _lanSupported = false;
  bool _negotiating = false;
  bool get negotiating => _negotiating;
  bool _awaitingRouteFrame = false;
  int _pictureRoute = 0;
  // Advances with the first valid JPEG on a new path, never with a notice
  // alone. The canvas can still be displaying the previous path while decoding.
  int get pictureRoute => _pictureRoute;
  bool get previewing => frame != null && (_negotiating || _awaitingRouteFrame);
  bool _direct = false;
  bool get direct => _direct;
  String? _routeReason;
  String? get routeReason => _routeReason;
  ViewerLink? _link;
  StreamSubscription<dynamic>? _events;
  String? _sid;
  bool _ready = false;
  Timer? _deadline;
  Timer? _heartbeat;
  final _sincePong = Stopwatch();

  bool _current(int epoch) => !_disposed && epoch == _epoch;

  Future<void> signIn(String input, String name, String password) async {
    if (_disposed || busy || phase != ViewerPhase.signedOut) return;
    final epoch = ++_epoch;
    busy = true;
    error = null;
    notifyListeners();
    try {
      final origin = viewerSite(input);
      site = origin.origin;
      account = name.trim();
      if (account.isEmpty || password.isEmpty) {
        throw const ViewerFailure('请填写账号和密码');
      }
      final platform = _transport.platform;
      final installation = await _transport.installation(origin);
      if (!_current(epoch)) return;
      await _login(
          origin,
          {
            'type': 'account',
            'username': account,
            'password': password,
            'id': 'lumapier-viewer:$platform',
            'uuid': installation,
            'deviceInfo': {'type': 'client', 'name': platform, 'os': platform},
          },
          epoch);
    } catch (e) {
      if (_current(epoch)) _failed(e);
    }
  }

  Future<void> verify(String code) async {
    if (_disposed || busy || phase != ViewerPhase.verification) return;
    if (code.trim().isEmpty) {
      error = '请输入验证码';
      notifyListeners();
      return;
    }
    final epoch = ++_epoch;
    busy = true;
    error = null;
    notifyListeners();
    try {
      await _login(
          Uri.parse(site),
          {
            'secret': _secret,
            (totp ? 'tfaCode' : 'verificationCode'): code.trim(),
          },
          epoch);
    } catch (e) {
      if (_current(epoch)) _failed(e);
    }
  }

  void cancelVerification() {
    if (phase != ViewerPhase.verification || _disposed) return;
    unawaited(signOut());
  }

  Future<void> _login(Uri origin, Map<String, dynamic> body, int epoch) async {
    final result =
        await _transport.request(origin.resolve('/api/login'), body: body);
    final token = result['access_token'];
    final issued = token is String && token.isNotEmpty;
    if (!_current(epoch)) {
      if (issued) await _revoke(origin, token);
      return;
    }
    if (result['error'] != null) {
      throw ViewerFailure(_secret == null ? '登录失败，请核对账号和密码' : '验证码无效或已过期，请重试');
    }
    final user = result['user'];
    if (user is! Map) throw invalidResponse;
    final guid = _field(user['guid']);
    if (_secret == null && result['type'] == 'email_check' && !issued) {
      if (!['tfa_check', 'email_check'].contains(result['tfa_type'])) {
        throw invalidResponse;
      }
      _secret = _field(result['secret']);
      _guid = guid;
      totp = result['tfa_type'] == 'tfa_check';
      phase = ViewerPhase.verification;
      busy = false;
      notifyListeners();
      return;
    }
    if (!issued ||
        result['type'] != 'access_token' ||
        ![null, ''].contains(result['secret']) ||
        ![null, ''].contains(result['tfa_type']) ||
        (_guid != null && _guid != guid)) {
      if (issued) unawaited(_revoke(origin, token));
      throw invalidResponse;
    }
    _token = token;
    _secret = null;
    _guid = guid;
    account = _field(user['name']);
    final response = await _transport.request(
        origin.resolve('/api/desktop/register'),
        bearer: token,
        body: {});
    if (!_current(epoch)) return;
    if (response['code'] != 0) throw invalidResponse;
    _local = _id(response['id']);
    phase = ViewerPhase.directory;
    busy = false;
    await refresh();
  }

  Future<void> refresh() => _reload(reinvite: false);

  /// A manual retry is a fresh invitation against the latest owned directory.
  Future<void> reinvite() => _reload(reinvite: true);

  bool get reinviting => busy && _retry != null;

  void cancelReinvite() {
    if (!reinviting || _disposed) return;
    ++_epoch;
    _retry = null;
    busy = false;
    notifyListeners();
  }

  Future<void> _reload({required bool reinvite}) async {
    if (_disposed || busy || phase != ViewerPhase.directory) return;
    if (reinvite && (_retry == null || _hosting)) return;
    if (!reinvite) _retry = null;
    final epoch = ++_epoch;
    busy = true;
    error = null;
    notifyListeners();
    try {
      final response = await _transport.request(
          Uri.parse(site).resolve('/api/desktop/devices'),
          bearer: _token);
      if (!_current(epoch)) return;
      final rows = response['data'];
      if (response['code'] != 0 ||
          response['local_id'] != _local ||
          response['scope'] != 'owned' ||
          rows is! List ||
          rows.length > 10000 ||
          response['total'] != rows.length) {
        throw invalidResponse;
      }
      final ids = {_local};
      final loaded = <ViewerDevice>[];
      for (final row in rows) {
        if (row is! Map ||
            row['owned'] != true ||
            row['status'] != 1 ||
            row['owner_guid'] != _guid ||
            row['online'] is! bool) {
          throw invalidResponse;
        }
        final id = _id(row['id']);
        final info = row['info'];
        final pref = row['preference'];
        if (!ids.add(id) ||
            info is! Map ||
            info['os'] != 'Windows' ||
            pref is! Map ||
            pref['id'] != id ||
            pref['alias'] is! String) {
          throw invalidResponse;
        }
        final alias = (pref['alias'] as String).trim();
        final label = alias.isEmpty ? _field(info['device_name']) : alias;
        if (label.length > 256 ||
            RegExp(r'[\x00-\x1F\x7F-\x9F\u202A-\u202E\u2066-\u2069]')
                .hasMatch(label)) {
          throw invalidResponse;
        }
        final caps = row['capabilities'];
        if (caps != null &&
            (caps is! Map ||
                caps['watch'] is! bool ||
                caps['mobile_control'] is! bool ||
                caps['display'] is! bool ||
                caps['busy'] is! bool)) {
          throw invalidResponse;
        }
        final rowId = row['row_id'];
        loaded.add(ViewerDevice(
          id: id,
          rowId: rowId is int && rowId > 0 ? rowId : null,
          name: label,
          online: row['online'],
          watch: caps?['watch'],
          mobileControl: caps?['mobile_control'],
          display: caps?['display'],
          busy: caps?['busy'] ?? false,
        ));
      }
      devices = List.unmodifiable([
        ...loaded.where((device) => device.online),
        ...loaded.where((device) => !device.online),
      ]);
      busy = false;
      final retry = _retry;
      _retry = null;
      if (retry != null) {
        final device = devices.where((d) => d.id == retry.id).firstOrNull;
        if (device == null ||
            device.rowId != retry.rowId ||
            device.name != retry.name) {
          error = '设备信息已变化，请重新选择电脑';
        } else if (!device.online) {
          error = '电脑已离线，请稍后刷新';
        } else if (device.busy) {
          error = '电脑正在使用中，请稍后再试';
        } else if (!_supports(device, retry.mode)) {
          error = '电脑已不支持上次的连接方式，请重新选择';
        } else {
          await _open(device, retry.mode);
          return;
        }
      }
      notifyListeners();
    } catch (e) {
      if (_current(epoch)) {
        devices = const [];
        if (e == invalidResponse) _retry = null;
        _failed(e);
      }
    }
  }

  void _failed(Object cause) {
    busy = false;
    error = cause is ViewerFailure ? cause.message : '无法连接站点，请检查网络、地址和证书';
    if ((_token != null && _local == null) ||
        (cause is ViewerFailure && cause.expired)) {
      _clearLogin();
    }
    notifyListeners();
  }

  /// Gets a role-limited live link without exposing the viewer credentials.
  Future<ViewerLink> connectAndroidHost() async {
    if (_disposed ||
        busy ||
        _hosting ||
        phase != ViewerPhase.directory ||
        _local == null ||
        _token == null ||
        _transport.platform != 'Android') {
      throw const ViewerFailure('当前无法接听，请先在 Android 登录并结束其他连接');
    }
    final epoch = ++_hostEpoch;
    _retry = null;
    _hosting = true;
    notifyListeners();
    try {
      final link =
          await _transport.connectAndroidHost(Uri.parse(site), _token!);
      if (_disposed || epoch != _hostEpoch) {
        await link.close();
        throw const ViewerFailure('接听已取消');
      }
      _host = link;
      return ViewerLink(link.events, (message) {
        if (epoch != _hostEpoch) throw const ViewerFailure('接听已结束');
        link.send(message);
      }, () async {
        if (epoch == _hostEpoch) await _finishHost(notify: true);
      }, sendBinary: (bytes) async {
        if (epoch != _hostEpoch) throw const ViewerFailure('接听已结束');
        await link.sendBinary(bytes);
      });
    } catch (_) {
      if (epoch == _hostEpoch) endAndroidHost();
      throw const ViewerFailure('无法建立接听连接，请检查站点版本和网络');
    }
  }

  Future<void> _finishHost({required bool notify}) async {
    if (!_hosting) return;
    ++_hostEpoch;
    final link = _host;
    _host = null;
    _hosting = false;
    if (notify && !_disposed) notifyListeners();
    await link?.close().catchError((Object _) {});
  }

  void endAndroidHost() => unawaited(_finishHost(notify: true));

  Future<void> watch(ViewerDevice device) => _open(device, _Mode.watch);
  Future<void> control(ViewerDevice device) => _open(device, _Mode.control);
  Future<void> display(ViewerDevice device) => _open(device, _Mode.display);

  bool _supports(ViewerDevice device, _Mode mode) => switch (mode) {
        _Mode.watch => device.watch != false,
        _Mode.control => device.mobileControl != false,
        _Mode.display => device.display != false,
      };

  Future<void> _open(ViewerDevice device, _Mode mode) async {
    if (_disposed ||
        busy ||
        _hosting ||
        phase != ViewerPhase.directory ||
        !devices.contains(device) ||
        !device.online ||
        device.busy ||
        !_supports(device, mode)) return;
    final epoch = ++_epoch;
    _retry = null;
    _mode = mode;
    target = device;
    phase = ViewerPhase.connecting;
    error = null;
    notifyListeners();
    try {
      final link = await _transport.connect(Uri.parse(site), _token!);
      if (!_current(epoch)) {
        await link.close();
        return;
      }
      _link = link;
      _limit(12, '站点未响应，请重试');
      _events = link.events.listen((data) {
        if (!_current(epoch)) return;
        try {
          if (data is String) {
            if (data.length > 4096) throw invalidResponse;
            _signal(jsonDecode(data) as Map<String, dynamic>);
          } else if (!_direct) {
            // An approved relay preview is read-only during LAN negotiation.
            _picture(data as List<int>);
          }
        } catch (_) {
          _end('桌面数据异常，请重新连接');
        }
      }, onError: (Object _) {
        if (_current(epoch)) _lost();
      }, onDone: () {
        if (_current(epoch)) _lost();
      });
    } catch (_) {
      if (_current(epoch)) _lost(message: '无法建立桌面连接，请检查网络或重新登录');
    }
  }

  void _send(Map<String, Object> message) => _link?.send(jsonEncode(message));

  void _sendProfile() {
    // Start with the legacy relay budget. Only an accepted second display
    // on an authenticated LAN path can request the larger picture.
    final detail = displayRequested && _direct;
    _send({
      'type': 'profile',
      'sid': _sid!,
      'height': detail ? 1080 : 720,
      'quality': detail ? 80 : 70,
      'fps': detail ? 15 : 20,
      if (detail) 'mbps': 0,
      'auto': true
    });
  }

  @override
  bool _input(Map<String, Object> event, {bool closing = false}) {
    if (!controlling) return false;
    final packet = <String, Object>{
      'type': 'input',
      'sid': _sid!,
      'event': event
    };
    try {
      if (_direct) {
        // Never replay a drag or a held modifier on another transport.
        return _lan!.input(packet);
      }
      _send(packet);
      return true;
    } catch (_) {
      if (!closing) _lost(sendEnd: false);
      return false;
    }
  }

  @override
  bool _sendText(String value) {
    if (!controlling) return false;
    try {
      _send({'type': 'text', 'sid': _sid!, 'text': value});
      return true;
    } catch (_) {
      _lost(sendEnd: false);
      return false;
    }
  }

  void _limit(int seconds, String message) {
    _deadline?.cancel();
    _deadline = Timer(Duration(seconds: seconds), () => _end(message));
  }

  void _signal(Map<String, dynamic> message) {
    final sid = message['sid'];
    final type = message['type'];
    if (!_ready) {
      if (type != 'ready' ||
          message['id'] != _local ||
          message['android_host'] == true ||
          message['viewer'] != true) {
        throw invalidResponse;
      }
      if ((controlRequested && message['mobile_control'] != true) ||
          (displayRequested && message['display'] != true)) {
        _end('站点暂不支持本次请求，请升级服务端或选择仅观看');
        return;
      }
      _lanSupported =
          _transport.supportsMobileLan && message['mobile_lan'] == true;
      _ready = true;
      _sincePong
        ..reset()
        ..start();
      _heartbeat = Timer.periodic(const Duration(seconds: 5), (_) {
        if (_sincePong.elapsed >= const Duration(seconds: 15)) {
          _lost();
          return;
        }
        try {
          _send({'type': 'ping'});
        } catch (_) {
          _lost();
        }
      });
      _send({
        'type': 'call',
        'id': target!.id,
        'watch': !controlRequested,
        if (displayRequested) 'display': true
      });
      return;
    }
    switch (type) {
      case 'pong':
        _sincePong.reset();
      case 'waiting':
        if (phase != ViewerPhase.connecting ||
            sid is! String ||
            !RegExp(r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$')
                .hasMatch(sid)) {
          throw invalidResponse;
        }
        _sid = sid;
        phase = ViewerPhase.waiting;
        _limit(40, '等待对方确认超时');
        notifyListeners();
      case 'started':
        if (phase != ViewerPhase.waiting ||
            sid != _sid ||
            message['v'] != 2 ||
            message['same'] != true ||
            message['regions'] == true ||
            message['avc'] == true) {
          throw invalidResponse;
        }
        // Never infer a control grant from a call request or a ready header.
        // An ordinary watch can still join a previous-generation host.
        if ((_mode != _Mode.watch && message['mobile'] != true) ||
            (message['control'] == true) != controlRequested ||
            (message['display'] == true) != displayRequested ||
            (message['mobile_lan'] == true &&
                (!_lanSupported || message['mobile'] != true))) {
          _end('电脑未确认所请求的模式，请检查电脑版本和授权');
          return;
        }
        _controlGranted = message['control'] == true;
        phase = ViewerPhase.watching;
        _limit(15, '暂未收到画面，请检查电脑是否仍在共享');
        _sendProfile();
        if (message['mobile_lan'] == true) _beginLan();
        notifyListeners();
      case 'ended':
        if (sid != _sid) throw invalidResponse;
        _end(
            switch (message['reason']) {
              'busy' => '电脑正在使用中，请稍后再试',
              'declined' when displayRequested => '电脑未接受副屏请求，请在电脑上检查可用扩展屏和本次授权',
              'declined' => '对方已拒绝邀请',
              'unsupported' => '电脑不支持所请求的模式，请检查版本和授权',
              'timeout' => '对方未及时确认，请重新发起邀请',
              'unavailable' => '电脑可能已离线或不支持本次请求，请刷新列表并检查电脑端版本',
              _ => '本次连接已结束',
            },
            sendEnd: false);
      case 'relay':
      case 'mobile_lan':
        if (sid == _sid && _sid != null) _lan?.receive(message);
      case 'lan':
        // The desktop QUIC protocol is distinct from the mobile transport.
        return;
      default:
        throw invalidResponse;
    }
  }

  void _beginLan() {
    final epoch = _epoch;
    final sid = _sid!;
    _negotiating = true;
    _routeReason = '正在尝试局域网直连';
    bool active() => _current(epoch) && _sid == sid && _lan != null;
    late final MobileLan link;
    link = _lanFactory(
        sid: sid,
        sendSignal: (message) {
          if (!active() ||
              message['sid'] != sid ||
              !const {'relay', 'mobile_connected'}.contains(message['type'])) {
            return;
          }
          try {
            _send(message);
          } catch (_) {
            _lost();
          }
        },
        onFrame: (bytes) {
          if (!active() || !_direct) return;
          try {
            _picture(bytes);
          } catch (_) {
            _end('直连画面异常，请重新连接');
          }
        },
        onRoute: (connected, reason) {
          if (!active() || (connected && !_negotiating)) return;
          final wasDirect = _direct;
          _negotiating = false;
          _direct = connected;
          _routeReason = reason;
          _resetInput();
          // Keep this session's last picture until the selected path delivers.
          // Never use its coordinates for input on a different connection.
          _awaitingRouteFrame = true;
          if (!connected) {
            // Relay is final for this SID. Delayed callbacks from the old
            // transport must never re-enable its input, pictures or profile.
            _lan = null;
            link.close();
          }
          if (displayRequested && wasDirect != connected) {
            try {
              _sendProfile();
            } catch (_) {
              _lost();
              return;
            }
          }
          _limit(15, '切换连接后暂未收到画面，请重新发起邀请');
          notifyListeners();
        });
    _lan = link;
    unawaited(link.start().catchError((Object _) {
      if (!active()) return;
      _lan = null;
      link.close();
      _negotiating = false;
      _awaitingRouteFrame = true;
      _routeReason = '无法建立直连，已切换到中转';
      try {
        _send({'type': 'relay', 'sid': sid});
        notifyListeners();
      } catch (_) {
        _lost();
      }
    }));
  }

  void _picture(List<int> packet) {
    if (phase != ViewerPhase.watching ||
        packet.length <= 36 ||
        packet.length > 36 + 1024 * 1024 ||
        String.fromCharCodes(packet, 0, 36) != _sid) {
      throw invalidResponse;
    }
    final jpeg = packet is Uint8List
        ? Uint8List.sublistView(packet, 36)
        : Uint8List.fromList(packet.sublist(36));
    if (!_boundedJpeg(jpeg)) {
      invalidPicture();
      return;
    }
    final first = frame == null || _awaitingRouteFrame;
    if (_awaitingRouteFrame && frame != null) _pictureRoute++;
    _awaitingRouteFrame = false;
    latestFrame.value = jpeg;
    if (first) {
      if (!_negotiating) _deadline?.cancel();
      notifyListeners();
    }
  }

  void invalidPicture() => _end('画面格式不受支持，请重新连接');
  void background() {
    cancelReinvite();
    _end(
        _negotiating ? '直连确认已中断。如出现本地网络权限提示，请处理后重新发起邀请' : '已结束桌面连接，返回后请重新发起邀请');
  }

  void stop() => _end(null);

  void _lost({String message = '桌面连接已断开', bool sendEnd = true}) {
    final device = target;
    if (_disposed || device == null) return;
    // Older sites without a stable row can still be called from the list.
    final rowId = device.rowId;
    if (rowId != null) {
      _retry = (id: device.id, rowId: rowId, name: device.name, mode: _mode);
    }
    _end(message, sendEnd: sendEnd);
  }

  void _end(String? reason, {bool sendEnd = true}) {
    if (_disposed || target == null) return;
    _closeLink(sendEnd: sendEnd);
    phase = ViewerPhase.directory;
    error = reason;
    notifyListeners();
  }

  void _closeLink({bool sendEnd = true}) {
    if (sendEnd && controlling && _holdingInput) {
      _input({'kind': 'release'}, closing: true);
    }
    _controlGranted = false;
    _resetInput(sessionEnded: true);
    ++_epoch;
    _lan?.close();
    _lan = null;
    _mode = _Mode.watch;
    _lanSupported = _direct = _negotiating = _awaitingRouteFrame = false;
    _pictureRoute = 0;
    _routeReason = null;
    _deadline?.cancel();
    _heartbeat?.cancel();
    _sincePong.stop();
    latestFrame.value = null;
    final link = _link;
    if (link != null) {
      if (sendEnd && _sid != null) {
        try {
          _send({'type': 'end', 'sid': _sid!});
        } catch (_) {
          // Closing the transport also ends the session on the server.
        }
      }
      unawaited(_events?.cancel().catchError((Object _) {}));
      unawaited(link.close().catchError((Object _) {}));
    }
    _events = null;
    _link = null;
    _sid = null;
    _ready = false;
    target = null;
  }

  Future<bool> _revoke(Uri origin, String token) async {
    try {
      final result = await _transport
          .request(origin.resolve('/api/logout'), bearer: token, body: {});
      return result['error'] == null;
    } catch (e) {
      return e is ViewerFailure && e.expired;
    }
  }

  Future<bool> _clearLogin() {
    final token = _token;
    _retry = null;
    unawaited(_finishHost(notify: false));
    _closeLink();
    _token = _secret = _guid = _local = null;
    account = '';
    totp = false;
    devices = const [];
    phase = ViewerPhase.signedOut;
    busy = false;
    return token == null ? Future.value(true) : _revoke(Uri.parse(site), token);
  }

  Future<void> signOut() async {
    if (_disposed) return;
    final revoked = _clearLogin();
    final epoch = _epoch;
    error = null;
    notifyListeners();
    if (!await revoked && _current(epoch)) {
      error = '已退出本机，站点未确认注销。可在登录设备中撤销本次登录';
      notifyListeners();
    }
  }

  @override
  void dispose() {
    _clearLogin();
    _disposed = true;
    latestFrame.dispose();
    super.dispose();
  }
}

// Check the actual JPEG dimensions before allocating a decoded image. APP15
// may also carry the desktop's original size, which is not the decode size.
bool _boundedJpeg(Uint8List bytes) {
  if (bytes.length < 12 ||
      bytes[0] != 0xff ||
      bytes[1] != 0xd8 ||
      bytes[bytes.length - 2] != 0xff ||
      bytes.last != 0xd9) return false;
  final view = ByteData.sublistView(bytes);
  int offset = 2;
  while (offset + 4 <= bytes.length && bytes[offset] == 0xff) {
    final marker = bytes[offset + 1];
    final length = view.getUint16(offset + 2);
    if (length < 2 || offset + 2 + length > bytes.length) return false;
    if (marker == 0xc0 || marker == 0xc2) {
      if (length < 8) return false;
      final height = view.getUint16(offset + 5);
      final width = view.getUint16(offset + 7);
      return width > 0 &&
          height > 0 &&
          width <= 4096 &&
          height <= 4096 &&
          width * height <= 3840 * 2160;
    }
    if (marker == 0xda) return false;
    offset += length + 2;
  }
  return false;
}
