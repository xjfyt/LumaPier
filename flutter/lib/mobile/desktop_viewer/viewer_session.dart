import 'dart:convert';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';

import 'desktop_viewer_service.dart';
import 'viewer_keys.dart';
import 'viewer_picture.dart';

const _panel = Color(0xf71a2436);
const _blue = Color(0xffa9cbff);
const _light = Color(0xfff4f7ff);
const _edge = Color(0x26ffffff);

enum _Sheet { details, keys, text, end }

/// The canvas has no input until the host has explicitly accepted control.
class ViewerSession extends StatefulWidget {
  const ViewerSession({super.key, required this.service});
  final DesktopViewerService service;

  @override
  State<ViewerSession> createState() => _ViewerSessionState();
}

class _ViewerSessionState extends State<ViewerSession> {
  final _zoom = TransformationController();
  final _picturePointers = <int>{};
  final _toolPointers = <int>{};
  _Sheet? _sheet;
  Alignment _anchor = Alignment.centerRight;
  bool _collapsed = false;
  bool _paused = false;
  bool _touchpad = false;
  int _displayedRoute = 0;

  DesktopViewerService get service => widget.service;
  bool get _left => _anchor.x < 0;
  bool get _blocked => _sheet != null || _toolPointers.isNotEmpty;
  bool get _previewing =>
      service.previewing || _displayedRoute != service.pictureRoute;
  bool get _canControl =>
      service.controlling &&
      service.controlRequested &&
      !_previewing &&
      !service.displayRequested;
  bool get _ready =>
      service.phase == ViewerPhase.watching && service.frame != null;
  String get _activity => service.displayRequested
      ? '副屏'
      : service.controlRequested
          ? '操作'
          : '观看';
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
    if (!_ready || (!_canControl && _inputSheet(_sheet))) _sheet = null;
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

  bool _inputSheet(_Sheet? sheet) =>
      sheet == _Sheet.keys || sheet == _Sheet.text;

  void _open(_Sheet? sheet) {
    if (_inputSheet(sheet) && (!_canControl || _paused)) return;
    if (sheet != null) _cancelPicture();
    if (_canControl) service.release();
    setState(() => _sheet = sheet);
  }

  void _back() {
    if (_sheet != null) {
      _open(null);
    } else if (_ready &&
        (service.controlRequested || service.displayRequested)) {
      _open(_Sheet.end);
    } else {
      _close();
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
        body: Listener(
          onPointerUp: _pointerUp,
          onPointerCancel: _pointerUp,
          child: SafeArea(
            child: LayoutBuilder(builder: (context, constraints) {
              final side = constraints.maxWidth > constraints.maxHeight;
              final leftRail = _left && (side || _collapsed);
              if (!_ready) return _waiting();
              return Stack(fit: StackFit.expand, children: [
                AbsorbPointer(
                  absorbing: _blocked,
                  child: Listener(
                    onPointerDown: _pictureDown,
                    child: ViewerPicture(
                      service: service,
                      transform: _zoom,
                      touchpad: _touchpad,
                      onRouteDisplayed: (route) =>
                          setState(() => _displayedRoute = route),
                      inputEnabled: _canControl && !_paused && !_blocked,
                    ),
                  ),
                ),
                if (_sheet == null) ...[
                  if (!_collapsed || _previewing)
                    Align(
                      alignment:
                          leftRail ? Alignment.topRight : Alignment.topLeft,
                      child: Padding(
                        padding: leftRail
                            ? const EdgeInsets.only(left: 76, top: 8, right: 8)
                            : const EdgeInsets.only(left: 8, top: 8, right: 76),
                        child: _tools(_status()),
                      ),
                    ),
                  if (_collapsed)
                    _EdgeHandle(
                      anchor: _anchor,
                      onDock: (anchor) => setState(() => _anchor = anchor),
                      child: _tools(_handle()),
                    )
                  else
                    Align(
                      alignment: side ? _anchor : Alignment.bottomCenter,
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
                  _panelFor(_sheet!, side && constraints.maxWidth >= 560),
                ],
              ]);
            }),
          ),
        ),
      ),
    );
  }

