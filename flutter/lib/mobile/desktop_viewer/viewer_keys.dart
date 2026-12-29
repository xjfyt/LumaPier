import 'package:flutter/material.dart';

import 'desktop_viewer_service.dart';

/// Modifiers stay on the phone until the next physical keystroke. Text
/// composition and confirmation belong to the separate send-text dialog.
class ViewerKeys extends StatefulWidget {
  const ViewerKeys({
    super.key,
    required this.service,
    required this.onClose,
    required this.onSendText,
  });

  final DesktopViewerService service;
  final VoidCallback onClose;
  final VoidCallback onSendText;

  @override
  State<ViewerKeys> createState() => _ViewerKeysState();
}

enum _Bank { shortcuts, functions, characters, numbers }

class _ViewerKeysState extends State<ViewerKeys> {
  static const _modifiers = {
    'control': 'Ctrl',
    'alt': 'Alt',
    'shift': 'Shift',
    'meta': 'Win',
  };
  static const _navigation = {
    'escape': 'Esc',
    'tab': 'Tab',
    'delete': 'Del',
    'space': '空格',
    'left': '←',
    'up': '↑',
    'down': '↓',
    'right': '→',
    'home': 'Home',
    'end': 'End',
    'pageup': 'PgUp',
    'pagedown': 'PgDn',
    'insert': 'Ins',
  };
  static const _shortcuts = {
    '复制': ('control', 'c'),
    '粘贴': ('control', 'v'),
    '显示桌面': ('meta', 'd'),
    '任务视图': ('meta', 'tab'),
    '切换窗口': ('alt', 'tab'),
    '全选': ('control', 'a'),
    '撤销': ('control', 'z'),
    '保存': ('control', 's'),
  };
  static const _characters = 'abcdefghijklmnopqrstuvwxyz';
  static const _numbers = "1234567890`-=[]\\;',./";
  final _selected = <String>{};
  final _navScroll = ScrollController(keepScrollOffset: false);
  final _bankScroll = ScrollController(keepScrollOffset: false);
  _Bank _bank = _Bank.shortcuts;

  bool get _blockDelete => _selected.containsAll(['control', 'alt']);
  bool get _typing => _bank == _Bank.characters || _bank == _Bank.numbers;

  @override
  void dispose() {
    _navScroll.dispose();
    _bankScroll.dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(ViewerKeys oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.service != widget.service || !widget.service.controlling) {
      _selected.clear();
      _bank = _Bank.shortcuts;
    }
  }

  void _leave(VoidCallback next) {
    if (widget.service.controlling) widget.service.release();
    if (_selected.isNotEmpty) setState(_selected.clear);
    next();
  }

  void _tap(String key, {String? shortcut}) {
    final service = widget.service;
    // Two fingers can tap a modifier and Del before the disabled key rebuilds.
    if (!service.controlling || (key == 'delete' && _blockDelete)) return;
    // A named shortcut always sends exactly the specified chord.
    final modifiers = shortcut == null ? _selected.toList() : [shortcut];
    if (_selected.isNotEmpty) setState(_selected.clear);
    for (final name in modifiers) {
      service.key(name, true);
    }
    service.key(key, true);
    service.key(key, false);
    for (final name in modifiers.reversed) {
      service.key(name, false);
    }
  }

