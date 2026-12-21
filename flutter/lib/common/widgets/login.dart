import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/common/hbbs/hbbs.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/user_model.dart';
import 'package:get/get.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:url_launcher/url_launcher.dart';

import '../../common.dart';
import '../../consts.dart';
import './dialog.dart';
import './oidc_auth_status.dart';

const kOpSvgList = [
  'github',
  'gitlab',
  'google',
  'apple',
  'okta',
  'facebook',
  'azure',
  'auth0',
  'microsoft'
];
const _requestingAccountAuth = 'Requesting account auth';
const _passwordLogin = '\u0000password';

String _loginErrorKey(String message) {
  switch (message) {
    case 'timeout':
      return 'OauthExpired';
    case 'TotpCodeInvalid':
    case 'TotpCodeAlreadyUsed':
      return 'The verification code is incorrect or has expired';
    case 'OauthVerifyInConsole':
    case 'Use password sign-in or approve sign-in through the console':
      return 'OauthNativeVerification';
    default:
      return message;
  }
}

class _OidcProviderBranding {
  final String label;
  final String iconKey;

  const _OidcProviderBranding({
    required this.label,
    required this.iconKey,
  });
}

_OidcProviderBranding _oidcProviderBranding(String op) {
  switch (op.toLowerCase()) {
    case 'azure':
      return _OidcProviderBranding(
        label: 'Microsoft',
        iconKey: 'microsoft',
      );
    default:
      return _OidcProviderBranding(
        label: {
              'github': 'GitHub',
              'gitlab': 'GitLab',
            }[op.toLowerCase()] ??
            toCapitalized(op),
        iconKey: op.toLowerCase(),
      );
  }
}

class _IconOP extends StatelessWidget {
  final String op;
  final String? icon;
  final EdgeInsets margin;
  const _IconOP(
      {Key? key,
      required this.op,
      required this.icon,
      this.margin = const EdgeInsets.symmetric(horizontal: 4.0)})
      : super(key: key);

  @override
  Widget build(BuildContext context) {
    final svgFile =
        kOpSvgList.contains(op.toLowerCase()) ? op.toLowerCase() : 'default';
    return Container(
      margin: margin,
      child: icon == null
          ? SvgPicture.asset(
              'assets/auth-$svgFile.svg',
              width: 20,
            )
          : SvgPicture.string(
              icon!,
              width: 20,
            ),
    );
  }
}

class ButtonOP extends StatelessWidget {
  final String op;
  final RxString curOP;
  final String? icon;
  final double height;
  final Function() onTap;
  final bool Function() canStartAuth;

  const ButtonOP({
    Key? key,
    required this.op,
    required this.curOP,
    required this.icon,
    required this.height,
    required this.onTap,
    required this.canStartAuth,
  }) : super(key: key);

  @override
  Widget build(BuildContext context) {
    final branding = _oidcProviderBranding(op);
    final browser = op == 'webauth';
    final buttonLabel = browser
        ? translate('Sign in with browser')
        : translate("Continue with {${branding.label}}");
    final colors = Theme.of(context).colorScheme;
    return Obx(() {
      final active = curOP.value == op;
      return OutlinedButton(
        style: OutlinedButton.styleFrom(
          minimumSize: Size(0, height),
          foregroundColor: colors.onSurface,
          backgroundColor: colors.primary.withOpacity(active ? 0.09 : 0.035),
          side: BorderSide(color: colors.primary.withOpacity(0.24)),
          shape:
              RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
        ),
        onPressed: curOP.isNotEmpty || !canStartAuth() ? null : onTap,
        child: Row(
          children: [
            if (active)
              const SizedBox.square(
                dimension: 20,
                child: CircularProgressIndicator(strokeWidth: 2),
              )
            else if (browser)
              Icon(Icons.language_rounded, size: 20, color: colors.primary)
            else if (icon == null && !kOpSvgList.contains(branding.iconKey))
              Icon(Icons.badge_outlined, size: 20, color: colors.primary)
            else
              _IconOP(
                  op: branding.iconKey, icon: icon, margin: EdgeInsets.zero),
            const SizedBox(width: 10),
            Expanded(
              child: Text(buttonLabel, textAlign: TextAlign.center),
            ),
            const SizedBox(width: 10),
            Icon(Icons.open_in_new_rounded,
                size: 18, color: colors.onSurfaceVariant),
          ],
        ),
      );
    });
  }
}

