import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/peer_tab_page.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/desktop/pages/desktop_tab_page.dart';
import 'package:flutter_hbb/models/peer_model.dart';
import 'package:flutter_hbb/models/peer_tab_model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:get/get.dart';

import 'device_sidebar.dart';
import 'lumapier_device_detail.dart';
import 'lumapier_directory.dart';
import 'main_window.dart';

typedef HomeDevice = ({Peer peer, PeerTabIndex tab});

// Keep recent order, but open a matching address-book entry in the context
// of the current book. Never apply one book's connection options to another.
List<HomeDevice> homeDevices(Map<PeerTabIndex, List<Peer>> sources,
    {String? selectedId}) {
  final devices = <String, HomeDevice>{};
  for (final tab in const [
    PeerTabIndex.recent,
    PeerTabIndex.fav,
    PeerTabIndex.group,
    PeerTabIndex.ab,
  ]) {
    for (final peer in sources[tab] ?? const <Peer>[]) {
      if (peer.id.isEmpty || peer.id == '...') continue;
      if (devices.length < 8 ||
          devices.containsKey(peer.id) ||
          peer.id == selectedId) {
        devices[peer.id] = (peer: peer, tab: tab);
      }
    }
  }
  if (devices.length > 8) {
    // A directory selection outside the most recent eight stays visible.
    return [devices[selectedId]!, ...devices.values.take(7)];
  }
  return devices.values.toList(growable: false);
}

class LumaPierDeviceWorkspace extends StatefulWidget {
  final Widget assistance;
  final Widget notices;

  const LumaPierDeviceWorkspace({
    super.key,
    required this.assistance,
    required this.notices,
  });

  @override
  State<LumaPierDeviceWorkspace> createState() => _DeviceWorkspaceState();
}

