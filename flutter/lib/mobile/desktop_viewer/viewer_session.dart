import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'desktop_viewer_service.dart';
import 'viewer_keys.dart';
import 'viewer_picture.dart';

const _panel = Color(0xf71a2436);
const _blue = Color(0xffa9cbff);
const _light = Color(0xfff4f7ff);
const _edge = Color(0x26ffffff);

enum _Sheet { details, keys, text }

/// The canvas has no input until the host has explicitly accepted control.
class ViewerSession extends StatefulWidget {
  const ViewerSession({super.key, required this.service});
  final DesktopViewerService service;

  @override
  State<ViewerSession> createState() => _ViewerSessionState();
}

class _ViewerSessionState extends State<ViewerSession> {
  final _zoom = TransformationController();
  final _toolPointers = <int>{};
  _Sheet? _sheet;
  bool _collapsed = false;
  bool _paused = false;
  bool _touchpad = false;
  int _displayedRoute = 0;

  DesktopViewerService get service => widget.service;
  bool get _previewing =>
      service.previewing || _displayedRoute != service.pictureRoute;
  bool get _canControl =>
      service.controlling &&
      service.controlRequested &&
      !_previewing &&
      !service.displayRequested;
  bool get _ready =>
      service.phase == ViewerPhase.watching && service.frame != null;
  String get _mode {
    if (_previewing) {
      if (service.displayRequested) {
        return service.negotiating ? '副屏中转预览' : '副屏预览';
      }
      return service.negotiating ? '中转预览' : '仅预览';
    }
    if (service.displayRequested) return '无线副屏';
    if (!_canControl) return '仅观看';
    if (_paused) return '操作已暂停';
    return _touchpad ? '触控板' : '远程操作';
  }