class ConfigOP {
  final String op;
  final String? icon;
  ConfigOP({required this.op, required this.icon});
}

class _OidcAuthController {
  final RxString curOP = ''.obs;
  Future<void> _pendingOperation = Future<void>.value();
  int _authAttempt = 0;
  bool _closed = false;
  final _cancelInProgress = false.obs;

  bool _isCurrent(int authAttempt, String op) {
    return !_closed && authAttempt == _authAttempt && curOP.value == op;
  }

  Future<bool> start(String op) {
    if (!canStart()) {
      return Future<bool>.value(false);
    }
    final authAttempt = ++_authAttempt;
    curOP.value = op;
    // Web auth must start during the original user gesture so popups are allowed.
    if (isWeb) {
      return _startWeb(authAttempt, op);
    }
    final completer = Completer<bool>();
    _pendingOperation = _pendingOperation.then((_) async {
      if (!_isCurrent(authAttempt, op)) {
        completer.complete(false);
        return;
      }
      try {
        await bind.mainAccountAuthCancel();
        if (!_isCurrent(authAttempt, op)) {
          completer.complete(false);
          return;
        }
        await bind.mainAccountAuth(op: op, rememberMe: true);
        completer.complete(_isCurrent(authAttempt, op));
      } catch (error, stackTrace) {
        completer.completeError(error, stackTrace);
      }
    });
    return completer.future;
  }

  Future<bool> _startWeb(int authAttempt, String op) async {
    await bind.mainAccountAuth(op: op, rememberMe: true);
    return _isCurrent(authAttempt, op);
  }

  bool canStart() {
    return !_closed && !_cancelInProgress.value;
  }

  Future<bool> cancelCurrent(String op) {
    if (!canStart() || curOP.value != op) {
      return Future<bool>.value(false);
    }
    final authAttempt = ++_authAttempt;
    final completer = Completer<bool>();
    _cancelInProgress.value = true;
    _pendingOperation = _pendingOperation.then((_) async {
      try {
        await bind.mainAccountAuthCancel();
        completer.complete(_isCurrent(authAttempt, op));
      } catch (error, stackTrace) {
        completer.completeError(error, stackTrace);
      } finally {
        _cancelInProgress.value = false;
      }
    });
    return completer.future;
  }

  Future<void> _cancelBackend() async {
    try {
      await bind.mainAccountAuthCancel();
    } catch (error, stackTrace) {
      debugPrint(
          'Failed to cancel account authentication (${error.runtimeType})');
      debugPrintStack(stackTrace: stackTrace);
    }
  }

  Future<void> close() async {
    if (_closed) {
      return;
    }
    final hasActiveOidcAuth =
        curOP.value.isNotEmpty && curOP.value != _passwordLogin;
    _closed = true;
    _authAttempt++;
    curOP.value = '';
    if (hasActiveOidcAuth) {
      await _cancelBackend();
    }
    await _pendingOperation;
    if (hasActiveOidcAuth) {
      await _cancelBackend();
    }
  }
}

class WidgetOP extends StatefulWidget {
  final ConfigOP config;
  final RxString curOP;
  final Future<void> Function(Map<String, dynamic>) cbLogin;
  final Future<bool> Function(String) startAuth;
  final Future<bool> Function(String) cancelAuth;
  final bool Function() canStartAuth;
  const WidgetOP({
    Key? key,
    required this.config,
    required this.curOP,
    required this.cbLogin,
    required this.startAuth,
    required this.cancelAuth,
    required this.canStartAuth,
  }) : super(key: key);

  @override
  State<StatefulWidget> createState() {
    return _WidgetOPState();
  }
}