  Widget _panelFor(_Sheet sheet, bool wide) {
    final atSide = sheet == _Sheet.details && wide;
    return Align(
      alignment: atSide
          ? Alignment(_anchor.x, 0)
          : sheet == _Sheet.end
              ? Alignment.center
              : Alignment.bottomCenter,
      child: Padding(
        padding: const EdgeInsets.all(8),
        child: ConstrainedBox(
          constraints: BoxConstraints(
              maxWidth: atSide || sheet == _Sheet.end ? 360 : 680),
          child: switch (sheet) {
            _Sheet.end => _confirmEnd(),
            _Sheet.details => _details(),
            _Sheet.keys => SizedBox(
                height: 176,
                child: ViewerKeys(
                    service: service,
                    onClose: _back,
                    onSendText: () => _open(_Sheet.text)),
              ),
            _Sheet.text => _SendText(service: service, onClose: _back),
          },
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

  // A button-up can arrive before the next build changes inputEnabled.
  // cancelPointer queues cancellation ahead of the next pointer event.
  void _pictureDown(PointerDownEvent event) {
    if (_blocked) {
      GestureBinding.instance.cancelPointer(event.pointer);
    } else {
      _picturePointers.add(event.pointer);
    }
  }

  void _cancelPicture() {
    for (final pointer in _picturePointers) {
      GestureBinding.instance.cancelPointer(pointer);
    }
    _picturePointers.clear();
  }

  // The tapped control may disappear before the last finger lifts. Track
  // releases on the session itself so input cannot get stuck after a swap.
  void _pointerUp(PointerEvent event) {
    _picturePointers.remove(event.pointer);
    if (mounted && _toolPointers.contains(event.pointer)) {
      setState(() => _toolPointers.remove(event.pointer));
    }
  }

  // An additional finger on the toolbar must also end a pending drag.
  Widget _tools(Widget child) {
    return Listener(
      behavior: HitTestBehavior.opaque,
      onPointerDown: (event) {
        _cancelPicture();
        if (_canControl) service.release();
        setState(() => _toolPointers.add(event.pointer));
      },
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

  void _swapSide() =>
      setState(() => _anchor = Alignment(-_anchor.x, _anchor.y));

  Widget _handle() {
    const round = Radius.circular(18);
    return Semantics(
      hint: '拖到屏幕两侧停靠',
      customSemanticsActions: {
        const CustomSemanticsAction(label: '切换停靠侧'): _swapSide,
      },
      child: Tooltip(
        message: '展开工具栏',
        // A long hold may be the start of a drag.
        triggerMode: TooltipTriggerMode.manual,
        child: Material(
          color: Colors.transparent,
          child: InkWell(
            onTap: () => setState(() => _collapsed = false),
            child: SizedBox.square(
              dimension: kMinInteractiveDimension,
              child: Align(
                alignment: _left ? Alignment.centerLeft : Alignment.centerRight,
                child: Ink(
                  width: 32,
                  height: 48,
                  decoration: BoxDecoration(
                    color: _panel,
                    border: Border.all(color: _edge),
                    borderRadius: _left
                        ? const BorderRadius.horizontal(right: round)
                        : const BorderRadius.horizontal(left: round),
                  ),
                  child: Icon(
                    _left
                        ? Icons.chevron_right_rounded
                        : Icons.chevron_left_rounded,
                    color: _paused ? const Color(0xffffcf84) : _blue,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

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
              tooltip: '收起工具栏',
              color: _blue,
              icon: Icon(!side
                  ? Icons.expand_more_rounded
                  : _left
                      ? Icons.chevron_left_rounded
                      : Icons.chevron_right_rounded),
              onPressed: () => setState(() => _collapsed = true),
            ),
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
              tooltip: '结束$_activity',
              color: const Color(0xffffaaaa),
              icon: const Icon(Icons.power_settings_new_rounded),
              onPressed: () => _open(_Sheet.end),
            ),
          ],
        ),
      ),
    );
  }

  Widget _confirmEnd() => Material(
        color: _panel,
        borderRadius: BorderRadius.circular(20),
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(20),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Semantics(
              header: true,
              liveRegion: true,
              child: Text('结束$_activity？',
                  style: const TextStyle(
                      color: _light,
                      fontSize: 18,
                      fontWeight: FontWeight.w600)),
            ),
            const SizedBox(height: 10),
            Text('将断开与${service.target?.name ?? '电脑'}的连接。',
                textAlign: TextAlign.center,
                style: const TextStyle(color: Colors.white70)),
            const SizedBox(height: 18),
            Wrap(
              alignment: WrapAlignment.center,
              spacing: 12,
              runSpacing: 8,
              children: [
                TextButton(
                  onPressed: _back,
                  style: TextButton.styleFrom(
                      foregroundColor: _blue, minimumSize: const Size(108, 48)),
                  child: const Text('保持连接'),
                ),
                FilledButton(
                  onPressed: _close,
                  style: FilledButton.styleFrom(
                      backgroundColor: const Color(0xffbd3947),
                      minimumSize: const Size(108, 48)),
                  child: const Text('确认结束'),
                ),
              ],
            ),
          ]),
        ),
      );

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
    final gestures = _touchpad
        ? '单指滑动移动指针，轻点单击，双指轻点在指针处右击。长按至指针变色后，松开右击，滑动拖拽。'
        : '轻点单击，单指拖动。双指轻点在两指中间右击，也可长按右击。';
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
            const Divider(height: 24, color: _edge),
            Row(children: [
              const Expanded(
                  child: Text('收起后，拖动把手到任一侧。',
                      style: TextStyle(color: Colors.white70, height: 1.5))),
              TextButton(
                onPressed: _swapSide,
                style: TextButton.styleFrom(
                    foregroundColor: _blue, minimumSize: const Size(72, 48)),
                child: Text(_left ? '移至右侧' : '移至左侧'),
              ),
            ]),
          ]),
        ),
      );
}

/// Position the handle in the current safe area, independent of the picture.
/// Only this overlay rebuilds while dragging, even during a live stream.
class _EdgeHandle extends StatefulWidget {
  const _EdgeHandle({
    required this.anchor,
    required this.onDock,
    required this.child,
  });

