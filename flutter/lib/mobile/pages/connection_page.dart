import 'dart:async';

import 'package:auto_size_text_field/auto_size_text_field.dart';
import 'package:flutter/material.dart';
import 'package:flutter_hbb/common/formatter/id_formatter.dart';
import 'package:flutter_hbb/common/widgets/connection_page_title.dart';
import 'package:flutter_hbb/models/state_model.dart';
import 'package:get/get.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';
import 'package:flutter_hbb/models/peer_model.dart';

import '../../common.dart';
import '../../common/widgets/peer_tab_page.dart';
import '../../common/widgets/peer_card.dart' show connectInPeerTab;
import '../../desktop/widgets/lumapier_directory.dart';
import '../../models/peer_tab_model.dart';
import '../../common/widgets/autocomplete.dart';
import '../../consts.dart';
import '../../models/model.dart';
import '../../models/platform_model.dart';
import '../widgets/mobile_assistance.dart';
import '../widgets/mobile_home.dart';
import '../widgets/mobile_palette.dart';
import 'home_page.dart';
import 'mobile_viewer_web.dart'
    if (dart.library.io) 'mobile_viewer_native.dart';

/// Connection page for connecting to a remote peer.
class ConnectionPage extends StatefulWidget implements PageShape {
  ConnectionPage({
    super.key,
    required this.appBarActions,
    this.assistance,
    this.onAssist,
    this.onShare,
  });

  // Web keeps its combined ID entry and device directory.
  final bool? assistance;
  final VoidCallback? onAssist;
  final VoidCallback? onShare;

  @override
  final icon = const Icon(Icons.connected_tv);

  @override
  final title = translate("Connection");

  @override
  final List<Widget> appBarActions;

  @override
  State<ConnectionPage> createState() => _ConnectionPageState();
}

/// State for the connection page.
class _ConnectionPageState extends State<ConnectionPage> {
  /// Controller for the id input bar.
  final _idController = IDTextEditingController();
  final RxBool _idEmpty = true.obs;

  final FocusNode _idFocusNode = FocusNode();
  final TextEditingController _idEditingController = TextEditingController();

  final AllPeersLoader _allPeersLoader = AllPeersLoader();
  bool _library = false;
  String _localId = "";
  String? _directoryAccount;
  late final _directoryModels = Listenable.merge([
    gFFI.peerTabModel,
    gFFI.recentPeersModel,
    gFFI.favoritePeersModel,
    gFFI.groupModel.peersModel,
  ]);

  StreamSubscription? _uniLinksSubscription;

  // https://github.com/flutter/flutter/issues/157244
  Iterable<Peer> _autocompleteOpts = [];

  _ConnectionPageState() {
    if (!isWeb) _uniLinksSubscription = listenUniLinks();
    _idController.addListener(() {
      _idEmpty.value = _idController.text.isEmpty;
    });
    Get.put<IDTextEditingController>(_idController);
  }

