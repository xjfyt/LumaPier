import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:path_provider/path_provider.dart';
import 'package:uuid/uuid.dart';

import 'mobile_lan.dart';

class ViewerFailure implements Exception {
  const ViewerFailure(this.message, {this.expired = false});
  final String message;
  final bool expired;
}

const invalidResponse = ViewerFailure('站点返回的信息不完整，请确认服务端版本');
const _unsupported = ViewerFailure('当前站点未开放移动连接，请确认权限和服务端版本');
const _timeout = Duration(seconds: 15);

Uri viewerSite(String input) {
  const invalid = ViewerFailure('请输入 HTTPS 站点根地址，例如 https://example.com');
  final raw = input.trim();
  // Validate the input before Uri can normalize path segments away.
  if (!RegExp(r'^https://(?:\[[a-f0-9:.]+\]|[a-z0-9.-]+)(?::[0-9]{1,5})?/?$',
          caseSensitive: false)
      .hasMatch(raw)) {
    throw invalid;
  }
  final uri = Uri.tryParse(raw);
  if (uri == null || uri.host.isEmpty || uri.port == 0 || uri.port > 65535) {
    throw invalid;
  }
  return Uri.parse(uri.origin);
}

class ViewerLink {
  const ViewerLink(this.events, this.send, this.close,
      {Future<void> Function(Uint8List)? sendBinary})
      : _sendBinary = sendBinary;
  final Stream<dynamic> events;
  final void Function(String) send;
  final Future<void> Function() close;
  final Future<void> Function(Uint8List)? _sendBinary;

  Future<void> sendBinary(Uint8List bytes) async {
    final write = _sendBinary;
    if (write == null ||
        bytes.length <= 36 ||
        bytes.length > 36 + 1024 * 1024) {
      throw const ViewerFailure('本次连接不能发送此画面');
    }
    await write(bytes);
  }
}

// The WebSocket upgrade is an authenticated GET. Disable redirects here just
// as for the JSON API, before dart:io sends the request.
class _UpgradeClient implements HttpClient {
  _UpgradeClient(this.client);
  final HttpClient client;

  @override
  Future<HttpClientRequest> openUrl(String method, Uri url) async {
    final request = await client.openUrl(method, url);
    request.followRedirects = false;
    return request;
  }

  @override
  Future<HttpClientRequest> getUrl(Uri url) => openUrl('GET', url);

  @override
  void close({bool force = false}) => client.close(force: force);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class ViewerTransport {
  bool get supportsMobileLan => MobileLan.supported;

  String get platform {
    if (Platform.isAndroid) return 'Android';
    if (Platform.isIOS) return 'iOS';
    throw const ViewerFailure('请使用 Android 或 iOS 客户端连接');
  }

  // Only the installation UUID persists. It is scoped to this site and
  // independent of the existing RustDesk identity.
  Future<String> installation(Uri site) async {
    final dir = await getApplicationSupportDirectory();
    const uuid = Uuid();
    final key = uuid.v5(Uuid.NAMESPACE_URL, site.origin);
    final file = File('${dir.path}/viewer-$key.id');
    if (await file.exists()) {
      final saved = await file.readAsString();
      if (RegExp(
              r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$')
          .hasMatch(saved)) {
        return saved;
      }
      throw const ViewerFailure('本机连接标识不可用，请检查应用存储');
    }
    final id = uuid.v4();
    await file.writeAsString(id, flush: true);
    return id;
  }

  HttpClient _client() =>
      HttpClient()..connectionTimeout = const Duration(seconds: 6);

  Future<Map<String, dynamic>> request(Uri uri,
      {String? bearer, Map<String, dynamic>? body}) async {
    final client = _client();
    try {
      return await _request(client, uri, bearer, body).timeout(_timeout);
    } finally {
      client.close(force: true);
    }
  }

  Future<Map<String, dynamic>> _request(HttpClient client, Uri uri,
      String? bearer, Map<String, dynamic>? body) async {
    final req = await client.openUrl(body == null ? 'GET' : 'POST', uri);
    req.followRedirects = false;
    if (bearer != null) {
      req.headers.set(HttpHeaders.authorizationHeader, 'Bearer $bearer');
    }
    if (body != null) {
      req.headers.contentType = ContentType.json;
      req.add(utf8.encode(jsonEncode(body)));
    }
    final res = await req.close();
    if (res.statusCode == 401 && bearer != null) {
      throw const ViewerFailure('登录已失效，请重新登录', expired: true);
    }
    if (res.statusCode == 403 || res.statusCode == 404) throw _unsupported;
    if (res.statusCode == 429) {
      throw const ViewerFailure('请求过于频繁，请稍后重试');
    }
    if (res.statusCode != 200) {
      if (uri.path == '/api/login' &&
          res.statusCode >= 400 &&
          res.statusCode < 500) {
        throw const ViewerFailure('登录未完成，请核对账号、密码或验证码');
      }
      throw const ViewerFailure('站点请求未成功，请检查地址和网络');
    }
    final bytes = BytesBuilder(copy: false);
    await for (final chunk in res) {
      if (bytes.length + chunk.length > 2 * 1024 * 1024) throw invalidResponse;
      bytes.add(chunk);
    }
    final data = jsonDecode(utf8.decode(bytes.takeBytes()));
    if (uri.path == '/api/logout' && data == null) return {};
    if (data is! Map<String, dynamic>) throw invalidResponse;
    return data;
  }

  Future<ViewerLink> connect(Uri site, String bearer) =>
      _openLink(site, bearer, host: false);

  Future<ViewerLink> connectAndroidHost(Uri site, String bearer) =>
      _openLink(site, bearer, host: true);

  Future<ViewerLink> _openLink(Uri site, String bearer,
      {required bool host}) async {
    final client = _client();
    try {
      final uri = site.replace(scheme: 'wss', path: '/api/desktop/live');
      final socket = await WebSocket.connect(
        uri.toString(),
        headers: {
          HttpHeaders.authorizationHeader: 'Bearer $bearer',
          'x-lumapier-desktop': '2',
          if (host) 'x-lumapier-android-host': '1',
          if (!host) 'x-lumapier-mobile-control': '1',
          if (!host) 'x-lumapier-display': '1',
          if (supportsMobileLan) 'x-lumapier-mobile-lan': '1',
        },
        customClient: _UpgradeClient(client),
        compression: CompressionOptions.compressionOff,
      ).timeout(_timeout);
      // WebSocket.addStream owns the sink until its Future completes. Keep
      // only one Android frame in flight and serialize short control messages.
      final pending = <String>[];
      bool closed = false;
      Future<void>? writing;
      void send(String value) {
        if (closed || pending.length >= 16) throw const ViewerFailure('连接不可用');
        if (writing == null) {
          socket.add(value);
        } else {
          pending.add(value);
        }
      }

      Future<void> write(Uint8List frame) async {
        if (closed || writing != null) throw const ViewerFailure('画面发送繁忙');
        try {
          writing = socket.addStream(Stream.value(frame));
          await writing!.timeout(const Duration(seconds: 5));
          for (final value in pending) {
            socket.add(value);
          }
        } finally {
          pending.clear();
          writing = null;
        }
      }

      return ViewerLink(socket, send, () async {
        if (closed) return;
        closed = true;
        try {
          await writing?.timeout(const Duration(seconds: 2));
          await socket.close().timeout(const Duration(seconds: 2));
        } finally {
          client.close(force: true);
        }
      }, sendBinary: host ? write : null);
    } catch (_) {
      client.close(force: true);
      rethrow;
    }
  }
}
