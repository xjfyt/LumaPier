import 'package:flutter_hbb/common/lumapier_handoff.dart';
import 'package:flutter_test/flutter_test.dart';

const _link = 'lumapier://handoff-v1/desktop/001234567'
    '?site=https%3A%2F%2Fexample.test%3A8443&account=42&row=9';

LumaPierHandoff? _parse(String link) => LumaPierHandoff.parse(Uri.parse(link));

void main() {
  test('GPUI links keep mode, exact device ID and account directory row', () {
    for (final mode in HandoffMode.values) {
      final request = _parse(_link.replaceFirst('desktop', mode.name))!;
      expect(request.id, '001234567');
      expect(request.mode, mode);
      expect(request.rowId, 9);
      expect(request.accountGuid, '42');
      expect(request.matchesSite('https://EXAMPLE.test:8443/'), isTrue);
      expect(request.matchesSite('https://example.test'), isFalse);
      expect(request.matchesSite('http://example.test:8443'), isFalse);
      expect(request.matchesSite('https://example.test:8443/api'), isFalse);
    }
  });

  test('rejects unknown routes and any extra or ambiguous parameters', () {
    for (final text in [
      _link.replaceFirst('lumapier:', 'https:'),
      _link.replaceFirst('handoff-v1', 'user@handoff-v1'),
      _link.replaceFirst('handoff-v1', 'handoff-v1:123'),
      _link.replaceFirst('desktop', 'terminal'),
      _link.replaceFirst('001234567', '127.0.0.1'),
      _link.replaceFirst('001234567', '123%2F456'),
      _link.replaceFirst('001234567', 'desk@other'),
      _link.replaceFirst('https%3A', 'http%3A'),
      _link.replaceFirst('example.test', 'user%40example.test'),
      _link.replaceFirst('example.test', 'x%2F..%2Fexample.test'),
      _link.replaceFirst('account=42', 'account=0'),
      _link.replaceFirst('row=9', 'row=2147483648'),
      _link.replaceFirst('row=9', 'row=09'),
      _link.replaceFirst('&row=9', ''),
      '$_link&row=9',
      '$_link&password=foo',
      '$_link&relay=true',
      '$_link#fragment',
    ]) {
      expect(_parse(text), isNull, reason: text);
    }
  });

  test('only approved current requests reach the directory', () async {
    final request = _parse(_link)!;
    final calls = <String>[];
    Future<HandoffResult> check({
      bool confirmed = true,
      bool owned = true,
      int staleAt = 0,
    }) {
      calls.clear();
      var checks = 0;
      return request.check(
        stillCurrent: () async {
          calls.add('local');
          return ++checks != staleAt;
        },
        confirm: () async {
          calls.add('confirm');
          return confirmed;
        },
        verifyOwnership: () async {
          calls.add('lookup');
          return owned;
        },
      );
    }

    expect(await check(staleAt: 1), HandoffResult.denied);
    expect(calls, ['local']);
    expect(await check(confirmed: false), HandoffResult.cancelled);
    expect(calls, ['local', 'confirm']);
    expect(await check(staleAt: 2), HandoffResult.denied);
    expect(calls, ['local', 'confirm', 'local']);
    expect(await check(owned: false), HandoffResult.denied);
    expect(await check(staleAt: 3), HandoffResult.denied);
    expect(await check(), HandoffResult.confirmed);
    expect(calls, ['local', 'confirm', 'local', 'lookup', 'local']);
  });
}
