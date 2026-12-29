import 'package:flutter/material.dart';

import '../widgets/mobile_palette.dart';
import 'desktop_viewer_service.dart';
import 'viewer_directory.dart';
import 'viewer_session.dart';

/// Desktop registration is separate from the legacy mobile account.
class DesktopViewerPage extends StatefulWidget {
  const DesktopViewerPage(
      {super.key,
      this.initialSite = '',
      this.allowHost = false,
      this.setAwake,
      this.createService});

  final String initialSite;
  final bool allowHost;
  final void Function(UniqueKey, bool)? setAwake;
  final DesktopViewerService Function()? createService;

  @override
  State<DesktopViewerPage> createState() => _DesktopViewerPageState();
}

class _DesktopViewerPageState extends State<DesktopViewerPage>
    with WidgetsBindingObserver {
  late final _service = widget.createService?.call() ?? DesktopViewerService();
  late final _site = TextEditingController(text: widget.initialSite);
  final _account = TextEditingController();
  final _password = TextEditingController();
  final _code = TextEditingController();
  final _awakeKey = UniqueKey();
  bool _awake = false;

  void _syncAwake() {
    _setAwake(_service.phase == ViewerPhase.watching && _service.frame != null);
  }

  void _setAwake(bool active) {
    if (_awake == active) return;
    _awake = active;
    widget.setAwake?.call(_awakeKey, active);
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _service.addListener(_syncAwake);
    _syncAwake();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) {
      if (_service.controlling) _service.release();
      _service.background();
      _password.clear();
      _code.clear();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _service.removeListener(_syncAwake);
    _setAwake(false);
    _service.dispose();
    _site.dispose();
    _account.dispose();
    _password.dispose();
    _code.dispose();
    super.dispose();
  }

  void _submit() {
    if (_service.busy) return;
    FocusScope.of(context).unfocus();
    if (_service.phase == ViewerPhase.verification) {
      _service.verify(_code.text.trim());
      _code.clear();
    } else {
      _service.signIn(_site.text.trim(), _account.text.trim(), _password.text);
      _password.clear();
    }
  }

  void _cancelVerification() {
    _code.clear();
    _service.cancelVerification();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: _service,
        builder: (context, _) {
          final colors = MobilePalette.of(context);
          final verify = _service.phase == ViewerPhase.verification;
          if (_service.phase == ViewerPhase.directory) {
            return ViewerDirectory(
                service: _service, allowHost: widget.allowHost);
          }
          if (!verify && _service.phase != ViewerPhase.signedOut) {
            return ViewerSession(
              key: ValueKey(_service.generation),
              service: _service,
            );
          }
          return PopScope<void>(
            canPop: !verify,
            onPopInvokedWithResult: (popped, _) {
              if (popped) return;
              if (verify) _cancelVerification();
            },
            child: Scaffold(
              backgroundColor: colors.background,
              appBar: AppBar(
                backgroundColor: colors.background,
                foregroundColor: colors.ink,
                elevation: 0,
                leading:
                    verify ? BackButton(onPressed: _cancelVerification) : null,
                title: Text(verify ? '两步验证' : '连接电脑',
                    style: TextStyle(color: colors.ink, fontSize: 18)),
              ),
              body: SafeArea(
                child: Align(
                  alignment: Alignment.topCenter,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 560),
                    child: _login(colors, verify),
                  ),
                ),
              ),
            ),
          );
        },
      );

  Widget _error() => Semantics(
        liveRegion: true,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 12),
          child: Text(_service.error!,
              style: TextStyle(color: Theme.of(context).colorScheme.error)),
        ),
      );

  Widget _login(MobilePalette colors, bool verify) {
    InputDecoration field(String label, IconData icon, {String? hint}) =>
        InputDecoration(
          labelText: label,
          hintText: hint,
          prefixIcon: Icon(icon, color: colors.muted),
          filled: true,
          fillColor: colors.surface,
          border: OutlineInputBorder(
              borderRadius: BorderRadius.circular(14),
              borderSide: BorderSide.none),
          focusedBorder: OutlineInputBorder(
              borderRadius: BorderRadius.circular(14),
              borderSide: BorderSide(color: colors.primary)),
        );
    final enabled = !_service.busy;
    return ListView(
      key: ValueKey(verify),
      padding: const EdgeInsets.fromLTRB(20, 24, 20, 24),
      keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
      children: [
        Text(
          verify
              ? (_service.totp ? '请输入验证器中的动态码' : '请输入邮箱收到的验证码')
              : '使用电脑上的站点和账号登录，即可观看、操作 Windows 电脑或把本机用作副屏。离开此页后需重新登录。',
          style: TextStyle(color: colors.muted, height: 1.5),
        ),
        const SizedBox(height: 22),
        if (verify)
          TextField(
            controller: _code,
            enabled: enabled,
            autofocus: true,
            keyboardType: TextInputType.number,
            autofillHints: const [AutofillHints.oneTimeCode],
            decoration: field('验证码', Icons.verified_user_outlined),
            onSubmitted: (_) => _submit(),
          )
        else ...[
          TextField(
            controller: _site,
            enabled: enabled,
            autocorrect: false,
            keyboardType: TextInputType.url,
            textInputAction: TextInputAction.next,
            decoration: field('HTTPS 站点', Icons.public_rounded,
                hint: 'https://example.com'),
          ),
          const SizedBox(height: 14),
          TextField(
            controller: _account,
            enabled: enabled,
            autocorrect: false,
            textInputAction: TextInputAction.next,
            decoration: field('账号', Icons.person_outline_rounded),
          ),
          const SizedBox(height: 14),
          TextField(
            controller: _password,
            enabled: enabled,
            obscureText: true,
            autocorrect: false,
            enableSuggestions: false,
            decoration: field('密码', Icons.lock_outline_rounded),
            onSubmitted: (_) => _submit(),
          ),
        ],
        if (_service.error != null) _error(),
        const SizedBox(height: 16),
        ElevatedButton(
          style: ElevatedButton.styleFrom(
            backgroundColor: colors.primary,
            foregroundColor: Colors.white,
            shape:
                RoundedRectangleBorder(borderRadius: BorderRadius.circular(14)),
            minimumSize: const Size(0, 50),
            elevation: 0,
          ),
          onPressed: enabled ? _submit : null,
          child: Text(enabled ? (verify ? '验证' : '登录') : '正在验证…'),
        ),
      ],
    );
  }
}