  String get _path {
    if (service.negotiating) return '尝试直连';
    if (_previewing) return service.direct ? '切换至直连' : '切换至中转';
    return service.direct ? '局域网直连' : '站点中转';
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Dialogs and other routes can obscure the canvas without backgrounding
    // the app. Discard drafts and require a deliberate resume on return.
    if (ModalRoute.isCurrentOf(context) == false && service.controlRequested) {
      _paused = true;
      _collapsed = false;
      _toolPointers.clear();
      _sheet = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _canControl) service.release();
      });
    }
  }

  @override
  void didUpdateWidget(ViewerSession oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!_canControl && _sheet != _Sheet.details) _sheet = null;
  }

  @override
  void dispose() {
    _zoom.dispose();
    super.dispose();
  }

  void _close() {
    if (_canControl) service.release();
    service.stop();
  }

  void _open(_Sheet? sheet) {
    if (_canControl) service.release();
    setState(() => _sheet = sheet);
  }

  void _back() {
    if (_sheet == null) {
      _close();
    } else {
      _open(null);
    }
  }

  @override
  Widget build(BuildContext context) {
    return PopScope<void>(
      canPop: false,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) _back();
      },
      child: Scaffold(
        backgroundColor: Colors.black,
        body: SafeArea(
          child: LayoutBuilder(builder: (context, constraints) {
            final side = constraints.maxWidth > constraints.maxHeight;
            if (!_ready) return _waiting();
            return Stack(fit: StackFit.expand, children: [
              AbsorbPointer(
                absorbing: _sheet != null,
                child: ViewerPicture(
                  service: service,
                  transform: _zoom,
                  touchpad: _touchpad,
                  onRouteDisplayed: (route) =>
                      setState(() => _displayedRoute = route),
                  inputEnabled: _canControl &&
                      !_paused &&
                      _sheet == null &&
                      _toolPointers.isEmpty,
                ),
              ),
              if (_sheet == null) ...[
                if (!_collapsed || _previewing)
                  Align(
                    alignment: Alignment.topLeft,
                    child: Padding(
                      padding:
                          const EdgeInsets.only(left: 8, top: 8, right: 76),
                      child: _tools(_status()),
                    ),
                  ),
                Align(
                  alignment: side
                      ? Alignment.centerRight
                      : _collapsed
                          ? Alignment.bottomRight
                          : Alignment.bottomCenter,
                  child: Padding(
                    padding: const EdgeInsets.all(8),
                    child: _tools(_dock(side)),
                  ),
                ),
              ] else ...[
                ModalBarrier(
                  color: Colors.black45,
                  dismissible: true,
                  semanticsLabel: '关闭面板',
                  onDismiss: _back,
                ),
                Align(
                  alignment: Alignment.bottomCenter,
                  child: Padding(
                    padding: const EdgeInsets.all(8),
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 680),
                      child: switch (_sheet!) {
                        _Sheet.details => _details(),
                        _Sheet.keys => SizedBox(
                            height: math.min(176.0, constraints.maxHeight),
                            child: ViewerKeys(
                                service: service,
                                onClose: _back,
                                onSendText: () => _open(_Sheet.text)),
                          ),
                        _Sheet.text =>
                          _SendText(service: service, onClose: _back),
                      },
                    ),
                  ),
                ),
              ],
            ]);
          }),
        ),
      ),
    );
  }

  Widget _waiting() {
    final request = service.controlRequested
        ? '操作'
        : service.displayRequested
            ? '副屏共享'
            : '观看';
    final message = switch (service.phase) {
      ViewerPhase.connecting => '正在连接电脑…',
      ViewerPhase.waiting => '等待电脑同意$request…',
      ViewerPhase.watching when service.negotiating => '电脑已同意，正在尝试局域网直连…',
      _ => '正在接收首帧…',
    };
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(16),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          const Icon(Icons.desktop_windows_rounded, color: _blue, size: 44),
          const SizedBox(height: 16),
          Text(service.target?.name ?? '',
              style: const TextStyle(
                  color: _light, fontWeight: FontWeight.w600, fontSize: 18),
              maxLines: 1,
              overflow: TextOverflow.ellipsis),
          const SizedBox(height: 10),
          Semantics(
              liveRegion: true,
              child: Text(message,
                  textAlign: TextAlign.center,
                  style: const TextStyle(color: Colors.white70))),
          if (service.phase == ViewerPhase.waiting || service.negotiating)
            const Padding(
              padding: EdgeInsets.only(top: 6),
              child: Text('优先直连，连接时可能经站点预览。',
                  textAlign: TextAlign.center,
                  style: TextStyle(color: Colors.white60, fontSize: 13)),
            ),
          const SizedBox(height: 24),
          Tooltip(
            message: '取消连接',
            child: TextButton(
              style: TextButton.styleFrom(
                  foregroundColor: _light,
                  backgroundColor: _panel,
                  minimumSize: const Size(144, 48)),
              onPressed: _close,
              child: const Text('取消连接'),
            ),
          ),
        ]),
      ),
    );
  }

  // An additional finger on the toolbar must also end a pending drag.
  Widget _tools(Widget child) {
    void up(PointerEvent event) {
      if (mounted && _toolPointers.contains(event.pointer)) {
        setState(() => _toolPointers.remove(event.pointer));
      }
    }

    return Listener(
      onPointerDown: (event) {
        if (!_canControl) return;
        service.release();
        setState(() => _toolPointers.add(event.pointer));
      },
      onPointerUp: up,
      onPointerCancel: up,
      child: child,
    );
  }

  Widget _status() => Material(
        color: _panel,
        borderRadius: BorderRadius.circular(20),
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: () => _open(_Sheet.details),
          child: Container(
            constraints: const BoxConstraints(minHeight: 48),
            padding: const EdgeInsets.symmetric(horizontal: 14),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              Icon(
                  _previewing
                      ? Icons.sync_rounded
                      : service.direct
                          ? Icons.wifi_rounded
                          : Icons.cloud_queue_rounded,
                  size: 18,
                  color: _previewing
                      ? const Color(0xffffcf84)
                      : service.direct
                          ? const Color(0xff76eab1)
                          : _blue),
              const SizedBox(width: 8),
              Flexible(
                  child: Text('$_mode · $_path',
                      style: const TextStyle(color: _light, fontSize: 13),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis)),
              const SizedBox(width: 6),
              const Icon(Icons.expand_more_rounded, size: 18, color: _blue),
            ]),
          ),
        ),
      );

  Widget _dock(bool side) {
    final axis = side ? Axis.vertical : Axis.horizontal;
    return Material(
      color: _panel,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(20),
        side: const BorderSide(color: _edge),
      ),
      child: SingleChildScrollView(
        scrollDirection: axis,
        child: Flex(
          direction: axis,
          mainAxisSize: MainAxisSize.min,
          children: [
            IconButton(
              tooltip: _collapsed ? '展开工具栏' : '收起工具栏',
              color: _blue,
              icon: Icon(_collapsed
                  ? Icons.more_horiz_rounded
                  : side
                      ? Icons.chevron_right_rounded
                      : Icons.expand_more_rounded),
              onPressed: () => setState(() => _collapsed = !_collapsed),
            ),
            if (!_collapsed) ...[
              if (_canControl) ...[
                IconButton(
                  tooltip: _paused ? '恢复操作' : '暂停操作',
                  color: _paused ? const Color(0xffffcf84) : _blue,
                  icon: Icon(
                      _paused ? Icons.play_arrow_rounded : Icons.pause_rounded),
                  onPressed: () => setState(() => _paused = !_paused),
                ),
                IconButton(
                  tooltip: '操作方式',
                  color: _touchpad ? const Color(0xff76eab1) : _blue,
                  disabledColor: Colors.white30,
                  icon: Icon(_touchpad
                      ? Icons.mouse_outlined
                      : Icons.touch_app_outlined),
                  onPressed: _paused ? null : () => _open(_Sheet.details),
                ),
                IconButton(
                  tooltip: '键盘与快捷键',
                  color: _blue,
                  disabledColor: Colors.white30,
                  icon: const Icon(Icons.keyboard_alt_outlined),
                  onPressed: _paused ? null : () => _open(_Sheet.keys),
                ),
              ],
              IconButton(
                tooltip: '还原画面',
                color: _blue,
                icon: const Icon(Icons.fit_screen_rounded),
                onPressed: () => _zoom.value = Matrix4.identity(),
              ),
              Padding(
                padding: const EdgeInsets.all(4),
                child: ColoredBox(
                  color: _edge,
                  child: SizedBox(width: side ? 22 : 1, height: side ? 1 : 22),
                ),
              ),
              IconButton(
                tooltip: service.displayRequested
                    ? '结束副屏'
                    : service.controlRequested
                        ? '结束操作'
                        : '结束观看',
                color: const Color(0xffffaaaa),
                icon: const Icon(Icons.close_rounded),
                onPressed: _close,
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _inputMode(bool touchpad) {
    final selected = _touchpad == touchpad;
    return Expanded(
      child: Semantics(
        selected: selected,
        child: TextButton(
          onPressed: () => setState(() => _touchpad = touchpad),
          style: TextButton.styleFrom(
            foregroundColor: selected ? Colors.white : _blue,
            backgroundColor:
                selected ? const Color(0xff286be0) : Colors.transparent,
            minimumSize: const Size(48, 48),
            padding: const EdgeInsets.symmetric(horizontal: 6),
            shape:
                RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
          ),
          child: Row(mainAxisAlignment: MainAxisAlignment.center, children: [
            Icon(touchpad ? Icons.mouse_outlined : Icons.touch_app_outlined,
                size: 18),
            const SizedBox(width: 6),
            Flexible(child: Text(touchpad ? '触控板' : '屏幕触控')),
          ]),
        ),
      ),
    );
  }

  String get _hint {
    if (_previewing && service.controlRequested) {
      return service.negotiating
          ? '当前通过站点预览，连接就绪并收到新画面后即可操作电脑。'
          : '连接切换期间仅可预览，收到新画面后才能操作电脑。';
    }
    if (!_canControl || _paused) {
      return '双指捏合缩放，放大后拖动画面。当前不会向电脑发送键鼠输入。';
    }
    final gestures =
        _touchpad ? '单指滑动移动指针，轻点单击。长按至指针变色后，松开右击，滑动拖拽。' : '轻点单击，单指拖动，长按右击。';
    return '$gestures原始比例下双指上下滑动可滚动页面，捏合缩放，放大后双指平移。';
  }

  Widget _details() => Material(
        color: _panel,
        borderRadius: BorderRadius.circular(20),
        child: SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(16, 8, 16, 20),
          child:
              Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Row(children: [
              Expanded(
                  child: Text(service.target?.name ?? '当前连接',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                          color: _light,
                          fontSize: 18,
                          fontWeight: FontWeight.w600))),
              IconButton(
                  tooltip: '关闭详情',
                  onPressed: _back,
                  icon: const Icon(Icons.close_rounded, color: _light)),
            ]),
            Text('$_mode · $_path', style: const TextStyle(color: _blue)),
            if (service.routeReason case final reason?)
              Text(reason,
                  style: const TextStyle(color: Colors.white70, height: 1.6)),
            const Divider(height: 28, color: _edge),
            if (_canControl && !_paused) ...[
              Container(
                padding: const EdgeInsets.all(3),
                decoration: BoxDecoration(
                  color: Colors.white10,
                  borderRadius: BorderRadius.circular(15),
                ),
                child: Row(children: [_inputMode(false), _inputMode(true)]),
              ),
              const SizedBox(height: 12),
            ],
            Text(_hint, style: const TextStyle(color: _light, height: 1.6)),
          ]),
        ),
      );
}

class _SendText extends StatefulWidget {
  const _SendText({required this.service, required this.onClose});
  final DesktopViewerService service;
  final VoidCallback onClose;

  @override
  State<_SendText> createState() => _SendTextState();
}

class _SendTextState extends State<_SendText> {
  final _input = TextEditingController();
  String? _error;

  @override
  void dispose() {
    _input.dispose();
    super.dispose();
  }

  void _send() {
    final composing = _input.value.composing;
    if (composing.isValid && !composing.isCollapsed) {
      setState(() => _error = '请先在输入法中确认候选词');
      return;
    }
    final text = _input.text;
    if (text.isEmpty || text.length > 256 || utf8.encode(text).length > 256) {
      setState(() => _error = '请输入 1 至 256 字节的文本');
    } else if (!widget.service.controlling || !widget.service.text(text)) {
      setState(() => _error = '未能发送，请检查连接、输入内容或稍后重试');
    } else {
      _input.clear();
      widget.onClose();
    }
  }

  @override
  Widget build(BuildContext context) => Material(
        color: _panel,
        borderRadius: BorderRadius.circular(20),
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(12),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            TextField(
              controller: _input,
              autofocus: true,
              enableSuggestions: false,
              autocorrect: false,
              enableIMEPersonalizedLearning: false,
              onChanged: (_) {
                if (_error != null) setState(() => _error = null);
              },
              style: const TextStyle(color: _light),
              decoration: InputDecoration(
                hintText: '发送到电脑当前输入框',
                hintStyle: const TextStyle(color: Colors.white60),
                errorText: _error,
                errorMaxLines: 3,
                filled: true,
                fillColor: Colors.white10,
                border:
                    OutlineInputBorder(borderRadius: BorderRadius.circular(12)),
              ),
            ),
            const SizedBox(height: 8),
            Row(children: [
              const Expanded(
                  child: Text('最多 256 字节',
                      style: TextStyle(color: Colors.white70, fontSize: 12))),
              TextButton(
                  onPressed: widget.onClose,
                  style: TextButton.styleFrom(
                      foregroundColor: _blue, minimumSize: const Size(64, 48)),
                  child: const Text('取消')),
              ElevatedButton(
                  onPressed: _send,
                  style: ElevatedButton.styleFrom(
                      backgroundColor: const Color(0xff3378f6),
                      foregroundColor: Colors.white,
                      minimumSize: const Size(64, 48)),
                  child: const Text('发送')),
            ]),
          ]),
        ),
      );
}