  Widget _button(String label, VoidCallback? action,
          {bool active = false, String? chord}) =>
      Semantics(
        selected: active,
        child: TextButton(
          onPressed: action,
          style: TextButton.styleFrom(
            foregroundColor: const Color(0xfff4f7ff),
            disabledForegroundColor: Colors.white38,
            backgroundColor: active ? const Color(0xff2864cf) : Colors.white10,
            minimumSize: const Size(44, 48),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            padding: const EdgeInsets.symmetric(horizontal: 4),
            shape:
                RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
          ),
          child: SizedBox(
            width: chord == null ? 36 : null,
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                Text(label, maxLines: 1),
                if (chord != null)
                  Text(chord,
                      style: const TextStyle(
                          fontSize: 11, color: Color(0xffa9cbff))),
              ]),
            ),
          ),
        ),
      );

  List<Widget> _switches() => [
        _button(
            'Fn',
            () => setState(() {
                  _bank = _bank == _Bank.functions
                      ? _Bank.shortcuts
                      : _Bank.functions;
                }),
            active: _bank == _Bank.functions),
        const SizedBox(width: 4),
        _button(
            'ABC',
            () => setState(() {
                  _bank = _typing ? _Bank.shortcuts : _Bank.characters;
                }),
            active: _typing),
      ];

  Widget _rail(ScrollController controller, List<Widget> keys,
          {Key? key, double minWidth = 44}) =>
      LayoutBuilder(builder: (_, size) {
        // Show whole keys on opening. The thumb hints at more keys offscreen.
        final count =
            ((size.maxWidth + 4) ~/ (minWidth + 4)).clamp(1, keys.length);
        final width = (size.maxWidth + 4) / count - 4;
        return RawScrollbar(
          controller: controller,
          thumbVisibility: true,
          thickness: 2,
          radius: const Radius.circular(2),
          thumbColor: const Color(0x99a9cbff),
          child: ListView.separated(
            key: key,
            controller: controller,
            padding: const EdgeInsets.only(bottom: 4),
            scrollDirection: Axis.horizontal,
            itemCount: keys.length,
            itemBuilder: (_, i) => SizedBox(width: width, child: keys[i]),
            separatorBuilder: (_, __) => const SizedBox(width: 4),
          ),
        );
      });

  Widget _header(bool compact) => SizedBox(
        height: 48,
        child: Row(children: [
          Expanded(
            child: TextButton(
              style: TextButton.styleFrom(
                backgroundColor: const Color(0xff2864cf),
                foregroundColor: Colors.white,
                minimumSize: const Size(0, 48),
                padding: const EdgeInsets.symmetric(horizontal: 2),
                shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(12)),
              ),
              onPressed: () {
                if (widget.service.controlling) _leave(widget.onSendText);
              },
              child:
                  const FittedBox(fit: BoxFit.scaleDown, child: Text('发送文本')),
            ),
          ),
          if (!compact) ...[const SizedBox(width: 4), ..._switches()],
          IconButton(
            constraints: const BoxConstraints.tightFor(width: 44, height: 48),
            tooltip: '退格',
            onPressed: () => _tap('backspace'),
            icon:
                const Icon(Icons.backspace_outlined, color: Color(0xffa9cbff)),
          ),
          IconButton(
            constraints: const BoxConstraints.tightFor(width: 44, height: 48),
            tooltip: '回车',
            onPressed: () => _tap('enter'),
            icon: const Icon(Icons.keyboard_return, color: Color(0xffa9cbff)),
          ),
          IconButton(
            constraints: const BoxConstraints.tightFor(width: 44, height: 48),
            tooltip: '收起键盘',
            onPressed: () => _leave(widget.onClose),
            icon: const Icon(Icons.close_rounded, color: Color(0xfff4f7ff)),
          ),
        ]),
      );

  // Keep selected modifiers visible even at the end of the navigation strip.
  Widget _navigationRow(bool pin) {
    final modifiers = [
      for (final item in _modifiers.entries)
        _button(
            item.value,
            () => setState(() {
                  if (!_selected.remove(item.key)) _selected.add(item.key);
                }),
            active: _selected.contains(item.key)),
    ];
    return SizedBox(
      height: 52,
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (pin)
          for (final key in modifiers) ...[key, const SizedBox(width: 4)],
        Expanded(
            child: _rail(_navScroll, [
          if (!pin) ...modifiers,
          for (final item in _navigation.entries)
            _button(
                item.value,
                item.key == 'delete' && _blockDelete
                    ? null
                    : () => _tap(item.key)),
        ])),
      ]),
    );
  }

  Widget _shortcut(String label, String modifier, String key) {
    final name = _navigation[key] ?? key.toUpperCase();
    return _button(label, () => _tap(key, shortcut: modifier),
        chord: '${_modifiers[modifier]} + $name');
  }

  Widget _bottomRow(bool compact) {
    final numbers = _bank == _Bank.numbers;
    return SizedBox(
      height: 52,
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        if (compact) ...[..._switches(), const SizedBox(width: 4)],
        if (_typing) ...[
          _button(
              numbers ? '字母' : '123',
              () => setState(() {
                    _bank = numbers ? _Bank.characters : _Bank.numbers;
                  })),
          const SizedBox(width: 4),
        ],
        Expanded(
            child: _rail(
                _bankScroll,
                [
                  if (_bank == _Bank.functions)
                    for (int i = 1; i <= 12; i++)
                      _button('F$i', () => _tap('f$i'))
                  else if (_typing)
                    for (final key
                        in (numbers ? _numbers : _characters).split(''))
                      _button(key.toUpperCase(), () => _tap(key))
                  else
                    for (final item in _shortcuts.entries)
                      _shortcut(item.key, item.value.$1, item.value.$2),
                ],
                key: ValueKey(_bank),
                minWidth: _bank == _Bank.shortcuts ? 62 : 44)),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.service.controlling) return const SizedBox.shrink();
    return Material(
      color: const Color(0xf21a2436),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(20),
        side: const BorderSide(color: Color(0x26ffffff)),
      ),
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
        child: LayoutBuilder(builder: (_, size) {
          final compact = size.maxWidth < 284;
          return MediaQuery.withClampedTextScaling(
              maxScaleFactor: 1.15,
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                _header(compact),
                const SizedBox(height: 6),
                _navigationRow(size.maxWidth >= 236),
                const SizedBox(height: 2),
                _bottomRow(compact),
              ]));
        }),
      ),
    );
  }
}