class _WidgetOPState extends State<WidgetOP> {
  Timer? _updateTimer;
  late final Worker _providerChange;
  bool _isAuthStatusQueryInFlight = false;
  int _authAttempt = 0;
  String _stateMsg = '';
  String _failedMsg = '';
  String _url = '';

  @override
  void initState() {
    super.initState();
    // A failed retry can start and finish before the next build.
    _providerChange = ever<String>(widget.curOP, (op) {
      if (mounted &&
          op.isNotEmpty &&
          op != widget.config.op &&
          _failedMsg.isNotEmpty) {
        setState(() => _failedMsg = '');
      }
    });
  }

  @override
  void dispose() {
    _providerChange.dispose();
    _updateTimer?.cancel();
    super.dispose();
  }

  _beginQueryState(int authAttempt) {
    _updateTimer?.cancel();
    unawaited(_runAuthStatusQuery(() => _updateState(authAttempt)));
    _updateTimer = Timer.periodic(Duration(seconds: 1), (timer) {
      unawaited(_runAuthStatusQuery(() => _updateState(authAttempt)));
    });
  }

  Future<void> _runAuthStatusQuery(Future<void> Function() query) async {
    if (_isAuthStatusQueryInFlight) {
      return;
    }
    _isAuthStatusQueryInFlight = true;
    try {
      await query();
    } finally {
      _isAuthStatusQueryInFlight = false;
    }
  }

  Future<void> _launchAuthUrl(String url) async {
    try {
      final launched = await launchUrl(
        Uri.parse(url),
        mode: LaunchMode.externalApplication,
      );
      if (!launched) {
        debugPrint('Failed to open OIDC authentication URL');
      }
    } catch (error, stackTrace) {
      debugPrint(
          'Failed to open OIDC authentication URL (${error.runtimeType})');
      debugPrintStack(stackTrace: stackTrace);
    }
  }

  Future<void> _copyAuthUrl(String url) async {
    try {
      await Clipboard.setData(ClipboardData(text: url));
      showToast(
        translate('Copied'),
      );
    } catch (error, stackTrace) {
      debugPrint(
          'Failed to copy OIDC authentication URL (${error.runtimeType})');
      debugPrintStack(stackTrace: stackTrace);
      showToast(translate('Failed'));
    }
  }

  void _runCurrentAuthUrlAction(
    int authAttempt,
    String authUrl,
    Future<void> Function(String) action,
  ) {
    if (!mounted ||
        authAttempt != _authAttempt ||
        widget.curOP.value != widget.config.op ||
        authUrl.isEmpty ||
        _url != authUrl) {
      return;
    }
    unawaited(action(authUrl));
  }

  void _invalidateAuthAttempt() {
    _authAttempt++;
    _url = '';
  }

  bool _isCurrentAuthAttempt(int authAttempt) {
    return mounted &&
        authAttempt == _authAttempt &&
        widget.curOP.value == widget.config.op;
  }

  Future<void> _handleAuthFailure(
    int authAttempt,
    Object error,
    String operation,
  ) async {
    debugPrint('Failed to $operation (${error.runtimeType})');
    if (!_isCurrentAuthAttempt(authAttempt)) {
      return;
    }
    _updateTimer?.cancel();
    setState(() => _failedMsg =
        error is FormatException ? 'Invalid auth response' : 'LoginFailed');
    try {
      final canceled = await widget.cancelAuth(widget.config.op);
      if (!canceled || !_isCurrentAuthAttempt(authAttempt)) {
        return;
      }
    } catch (cancelError, stackTrace) {
      debugPrint(
          'Failed to cancel account authentication (${cancelError.runtimeType})');
      debugPrintStack(stackTrace: stackTrace);
    }
    if (!_isCurrentAuthAttempt(authAttempt)) return;
    setState(() {
      _invalidateAuthAttempt();
      widget.curOP.value = '';
    });
  }

