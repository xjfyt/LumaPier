import 'dart:async';
import 'dart:convert';

import 'package:bot_toast/bot_toast.dart';
import 'package:flutter/material.dart';
import 'package:flutter_hbb/common/hbbs/hbbs.dart';
import 'account_directory.dart';
import 'package:get/get.dart';

import '../common.dart';
import '../utils/http_service.dart' as http;
import 'model.dart';
import 'platform_model.dart';

class UserModel {
  final RxString userName = ''.obs;
  final RxString displayName = ''.obs;
  final RxString avatar = ''.obs;
  final RxBool isAdmin = false.obs;
  final RxString networkError = ''.obs;
  // True when networkError carries a server-reported error rather than a
  // connectivity failure; netWorkErrorWidget hides the network tip then.
  final RxBool networkErrorFromServer = false.obs;
  bool get isLogin => userName.isNotEmpty;
  String get displayNameOrUserName =>
      displayName.value.trim().isEmpty ? userName.value : displayName.value;
  String get accountLabelWithHandle {
    final username = userName.value.trim();
    if (username.isEmpty) {
      return '';
    }
    final preferred = displayName.value.trim();
    if (preferred.isEmpty || preferred == username) {
      return username;
    }
    return '$preferred (@$username)';
  }

  WeakReference<FFI> parent;
  String _accountGuid = '';
  String get accountGuid => _accountGuid;
  String _server = '';
  String _verifiedToken = '';
  int _session = 0;
  Future<void> _currentUserQueue = Future.value();

  bool hasDirectorySession(String server, String token) =>
      isLogin &&
      token.isNotEmpty &&
      token == _verifiedToken &&
      server == _server;

  // The native HTTP bridge stores responses by URL. Serialize currentUser
  // checks so a launch and a background refresh can't consume each other's data.
  Future<http.Response> currentUser(String server, String token, String id) {
    final result = _currentUserQueue.then((_) async {
      final uuid = await bind.mainGetUuid();
      if (directoryServer(await bind.mainGetApiServer()) != server ||
          bind.mainGetLocalOption(key: 'access_token') != token) {
        throw StateError('Account changed');
      }
      return http.post(Uri.parse('$server/api/currentUser'),
          headers: {
            'Content-Type': 'application/json',
            'Authorization': 'Bearer $token'
          },
          body: json.encode({'id': id, 'uuid': uuid}));
    });
    _currentUserQueue = result.then<void>((_) {}, onError: (Object _) {});
    return result;
  }

  UserModel(this.parent) {
    userName.listen((p0) {
      // When user name becomes empty, show login button
      // When user name becomes non-empty:
      //  For _updateLocalUserInfo, network error will be set later
      //  For login success, should clear network error
      networkError.value = '';
    });
  }

  Future<void>? _refresh;
  Future<void> waitForCurrentUser() => _refresh ?? Future.value();

  Future<void> refreshCurrentUser() {
    if (_refresh != null) return _refresh!;
    final cycle = ++_session;
    late final Future<void> pending;
    pending = _refreshCurrentUser(cycle).whenComplete(() {
      if (identical(pending, _refresh)) _refresh = null;
    });
    return _refresh = pending;
  }

  Future<void> _refreshCurrentUser(int cycle) async {
    if (bind.isDisableAccount()) return;
    networkError.value = '';
    networkErrorFromServer.value = false;
    final token = bind.mainGetLocalOption(key: 'access_token');
    if (token.isEmpty) {
      _clearIdentity();
      return;
    }
    final url = directoryServer(await bind.mainGetApiServer());
    if (cycle != _session) return;
    if (_server.isNotEmpty && !hasDirectorySession(url, token)) {
      await reset(resetOther: true);
      return;
    }
    final cached = getLocalUserInfo();
    if (cached?['api_server'] != null && cached?['api_server'] != url) {
      await reset(resetOther: true);
      return;
    }
    if (!isLogin) _updateLocalUserInfo();
    Future<bool> active() async =>
        directoryServer(await bind.mainGetApiServer()) == url &&
        bind.mainGetLocalOption(key: 'access_token') == token &&
        cycle == _session;
    try {
      final response = await currentUser(url, token, await bind.mainGetMyId());
      if (!await active()) return;
      final status = response.statusCode;
      if (status == 401 || status == 400) {
        await reset(resetOther: true);
        return;
      }
      final data = json.decode(decode_http_response(response));
      final error = data['error'];
      if (error != null) {
        // The only failure known to come from the server itself, so the
        // check-your-network tip does not apply. Flag before the message is
        // set in the catch below so rebuilds read a consistent pair.
        networkErrorFromServer.value = true;
        throw error;
      }

      final user = UserPayload.fromJson(data);
      if (status != 200 ||
          user.name.isEmpty ||
          user.status != UserStatus.kNormal) {
        throw const FormatException('Invalid user');
      }
      _parseAndUpdateUser(user, url, token);
      unawaited(updateOtherModels());
    } catch (e) {
      if (!await active()) return;
      debugPrint('Failed to refreshCurrentUser: ${e.runtimeType}');
      // Surface failures in the address book / group tabs, which offer a
      // retry. Anything not flagged above -- transport errors, non-JSON or
      // unexpected-schema bodies (e.g. a filter's block page) -- keeps the
      // check-your-network tip.
      if (networkError.value.isEmpty) {
        networkError.value = e.toString();
      }
    }
  }

