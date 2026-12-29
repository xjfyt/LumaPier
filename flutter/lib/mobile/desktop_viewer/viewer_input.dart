part of 'desktop_viewer_service.dart';

/// All gesture and keyboard paths share the same authorization gate. Pointer
/// coordinates are relative to the picture, not the surrounding letterbox.
mixin _ViewerInput {
  bool get controlling;
  bool _input(Map<String, Object> event);
  bool _sendText(String value);

  final _heldKeys = <String>{};
  final _heldButtons = <int>{};
  final _textClock = Stopwatch()..start();
  final _textTimes = <int>[];
  bool get _holdingInput => _heldKeys.isNotEmpty || _heldButtons.isNotEmpty;

  void _resetInput({bool sessionEnded = false}) {
    _heldKeys.clear();
    _heldButtons.clear();
    if (sessionEnded) _textTimes.clear();
  }

  bool _pointer(String kind, double x, double y,
      [Map<String, Object> extra = const {}]) {
    if (!controlling || !x.isFinite || !y.isFinite) return false;
    return _input({
      'kind': kind,
      'x': (x.clamp(0.0, 1.0) * 65535).round(),
      'y': (y.clamp(0.0, 1.0) * 65535).round(),
      ...extra,
    });
  }

  void move(double x, double y) => _pointer('move', x, y);

  void button(double x, double y, int button, bool down) {
    if (button < 0 || button > 2 || _heldButtons.contains(button) == down) {
      return;
    }
    if (_pointer('button', x, y, {'button': button, 'down': down}) &&
        controlling) {
      down ? _heldButtons.add(button) : _heldButtons.remove(button);
    }
  }

  void scroll(double x, double y, int delta) {
    if (delta == 0) return;
    _pointer('scroll', x, y, {'delta': delta.clamp(-10, 10)});
  }

  static final _key = RegExp(
    r'^(?:[!-@\[-~]|enter|space|backspace|tab|escape|delete|insert|home|end|'
    r'pageup|pagedown|up|down|left|right|shift|control|alt|meta|f(?:[1-9]|1[0-2]))$',
  );

  void key(String name, bool down) {
    if (!controlling ||
        !_key.hasMatch(name) ||
        (!down && !_heldKeys.contains(name))) return;
    if (_input({'kind': 'key', 'key': name, 'down': down}) && controlling) {
      down ? _heldKeys.add(name) : _heldKeys.remove(name);
    }
  }

  void release() {
    if (controlling && _holdingInput) _input({'kind': 'release'});
    _heldKeys.clear();
    _heldButtons.clear();
  }

  // Committed text uses the authorized WSS path even during a LAN session.
  bool text(String value) {
    if (!controlling ||
        value.isEmpty ||
        value.length > 256 ||
        value.runes.any((rune) => rune >= 0xd800 && rune <= 0xdfff) ||
        utf8.encode(value).length > 256 ||
        RegExp(r'[\x00-\x1f\x7f-\x9f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]')
            .hasMatch(value)) {
      return false;
    }
    final now = _textClock.elapsedMilliseconds;
    _textTimes.removeWhere((t) => now - t >= 1000);
    if (_textTimes.length >= 8 || !_sendText(value)) return false;
    _textTimes.add(now);
    return true;
  }
}