  Future<void> _updateState(int authAttempt) {
    if (!mounted ||
        authAttempt != _authAttempt ||
        widget.curOP.value != widget.config.op) {
      _updateTimer?.cancel();
      return Future<void>.value();
    }
    return bind.mainAccountAuthResult().then<void>((result) async {
      if (!mounted ||
          authAttempt != _authAttempt ||
          widget.curOP.value != widget.config.op ||
          result.isEmpty) {
        return;
      }
      final resultMap = jsonDecode(result);
      if (resultMap == null) {
        return;
      }
      final String stateMsg = resultMap['state_msg'];
      final String failedMsg = _loginErrorKey(resultMap['failed_msg']);
      final String? url = resultMap['url'];
      final bool urlLaunched = (resultMap['url_launched'] as bool?) ?? false;
      final authBody = resultMap['auth_body'];
      if (authBody != null && failedMsg.isEmpty) {
        _updateTimer?.cancel();
        if (authBody is! Map<String, dynamic>) {
          throw const FormatException('Invalid auth response');
        }
        if (authBody['type'] == HttpType.kAuthResTypeEmailCheck) {
          // The challenge is now local to the dialog. Stop polling and clear
          // the native copy before accepting any verification input.
          _url = '';
          if (!await widget.cancelAuth(widget.config.op) ||
              !_isCurrentAuthAttempt(authAttempt)) return;
        }
        await widget.cbLogin(authBody);
        if (!_isCurrentAuthAttempt(authAttempt)) return;
        _invalidateAuthAttempt();
        widget.curOP.value = '';
        return;
      }
      final stateChanged = _stateMsg != stateMsg || _failedMsg != failedMsg;
      final newUrl = _url.isEmpty && url != null && url.isNotEmpty ? url : null;
      if (!stateChanged && newUrl == null) {
        return;
      }
      setState(() {
        _stateMsg = stateMsg;
        _failedMsg = failedMsg;
        if (newUrl != null) {
          _url = newUrl;
        }
        if (failedMsg.isNotEmpty) {
          _invalidateAuthAttempt();
          widget.curOP.value = '';
          _updateTimer?.cancel();
        }
      });
      if (newUrl != null && failedMsg.isEmpty && !urlLaunched) {
        unawaited(_launchAuthUrl(newUrl));
      }
    }).catchError(
      (e) => _handleAuthFailure(
        authAttempt,
        e,
        'query account authentication',
      ),
    );
  }

  int _resetState() {
    _updateTimer?.cancel();
    setState(() {
      _invalidateAuthAttempt();
      _stateMsg = _requestingAccountAuth;
      _failedMsg = '';
    });
    return _authAttempt;
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        ButtonOP(
          op: widget.config.op,
          curOP: widget.curOP,
          icon: widget.config.icon,
          height: 42,
          canStartAuth: widget.canStartAuth,
          onTap: () async {
            if (!widget.canStartAuth()) {
              return;
            }
            final authAttempt = _resetState();
            try {
              final started = await widget.startAuth(widget.config.op);
              if (!started) {
                return;
              }
            } catch (e) {
              await _handleAuthFailure(
                authAttempt,
                e,
                'start account authentication',
              );
              return;
            }
            if (!mounted ||
                authAttempt != _authAttempt ||
                widget.curOP.value != widget.config.op) {
              return;
            }
            _beginQueryState(authAttempt);
          },
        ),
        Obx(() {
          final active = widget.curOP.value == widget.config.op;
          final authAttempt = _authAttempt;
          final authUrl = _url;
          final visible = _failedMsg.isNotEmpty || active;
          return AnimatedSize(
            duration: const Duration(milliseconds: 180),
            curve: Curves.easeOutCubic,
            child: !visible
                ? const SizedBox.shrink()
                : Column(
                    crossAxisAlignment: CrossAxisAlignment.center,
                    children: [
                      if (_stateMsg.isNotEmpty && _failedMsg.isEmpty)
                        Padding(
                          padding: const EdgeInsets.only(top: 8.0),
                          child: OidcAuthStatus(
                            message: translate(_stateMsg),
                            browserFallbackPrompt: translate(
                              "Browser didn't open? Use the url below to sign in.",
                            ),
                            authUrl: authUrl,
                            copyLabel: translate('Copy to clipboard'),
                            onCopy: authUrl.isEmpty
                                ? null
                                : () => _runCurrentAuthUrlAction(
                                      authAttempt,
                                      authUrl,
                                      _copyAuthUrl,
                                    ),
                          ),
                        ),
                      if (_failedMsg.isEmpty)
                        TextButton(
                          onPressed: !widget.canStartAuth()
                              ? null
                              : () async {
                                  try {
                                    if (await widget
                                            .cancelAuth(widget.config.op) &&
                                        _isCurrentAuthAttempt(authAttempt)) {
                                      _updateTimer?.cancel();
                                      _invalidateAuthAttempt();
                                      widget.curOP.value = '';
                                    }
                                  } catch (e) {
                                    await _handleAuthFailure(
                                        authAttempt, e, 'cancel authorization');
                                  }
                                },
                          child: Text(translate('Cancel')),
                        ),
                      if (_failedMsg.isNotEmpty)
                        Padding(
                          padding: const EdgeInsets.only(top: 8.0),
                          child: Builder(builder: (context) {
                            final errorColor =
                                Theme.of(context).colorScheme.error;
                            final bgColor = Theme.of(context)
                                .colorScheme
                                .errorContainer
                                .withOpacity(0.3);
                            return Container(
                              padding: const EdgeInsets.symmetric(
                                  horizontal: 8.0, vertical: 6.0),
                              decoration: BoxDecoration(
                                color: bgColor,
                                borderRadius: BorderRadius.circular(8.0),
                              ),
                              child: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Icon(Icons.error_outline,
                                      color: errorColor, size: 16),
                                  const SizedBox(width: 6),
                                  Flexible(
                                    child: SelectableText(
                                      translate(_failedMsg),
                                      style: DefaultTextStyle.of(context)
                                          .style
                                          .copyWith(
                                            fontSize: 13,
                                            color: errorColor,
                                          ),
                                    ),
                                  ),
                                ],
                              ),
                            );
                          }),
                        ),
                    ],
                  ),
          );
        }),
      ],
    );
  }
}

