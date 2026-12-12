import 'package:flutter_hbb/models/server_model.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Connection manager preserves only the received switch locks', () {
    final fields =
        Client(1, false, false, false, 'Guest', 'test', false, true, true)
            .toJson();
    expect(fields, isNot(contains('locked_permissions')));
    expect(Client.fromJson(fields).lockedPermissions, isEmpty);

    fields['locked_permissions'] = ['keyboard', 'recording'];
    final restricted = Client.fromJson(fields);
    expect(restricted.lockedPermissions, ['keyboard', 'recording']);
    expect(restricted.toJson()['locked_permissions'], ['keyboard', 'recording']);
  });
}
