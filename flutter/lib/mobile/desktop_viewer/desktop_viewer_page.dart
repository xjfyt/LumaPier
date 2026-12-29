import 'dart:io' show Platform;

import 'package:flutter/material.dart';

import '../widgets/mobile_palette.dart';
import 'android_host/android_host_page.dart';
import 'desktop_viewer_service.dart';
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
          final directory = _service.phase == ViewerPhase.directory;
          if (!verify &&
              !directory &&
              _service.phase != ViewerPhase.signedOut) {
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
                title: Text(
                    verify
                        ? '两步验证'
                        : directory
                            ? '我的电脑'
                            : '连接电脑',
                    style: TextStyle(color: colors.ink, fontSize: 18)),
                actions: directory
                    ? [
                        IconButton(
                          tooltip: '刷新设备',
                          onPressed: _service.busy ? null : _service.refresh,
                          icon: const Icon(Icons.refresh_rounded),
                        ),
                        IconButton(
                          tooltip: '退出登录',
                          onPressed: _service.signOut,
                          icon: const Icon(Icons.logout_rounded),
                        ),
                      ]
                    : null,
              ),
              body: SafeArea(
                child: Align(
                  alignment: Alignment.topCenter,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 560),
                    child:
                        directory ? _directory(colors) : _login(colors, verify),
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

  Widget _directory(MobilePalette colors) {
    final online = _service.devices.where((d) => d.online).toList();
    final offline = _service.devices.where((d) => !d.online).toList();
    return RefreshIndicator(
      onRefresh: _service.refresh,
      child: CustomScrollView(
        physics: const AlwaysScrollableScrollPhysics(),
        slivers: [
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
            sliver: SliverList.list(children: [
              Text(_service.account,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                      color: colors.ink,
                      fontWeight: FontWeight.w600,
                      fontSize: 18)),
              const SizedBox(height: 4),
              Text(_service.site,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: colors.muted)),
              const SizedBox(height: 14),
              if (Platform.isAndroid && widget.allowHost)
                Material(
                  color: colors.surface,
                  borderRadius: BorderRadius.circular(16),
                  clipBehavior: Clip.antiAlias,
                  child: ListTile(
                    enabled: !_service.busy && !_service.hosting,
                    leading: Icon(Icons.phone_android_rounded,
                        color: colors.primary),
                    minLeadingWidth: 24,
                    horizontalTitleGap: 12,
                    title: const Text('允许电脑连接'),
                    subtitle: const Text('同账号电脑可请求观看或操作此手机，每次都需你确认。'),
                    trailing: const Icon(Icons.chevron_right_rounded),
                    onTap: () => Navigator.of(context).push(
                      MaterialPageRoute<void>(
                        builder: (_) => AndroidHostPage(service: _service),
                      ),
                    ),
                  ),
                ),
              if (_service.busy) const LinearProgressIndicator(),
              if (_service.error != null)
                Row(children: [
                  Expanded(child: _error()),
                  TextButton(
                    onPressed: _service.busy ? null : _service.refresh,
                    child: const Text('刷新'),
                  ),
                ])
              else if (!_service.busy && _service.devices.isEmpty) ...[
                const SizedBox(height: 36),
                Icon(Icons.desktop_windows_rounded,
                    size: 46, color: colors.muted),
                const SizedBox(height: 12),
                Text('还没有 Windows 电脑',
                    textAlign: TextAlign.center,
                    style: TextStyle(
                        fontWeight: FontWeight.w600, color: colors.ink)),
                const SizedBox(height: 6),
                Text('请先在电脑上登录相同的站点和账号。',
                    textAlign: TextAlign.center,
                    style: TextStyle(color: colors.muted)),
                TextButton(
                    onPressed: _service.refresh, child: const Text('重新加载')),
              ],
              if (online.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 12),
                  child: Text('操作和副屏需新版电脑端确认。副屏模式不发送键鼠输入。',
                      style: TextStyle(color: colors.muted, fontSize: 13)),
                ),
            ]),
          ),
          for (final group in [online, offline])
            if (group.isNotEmpty) ...[
              SliverToBoxAdapter(
                child: Padding(
                  padding:
                      const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
                  child: Text(
                      '${group.first.online ? '在线' : '离线'}  ${group.length}',
                      style: TextStyle(color: colors.muted)),
                ),
              ),
              SliverList.builder(
                itemCount: group.length,
                itemBuilder: (_, index) => _computer(colors, group[index]),
              ),
            ],
        ],
      ),
    );
  }

  Widget _computer(MobilePalette colors, ViewerDevice device) {
    final available = device.online && !_service.busy && !_service.hosting;
    Widget action(String label, IconData icon, VoidCallback onTap,
        {bool primary = false}) {
      return Expanded(
        child: TextButton(
          onPressed: available ? onTap : null,
          style: TextButton.styleFrom(
            foregroundColor: primary ? Colors.white : colors.ink,
            backgroundColor:
                primary && available ? colors.primary : colors.subtle,
            padding: const EdgeInsets.symmetric(horizontal: 4),
            minimumSize: const Size(48, 48),
            shape:
                RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
          ),
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(icon, size: 18),
              const SizedBox(width: 5),
              Text(label),
            ]),
          ),
        ),
      );
    }

    return Card(
      color: colors.surface,
      elevation: 0,
      margin: const EdgeInsets.fromLTRB(16, 0, 16, 10),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(18)),
      clipBehavior: Clip.antiAlias,
      child: Column(children: [
        ListTile(
          enabled: available,
          onTap: () => _service.watch(device),
          minLeadingWidth: 24,
          horizontalTitleGap: 12,
          leading: Container(
            width: 44,
            height: 44,
            decoration: BoxDecoration(
              color: device.online
                  ? colors.primary.withOpacity(.1)
                  : colors.subtle,
              borderRadius: BorderRadius.circular(13),
            ),
            child: Icon(Icons.desktop_windows_rounded,
                color: device.online ? colors.primary : colors.muted),
          ),
          title: Text(device.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontWeight: FontWeight.w600)),
          subtitle: FittedBox(
            fit: BoxFit.scaleDown,
            alignment: AlignmentDirectional.centerStart,
            child: Text('ID  ${device.id}'),
          ),
          trailing: Icon(Icons.circle,
              size: 10, color: device.online ? colors.online : colors.muted),
        ),
        if (device.online)
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
            child: Row(children: [
              action('观看', Icons.visibility_outlined,
                  () => _service.watch(device)),
              const SizedBox(width: 6),
              action(
                  '操作', Icons.touch_app_rounded, () => _service.control(device),
                  primary: true),
              const SizedBox(width: 6),
              action('副屏', Icons.tablet_android_rounded,
                  () => _service.display(device)),
            ]),
          ),
      ]),
    );
  }
}