class LoginWidgetOP extends StatelessWidget {
  final List<ConfigOP> ops;
  final RxString curOP;
  final Future<void> Function(Map<String, dynamic>) cbLogin;
  final Future<bool> Function(String) startAuth;
  final Future<bool> Function(String) cancelAuth;
  final bool Function() canStartAuth;

  LoginWidgetOP({
    Key? key,
    required this.ops,
    required this.curOP,
    required this.cbLogin,
    required this.startAuth,
    required this.cancelAuth,
    required this.canStartAuth,
  }) : super(key: key);

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final op in ops) ...[
          if (op != ops.first) const SizedBox(height: 8),
          WidgetOP(
            key: ValueKey(op.op),
            config: op,
            curOP: curOP,
            cbLogin: cbLogin,
            startAuth: startAuth,
            cancelAuth: cancelAuth,
            canStartAuth: canStartAuth,
          ),
        ],
      ],
    );
  }
}

class LoginWidgetUserPass extends StatelessWidget {
  final TextEditingController username;
  final TextEditingController pass;
  final String? usernameMsg;
  final String? passMsg;
  final bool isInProgress;
  final RxString curOP;
  final Function() onLogin;
  final FocusNode? userFocusNode;
  const LoginWidgetUserPass({
    Key? key,
    this.userFocusNode,
    required this.username,
    required this.pass,
    required this.usernameMsg,
    required this.passMsg,
    required this.isInProgress,
    required this.curOP,
    required this.onLogin,
  }) : super(key: key);

  @override
  Widget build(BuildContext context) {
    return Padding(
        padding: EdgeInsets.all(0),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.center,
          children: [
            const SizedBox(height: 8.0),
            DialogTextField(
                title: translate(DialogTextField.kUsernameTitle),
                controller: username,
                focusNode: userFocusNode,
                prefixIcon: DialogTextField.kUsernameIcon,
                errorText: usernameMsg),
            PasswordWidget(
              controller: pass,
              autoFocus: false,
              reRequestFocus: true,
              errorText: passMsg,
            ),
            // NOT use Offstage to wrap LinearProgressIndicator
            if (isInProgress) const LinearProgressIndicator(),
            const SizedBox(height: 12.0),
            SizedBox(
              width: double.infinity,
              child: Obx(() => ElevatedButton(
                    style: ElevatedButton.styleFrom(
                      elevation: 0,
                      minimumSize: const Size(0, 44),
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(10),
                      ),
                    ),
                    child: Text(
                      translate('Login'),
                      style: TextStyle(fontSize: 16),
                    ),
                    onPressed: curOP.value.isEmpty && !isInProgress
                        ? () {
                            onLogin();
                          }
                        : null,
                  )),
            ),
          ],
        ));
  }
}

