import 'package:flutter_hbb/common/permanent_password.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('new permanent password requires only seven characters', () {
    const valid = ['1234567', 'abcdefg', 'ABCDEFG', '一二三四五六七', '123456🍊'];
    for (final value in valid) {
      expect(isValidNewPermanentPassword(value), isTrue);
    }
  });

  test('empty or short input cannot set or remove a permanent password', () {
    const invalid = ['', '       ', '123456', ' Abc123 ', '一二三四五六', '12345🍊'];
    for (final value in invalid) {
      expect(isValidNewPermanentPassword(value), isFalse);
    }
  });
}
