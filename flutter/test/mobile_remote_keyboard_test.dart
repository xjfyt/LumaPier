import 'package:flutter_hbb/mobile/remote_keyboard_utils.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final pad = RemoteKeyboardBuffer.initialText;

  test('mobile IME preserves paired punctuation and candidate replacements',
      () {
    final keyboard = RemoteKeyboardBuffer();
    expect(keyboard.update('$pad()'), (backspaces: 0, text: '()'));
    expect(keyboard.update('$pad(字)'), (backspaces: 1, text: '字)'));
    expect(keyboard.update('$pad(词)'), (backspaces: 2, text: '词)'));

    keyboard.reset();
    expect(keyboard.update('${pad}n'), (backspaces: 0, text: 'n'));
    expect(keyboard.update('${pad}ni', composingLength: 2),
        (backspaces: 0, text: ''));
    expect(keyboard.update('${pad}ni'), (backspaces: 0, text: 'i'));
    expect(keyboard.update('${pad}你'), (backspaces: 2, text: '你'));
  });

  test('remote Backspace and replacement keep Unicode graphemes intact', () {
    final keyboard = RemoteKeyboardBuffer();
    keyboard.update('$pad😀');
    expect(keyboard.update('$pad😁'), (backspaces: 1, text: '😁'));
    keyboard.update('${pad}e');
    expect(keyboard.update('${pad}e\u0301'), (backspaces: 1, text: 'e\u0301'));
    keyboard.update('${pad}e\u0301👩‍💻');
    expect(keyboard.update(pad), (backspaces: 2, text: ''));
  });

  test('remote input distinguishes local padding from typed digits and paste',
      () {
    final keyboard = RemoteKeyboardBuffer();
    final shorter = pad.substring(1);
    expect(keyboard.update(shorter), (backspaces: 1, text: ''));
    expect(keyboard.update('${shorter}123'), (backspaces: 0, text: '123'));
    expect(keyboard.update(shorter), (backspaces: 3, text: ''));
    expect(keyboard.update('12345'), (backspaces: 0, text: '12345'));
    keyboard.reset();
    keyboard.update('${pad}hello');
    expect(
        keyboard.update('pasted text'), (backspaces: 0, text: 'pasted text'));
    keyboard.reset();
    expect(keyboard.update(''), (backspaces: 1, text: ''));
  });
}
