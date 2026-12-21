/// Public, untrusted routing metadata only. No URL grants access or selects
/// credentials, alternate network settings, or a less restrictive login mode.
enum HandoffMode { desktop, view, file }

enum HandoffResult { cancelled, denied, confirmed }

class LumaPierHandoff {
  static const host = 'handoff-v1';
  final String site;
  final String accountGuid;
  final int rowId;
  final String id;
  final HandoffMode mode;

  LumaPierHandoff._(
      this.site, this.accountGuid, this.rowId, this.id, this.mode);

  static int? _positiveId(String? value) {
    if (value == null || !RegExp(r'^[1-9][0-9]{0,9}$').hasMatch(value)) {
      return null;
    }
    final n = int.tryParse(value);
    return n != null && n <= 0x7fffffff ? n : null;
  }

  static String? _origin(String? value) {
    if (value == null ||
        !RegExp(r'^https://[A-Za-z0-9.:\[\]_-]+/?$').hasMatch(value)) {
      return null;
    }
    final uri = Uri.tryParse(value);
    if (uri == null ||
        uri.host.isEmpty ||
        uri.port < 1 ||
        uri.port > 65535 ||
        value.endsWith(':') ||
        value.endsWith(':/')) {
      return null;
    }
    return uri.origin;
  }

  bool matchesSite(String active) => _origin(active) == site;

  static LumaPierHandoff? parse(Uri uri) {
    if (uri.scheme != 'lumapier' ||
        uri.authority != host ||
        uri.hasFragment ||
        uri.toString().length > 1024 ||
        uri.query.split('&').length != 3) {
      return null;
    }
    final match =
        RegExp(r'^/(desktop|view|file)/([A-Za-z0-9][A-Za-z0-9_-]{0,63})$')
            .firstMatch(uri.path);
    if (match == null) return null;
    try {
      final query = uri.queryParametersAll;
      if (query.length != 3 || query.values.any((v) => v.length != 1)) {
        return null;
      }
      final site = _origin(query['site']?.single);
      final account = query['account']?.single;
      final row = _positiveId(query['row']?.single);
      if (site == null ||
          account == null ||
          _positiveId(account) == null ||
          row == null) {
        return null;
      }
      return LumaPierHandoff._(
          site, account, row, match[2]!, HandoffMode.values.byName(match[1]!));
    } on FormatException {
      return null;
    } on ArgumentError {
      return null;
    }
  }

  /// Ask before doing a directory lookup. Both the prompt and the lookup
  /// cross async boundaries during which the active account may change.
  Future<HandoffResult> check({
    required Future<bool> Function() stillCurrent,
    required Future<bool> Function() confirm,
    required Future<bool> Function() verifyOwnership,
  }) async {
    if (!await stillCurrent()) return HandoffResult.denied;
    if (!await confirm()) return HandoffResult.cancelled;
    if (!await stillCurrent() ||
        !await verifyOwnership() ||
        !await stillCurrent()) {
      return HandoffResult.denied;
    }
    return HandoffResult.confirmed;
  }
}
