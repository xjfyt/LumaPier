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

enum _Bank { shortcuts, functions, characters }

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
    '全选': ('control', 'a'),
    '撤销': ('control', 'z'),
    '切换窗口': ('alt', 'tab'),
    '保存': ('control', 's'),
  };
  static const _characters = "abcdefghijklmnopqrstuvwxyz1234567890`-=[]\\;',./";
  final _selected = <String>{};
  _Bank _bank = _Bank.shortcuts;

  void _leave(VoidCallback next) {
    if (widget.service.controlling) widget.service.release();
    if (_selected.isNotEmpty) setState(_selected.clear);
    next();
  }

  void _tap(String key, {String? shortcut}) {
    final service = widget.service;
    if (!service.controlling) return;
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

  Widget _button(String label, VoidCallback? action, {bool active = false}) =>
      Semantics(
        selected: active,
        child: TextButton(
          onPressed: action,
          style: TextButton.styleFrom(
            foregroundColor: const Color(0xfff4f7ff),
            disabledForegroundColor: Colors.white38,
            backgroundColor: active ? const Color(0xff2864cf) : Colors.white10,
            minimumSize: const Size(48, 48),
            padding: const EdgeInsets.symmetric(horizontal: 10),
            shape:
                RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
          ),
          child: Text(label, maxLines: 1),
        ),
      );

  Widget _toggle(String label, _Bank bank) => _button(
        label,
        () => setState(() => _bank = _bank == bank ? _Bank.shortcuts : bank),
        active: _bank == bank,
      );

  Widget _rail(List<Widget> keys, {Key? key}) => SizedBox(
        height: 48,
        child: ListView.separated(
          key: key,
          scrollDirection: Axis.horizontal,
          itemCount: keys.length,
          itemBuilder: (_, i) => keys[i],
          separatorBuilder: (_, __) => const SizedBox(width: 5),
        ),
      );

  Widget _header() => SizedBox(
        height: 48,
        child: Row(children: [
          Expanded(
            child: TextButton(
              style: TextButton.styleFrom(
                backgroundColor: const Color(0xff2864cf),
                foregroundColor: Colors.white,
                minimumSize: const Size(0, 48),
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
          IconButton(
            tooltip: '退格',
            onPressed: () => _tap('backspace'),
            icon:
                const Icon(Icons.backspace_outlined, color: Color(0xffa9cbff)),
          ),
          IconButton(
            tooltip: '回车',
            onPressed: () => _tap('enter'),
            icon: const Icon(Icons.keyboard_return, color: Color(0xffa9cbff)),
          ),
          IconButton(
            tooltip: '收起键盘',
            onPressed: () => _leave(widget.onClose),
            icon: const Icon(Icons.close_rounded, color: Color(0xfff4f7ff)),
          ),
        ]),
      );

  @override
  Widget build(BuildContext context) {
    if (!widget.service.controlling) return const SizedBox.shrink();
    final blockDelete = _selected.containsAll(['control', 'alt']);
    return Material(
      color: const Color(0xf21a2436),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(20),
        side: const BorderSide(color: Color(0x26ffffff)),
      ),
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(8),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          _header(),
          const SizedBox(height: 6),
          _rail([
            for (final item in _modifiers.entries)
              _button(
                  item.value,
                  () => setState(() {
                        if (!_selected.remove(item.key)) {
                          _selected.add(item.key);
                        }
                      }),
                  active: _selected.contains(item.key)),
            for (final item in _navigation.entries)
              _button(
                  item.value,
                  item.key == 'delete' && blockDelete
                      ? null
                      : () => _tap(item.key)),
          ]),
          const SizedBox(height: 6),
          Row(children: [
            _toggle('Fn', _Bank.functions),
            const SizedBox(width: 5),
            _toggle('ABC', _Bank.characters),
            const SizedBox(width: 5),
            Expanded(
                child: _rail([
              if (_bank == _Bank.functions)
                for (int i = 1; i <= 12; i++) _button('F$i', () => _tap('f$i'))
              else if (_bank == _Bank.characters)
                for (final key in _characters.split(''))
                  _button(key.toUpperCase(), () => _tap(key))
              else
                for (final item in _shortcuts.entries)
                  _button(item.key,
                      () => _tap(item.value.$2, shortcut: item.value.$1)),
            ], key: ValueKey(_bank))),
          ]),
        ]),
      ),
    );
  }
}