const kAuthReqTypeOidc = 'oidc/';

Future<bool?>? _activeLoginDialog;

// call this directly
Future<bool?> loginDialog() {
  final activeDialog = _activeLoginDialog;
  if (activeDialog != null) {
    return activeDialog;
  }
  final dialog = _openLoginDialogOnce();
  _activeLoginDialog = dialog;
  return dialog;
}

Future<bool?> _openLoginDialogOnce() async {
  try {
    return await _openLoginDialog();
  } finally {
    _activeLoginDialog = null;
  }
}

Future<bool?> _openLoginDialog() async {
  final hideAccountPasswordLogin =
      bind.mainGetBuildinOption(key: kOptionHideAccountPasswordLogin) == 'Y';
  var username =
      TextEditingController(text: UserModel.getLocalUserInfo()?['name'] ?? '');
  var password = TextEditingController();
  final userFocusNode = FocusNode();
  if (!hideAccountPasswordLogin) userFocusNode.requestFocus();

  String? usernameMsg;
  String? passwordMsg;
  var isInProgress = false;
  final oidcAuth = _OidcAuthController();
  final curOP = oidcAuth.curOP;
  final loginOptions = <Map<String, String>>[].obs;
  final loginOptionsError = Rxn<Object>();
  final loginOptionsInProgress = hideAccountPasswordLogin.obs;
  fetchLoginOptions() async {
    loginOptionsInProgress.value = true;
    try {
      loginOptions.value = await UserModel.queryOidcLoginOptions();
      loginOptionsError.value = null;
    } catch (e) {
      debugPrint("queryOidcLoginOptions failed (${e.runtimeType})");
      loginOptionsError.value = e;
    } finally {
      loginOptionsInProgress.value = false;
    }
  }

  Future.delayed(Duration.zero, fetchLoginOptions);

  LoginResponse? challenge;
  bool listening = false;
  bool closed = false;
  bool committing = false;
  var res = await gFFI.dialogManager.show<bool>((setState, close, context) {
    if (!listening) {
      listening = true;
      username.addListener(() {
        if (usernameMsg != null) setState(() => usernameMsg = null);
      });
      password.addListener(() {
        if (passwordMsg != null) setState(() => passwordMsg = null);
      });
    }

    onDialogCancel() {
      if (closed || committing) return;
      closed = true;
      close(false);
    }

    Future<void> handleLoginResponse(LoginResponse response,
        {bool tokenStoredByBridge = false}) async {
      if (closed) return;
      if (response.type == HttpType.kAuthResTypeEmailCheck) {
        // Close the first dialog and clear the bridge before showing the
        // verification field. This also releases keyboard focus on mobile.
        challenge = response;
        closed = true;
        close(null);
        return;
      }
      committing = true;
      try {
        await gFFI.userModel
            .completeLogin(response, tokenStoredByBridge: tokenStoredByBridge);
        if (!closed) {
          closed = true;
          close(true);
        }
      } finally {
        committing = false;
      }
    }

    onLogin() async {
      if (curOP.value.isNotEmpty || isInProgress) {
        return;
      }
      // validate
      if (username.text.isEmpty) {
        setState(() => usernameMsg = translate('Username missed'));
        return;
      }
      if (password.text.isEmpty) {
        setState(() => passwordMsg = translate('Password missed'));
        return;
      }
      curOP.value = _passwordLogin;
      setState(() => isInProgress = true);
      try {
        final resp = await gFFI.userModel.login(LoginRequest(
            username: username.text,
            password: password.text,
            id: await bind.mainGetMyId(),
            uuid: await bind.mainGetUuid(),
            autoLogin: true,
            type: HttpType.kAuthReqTypeAccount));
        await handleLoginResponse(resp);
      } on RequestException catch (err) {
        passwordMsg = translate(err.cause);
      } on FormatException {
        passwordMsg = translate('Invalid auth response');
      } catch (_) {
        passwordMsg = translate('network_error_tip');
      }
      if (closed) return;
      curOP.value = '';
      setState(() => isInProgress = false);
    }

    thirdAuthWidget() => Obx(() {
          final error = loginOptionsError.value;
          final inProgress = loginOptionsInProgress.value;
          if (error != null) {
            return Column(
              children: [
                const SizedBox(height: 8.0),
                // NOT use Offstage to wrap LinearProgressIndicator
                if (inProgress) const LinearProgressIndicator(),
                if (!inProgress)
                  Text(
                    translate('Login options unavailable'),
                    style: const TextStyle(fontSize: 12),
                    textAlign: TextAlign.center,
                  ),
                TextButton(
                  style: TextButton.styleFrom(
                    foregroundColor: Theme.of(context).colorScheme.primary,
                  ),
                  onPressed: inProgress ? null : fetchLoginOptions,
                  child: Text(translate('Retry')),
                ),
              ],
            );
          }
          if (hideAccountPasswordLogin && loginOptions.isEmpty) {
            return Column(children: [
              if (inProgress)
                const LinearProgressIndicator()
              else
                Text(translate('username-login-disabled-oidc-unavailable')),
            ]);
          }
          if (loginOptions.isEmpty) return const SizedBox.shrink();
          final hasSso = loginOptions.any((e) => e['name'] != 'webauth');
          return Column(
            children: [
              const SizedBox(
                height: 8.0,
              ),
              if (!hideAccountPasswordLogin || hasSso)
                Row(children: [
                  const Expanded(child: Divider()),
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    child: Text(
                      translate(hasSso ? 'Single sign-on' : 'or'),
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ),
                  const Expanded(child: Divider()),
                ]),
              const SizedBox(
                height: 8.0,
              ),
              LoginWidgetOP(
                ops: loginOptions
                    .map((e) => ConfigOP(op: e['name']!, icon: e['icon']))
                    .toList(),
                curOP: curOP,
                startAuth: oidcAuth.start,
                cancelAuth: oidcAuth.cancelCurrent,
                canStartAuth: oidcAuth.canStart,
                cbLogin: (Map<String, dynamic> authBody) async {
                  // Native and web bridges store the token on redemption.
                  final resp =
                      gFFI.userModel.getLoginResponseFromAuthBody(authBody);
                  await handleLoginResponse(resp, tokenStoredByBridge: true);
                },
              ),
            ],
          );
        });

    final title = Row(
      children: [
        Container(
          padding: const EdgeInsets.all(9),
          decoration: BoxDecoration(
            color: Theme.of(context).colorScheme.primary.withOpacity(0.10),
            borderRadius: BorderRadius.circular(12),
          ),
          child: Icon(Icons.person_outline_rounded,
              color: Theme.of(context).colorScheme.primary, size: 23),
        ),
        const SizedBox(width: 12),
        Expanded(child: Text(translate('Login'))),
        IconButton(
          icon: const Icon(Icons.close_rounded, size: 21),
          tooltip: translate('Close'),
          onPressed: onDialogCancel,
        ),
      ],
    );
    final titlePadding = EdgeInsets.fromLTRB(MyTheme.dialogPadding, 16, 12, 0);

    return CustomAlertDialog(
      title: title,
      titlePadding: titlePadding,
      contentBoxConstraints: const BoxConstraints.tightFor(width: 376),
      content: Column(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          const SizedBox(
            height: 8.0,
          ),
          if (!hideAccountPasswordLogin)
            LoginWidgetUserPass(
              username: username,
              pass: password,
              usernameMsg: usernameMsg,
              passMsg: passwordMsg,
              isInProgress: isInProgress,
              curOP: curOP,
              onLogin: onLogin,
              userFocusNode: userFocusNode,
            ),
          AnimatedSize(
            duration: const Duration(milliseconds: 180),
            curve: Curves.easeOutCubic,
            child: thirdAuthWidget(),
          ),
        ],
      ),
      onCancel: onDialogCancel,
      onSubmit: hideAccountPasswordLogin ? null : onLogin,
    );
  }).whenComplete(() async {
    closed = true;
    await oidcAuth.close();
  });

  final pending = challenge;
  if (pending != null) {
    res = await verificationCodeDialog(
      pending.user,
      pending.secret!,
      pending.tfa_type != HttpType.kAuthResTypeTfaCheck,
    );
  }
  if (res == true) await UserModel.updateOtherModels();
  return res;
}

