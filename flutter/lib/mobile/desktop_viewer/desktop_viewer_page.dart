import 'package:flutter/material.dart';

import '../widgets/mobile_palette.dart';
import 'desktop_viewer_service.dart';
import 'viewer_picture.dart';

/// A separate account and a view-only session, scoped to this route.
class DesktopViewerPage extends StatefulWidget {
  const DesktopViewerPage(
      {super.key, this.initialSite = '', this.createService});

  final String initialSite;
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

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) {
      _service.background();
      _password.clear();
      _code.clear();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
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
          final session =
              !verify && !directory && _service.phase != ViewerPhase.signedOut;
          return PopScope<void>(
            canPop: !session && !verify,
            onPopInvokedWithResult: (popped, _) {
              if (popped) return;
              if (session) _service.stop();
              if (verify) _cancelVerification();
            },
            child: session
                ? _WatchScreen(service: _service)
                : Scaffold(
                    backgroundColor: colors.background,
                    appBar: AppBar(
                      backgroundColor: colors.background,
                      foregroundColor: colors.ink,
                      elevation: 0,
                      leading: verify
                          ? BackButton(onPressed: _cancelVerification)
                          : null,
                      title: Text(
                          verify
                              ? '两步验证'
                              : directory
                                  ? '我的电脑'
                                  : '观看电脑',
                          style: TextStyle(color: colors.ink, fontSize: 18)),
                      actions: directory
                          ? [
                              IconButton(
                                tooltip: '刷新设备',
                                onPressed:
                                    _service.busy ? null : _service.refresh,
                                icon: const Icon(Icons.refresh_rounded),
                              ),
                              IconButton(
                                tooltip: '退出观看账号',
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
                          child: directory
                              ? _directory(colors)
                              : _login(colors, verify),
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
              : '请使用与 Windows 电脑相同的站点和账号登录。手机仅能观看，离开此页后需重新登录。',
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
                      color: colors.ink, fontWeight: FontWeight.w600)),
              Text(_service.site,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: colors.muted)),
              const SizedBox(height: 14),
              if (_service.busy) const LinearProgressIndicator(),
              if (_service.error != null) _error(),
              if (!_service.busy &&
                  _service.error == null &&
                  _service.devices.isEmpty)
                const Text('暂无 Windows 电脑。请先在电脑上登录相同的站点和账号，再下拉刷新。'),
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
                itemBuilder: (_, index) {
                  final device = group[index];
                  return Card(
                    color: colors.surface,
                    elevation: 0,
                    margin: const EdgeInsets.fromLTRB(16, 0, 16, 8),
                    shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(16)),
                    clipBehavior: Clip.antiAlias,
                    child: ListTile(
                      enabled: device.online && !_service.busy,
                      onTap: () => _service.watch(device),
                      minLeadingWidth: 24,
                      horizontalTitleGap: 12,
                      leading: Icon(Icons.desktop_windows_outlined,
                          color: device.online ? colors.primary : colors.muted),
                      title: Text(device.name,
                          maxLines: 1, overflow: TextOverflow.ellipsis),
                      subtitle: FittedBox(
                        fit: BoxFit.scaleDown,
                        alignment: AlignmentDirectional.centerStart,
                        child: Text('ID  ${device.id}'),
                      ),
                      trailing: device.online
                          ? Text('观看', style: TextStyle(color: colors.primary))
                          : null,
                    ),
                  );
                },
              ),
            ],
        ],
      ),
    );
  }
}

class _WatchScreen extends StatefulWidget {
  const _WatchScreen({required this.service});
  final DesktopViewerService service;

  @override
  State<_WatchScreen> createState() => _WatchScreenState();
}

class _WatchScreenState extends State<_WatchScreen> {
  final _zoom = TransformationController();

  @override
  void dispose() {
    _zoom.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final service = widget.service;
    final landscape =
        MediaQuery.orientationOf(context) == Orientation.landscape;
    final ready =
        service.phase == ViewerPhase.watching && service.frame != null;
    final message = switch (service.phase) {
      ViewerPhase.connecting => '正在连接电脑…',
      ViewerPhase.waiting => '等待电脑同意观看…',
      _ => '正在接收首帧…',
    };
    final axis = landscape ? Axis.vertical : Axis.horizontal;
    return Scaffold(
      backgroundColor: Colors.black,
      body: SafeArea(
        child: Flex(
          direction: landscape ? Axis.horizontal : Axis.vertical,
          children: [
            Expanded(
              child: ready
                  ? InteractiveViewer(
                      transformationController: _zoom,
                      maxScale: 6,
                      child: SizedBox.expand(
                        child: ViewerPicture(
                          key: ValueKey(service.target?.id),
                          service: service,
                        ),
                      ),
                    )
                  : Center(
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(service.target?.name ?? '',
                              style: const TextStyle(
                                  color: Colors.white, fontSize: 18),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis),
                          const SizedBox(height: 8),
                          Text(message,
                              style: const TextStyle(color: Colors.white70)),
                        ],
                      ),
                    ),
            ),
            Container(
              margin: const EdgeInsets.all(8),
              decoration: BoxDecoration(
                color: const Color(0xf21a2436),
                border: Border.all(color: const Color(0x26ffffff)),
                borderRadius: BorderRadius.circular(20),
              ),
              child: Flex(
                direction: axis,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Tooltip(
                    message: '仅观看',
                    child: Padding(
                      padding: const EdgeInsets.all(12),
                      child: landscape
                          ? const Icon(Icons.visibility_outlined,
                              color: Color(0xffa9cbff))
                          : const Text('仅观看',
                              style: TextStyle(color: Color(0xfff4f7ff))),
                    ),
                  ),
                  if (ready)
                    IconButton(
                      tooltip: '还原画面',
                      color: const Color(0xffa9cbff),
                      icon: const Icon(Icons.fit_screen_rounded),
                      onPressed: () => _zoom.value = Matrix4.identity(),
                    ),
                  IconButton(
                    tooltip: ready ? '结束观看' : '取消连接',
                    color: const Color(0xffffaaaa),
                    icon: const Icon(Icons.close_rounded),
                    onPressed: service.stop,
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
