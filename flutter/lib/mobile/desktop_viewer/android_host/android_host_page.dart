import 'package:flutter/material.dart';

import '../../widgets/mobile_palette.dart';
import '../desktop_viewer_service.dart';
import '../viewer_computer.dart';
import 'android_host_session.dart';

class AndroidHostPage extends StatefulWidget {
  const AndroidHostPage({super.key, required this.service});
  final DesktopViewerService service;

  @override
  State<AndroidHostPage> createState() => _AndroidHostPageState();
}

class _AndroidHostPageState extends State<AndroidHostPage>
    with WidgetsBindingObserver {
  late final _session = AndroidHostSession(widget.service);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted &&
          ModalRoute.of(context)?.isCurrent == true &&
          WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
        _session.start();
      }
    });
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.detached) {
      _session.stop();
    } else if (state != AppLifecycleState.resumed) {
      _session.background();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _session.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    return PopScope<void>(
      onPopInvokedWithResult: (popped, _) {
        if (popped) _session.stop();
      },
      child: Scaffold(
        backgroundColor: colors.background,
        appBar: AppBar(
          backgroundColor: colors.background,
          foregroundColor: colors.ink,
          elevation: 0,
          title: const Text('允许电脑连接', style: TextStyle(fontSize: 18)),
        ),
        body: SafeArea(
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 560),
              child: ListenableBuilder(
                listenable: _session,
                builder: (_, __) => _content(colors),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _content(MobilePalette colors) {
    final phase = _session.phase;
    final control = _session.control;
    final offered = phase == AndroidHostPhase.offered;
    final confirming = phase == AndroidHostPhase.confirming;
    final authorizing = phase == AndroidHostPhase.authorizing;
    final sharing = phase == AndroidHostPhase.sharing;
    final waiting = phase == AndroidHostPhase.waiting;
    final stopped =
        phase == AndroidHostPhase.stopped || phase == AndroidHostPhase.idle;
    final needsSettings =
        !_session.controlEnabled && (waiting || offered && control);
    final peer = _session.peerName;
    final id = waiting ? _session.localId : _session.peerId;
    final route = _session.negotiating
        ? '正在尝试局域网直连'
        : _session.direct
            ? '局域网直连'
            : _session.message ?? '站点中转';
    final title = switch (phase) {
      AndroidHostPhase.idle => '等待开启',
      AndroidHostPhase.connecting => '正在连接站点…',
      AndroidHostPhase.waiting => '等待电脑连接',
      AndroidHostPhase.offered => control ? '请求控制手机' : '请求观看手机屏幕',
      AndroidHostPhase.confirming => '正在确认邀请…',
      AndroidHostPhase.authorizing => '请确认系统授权',
      AndroidHostPhase.accepting => '正在连接电脑…',
      AndroidHostPhase.sharing => control ? '共享中 · 允许控制' : '共享中 · 仅观看',
      AndroidHostPhase.stopped => '已停止连接',
    };
    final detail = switch (phase) {
      AndroidHostPhase.waiting =>
        '在 Windows 电脑上登录同一账号，打开「开始协助」并输入本机 ID。请保持此页面在前台，每次连接都需要你确认。',
      AndroidHostPhase.offered when control =>
        '对方能查看全屏、点击、滑动和切换应用。请核对电脑 ID，只接受你发起的请求。',
      AndroidHostPhase.offered => '对方只能观看共享内容，无法操作手机。请核对电脑 ID，只接受你发起的请求。',
      AndroidHostPhase.authorizing =>
        '请允许显示共享通知。${control ? '控制手机需要共享整个屏幕。' : '请确认屏幕共享范围。'}',
      AndroidHostPhase.sharing => '$route。切换应用后共享会继续。可随时通过通知栏停止共享，返回上一页也会结束连接。',
      _ => _session.message,
    };
    final muted = TextStyle(color: colors.muted, height: 1.5);
    final shape =
        RoundedRectangleBorder(borderRadius: BorderRadius.circular(14));
    final primary = FilledButton.styleFrom(
      foregroundColor: Colors.white,
      backgroundColor: sharing ? Colors.red.shade700 : colors.primary,
      minimumSize: const Size(0, 50),
      shape: shape,
    );
    return ListView(
      key: ValueKey(phase),
      padding: const EdgeInsets.fromLTRB(20, 20, 20, 28),
      children: [
        Container(
          decoration: BoxDecoration(
              color: colors.surface, borderRadius: shape.borderRadius),
          padding: const EdgeInsets.all(20),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(children: [
                Icon(
                    sharing
                        ? Icons.screen_share_outlined
                        : Icons.devices_rounded,
                    size: 32,
                    color: colors.primary),
                if (offered || confirming || authorizing) ...[
                  const SizedBox(width: 12),
                  Expanded(
                    child: Align(
                      alignment: Alignment.centerRight,
                      child: Container(
                        decoration: BoxDecoration(
                            color: colors.subtle,
                            borderRadius: BorderRadius.circular(12)),
                        padding: const EdgeInsets.symmetric(
                            horizontal: 10, vertical: 5),
                        child: Text(
                            '${authorizing ? '授权' : '邀请'}剩余 ${_session.remainingSeconds} 秒',
                            style: TextStyle(
                                color: colors.muted,
                                fontSize: 13,
                                fontFeatures: const [
                                  FontFeature.tabularFigures()
                                ])),
                      ),
                    ),
                  ),
                ],
              ]),
              const SizedBox(height: 14),
              Semantics(
                liveRegion: true,
                header: true,
                child: Text(title,
                    style: TextStyle(
                        color: colors.ink,
                        fontSize: 20,
                        fontWeight: FontWeight.w600)),
              ),
              if (id != null) ...[
                const SizedBox(height: 18),
                if (waiting)
                  Row(children: [
                    Expanded(child: Text('本机 ID', style: muted)),
                    CopyViewerId(id: id),
                  ])
                else
                  Text('同账号电脑', style: muted),
                if (peer != null)
                  Text(peer,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                          color: colors.ink,
                          fontSize: 17,
                          fontWeight: FontWeight.w600)),
                FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(
                    viewerDeviceNumber(id),
                    textDirection: TextDirection.ltr,
                    style: TextStyle(
                        color: colors.ink,
                        fontSize: waiting ? 30 : 22,
                        fontWeight: FontWeight.w600,
                        letterSpacing: 1),
                  ),
                ),
              ],
              if (detail != null) ...[
                const SizedBox(height: 14),
                Text(detail, style: muted),
              ],
            ],
          ),
        ),
        const SizedBox(height: 18),
        if (needsSettings) ...[
          Text(
            '控制手机需 Android 7 或更高版本，并启用「LumaPier Input」。'
            '打开设置会结束本次${offered ? '请求' : '等待'}。返回后请重新开启连接，再从电脑发起请求。',
            style: muted,
          ),
          TextButton(
            style: TextButton.styleFrom(foregroundColor: colors.primary),
            onPressed: _session.openControlSettings,
            child: Text(offered ? '拒绝并打开无障碍设置' : '打开无障碍设置'),
          ),
        ],
        if (stopped && _session.localId != null)
          FilledButton(
            style: primary,
            onPressed: _session.start,
            child: const Text('开启连接'),
          ),
        if (offered && !needsSettings) ...[
          FilledButton(
            style: primary,
            onPressed: _session.accept,
            child: Text(control ? '允许本次观看和控制' : '允许本次观看'),
          ),
          const SizedBox(height: 10),
        ],
        if (sharing)
          FilledButton(
            style: primary,
            onPressed: _session.stop,
            child: const Text('停止共享'),
          )
        else if (!stopped)
          OutlinedButton(
            style: OutlinedButton.styleFrom(
                foregroundColor: colors.ink,
                minimumSize: const Size(0, 50),
                side: BorderSide(color: colors.muted),
                shape: shape),
            onPressed: _session.stop,
            child: Text(offered
                ? '拒绝'
                : waiting
                    ? '停止等待'
                    : '取消连接'),
          ),
      ],
    );
  }
}