  static Map<String, dynamic>? getLocalUserInfo() {
    final userInfo = bind.mainGetLocalOption(key: 'user_info');
    if (userInfo == '') {
      return null;
    }
    try {
      return json.decode(userInfo);
    } catch (e) {
      debugPrint('Failed to get local user info (${e.runtimeType})');
    }
    return null;
  }

  _updateLocalUserInfo() {
    final userInfo = getLocalUserInfo();
    if (userInfo != null) {
      userName.value = (userInfo['name'] ?? '').toString();
      displayName.value = (userInfo['display_name'] ?? '').toString();
      avatar.value = (userInfo['avatar'] ?? '').toString();
    }
  }

  void _clearIdentity() {
    _refresh = null;
    ++_session;
    _server = _verifiedToken = _accountGuid = '';
    userName.value = '';
    displayName.value = '';
    avatar.value = '';
    isAdmin.value = false;
    gFFI.groupModel.invalidate();
  }

  Future<void> reset({bool resetOther = false}) async {
    _clearIdentity();
    await Future.wait([
      bind.mainSetLocalOption(key: 'access_token', value: ''),
      bind.mainSetLocalOption(key: 'user_info', value: ''),
    ]);
    if (resetOther) await gFFI.abModel.reset();
  }

  void _parseAndUpdateUser(UserPayload user, String server, String token) {
    if (!hasDirectorySession(server, token) ||
        user.name != userName.value ||
        user.guid != accountGuid) {
      gFFI.groupModel.invalidate();
    }
    _server = server;
    _verifiedToken = token;
    _accountGuid = user.guid;
    userName.value = user.name;
    displayName.value = user.displayName;
    avatar.value = user.avatar;
    isAdmin.value = user.isAdmin;
    bind.mainSetLocalOption(
        key: 'user_info',
        value: jsonEncode({...user.toJson(), 'api_server': server}));
    if (isWeb) {
      // ugly here, tmp solution
      bind.mainSetLocalOption(key: 'verifier', value: user.verifier ?? '');
    }
  }

  static Future<void> updateOtherModels() => gFFI.groupModel.pull();

  Future<void> logOut({String? apiServer}) async {
    final authHeaders = getHttpHeaders();
    final previousServer = apiServer ?? _server;
    final tag = gFFI.dialogManager.showLoading(translate('Waiting'));
    try {
      // Clear the old identity before waiting for the server. A delayed
      // response must never sign out a new account on another site.
      await reset(resetOther: true);
      final url = previousServer.isEmpty
          ? await bind.mainGetApiServer()
          : previousServer;
      authHeaders['Content-Type'] = "application/json";
      await http
          .post(Uri.parse('$url/api/logout'),
              body: jsonEncode({
                'id': await bind.mainGetMyId(),
                'uuid': await bind.mainGetUuid(),
              }),
              headers: authHeaders)
          .timeout(Duration(seconds: 2));
    } catch (e) {
      debugPrint("request /api/logout failed (${e.runtimeType})");
    } finally {
      gFFI.dialogManager.dismissByTag(tag);
    }
  }