  @override
  void initState() {
    super.initState();
    _allPeersLoader.init(setState);
    if (widget.assistance != null) {
      _reloadLocalPeers();
      if (!bind.isOutgoingOnly()) _loadLocalId();
    }
    _idFocusNode.addListener(onFocusChanged);
    if (_idController.text.isEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) async {
        final lastRemoteId = await bind.mainGetLastRemoteId();
        if (!mounted ||
            _idFocusNode.hasFocus ||
            _idController.text.isNotEmpty) {
          return;
        }
        if (lastRemoteId != _idController.id) {
          setState(() {
            _idController.id = lastRemoteId;
          });
        }
      });
    }
    Get.put<TextEditingController>(_idEditingController);
  }

  @override
  Widget build(BuildContext context) {
    if (widget.assistance != null) {
      return widget.assistance! ? _assistance() : _overview();
    }
    Provider.of<FfiModel>(context);
    return CustomScrollView(
      slivers: [
        SliverList(
            delegate: SliverChildListDelegate([
          if (!bind.isCustomClient() && !isIOS)
            Obx(() => _buildUpdateUI(stateGlobal.updateUrl.value)),
          _buildRemoteIDTextField(),
        ])),
        SliverFillRemaining(
          hasScrollBody: true,
          child: AnimatedBuilder(
            animation: _directoryModels,
            builder: (_, __) => Obx(() => _devices(setState)),
          ),
        )
      ],
    ).marginOnly(top: 2, left: 10, right: 10);
  }

  bool _enabled(PeerTabIndex tab) {
    final tabs = gFFI.peerTabModel;
    return tabs.visibleEnabledOrderedIndexs.contains(tab.index) &&
        (!isOptionFixed(kOptionPeerTabIndex) || tabs.currentTab == tab.index);
  }

  void _reloadLocalPeers() {
    if (_enabled(PeerTabIndex.recent)) bind.mainLoadRecentPeers();
    if (_enabled(PeerTabIndex.fav)) bind.mainLoadFavPeers();
  }

  Future<void> _loadLocalId() async {
    try {
      final id = await bind.mainGetMyId();
      if (mounted && id.isNotEmpty) setState(() => _localId = id);
    } catch (_) {
      // Reading local service details is optional for outgoing connections.
    }
  }

  Widget _devices(StateSetter updateDirectory) {
    final user = gFFI.userModel;
    final account = user.userName.value;
    if (_directoryAccount != account) {
      _directoryAccount = account;
      _library = false;
      if (account.isNotEmpty && _enabled(PeerTabIndex.group)) {
        if (_enabled(PeerTabIndex.recent)) bind.mainLoadRecentPeers();
        if (_enabled(PeerTabIndex.fav)) bind.mainLoadFavPeers();
      }
    }
    if (account.isEmpty || !_enabled(PeerTabIndex.group)) {
      return const PeerTabPage();
    }
    if (_library) {
      return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        TextButton.icon(
          onPressed: () => updateDirectory(() => _library = false),
          icon: const Icon(Icons.arrow_back_rounded),
          label: Text(translate('My devices')),
        ),
        const Expanded(child: PeerTabPage()),
      ]);
    }
    final group = gFFI.groupModel;
    final sources = {
      PeerTabIndex.group: group.peers,
      if (_enabled(PeerTabIndex.recent))
        PeerTabIndex.recent: gFFI.recentPeersModel.peers,
      if (_enabled(PeerTabIndex.fav))
        PeerTabIndex.fav: gFFI.favoritePeersModel.peers,
    };
    return LumaPierDirectory(
      key: ValueKey(account),
      sources: sources,
      ownedIds: group.ownedIds.toSet(),
      accountFavoriteIds: group.accountFavoriteIds.toSet(),
      loading: group.groupLoading.value,
      error: user.networkError.isNotEmpty
          ? translate('pull_group_failed_tip')
          : group.groupLoadError.value,
      onRefresh: group.refresh,
      favoritesOnly: false,
      inlineFavorites: true,
      onOpenLibrary: () => updateDirectory(() => _library = true),
      onSelect: (peer) {
        if (!mounted || user.userName.value != account) return;
        for (final entry in sources.entries) {
          if (entry.value.any((p) => identical(p, peer))) {
            connectInPeerTab(context, peer, entry.key);
            return;
          }
        }
      },
    );
  }

  void _openLibrary() {
    _library = false;
    Navigator.of(context).push(MaterialPageRoute<void>(
      builder: (routeContext) => Scaffold(
        appBar: AppBar(title: Text(translate('All devices'))),
        body: SafeArea(
          child: StatefulBuilder(
            builder: (_, updateDirectory) => AnimatedBuilder(
              animation: _directoryModels,
              builder: (_, __) => Obx(() => _devices(updateDirectory)),
            ),
          ),
        ),
      ),
    ));
  }

  Widget _shareService({bool activeOnly = false}) {
    final server = gFFI.serverModel;
    return AnimatedBuilder(
      animation: server,
      builder: (context, _) {
        if (activeOnly && !server.isStart) return const SizedBox.shrink();
        return Padding(
          padding: const EdgeInsets.only(bottom: 10),
          child: MobileAction(
            icon: Icons.mobile_screen_share_rounded,
            title: translate('Share screen'),
            onTap: widget.onShare!,
            subtitle: translate(server.isStart
                ? 'Service is running'
                : 'Service is not running'),
            trailing: !server.isStart
                ? null
                : IconButton(
                    icon: const Icon(Icons.stop_circle_outlined),
                    tooltip: translate('Stop service'),
                    color: Theme.of(context).colorScheme.error,
                    onPressed: () {
                      // Never start sharing from the stop shortcut on a stale frame.
                      if (server.isStart) server.toggleService();
                    },
                  ),
          ),
        );
      },
    );
  }

  List<Peer> _shortcuts(PeerTabIndex tab) {
    if (!_enabled(tab)) return const [];
    final peers = tab == PeerTabIndex.fav
        ? gFFI.favoritePeersModel.peers
        : gFFI.recentPeersModel.peers;
    return peers
        .where((peer) =>
            peer.id.isNotEmpty && peer.id != '...' && peer.id != _localId)
        .toList();
  }

  Future<void> _pickPeer(PeerTabIndex tab, String title) async {
    final colors = MobilePalette.of(context);
    _idFocusNode.unfocus();
    final account = gFFI.userModel.userName.value;
    final selected = await showModalBottomSheet<Peer>(
      context: context,
      useSafeArea: true,
      backgroundColor: colors.surface,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(20)),
      ),
      builder: (sheet) => SafeArea(
        top: false,
        child: AnimatedBuilder(
          animation: _directoryModels,
          builder: (_, __) {
            final peers = _shortcuts(tab);
            return Column(mainAxisSize: MainAxisSize.min, children: [
              MobileHeader(
                title: title,
                actions: [
                  IconButton(
                      icon: const Icon(Icons.close_rounded),
                      tooltip: translate('Close'),
                      onPressed: () => Navigator.of(sheet).pop()),
                ],
              ),
              Flexible(
                child: ListView.builder(
                  shrinkWrap: true,
                  itemCount: peers.length,
                  itemBuilder: (_, index) {
                    final peer = peers[index];
                    final name =
                        peer.alias.isEmpty ? peer.hostname : peer.alias;
                    return ListTile(
                      title: Text(name.isEmpty ? formatID(peer.id) : name,
                          maxLines: 1, overflow: TextOverflow.ellipsis),
                      subtitle: name.isEmpty ? null : Text(formatID(peer.id)),
                      trailing:
                          Icon(Icons.north_west_rounded, color: colors.muted),
                      onTap: () => Navigator.of(sheet).pop(peer),
                    );
                  },
                ),
              ),
            ]);
          },
        ),
      ),
    );
    if (!mounted ||
        selected == null ||
        account != gFFI.userModel.userName.value ||
        !_shortcuts(tab).any((peer) => identical(peer, selected))) return;
    // Explicit confirmation stays in the form, including for stored favorites.
    _idController.id = selected.id;
    _idEditingController.text = _idController.text;
  }

  Widget _assistance() {
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 640),
        child: ListView(
          key: const PageStorageKey('mobile-assistance'),
          padding: EdgeInsets.zero,
          keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
          children: [
            MobileHeader(
              title: translate('Remote assistance'),
              actions: widget.appBarActions,
            ),
            Padding(
              padding: EdgeInsets.symmetric(horizontal: _inset),
              child: Column(
                children: [
                  AnimatedBuilder(
                    animation: _directoryModels,
                    builder: (_, field) => MobileAssistance(
                      title: translate('Control a partner device'),
                      // Preserve the protocol name across customized client brands.
                      description: translate(
                              "Enter the partner's %protocol% ID and follow the prompts.")
                          .replaceAll('%protocol%', 'RustDesk'),
                      fieldLabel: translate('Partner device ID'),
                      label: translate('Start assistance'),
                      controller: _idController,
                      field: field!,
                      onConnect: onConnect,
                      shortcuts: [
                        for (final entry in const {
                          PeerTabIndex.recent: 'Recent connections',
                          PeerTabIndex.fav: 'Favorite devices',
                        }.entries)
                          if (_shortcuts(entry.key).isNotEmpty)
                            TextButton(
                              style: TextButton.styleFrom(
                                  foregroundColor:
                                      MobilePalette.of(context).primary),
                              onPressed: () =>
                                  _pickPeer(entry.key, translate(entry.value)),
                              child: Text(translate(entry.value),
                                  style: const TextStyle(
                                      fontSize: 13,
                                      fontWeight: FontWeight.w400)),
                            ),
                      ],
                    ),
                    child: _buildRemoteIDTextField(),
                  ),
                  if (widget.onShare != null) ...[
                    const SizedBox(height: 12),
                    _shareService(),
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  double get _inset => MediaQuery.sizeOf(context).shortestSide >= 600 ? 24 : 16;

  Widget _overview() {
    final colors = MobilePalette.of(context);
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 1080),
        child: Column(
          children: [
            MobileHeader(
              title: translate('My devices'),
              actions: [
                IconButton(
                  tooltip: translate('All devices'),
                  icon: const Icon(Icons.grid_view_rounded),
                  onPressed: _openLibrary,
                ),
                ...widget.appBarActions,
              ],
            ),
            Expanded(
              child: RefreshIndicator(
                color: colors.primary,
                onRefresh: () async {
                  _reloadLocalPeers();
                  if (gFFI.userModel.isLogin && _enabled(PeerTabIndex.group)) {
                    await gFFI.groupModel.refresh();
                  }
                },
                child: AnimatedBuilder(
                  animation: _directoryModels,
                  builder: (_, __) => Obx(_deviceList),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _deviceList() {
    final colors = MobilePalette.of(context);
    final user = gFFI.userModel;
    final account = user.userName.value;
    final group = gFFI.groupModel;
    final showOwned = account.isNotEmpty && _enabled(PeerTabIndex.group);
    final loading = showOwned && group.groupLoading.value;
    final error = !showOwned
        ? ''
        : user.networkError.isNotEmpty
            ? translate('pull_group_failed_tip')
            : group.groupLoadError.value;
    final seen = {'', '...', _localId};
    List<Peer> unique(Iterable<Peer> items) =>
        items.where((peer) => seen.add(peer.id)).toList(growable: false);

    // Keep owned, local history and shared directory records separate.
    // A history item alone never implies account ownership or presence.
    final owned = showOwned ? unique(group.ownedPeers) : <Peer>[];
    final online = <Peer>[], offline = <Peer>[];
    for (final peer in owned) {
      (peer.online ? online : offline).add(peer);
    }
    final favorites = _enabled(PeerTabIndex.fav)
        ? gFFI.favoritePeersModel.peers
        : const <Peer>[];
    final stars = {
      if (showOwned) ...group.accountFavoriteIds,
      for (final peer in favorites) peer.id,
    };
    final recent = _enabled(PeerTabIndex.recent)
        ? unique(gFFI.recentPeersModel.peers)
        : <Peer>[];
    final saved = unique(favorites);

    List<Widget> section(String title, List<Peer> peers, PeerTabIndex tab) {
      if (peers.isEmpty) return const [];
      return [
        MobileDeviceGroup(
            key: ValueKey(title),
            title: translate(title),
            count: peers.length,
            initiallyExpanded: title != 'Offline devices' || online.isEmpty,
            grid: MobileDeviceGrid(
                count: peers.length,
                itemBuilder: (context, index, vertical) {
                  final peer = peers[index];
                  final id = formatID(peer.id);
                  final name = [peer.alias, peer.hostname, id].firstWhere(
                      (text) => text.trim().isNotEmpty,
                      orElse: () => peer.id);
                  return MobileDeviceTile(
                    key: ValueKey(peer.id),
                    seed: peer.id.hashCode,
                    vertical: vertical,
                    name: name,
                    subtitle: name == id ? peer.platform : id,
                    online: peer.online
                        ? translate('Online')
                        : tab == PeerTabIndex.group
                            ? ''
                            : null,
                    favorite: stars.contains(peer.id),
                    platform: switch (peer.platform.toLowerCase()) {
                      'windows' => Icons.window_rounded,
                      'android' => Icons.android_rounded,
                      'ios' => Icons.phone_iphone_rounded,
                      'mac os' || 'macos' => Icons.laptop_mac_rounded,
                      _ => Icons.computer_rounded,
                    },
                    onTap: () {
                      if (!mounted ||
                          user.userName.value != account ||
                          !_enabled(tab)) return;
                      final current = switch (tab) {
                        PeerTabIndex.group => group.ownedPeers,
                        PeerTabIndex.fav => gFFI.favoritePeersModel.peers,
                        PeerTabIndex.recent => gFFI.recentPeersModel.peers,
                        _ => const <Peer>[],
                      };
                      if (current.any((p) => identical(peer, p))) {
                        connectInPeerTab(context, peer, tab);
                      }
                    },
                  );
                })),
      ];
    }

    final viewer = desktopViewerBuilder;
    final empty = owned.isEmpty && recent.isEmpty && saved.isEmpty;
    return CustomScrollView(
      key: PageStorageKey('mobile-devices-$account'),
      physics: const AlwaysScrollableScrollPhysics(),
      slivers: [
        SliverPadding(
          padding: EdgeInsets.fromLTRB(_inset, 0, _inset, 24),
          sliver: SliverMainAxisGroup(slivers: [
            SliverToBoxAdapter(
              child: Column(
                children: [
                  if (!bind.isCustomClient() && !isIOS)
                    Obx(() => _buildUpdateUI(stateGlobal.updateUrl.value)),
                  if (widget.onShare != null) _shareService(activeOnly: true),
                  if (viewer != null &&
                      (isAndroid || isIOS) &&
                      !bind.isDisableAccount())
                    MobileAction(
                      icon: Icons.desktop_windows_outlined,
                      title: translate('View a Windows PC'),
                      subtitle: translate('Same site account · View only'),
                      onTap: () => Navigator.of(context)
                          .push(MaterialPageRoute<void>(builder: viewer)),
                    ),
                  if (loading)
                    const Padding(
                      padding: EdgeInsets.symmetric(vertical: 10),
                      child: LinearProgressIndicator(minHeight: 2),
                    ),
                  if (error.isNotEmpty)
                    Padding(
                      padding: const EdgeInsets.only(top: 10),
                      child: MobileAction(
                        icon: Icons.refresh_rounded,
                        title: translate('Retry'),
                        subtitle: error,
                        onTap: group.refresh,
                      ),
                    ),
                  if (empty && !loading && widget.onAssist != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 10),
                      child: MobileAction(
                        icon: Icons.swap_horiz_rounded,
                        title: translate('Start assistance'),
                        subtitle: 'RustDesk · ${translate('Enter Remote ID')}',
                        onTap: widget.onAssist!,
                      ),
                    ),
                ],
              ),
            ),
            ...section('Online devices', online, PeerTabIndex.group),
            ...section('Offline devices', offline, PeerTabIndex.group),
            ...section('Recent connections', recent, PeerTabIndex.recent),
            ...section('Favorite devices', saved, PeerTabIndex.fav),
            SliverToBoxAdapter(
              child: Padding(
                padding: const EdgeInsets.only(top: 10),
                child: TextButton.icon(
                  icon: const Icon(Icons.grid_view_rounded, size: 16),
                  label: Text(translate('All devices')),
                  style: TextButton.styleFrom(foregroundColor: colors.primary),
                  onPressed: _openLibrary,
                ),
              ),
            ),
          ]),
        ),
      ],
    );
  }

  /// Callback for the connect button.
  /// Connects to the selected peer.
  void onConnect() {
    final id = _idController.id;
    if (id.isEmpty) return;
    _idFocusNode.unfocus();
    connect(context, id);
  }

  void onFocusChanged() {
    _idEmpty.value = _idEditingController.text.isEmpty;
    if (_idFocusNode.hasFocus) {
      if (_allPeersLoader.needLoad) {
        _allPeersLoader.getAllPeers();
      }

      final textLength = _idEditingController.value.text.length;
      // Select all to facilitate removing text, just following the behavior of address input of chrome.
      _idEditingController.selection =
          TextSelection(baseOffset: 0, extentOffset: textLength);
    }
  }

  /// UI for software update.
  /// If _updateUrl] is not empty, shows a button to update the software.
  Widget _buildUpdateUI(String updateUrl) {
    return updateUrl.isEmpty
        ? const SizedBox(height: 0)
        : InkWell(
            onTap: () async {
              final url = 'https://rustdesk.com/download';
              // https://pub.dev/packages/url_launcher#configuration
              // https://developer.android.com/training/package-visibility/use-cases#open-urls-custom-tabs
              //
              // `await launchUrl(Uri.parse(url))` can also run if skip
              // 1. The following check
              // 2. `<action android:name="android.support.customtabs.action.CustomTabsService" />` in AndroidManifest.xml
              //
              // But it is better to add the check.
              await launchUrl(Uri.parse(url));
            },
            child: Container(
                alignment: AlignmentDirectional.center,
                width: double.infinity,
                color: Colors.pinkAccent,
                padding: const EdgeInsets.symmetric(vertical: 12),
                child: Text(translate('Download new version'),
                    style: const TextStyle(
                        color: Colors.white, fontWeight: FontWeight.bold))));
  }

  Widget _autocomplete(double menuWidth) {
    final theme = Theme.of(context);
    final accent = connectionAccent(theme);
    final secondary = theme.colorScheme.onSurface.withOpacity(0.65);
    return RawAutocomplete<Peer>(
      optionsBuilder: (TextEditingValue textEditingValue) {
        if (textEditingValue.text == '') {
          _autocompleteOpts = const Iterable<Peer>.empty();
        } else if (_allPeersLoader.peers.isEmpty &&
            !_allPeersLoader.isPeersLoaded) {
          Peer emptyPeer = Peer(
            id: '',
            username: '',
            hostname: '',
            alias: '',
            platform: '',
            tags: [],
            hash: '',
            password: '',
            forceAlwaysRelay: false,
            rdpPort: '',
            rdpUsername: '',
            loginName: '',
            device_group_name: '',
            note: '',
          );
          _autocompleteOpts = [emptyPeer];
        } else {
          String textWithoutSpaces = textEditingValue.text.replaceAll(" ", "");
          if (int.tryParse(textWithoutSpaces) != null) {
            textEditingValue = TextEditingValue(
              text: textWithoutSpaces,
              selection: textEditingValue.selection,
            );
          }
          String textToFind = textEditingValue.text.toLowerCase();

          _autocompleteOpts = _allPeersLoader.peers
              .where((peer) =>
                  peer.id.toLowerCase().contains(textToFind) ||
                  peer.username.toLowerCase().contains(textToFind) ||
                  peer.hostname.toLowerCase().contains(textToFind) ||
                  peer.alias.toLowerCase().contains(textToFind))
              .toList();
          _allPeersLoader.queryOnlines(_autocompleteOpts);
        }
        return _autocompleteOpts;
      },
      focusNode: _idFocusNode,
      textEditingController: _idEditingController,
      fieldViewBuilder: (BuildContext context,
          TextEditingController fieldTextEditingController,
          FocusNode fieldFocusNode,
          VoidCallback onFieldSubmitted) {
        // Directory and presence updates must not reset a composing keyboard.
        if (fieldTextEditingController.text != _idController.text) {
          updateTextAndPreserveSelection(
              fieldTextEditingController, _idController.text);
        }
        if (widget.assistance != null) {
          final colors = MobilePalette.of(context);
          return TextField(
            controller: fieldTextEditingController,
            focusNode: fieldFocusNode,
            autocorrect: false,
            enableSuggestions: false,
            keyboardType: TextInputType.visiblePassword,
            inputFormatters: [IDTextInputFormatter()],
            textInputAction: TextInputAction.go,
            onChanged: (text) => _idController.id = text,
            onSubmitted: (_) => onConnect(),
            style: TextStyle(color: colors.ink, fontSize: 16, height: 1.25),
            cursorColor: colors.primary,
            decoration: InputDecoration(
              filled: true,
              fillColor: colors.subtle,
              contentPadding:
                  const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
              border: OutlineInputBorder(
                borderRadius: BorderRadius.circular(10),
                borderSide: BorderSide.none,
              ),
              enabledBorder: OutlineInputBorder(
                borderRadius: BorderRadius.circular(10),
                borderSide: BorderSide.none,
              ),
              focusedBorder: OutlineInputBorder(
                borderRadius: BorderRadius.circular(10),
                borderSide: BorderSide(color: colors.primary),
              ),
              hintText: translate('Enter Remote ID'),
              hintStyle: TextStyle(fontSize: 15, color: colors.muted),
              suffixIcon: Obx(() => _idEmpty.value
                  ? const SizedBox.shrink()
                  : IconButton(
                      onPressed: () {
                        _idController.clear();
                        fieldTextEditingController.clear();
                        fieldFocusNode.requestFocus();
                      },
                      tooltip: translate('Clear'),
                      icon: Icon(Icons.cancel_rounded,
                          size: 18, color: colors.muted),
                    )),
            ),
          );
        }
        return AutoSizeTextField(
          controller: fieldTextEditingController,
          focusNode: fieldFocusNode,
          minFontSize: 18,
          autocorrect: false,
          enableSuggestions: false,
          keyboardType: TextInputType.visiblePassword,
          // keyboardType: TextInputType.number,
          onChanged: (String text) {
            _idController.id = text;
          },
          style: TextStyle(
            fontFamily: 'WorkSans',
            fontWeight: FontWeight.w600,
            fontSize: 26,
            color: accent,
          ),
          decoration: InputDecoration(
            labelText: translate('Remote ID'),
            filled: false,
            border: InputBorder.none,
            contentPadding: const EdgeInsets.symmetric(vertical: 4),
            labelStyle: TextStyle(
                fontWeight: FontWeight.w500, fontSize: 17, color: secondary),
            floatingLabelStyle: TextStyle(color: accent),
          ),
          inputFormatters: [IDTextInputFormatter()],
          onSubmitted: (_) {
            onConnect();
          },
        );
      },
      onSelected: (option) {
        setState(() {
          _idController.id = option.id;
          FocusScope.of(context).unfocus();
        });
      },
      optionsViewBuilder: (BuildContext context,
          AutocompleteOnSelected<Peer> onSelected, Iterable<Peer> options) {
        options = _autocompleteOpts;
        double maxHeight = options.length * 50;
        if (options.length == 1) {
          maxHeight = 52;
        } else if (options.length == 3) {
          maxHeight = 146;
        } else if (options.length == 4) {
          maxHeight = 193;
        }
        maxHeight = maxHeight.clamp(0, 200);
        return Align(
            alignment: AlignmentDirectional.topStart,
            child: Container(
                decoration: BoxDecoration(
                  boxShadow: [
                    BoxShadow(
                      color: theme.shadowColor.withOpacity(0.16),
                      blurRadius: 12,
                      offset: const Offset(0, 4),
                    ),
                  ],
                ),
                child: ClipRRect(
                    borderRadius: BorderRadius.circular(10),
                    child: Material(
                        color: theme.scaffoldBackgroundColor,
                        child: ConstrainedBox(
                            constraints: BoxConstraints(
                              maxHeight: maxHeight,
                              maxWidth: menuWidth,
                            ),
                            child: _allPeersLoader.peers.isEmpty &&
                                    !_allPeersLoader.isPeersLoaded
                                ? Container(
                                    height: 80,
                                    child: Center(
                                        child: CircularProgressIndicator(
                                      strokeWidth: 2,
                                    )))
                                : ListView(
                                    padding: EdgeInsets.only(top: 5),
                                    children: options
                                        .map((peer) => AutocompletePeerTile(
                                            onSelect: () => onSelected(peer),
                                            peer: peer))
                                        .toList(),
                                  ))))));
      },
    );
  }

  /// UI for the remote ID TextField.
  /// Search for a peer and connect to it if the id exists.
  Widget _buildRemoteIDTextField() {
    if (widget.assistance != null) {
      return LayoutBuilder(
          builder: (_, constraints) => _autocomplete(constraints.maxWidth));
    }
    final theme = Theme.of(context);
    final accent = connectionAccent(theme);
    final secondary = theme.colorScheme.onSurface.withOpacity(0.65);
    final w = Padding(
      padding: const EdgeInsets.symmetric(vertical: 12, horizontal: 2),
      child: ListenableBuilder(
        listenable: _idFocusNode,
        builder: (context, child) => Material(
          color: Color.alphaBlend(
              accent.withOpacity(0.055), theme.scaffoldBackgroundColor),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(16),
            side: _idFocusNode.hasFocus
                ? BorderSide(color: accent, width: 2)
                : BorderSide(color: accent.withOpacity(0.70)),
          ),
          child: Padding(
            padding: const EdgeInsetsDirectional.fromSTEB(16, 10, 10, 10),
            child: child,
          ),
        ),
        child: LayoutBuilder(builder: (context, constraints) {
          final menuWidth = constraints.maxWidth.clamp(0.0, 320.0).toDouble();
          return Row(
            children: <Widget>[
              Expanded(
                child: Padding(
                  padding: const EdgeInsetsDirectional.only(end: 6),
                  child: _autocomplete(menuWidth),
                ),
              ),
              Obx(() => Offstage(
                    offstage: _idEmpty.value,
                    child: IconButton(
                        tooltip: translate('Clear'),
                        onPressed: () {
                          setState(() {
                            _idController.clear();
                          });
                        },
                        icon: Icon(Icons.clear, color: secondary)),
                  )),
              Material(
                color: accent,
                borderRadius: BorderRadius.circular(12),
                clipBehavior: Clip.antiAlias,
                child: IconButton(
                  tooltip: translate('Connect'),
                  constraints:
                      const BoxConstraints.tightFor(width: 48, height: 48),
                  color: theme.scaffoldBackgroundColor,
                  iconSize: 26,
                  icon: const Icon(Icons.arrow_forward),
                  onPressed: onConnect,
                ),
              ),
            ],
          );
        }),
      ),
    );
    final child = Column(children: [
      if (isWebDesktop)
        getConnectionPageTitle(context, true)
            .marginOnly(bottom: 10, top: 15, left: 12),
      w
    ]);
    return Align(
        alignment: Alignment.topCenter,
        child: Container(constraints: kMobilePageConstraints, child: child));
  }

  @override
  void dispose() {
    _uniLinksSubscription?.cancel();
    _idController.dispose();
    _idFocusNode.removeListener(onFocusChanged);
    _allPeersLoader.clear();
    _idFocusNode.dispose();
    _idEditingController.dispose();
    if (Get.isRegistered<IDTextEditingController>()) {
      Get.delete<IDTextEditingController>();
    }
    if (Get.isRegistered<TextEditingController>()) {
      Get.delete<TextEditingController>();
    }
    super.dispose();
  }
}
