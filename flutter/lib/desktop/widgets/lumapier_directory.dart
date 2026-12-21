import 'package:flutter/material.dart';

import '../../common.dart';
import '../../common/formatter/id_formatter.dart';
import '../../common/widgets/peer_card.dart' show connectInPeerTab;
import '../../models/peer_model.dart';
import '../../models/peer_tab_model.dart';
import '../../models/platform_model.dart' show bind;

class LumaPierDirectory extends StatefulWidget {
  /// Only sources permitted by the current tab policy.
  final Map<PeerTabIndex, List<Peer>> sources;
  final bool favoritesOnly;
  final ValueChanged<Peer> onSelect;
  final VoidCallback onOpenLibrary;
  final Set<String>? ownedIds;
  final Set<String> accountFavoriteIds;
  final VoidCallback? onRefresh;
  final bool loading;
  final String error;
  final bool inlineFavorites;

  const LumaPierDirectory({
    super.key,
    required this.sources,
    required this.favoritesOnly,
    required this.onSelect,
    required this.onOpenLibrary,
    this.ownedIds,
    this.accountFavoriteIds = const {},
    this.onRefresh,
    this.loading = false,
    this.error = '',
    this.inlineFavorites = false,
  });

  @override
  State<LumaPierDirectory> createState() => _DirectoryState();
}

enum _Choice { details, copy, remove }

enum _Scope { owned, shared, recent, favorites }

class _DirectoryState extends State<LumaPierDirectory> {
  _Scope _scope = _Scope.owned;
  bool get _scoped => widget.ownedIds != null && !widget.favoritesOnly;
  bool get _accountList =>
      _scoped && (_scope == _Scope.owned || _scope == _Scope.shared);
  bool get _favorites =>
      widget.favoritesOnly || _scoped && _scope == _Scope.favorites;

  Map<_Scope, String> get _choices => {
        _Scope.owned: 'My devices',
        _Scope.shared: 'Accessible devices',
        if (widget.sources.containsKey(PeerTabIndex.recent))
          _Scope.recent: 'Recent sessions',
        if (widget.inlineFavorites &&
            widget.sources.containsKey(PeerTabIndex.fav))
          _Scope.favorites: 'Favorite devices',
      };

  bool _hint = true;
  bool _adding = false;
  bool _saving = false;
  bool _searching = false;
  final _filter = TextEditingController();
  final _closed = <String>{};
  String _localId = '';

  @override
  void initState() {
    super.initState();
    if (!bind.isOutgoingOnly()) _loadLocalId();
  }

  Future<void> _loadLocalId() async {
    try {
      final id = await bind.mainGetMyId();
      if (mounted && id.isNotEmpty) setState(() => _localId = id);
    } catch (_) {
      // Remote entries are still usable when the local service is unavailable.
    }
  }

