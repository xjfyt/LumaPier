typedef DirectoryJson = Map<String, dynamic>;
typedef DirectoryGet = Future<DirectoryJson> Function(Uri uri);

String directoryServer(String api) =>
    api.trim().replaceFirst(RegExp(r'/+$'), '');

/// A listing is for display only. A launch from another process must re-check
/// the account and the exact server-side row, even if the ID is still listed.
class AccountDirectory {
  final String server;
  final String account;
  final String guid;
  final String localId;
  final DirectoryGet get;

  AccountDirectory({
    required this.server,
    required this.account,
    required this.guid,
    required this.localId,
    required this.get,
  });

  Uri _uri(int page, {String? exactId}) {
    final uri = Uri.parse('${directoryServer(server)}/api/peers');
    if (!['https', 'http'].contains(uri.scheme) ||
        uri.host.isEmpty ||
        uri.userInfo.isNotEmpty ||
        uri.hasQuery ||
        uri.hasFragment ||
        account.trim().isEmpty) {
      throw const FormatException('Invalid directory origin');
    }
    return uri.replace(queryParameters: {
      'scope': exactId == null ? 'accessible' : 'owned',
      if (exactId == null) 'accessible': '',
      if (exactId != null) 'exact_id': exactId,
      'status': '1',
      'current': page.toString(),
      'pageSize': exactId == null ? '100' : '2',
    });
  }

  bool _owned(DirectoryJson row) =>
      guid.trim().isNotEmpty &&
      row['owned'] == true &&
      row['owner_guid'] == guid &&
      row['user_name'] == account;

  Future<bool> verifyTarget(DirectoryJson actor, String id, int rowId) async {
    if (actor['error'] != null ||
        actor['status'] != 1 ||
        actor['guid'] != guid ||
        guid.trim().isEmpty ||
        actor['name'] != account ||
        rowId <= 0 ||
        id.trim().isEmpty ||
        id == localId ||
        id == '...') {
      return false;
    }
    final result = await get(_uri(1, exactId: id));
    final data = result['data'];
    if (result['error'] != null ||
        result['scope'] != 'owned' ||
        result['total'] != 1 ||
        data is! List ||
        data.length != 1) return false;
    final row = data.single;
    return row is DirectoryJson &&
        row['status'] == 1 &&
        row['id'] == id &&
        row['row_id'] is int &&
        row['row_id'] == rowId &&
        _owned(row);
  }

  /// Publish a complete, consistent snapshot only. A changed total or duplicate
  /// ID indicates that rows shifted during pagination; retry from page one.
  Future<List<({DirectoryJson row, bool owned})>> load() async {
    final devices = <({DirectoryJson row, bool owned})>[];
    final seen = <String>{};
    int? total;
    bool? scoped;
    for (var page = 1;; page++) {
      final result = await get(_uri(page));
      final count = result['total'];
      final rows = result['data'];
      final modern = result.containsKey('scope');
      if (result['error'] != null ||
          count is! int ||
          count < 0 ||
          count > 100000 ||
          rows is! List ||
          rows.length > 100 ||
          (scoped != null && scoped != modern) ||
          (modern && result['scope'] != 'accessible') ||
          (total != null && total != count) ||
          rows.length != (count - seen.length).clamp(0, 100)) {
        throw const FormatException('Invalid device page');
      }
      total = count;
      scoped = modern;
      for (final row in rows) {
        if (row is! DirectoryJson) {
          throw const FormatException('Invalid device');
        }
        final id = row['id'];
        if (id is! String ||
            id.trim().isEmpty ||
            id == '...' ||
            !seen.add(id)) {
          throw const FormatException('Invalid device ID');
        }
        if (id == localId || row['status'] != 1) continue;
        if (modern) {
          if (_owned(row)) {
            devices.add((row: row, owned: true));
          } else if (row['owned'] == false && row['owner_guid'] == null) {
            devices.add((row: row, owned: false));
          }
        } else if (!row.containsKey('owned') &&
            !row.containsKey('owner_guid') &&
            row['user_name'] == account) {
          // Legacy administrator visibility doesn't imply remote access.
          devices.add((row: row, owned: true));
        }
      }
      if (seen.length == count) return devices;
    }
  }
}