  /// throw [RequestException]
  Future<LoginResponse> login(LoginRequest loginRequest) async {
    final url =
        (await bind.mainGetApiServer()).trim().replaceFirst(RegExp(r'/+$'), '');
    final resp = await http.post(Uri.parse('$url/api/login'),
        body: jsonEncode(loginRequest.toJson()));
    if (directoryServer(await bind.mainGetApiServer()) != url) {
      throw const FormatException('API server changed');
    }

    final Map<String, dynamic> body;
    try {
      body = jsonDecode(decode_http_response(resp));
    } catch (e) {
      debugPrint("login: invalid response (${e.runtimeType})");
      if (resp.statusCode != 200) {
        BotToast.showText(
            contentColor: Colors.red, text: 'HTTP ${resp.statusCode}');
      }
      rethrow;
    }
    if (resp.statusCode != 200) {
      throw RequestException(resp.statusCode, body['error'] ?? '');
    }
    if (body['error'] != null) {
      throw RequestException(0, body['error']);
    }

    return getLoginResponseFromAuthBody(body);
  }

  LoginResponse getLoginResponseFromAuthBody(Map<String, dynamic> body) {
    final response = LoginResponse.fromJson(body);
    final hasToken = response.access_token?.trim().isNotEmpty ?? false;
    if (response.type == HttpType.kAuthResTypeToken && hasToken) {
      return response;
    }
    if (response.type == HttpType.kAuthResTypeEmailCheck &&
        !hasToken &&
        (response.secret?.trim().isNotEmpty ?? false) &&
        ((response.tfa_type?.isEmpty ?? true) ||
            response.tfa_type == HttpType.kAuthResTypeEmailCheck ||
            response.tfa_type == HttpType.kAuthResTypeTfaCheck)) {
      return response;
    }
    throw const FormatException('Invalid auth response');
  }

  /// Only the still-active dialog may commit a response. Closing a challenge
  /// while the request is in flight must leave the local account untouched.
  Future<void> completeLogin(LoginResponse response,
      {bool tokenStoredByBridge = false}) async {
    if (response.type != HttpType.kAuthResTypeToken ||
        (response.access_token?.trim().isEmpty ?? true)) {
      throw const FormatException('Invalid auth response');
    }
    final server = directoryServer(await bind.mainGetApiServer());
    _clearIdentity();
    if (!tokenStoredByBridge) {
      await bind.mainSetLocalOption(
          key: 'access_token', value: response.access_token!);
    }
    if (response.user != null) {
      _parseAndUpdateUser(response.user!, server, response.access_token!);
    } else {
      await refreshCurrentUser();
    }
  }

  /// Throws on network failures, non-success responses, and invalid response
  /// data. Returns an empty list when no API server is configured or a
  /// successful response contains no third-party login options.
  static Future<List<Map<String, String>>> queryOidcLoginOptions() async {
    final url =
        (await bind.mainGetApiServer()).trim().replaceFirst(RegExp(r'/+$'), '');
    if (url.isEmpty) return [];
    final resp = await http.get(Uri.parse('$url/api/login-options'));
    const successStatusCodeStart = 200;
    const successStatusCodeEnd = 300;
    if (resp.statusCode < successStatusCodeStart ||
        resp.statusCode >= successStatusCodeEnd) {
      throw RequestException(
          resp.statusCode, resp.reasonPhrase ?? 'Request failed');
    }
    return parseOidcLoginOptions(decode_http_response(resp));
  }

  static List<Map<String, String>> parseOidcLoginOptions(String body) {
    final options = jsonDecode(body);
    if (options is! List) throw const FormatException('Invalid login options');
    final providers = <String, Map<String, String>>{};
    final legacy = <String>[];
    var malformed = false;
    void add(dynamic name, [dynamic icon]) {
      if (name is! String || name.trim().isEmpty) {
        malformed = true;
        return;
      }
      // The op is a case-sensitive server identifier, independent of its label.
      providers.putIfAbsent(
          name,
          () => {
                'name': name,
                if (icon is String && icon.trim().isNotEmpty) 'icon': icon,
              });
    }

    for (final item in options.whereType<String>()) {
      if (item.startsWith('common-oidc/')) {
        try {
          final entries = jsonDecode(item.substring('common-oidc/'.length));
          if (entries is! List) throw const FormatException();
          for (final entry in entries) {
            if (entry is Map) {
              add(entry['name'], entry['icon']);
            } else {
              malformed = true;
            }
          }
        } on FormatException {
          malformed = true;
        }
      } else if (item.startsWith('oidc/')) {
        legacy.add(item.substring('oidc/'.length));
      }
    }
    if (providers.isEmpty || malformed) {
      for (final name in legacy) {
        add(name);
      }
    }
    if (providers.isEmpty && malformed) {
      throw const FormatException('Invalid login options');
    }
    final webAuth = providers.remove('webauth');
    return [...providers.values, if (webAuth != null) webAuth];
  }
}