  @override
  void didUpdateWidget(LumaPierDirectory oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.favoritesOnly != oldWidget.favoritesOnly ||
        !_choices.containsKey(_scope) ||
        (widget.ownedIds == null) != (oldWidget.ownedIds == null)) {
      _scope = _Scope.owned;
      _reset();
    }
    if (!_canAdd && _adding) _reset();
  }

  void _reset({bool adding = false}) {
    _filter.clear();
    _closed.clear();
    _searching = _adding = adding;
  }

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  bool get _canAdd =>
      widget.sources.containsKey(PeerTabIndex.fav) &&
      widget.sources.containsKey(PeerTabIndex.recent);

  String _name(Peer peer) => [peer.alias, peer.hostname, formatID(peer.id)]
      .firstWhere((s) => s.trim().isNotEmpty, orElse: () => peer.id);

  bool _matches(Peer peer, String query) =>
      query.isEmpty ||
      peer.id.toLowerCase().contains(trimID(query)) ||
      [peer.alias, peer.hostname, peer.platform, peer.device_group_name]
          .any((s) => s.toLowerCase().contains(query));

  // Resolve duplicates in the same order as the sidebar. Favorites use the
  // local favorite record for direct connections, never a shared book password.
  Iterable<Peer> _entries() {
    final query = _filter.text.trim().toLowerCase();
    final favorites = widget.sources[PeerTabIndex.fav] ?? const <Peer>[];
    final skip =
        _adding ? favorites.map((p) => p.id).toSet() : const <String>{};
    final records = <String, Peer>{};
    final tabs = _adding || _scoped && _scope == _Scope.recent
        ? const [PeerTabIndex.recent]
        : _favorites
            ? const [PeerTabIndex.fav]
            : _accountList
                ? const [PeerTabIndex.group]
                : const [
                    PeerTabIndex.recent,
                    PeerTabIndex.fav,
                    PeerTabIndex.group,
                    PeerTabIndex.ab
                  ];
    for (final tab in tabs) {
      for (final peer in widget.sources[tab] ?? const <Peer>[]) {
        if (_accountList &&
            widget.ownedIds!.contains(peer.id) != (_scope == _Scope.owned)) {
          continue;
        }
        if (peer.id.isEmpty ||
            peer.id == '...' ||
            peer.id == _localId ||
            skip.contains(peer.id)) continue;
        records[peer.id] = peer;
      }
    }
    if (!_scoped &&
        !widget.favoritesOnly &&
        _localId.isNotEmpty &&
        widget.sources.containsKey(PeerTabIndex.recent)) {
      final local = Peer.fromJson({
        'id': _localId,
        'platform': switch (Theme.of(context).platform) {
          TargetPlatform.windows => 'Windows',
          TargetPlatform.macOS => 'Mac OS',
          TargetPlatform.linux => 'Linux',
          _ => '',
        },
      });
      if (_matches(local, query) ||
          translate('This device').toLowerCase().contains(query)) {
        return [local, ...records.values.where((p) => _matches(p, query))];
      }
    }
    return records.values.where((p) => _matches(p, query));
  }

  Future<void> _favorite(Peer peer, bool add) async {
    if (_saving || !widget.sources.containsKey(PeerTabIndex.fav)) return;
    setState(() => _saving = true);
    try {
      final ids = (await bind.mainGetFav()).toSet();
      if (!mounted || !widget.sources.containsKey(PeerTabIndex.fav)) return;
      final source =
          widget.sources[add ? PeerTabIndex.recent : PeerTabIndex.fav];
      if (source == null || !source.any((p) => p.id == peer.id)) return;
      final changed = add ? ids.add(peer.id) : ids.remove(peer.id);
      if (changed) await bind.mainStoreFav(favs: ids.toList());
      await bind.mainLoadFavPeers();
      if (mounted && add && _adding) setState(_reset);
    } catch (_) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(translate('Failed'))));
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  void _showInfo([Peer? peer]) {
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(
            translate(peer == null ? 'How to add a device' : 'Device details')),
        content: peer == null
            ? Text(
                '${translate('Sign in to LumaPier on your other device, then connect with its ID.')}\n\n${translate(_instructions)}')
            : Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                    Text(_name(peer),
                        maxLines: 2, overflow: TextOverflow.ellipsis),
                    SelectableText('${translate('ID')}   ${formatID(peer.id)}'),
                    if (peer.platform.isNotEmpty)
                      Text('${translate('Platform')}   ${peer.platform}'),
                  ]),
        scrollable: true,
        actions: [
          if (peer != null)
            TextButton(
              onPressed: () => onCopyId(peer.id),
              child: Text(translate('Copy ID')),
            ),
          TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: Text(translate('Close'))),
        ],
      ),
    );
  }

  static const _instructions =
      'After a connection, the device appears in your recent sessions. You can then add it to favorites.';

  Widget _button(IconData icon, String label, VoidCallback action) =>
      IconButton(
        tooltip: translate(label),
        iconSize: 19,
        padding: EdgeInsets.zero,
        constraints: const BoxConstraints.tightFor(width: 36, height: 36),
        onPressed: action,
        icon: Icon(icon),
      );

  Widget _header(bool narrow) {
    final label = _adding
        ? 'Choose a recent device'
        : _favorites
            ? 'Favorite devices'
            : 'All devices';
    return Row(children: [
      if (_adding) _button(Icons.arrow_back, 'Cancel', () => setState(_reset)),
      Expanded(
          child: Text(translate(label),
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                  fontSize: narrow ? 20 : 24, fontWeight: FontWeight.bold))),
      if (!_adding) ...[
        if (_canAdd && _favorites)
          if (narrow)
            _button(Icons.star_outline, 'Add favorite device',
                () => setState(() => _reset(adding: true)))
          else
            Flexible(
                child: OutlinedButton(
              onPressed: () => setState(() => _reset(adding: true)),
              child: Text(translate('Add favorite device'),
                  maxLines: 1, overflow: TextOverflow.ellipsis),
            )),
        if (_accountList && widget.onRefresh != null)
          _button(Icons.refresh_rounded, 'Refresh device', widget.onRefresh!),
        _button(
            _searching ? Icons.close : Icons.search,
            _searching ? 'Close' : 'Search',
            () => setState(() {
                  _searching = !_searching;
                  _filter.clear();
                })),
        _button(
            Icons.view_list_outlined, 'Device library', widget.onOpenLibrary),
      ],
    ]);
  }

  Widget _filters() => SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Row(children: [
          for (final entry in _choices.entries)
            Padding(
              padding: const EdgeInsetsDirectional.only(end: 8),
              child: ChoiceChip(
                label: Text(translate(entry.value)),
                showCheckmark: false,
                selected: _scope == entry.key,
                onSelected: (_) => setState(() {
                  _scope = entry.key;
                  _closed.clear();
                }),
              ),
            ),
        ]),
      );

  Widget _card(Widget child) {
    final theme = Theme.of(context);
    return Material(
      color: theme.brightness == Brightness.dark
          ? const Color(0xff1c2431)
          : Colors.white,
      shape: RoundedRectangleBorder(
          side: BorderSide(color: theme.colorScheme.onSurface.withOpacity(.1)),
          borderRadius: BorderRadius.circular(4)),
      clipBehavior: Clip.antiAlias,
      child: child,
    );
  }

  Widget _tip() => _card(Padding(
        padding: const EdgeInsets.fromLTRB(14, 8, 4, 8),
        child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          const Padding(
              padding: EdgeInsets.only(top: 6),
              child: Icon(Icons.info, size: 19, color: Color(0xff397eff))),
          const SizedBox(width: 10),
          Expanded(
              child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                const SizedBox(height: 6),
                Text(translate('Add another device'),
                    style: const TextStyle(fontWeight: FontWeight.w600)),
                const SizedBox(height: 4),
                Text(
                    translate(
                        'Sign in to LumaPier on your other device, then connect with its ID.'),
                    style: const TextStyle(fontSize: 12)),
                const SizedBox(height: 6),
                OutlinedButton(
                    style: OutlinedButton.styleFrom(
                        visualDensity: VisualDensity.compact),
                    onPressed: () => _showInfo(),
                    child: Text(translate('How to add a device'))),
              ])),
          _button(Icons.close, 'Close', () => setState(() => _hint = false)),
        ]),
      ));

  Widget _menu(Peer peer) => PopupMenuButton<_Choice>(
        tooltip: translate('More'),
        icon: const Icon(Icons.more_horiz, size: 20),
        onSelected: (value) {
          switch (value) {
            case _Choice.details:
              _showInfo(peer);
            case _Choice.copy:
              onCopyId(peer.id);
            case _Choice.remove:
              _favorite(peer, false);
          }
        },
        itemBuilder: (_) => [
          PopupMenuItem(
              value: _Choice.details, child: Text(translate('Device details'))),
          PopupMenuItem(value: _Choice.copy, child: Text(translate('Copy ID'))),
          PopupMenuItem(
              value: _Choice.remove,
              enabled: !_saving,
              child: Text(translate('Remove from Favorites'))),
        ],
      );

  Widget _device(Peer peer, bool compact) {
    final local = peer.id == _localId;
    final label = _name(peer);
    final platform = peer.platform.toLowerCase();
    final icon = switch (platform) {
      'windows' => Icons.window_rounded,
      'mac os' || 'macos' || 'ios' => Icons.apple,
      'android' => Icons.android,
      'linux' => Icons.terminal_rounded,
      _ => Icons.computer_outlined,
    };
    void connect() => connectInPeerTab(context, peer, PeerTabIndex.fav);
    void select() {
      if (local) {
        _showInfo(peer);
      } else if (_adding) {
        _favorite(peer, true);
      } else {
        widget.onSelect(peer);
      }
    }

    return Padding(
      key: ValueKey(peer.id),
      padding: const EdgeInsets.only(bottom: 4),
      child: _card(InkWell(
        onTap: _adding && _saving ? null : select,
        child: Padding(
          padding: EdgeInsets.only(left: compact ? 8 : 16, right: 6),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 56),
            child: Row(children: [
              if (_accountList)
                Padding(
                  padding: const EdgeInsetsDirectional.only(end: 7),
                  child: Tooltip(
                    message: translate(peer.online ? 'Online' : 'Offline'),
                    child: Icon(Icons.circle,
                        size: 8,
                        color: peer.online
                            ? const Color(0xff12b77b)
                            : Colors.grey),
                  ),
                ),
              Container(
                width: compact ? 26 : 32,
                height: compact ? 26 : 32,
                decoration: BoxDecoration(
                    color: const Color(0xff397eff),
                    borderRadius: BorderRadius.circular(5)),
                child: Icon(icon, size: 21, color: Colors.white),
              ),
              SizedBox(width: compact ? 6 : 12),
              Expanded(
                  child: Tooltip(
                      message: {label, formatID(peer.id)}.join('\n'),
                      child: Row(children: [
                        Flexible(
                            child: Text(
                                local && compact
                                    ? translate('This device')
                                    : label,
                                overflow: TextOverflow.ellipsis,
                                style: const TextStyle(fontSize: 14))),
                        if (local && !compact) ...[
                          const SizedBox(width: 8),
                          Flexible(
                              child: Container(
                            padding: const EdgeInsets.symmetric(
                                horizontal: 5, vertical: 1),
                            decoration: BoxDecoration(
                              color: const Color(0xff397eff).withOpacity(.12),
                              borderRadius: BorderRadius.circular(3),
                            ),
                            child: Text(translate('This device'),
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                    fontSize: 12,
                                    color: Theme.of(context).brightness ==
                                            Brightness.dark
                                        ? const Color(0xff8eb9ff)
                                        : const Color(0xff255fb2))),
                          )),
                        ],
                      ]))),
              if (_accountList &&
                  _scope == _Scope.owned &&
                  widget.accountFavoriteIds.contains(peer.id))
                Tooltip(
                  message:
                      "${translate('Account')} · ${translate('Favorite devices')}",
                  child: const Icon(Icons.star_rounded,
                      color: Color(0xffd99518), size: 20),
                ),
              if (_adding)
                _button(Icons.star_outline, 'Add to Favorites', select)
              else if (_favorites) ...[
                if (compact)
                  _button(Icons.desktop_windows, 'Connect', connect)
                else
                  OutlinedButton(
                      onPressed: connect, child: Text(translate('Connect'))),
                _menu(peer),
              ] else ...[
                _button(Icons.info_outline, 'Device details',
                    () => _showInfo(peer)),
                if (!local && !compact)
                  const Icon(Icons.chevron_right, size: 18),
                if (local && !compact) const SizedBox(width: 18),
              ],
            ]),
          ),
        ),
      )),
    );
  }

  Widget _group(String title, int count) {
    final open = !_closed.contains(title);
    return InkWell(
      onTap: () =>
          setState(() => open ? _closed.add(title) : _closed.remove(title)),
      child: SizedBox(
          height: 40,
          child: Row(children: [
            Icon(open ? Icons.keyboard_arrow_down : Icons.keyboard_arrow_right,
                size: 20),
            const SizedBox(width: 8),
            Expanded(
                child: Text('${translate(title)}  $count',
                    overflow: TextOverflow.ellipsis)),
          ])),
    );
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final narrow = box.maxWidth < 485;
        final inset = (box.maxWidth * .12 - 40).clamp(10.0, 40.0).toDouble();
        final compact = box.maxWidth < 370;
        final devices = _entries().toList();
        final groups = <String, List<Peer>>{
          'Computers': [],
          'Mobile devices': []
        };
        if (!_favorites) {
          for (final p in devices) {
            final mobile = const {'android', 'ios', 'ipad os'}
                .contains(p.platform.toLowerCase());
            groups[mobile ? 'Mobile devices' : 'Computers']!.add(p);
          }
        }
        return Center(
            child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 940),
          child: CustomScrollView(
            key: ValueKey((_scope, _favorites, _adding)),
            primary: false,
            slivers: [
              SliverPadding(
                padding: EdgeInsets.fromLTRB(inset, 20, inset, 12),
                sliver: SliverToBoxAdapter(
                    child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                      _header(narrow),
                      if (_scoped && !_adding) _filters(),
                      if (_accountList && widget.loading)
                        const LinearProgressIndicator(minHeight: 2),
                      if (_accountList && widget.error.isNotEmpty)
                        TextButton.icon(
                          onPressed: widget.onRefresh,
                          icon: const Icon(Icons.refresh_rounded),
                          label: Text(widget.error),
                        ),
                      if (_searching) ...[
                        const SizedBox(height: 12),
                        TextField(
                          controller: _filter,
                          autofocus: true,
                          onChanged: (_) => setState(_closed.clear),
                          decoration: InputDecoration(
                              hintText: translate('Search'),
                              prefixIcon: const Icon(Icons.search, size: 18),
                              isDense: true,
                              border: const OutlineInputBorder()),
                        ),
                      ],
                      if (_hint &&
                          !_favorites &&
                          !_searching &&
                          (!_scoped ||
                              _scope == _Scope.owned && devices.isEmpty) &&
                          !widget.loading &&
                          widget.error.isEmpty) ...[
                        const SizedBox(height: 18),
                        if (compact)
                          OutlinedButton(
                            onPressed: () => _showInfo(),
                            child: Text(translate('How to add a device')),
                          )
                        else
                          _tip(),
                      ],
                      if (devices.isEmpty &&
                          !(_accountList &&
                              (widget.loading || widget.error.isNotEmpty)))
                        Padding(
                          padding: const EdgeInsets.all(20),
                          child: Text(
                              translate(_filter.text.isEmpty && _favorites
                                  ? _instructions
                                  : 'No matching devices'),
                              textAlign: TextAlign.center),
                        ),
                    ])),
              ),
              if (_favorites)
                SliverPadding(
                    padding: EdgeInsets.symmetric(horizontal: inset),
                    sliver: SliverList.builder(
                      itemCount: devices.length,
                      itemBuilder: (context, i) => _device(devices[i], compact),
                    ))
              else
                for (final group
                    in groups.entries.where((g) => g.value.isNotEmpty)) ...[
                  SliverPadding(
                      padding: EdgeInsets.symmetric(horizontal: inset),
                      sliver: SliverToBoxAdapter(
                          child: _group(group.key, group.value.length))),
                  if (!_closed.contains(group.key))
                    SliverPadding(
                      padding: EdgeInsets.symmetric(horizontal: inset),
                      sliver: SliverList.builder(
                          itemCount: group.value.length,
                          itemBuilder: (context, i) =>
                              _device(group.value[i], compact)),
                    ),
                ],
              const SliverToBoxAdapter(child: SizedBox(height: 24)),
            ],
          ),
        ));
      });
}
