import 'dart:math';

import 'package:flutter/widgets.dart';

/// Translates the hidden text field into edits at the remote caret.
class RemoteKeyboardBuffer {
  // Keep the field nonempty so soft keyboards can send Backspace even when
  // the remote text predates this keyboard session.
  static final initialText = '1' * 1024;
  static const _noEdit = (backspaces: 0, text: '');

  String _padding = initialText;
  String _value = initialText;

  void reset() {
    _padding = initialText;
    _value = initialText;
  }

  ({int backspaces, String text}) update(String next,
      {int composingLength = 0}) {
    if (next == _value) return _noEdit;

    var prefix = _padding.length;
    if (next.startsWith(_value)) {
      prefix = _value.length;
    } else if (!next.startsWith(_padding)) {
      // Keep the remaining padding separate from any literal "1" typed after
      // a Backspace. A whole-field paste must never erase the local padding
      // on the remote.
      if (_padding.startsWith(next)) {
        _padding = next;
        _value = next;
        return (backspaces: 1, text: '');
      }
      _padding = '';
      _value = '';
      prefix = 0;
    } else if (_value.startsWith(next)) {
      prefix = next.length;
    } else {
      while (prefix < _value.length &&
          prefix < next.length &&
          _value.codeUnitAt(prefix) == next.codeUnitAt(prefix)) {
        prefix++;
      }
    }

    // The remote caret follows the last transmitted character. Rewrite the
    // changed suffix, backing up to a whole grapheme for emoji and accents.
    final oldStart = CharacterRange.at(_value, prefix).stringBeforeLength;
    final newStart = CharacterRange.at(next, prefix).stringBeforeLength;
    prefix = max(_padding.length, min(oldStart, newStart));
    final text = next.substring(prefix);
    // iOS may commit a candidate by changing only the composing range.
    if (composingLength > text.length) return _noEdit;
    final backspaces = _value.substring(prefix).characters.length;
    _value = next;
    return (backspaces: backspaces, text: text);
  }
}