class _DeviceWorkspaceState extends State<LumaPierDeviceWorkspace>
    with WidgetsBindingObserver {
  final _tabs = gFFI.peerTabModel;
  late final _models = Listenable.merge([
    _tabs,
    gFFI.recentPeersModel,
    gFFI.favoritePeersModel,
    gFFI.groupModel.peersModel,
  ]);
  bool _showLibrary = false;
  HomeSection? _section;
  String? _selectedId;
  PeerTabIndex? _selectedTab;
  String? _lastAccount;
  Timer? _refresh;
  List<String> _ids = const [];
  bool _active = true;
  bool _publicServer = true;
  int _queries = 0;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    final tabs = _allowedTabs;
    if (tabs.contains(PeerTabIndex.recent.index)) bind.mainLoadRecentPeers();
    if (tabs.contains(PeerTabIndex.fav.index)) bind.mainLoadFavPeers();
    bind.mainIsUsingPublicServer().then((value) {
      if (mounted) {
        _publicServer = value;
        _scheduleRefresh(immediate: _queries == 0);
      }
    });
  }

  List<int> get _allowedTabs {
    final visible = _tabs.visibleEnabledOrderedIndexs;
    if (!isOptionFixed(kOptionPeerTabIndex)) return visible;
    return visible.where((index) => index == _tabs.currentTab).toList();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _active = state == AppLifecycleState.resumed;
    if (_active) _queries = 0;
    _scheduleRefresh(immediate: _active);
  }

  void _scheduleRefresh({bool immediate = false}) {
    _refresh?.cancel();
    if (!_active || _ids.isEmpty || (_publicServer && _queries >= 3)) return;
    _refresh = Timer(
        immediate
            ? const Duration(milliseconds: 250)
            : Duration(seconds: _publicServer ? 20 : 6), () {
      if (!mounted) return;
      // In the embedded settings view the device list is still visible.
      if (context.getInheritedWidgetOfExactType<MainWindowPanelScope>() !=
              null ||
          isInHomePage()) {
        bind.queryOnlines(ids: _ids);
        _queries++;
      }
      _scheduleRefresh();
    });
  }

  @override
  void dispose() {
    _refresh?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  // Keep the directory's context menu reachable when the user has hidden
  // every tab. A managed policy can still lock it completely.
  bool get _canRestoreTabs =>
      !isOptionFixed(kOptionPeerTabVisible) &&
      !isOptionFixed(kOptionPeerTabIndex);

  void _refreshDevices() {
    if (!mounted) return;
    final tabs = _allowedTabs;
    if (tabs.contains(PeerTabIndex.recent.index)) bind.mainLoadRecentPeers();
    if (tabs.contains(PeerTabIndex.fav.index)) bind.mainLoadFavPeers();
    if (gFFI.userModel.isLogin) {
      if (tabs.contains(PeerTabIndex.group.index)) gFFI.groupModel.refresh();
    }
    _queries = 0;
    _scheduleRefresh(immediate: true);
  }

  void _navigate(HomeSection section, [String? id, PeerTabIndex? tab]) {
    FocusScope.of(context).unfocus();
    MainWindowPanelScope.dismiss(context);
    if (_tabs.multiSelectionMode) _tabs.setMultiSelectionMode(false);
    setState(() {
      _section = section;
      _showLibrary = false;
      _selectedId = id;
      _selectedTab = tab;
    });
  }

  void _openLibrary(HomeSection section) {
    final visible = _allowedTabs;
    if (visible.isEmpty) return;
    final next = section == HomeSection.favorites
        ? PeerTabIndex.fav.index
        : visible.firstWhere((i) => i != PeerTabIndex.fav.index,
            orElse: () => visible.first);
    if (!visible.contains(next)) return;
    FocusScope.of(context).unfocus();
    if (next != _tabs.currentTab) {
      _tabs.setCurrentTabCachedPeers([]);
      _tabs.setCurrentTab(next);
    }
    if (next == PeerTabIndex.ab.index) {
      gFFI.abModel.pullAb(force: null, quiet: false);
    }
    if (next == PeerTabIndex.group.index) {
      gFFI.groupModel.pull(force: false);
    }
    setState(() => _showLibrary = true);
  }

  Widget _library(HomeSection section, bool showBack) => Padding(
        padding: const EdgeInsets.only(left: 16, top: 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (showBack)
              TextButton.icon(
                onPressed: () => _navigate(section),
                icon: const Icon(Icons.arrow_back_rounded, size: 18),
                label: Text(translate(section == HomeSection.favorites
                    ? 'Favorite devices'
                    : 'All devices')),
              ),
            const Expanded(child: PeerTabPage()),
          ],
        ),
      );

  Widget _content(HomeSection section, HomeDevice? device,
      Map<PeerTabIndex, List<Peer>> sources, bool emptyTabs) {
    if (section == HomeSection.device && device != null) {
      final id = device.peer.id;
      final favorite =
          sources[PeerTabIndex.fav]?.any((p) => p.id == id) ?? false;
      final local =
          sources[PeerTabIndex.recent]?.any((p) => p.id == id) ?? false;
      return LumaPierDeviceDetail(
        peer: device.peer,
        tab: device.tab,
        isFavorite: sources.containsKey(PeerTabIndex.fav) && (local || favorite)
            ? favorite
            : null,
        hasLocalRecord: local,
        onRefresh: _refreshDevices,
      );
    }
    if (_showLibrary || emptyTabs) return _library(section, !emptyTabs);
    return LumaPierDirectory(
      sources: sources,
      favoritesOnly: section == HomeSection.favorites,
      ownedIds: sources.containsKey(PeerTabIndex.group)
          ? gFFI.groupModel.ownedIds.toSet()
          : null,
      accountFavoriteIds: gFFI.groupModel.accountFavoriteIds.toSet(),
      loading: gFFI.groupModel.groupLoading.value,
      error: gFFI.userModel.networkError.isNotEmpty
          ? translate('pull_group_failed_tip')
          : gFFI.groupModel.groupLoadError.value,
      onRefresh: _refreshDevices,
      onSelect: (peer) {
        for (final entry in sources.entries) {
          if (entry.value.any((p) => identical(p, peer))) {
            _navigate(HomeSection.device, peer.id, entry.key);
            return;
          }
        }
      },
      onOpenLibrary: () => _openLibrary(section),
    );
  }

  Widget _pages(
      BuildContext context,
      Widget? panel,
      HomeSection section,
      HomeDevice? device,
      Map<PeerTabIndex, List<Peer>> sources,
      bool emptyTabs) {
    // The assistance page owns the desktop listener and ID editors. Keep
    // it mounted, with focus and tickers disabled while another page is open.
    final workspace = MainWindowPages(
      selected: section == HomeSection.assist ? 0 : 1,
      pages: [
        Focus(
          canRequestFocus: false,
          onFocusChange: (focused) {
            if (focused) _section ??= HomeSection.assist;
          },
          child: widget.assistance,
        ),
        if (section != HomeSection.assist)
          TweenAnimationBuilder<double>(
            key: ValueKey((section, device?.peer.id, _showLibrary)),
            tween: Tween(begin: 0, end: 1),
            duration: MediaQuery.disableAnimationsOf(context)
                ? Duration.zero
                : const Duration(milliseconds: 170),
            curve: Curves.easeOutCubic,
            builder: (context, t, child) => Opacity(opacity: t, child: child),
            child: _content(section, device, sources, emptyTabs),
          ),
      ],
    );
    return MainWindowPages(
      selected: panel == null ? 0 : 1,
      pages: [workspace, if (panel != null) panel],
    );
  }

  @override
  Widget build(BuildContext context) {
    final panel = MainWindowPanelScope.maybeOf(context);
    final dark = Theme.of(context).brightness == Brightness.dark;
    return AnimatedBuilder(
      animation: _models,
      builder: (context, _) => Obx(() {
        final loggedIn = gFFI.userModel.isLogin;
        final account = gFFI.userModel.userName.value;
        if (_lastAccount != account) {
          _lastAccount = account;
          _selectedId = null;
          _selectedTab = null;
          _showLibrary = false;
          _section = null;
        }
        final tabs = _allowedTabs;
        final favorites = tabs.contains(PeerTabIndex.fav.index);
        final showAll = tabs.any((i) => i != PeerTabIndex.fav.index) ||
            tabs.isEmpty && _canRestoreTabs;
        final sources = {
          if (tabs.contains(PeerTabIndex.recent.index))
            PeerTabIndex.recent: gFFI.recentPeersModel.peers,
          if (favorites) PeerTabIndex.fav: gFFI.favoritePeersModel.peers,
          if (loggedIn && tabs.contains(PeerTabIndex.group.index))
            PeerTabIndex.group: gFFI.groupModel.peers,
        };
        final scoped = sources.containsKey(PeerTabIndex.group);
        final primary = scoped ? PeerTabIndex.group : PeerTabIndex.recent;
        final devices = homeDevices({
          primary: scoped
              ? gFFI.groupModel.ownedPeers.toList()
              : sources[primary] ?? const <Peer>[],
        }, selectedId: _selectedId);
        final ids = devices.map((d) => d.peer.id).toList(growable: false);
        if (!listEquals(ids, _ids)) {
          _ids = ids;
          _queries = 0;
          _scheduleRefresh(immediate: true);
        }

        final selectedTab = _selectedTab ?? primary;
        final selected =
            sources[selectedTab]?.firstWhereOrNull((p) => p.id == _selectedId);
        final HomeDevice? current = _section == null
            ? (devices.isEmpty ? null : devices.first)
            : selected == null
                ? null
                : (peer: selected, tab: selectedTab);
        var section = _section ?? HomeSection.device;
        if (section == HomeSection.device && current == null ||
            section == HomeSection.all && !showAll ||
            section == HomeSection.favorites && !favorites) {
          section = scoped && showAll ? HomeSection.all : HomeSection.assist;
        }
        final pages =
            _pages(context, panel, section, current, sources, tabs.isEmpty);
        return LayoutBuilder(builder: (context, box) {
          final width = box.maxWidth < 580
              ? 60.0
              : (box.maxWidth * .26).clamp(176.0, 240.0).toDouble();
          return ColoredBox(
            color: mainWindowBackground(context),
            child: Row(children: [
              SizedBox(
                width: width,
                child: DeviceSidebar(
                  heading: scoped ? 'My devices' : 'Recent sessions',
                  translate: translate,
                  devices: [
                    for (final device in devices)
                      (
                        id: device.peer.id,
                        name: [
                          device.peer.alias,
                          device.peer.hostname,
                          device.peer.id
                        ].firstWhere((value) => value.trim().isNotEmpty,
                            orElse: () => device.peer.id),
                        platform: device.peer.platform,
                        online: device.peer.online,
                      )
                  ],
                  selectedId: current?.peer.id,
                  section: panel == null ? section : HomeSection.settings,
                  showFavorites: favorites,
                  showAll: showAll,
                  onSelect: _navigate,
                  onSettings: bind.isDisableSettings()
                      ? null
                      : DesktopTabPage.onAddSetting,
                  notices:
                      width >= 160 ? widget.notices : const SizedBox.shrink(),
                ),
              ),
              Expanded(
                  child: Container(
                clipBehavior: Clip.antiAlias,
                decoration: BoxDecoration(
                  color:
                      dark ? const Color(0xff101621) : const Color(0xfff8fafc),
                  borderRadius:
                      const BorderRadius.only(topLeft: Radius.circular(9)),
                  border: Border.all(
                      color: Theme.of(context).dividerColor.withOpacity(.1)),
                ),
                child: Column(children: [
                  if (width < 160)
                    ConstrainedBox(
                      constraints:
                          BoxConstraints(maxHeight: box.maxHeight * .32),
                      child: SingleChildScrollView(
                          primary: false, child: widget.notices),
                    ),
                  Expanded(child: pages),
                ]),
              )),
            ]),
          );
        });
      }),
    );
  }
}