  final Alignment anchor;
  final ValueChanged<Alignment> onDock;
  final Widget child;

  @override
  State<_EdgeHandle> createState() => _EdgeHandleState();
}

class _EdgeHandleState extends State<_EdgeHandle> {
  Alignment? _drag;

  void _move(Offset delta, Size area) {
    final current = _drag ?? widget.anchor;
    double shift(double value, double distance, double span) {
      final available = span - kMinInteractiveDimension;
      if (available <= 0) return value;
      return (value + 2 * distance / available).clamp(-1.0, 1.0).toDouble();
    }

    setState(() {
      _drag = Alignment(
        shift(current.x, delta.dx, area.width),
        shift(current.y, delta.dy, area.height),
      );
    });
  }

  void _settle() {
    final drag = _drag;
    if (drag == null) return;
    setState(() => _drag = null);
    widget.onDock(Alignment(drag.x < 0 ? -1 : 1, drag.y));
  }

  void _cancel() {
    if (mounted && _drag != null) setState(() => _drag = null);
  }

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.symmetric(vertical: 8),
        child: LayoutBuilder(
          builder: (context, constraints) => AnimatedAlign(
            duration: _drag != null || MediaQuery.disableAnimationsOf(context)
                ? Duration.zero
                : const Duration(milliseconds: 160),
            curve: Curves.easeOutCubic,
            alignment: _drag ?? widget.anchor,
            child: GestureDetector(
              dragStartBehavior: DragStartBehavior.down,
              onPanUpdate: (event) => _move(event.delta, constraints.biggest),
              onPanEnd: (_) => _settle(),
              onPanCancel: _cancel,
              // Flutter may finish an accepted pan with onPanEnd even for
              // a system-cancelled pointer. Discard it before committing.
              child: Listener(
                onPointerCancel: (_) => _cancel(),
                child: widget.child,
              ),
            ),
          ),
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