Future<bool?> verificationCodeDialog(
    UserPayload? user, String secret, bool isEmailVerification) async {
  var isInProgress = false;
  var closed = false;
  var committing = false;
  String? errorText;
  final code = TextEditingController();

  return gFFI.dialogManager.show<bool>((setState, close, context) {
    void cancel() {
      if (closed || committing) return;
      closed = true;
      close(false);
    }

    void onVerify() async {
      if (closed || isInProgress) return;
      final entered = code.text;
      setState(() {
        errorText = null;
        isInProgress = true;
      });
      try {
        final request = LoginRequest(
          verificationCode: isEmailVerification ? entered : null,
          tfaCode: isEmailVerification ? null : entered,
          secret: secret,
          username: user?.name,
          id: await bind.mainGetMyId(),
          uuid: await bind.mainGetUuid(),
          autoLogin: true,
          type: isEmailVerification
              ? HttpType.kAuthReqTypeEmailCode
              : HttpType.kAuthReqTypeTfaCode,
        );
        if (closed) return;
        final response = await gFFI.userModel.login(request);
        if (closed) return;
        committing = true;
        await gFFI.userModel.completeLogin(response);
        if (!closed) {
          closed = true;
          close(true);
        }
        return;
      } on RequestException catch (err) {
        errorText = translate(_loginErrorKey(err.cause));
      } on FormatException {
        errorText = translate('Invalid auth response');
      } catch (_) {
        errorText = translate('network_error_tip');
      } finally {
        committing = false;
      }
      if (!closed) setState(() => isInProgress = false);
    }

    void clearError() {
      if (errorText != null) setState(() => errorText = null);
    }

    final codeField = isEmailVerification
        ? DialogEmailCodeField(
            controller: code,
            errorText: errorText,
            readyCallback: onVerify,
            onChanged: clearError,
          )
        : Dialog2FaField(
            controller: code,
            errorText: errorText,
            readyCallback: onVerify,
            onChanged: clearError,
          );
    final submit = !isInProgress && codeField.isReady ? onVerify : null;

    return CustomAlertDialog(
      title: Text(
          translate(isEmailVerification ? 'Verification code' : '2FA code')),
      contentBoxConstraints: const BoxConstraints(maxWidth: 320),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (isEmailVerification && (user?.email.isNotEmpty ?? false))
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Text(user!.email),
            ),
          codeField,
          if (isInProgress) const LinearProgressIndicator(),
        ],
      ),
      onCancel: cancel,
      onSubmit: submit,
      actions: [
        dialogButton('Cancel', onPressed: cancel, isOutline: true),
        dialogButton('Verify', onPressed: submit),
      ],
    );
  }).whenComplete(() {
    closed = true;
    // The overlay detaches its text fields on the next frame.
    WidgetsBinding.instance.addPostFrameCallback((_) => code.dispose());
  });
}

void logOutConfirmDialog() {
  gFFI.dialogManager.show((setState, close, context) {
    submit() {
      close();
      gFFI.userModel.logOut();
    }

    return CustomAlertDialog(
      content: Text(translate("logout_tip")),
      actions: [
        dialogButton(translate("Cancel"), onPressed: close, isOutline: true),
        dialogButton(translate("OK"), onPressed: submit),
      ],
      onSubmit: submit,
      onCancel: close,
    );
  });
}
