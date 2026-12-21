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
    gFFI.abModel.peersModel,
    gFFI.groupModel.peersModel,
  ]);
  final _directory = const PeerTabPage();
  HomeSection? _section;
  String? _selectedId;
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
      if (isInHomePage()) {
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

  void _navigate(HomeSection section, [String? id]) {
    FocusScope.of(context).unfocus();
    if (_tabs.multiSelectionMode) _tabs.setMultiSelectionMode(false);
    if (section == HomeSection.all || section == HomeSection.favorites) {
      final visible = _allowedTabs;
      if (visible.isEmpty) {
        if (section == HomeSection.all && _canRestoreTabs) {
          setState(() {
            _section = section;
            _selectedId = null;
          });
        }
        return;
      }
      final next = section == HomeSection.favorites
          ? PeerTabIndex.fav.index
          : visible.firstWhere((i) => i != PeerTabIndex.fav.index,
              orElse: () => visible.first);
      if (!visible.contains(next)) return;
      if (next != _tabs.currentTab) {
        _tabs.setCurrentTabCachedPeers([]);
        _tabs.setCurrentTab(next);
        if (next == PeerTabIndex.ab.index) {
          gFFI.abModel.pullAb(force: null, quiet: false);
        }
        if (next == PeerTabIndex.group.index) {
          gFFI.groupModel.pull(force: false);
        }
      }
    }
    setState(() {
      _section = section;
      _selectedId = id;
    });
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
        animation: _models,
        builder: (context, _) => Obx(() {
          final loggedIn = gFFI.userModel.isLogin;
          final tabs = _allowedTabs;
          final recent = tabs.contains(PeerTabIndex.recent.index);
          final favorites = tabs.contains(PeerTabIndex.fav.index);
          final devices = homeDevices({
            if (recent) PeerTabIndex.recent: gFFI.recentPeersModel.peers,
            if (favorites) PeerTabIndex.fav: gFFI.favoritePeersModel.peers,
            if (loggedIn && tabs.contains(PeerTabIndex.group.index))
              PeerTabIndex.group: gFFI.groupModel.peers,
            if (loggedIn && tabs.contains(PeerTabIndex.ab.index))
              PeerTabIndex.ab: gFFI.abModel.currentAbPeers,
          }, selectedId: _selectedId);
          final ids = devices.map((d) => d.peer.id).toList(growable: false);
          if (!listEquals(ids, _ids)) {
            _ids = ids;
            _queries = 0;
            _scheduleRefresh(immediate: true);
          }

          final current = _section == null
              ? (devices.isEmpty ? null : devices.first)
              : devices.firstWhereOrNull((d) => d.peer.id == _selectedId);
          var section = _section ?? HomeSection.device;
          if (section == HomeSection.device && current == null) {
            section = HomeSection.assist;
          }
          if (section == HomeSection.favorites || section == HomeSection.all) {
            section = tabs.isEmpty
                ? (_canRestoreTabs ? HomeSection.all : HomeSection.assist)
                : _tabs.currentTab == PeerTabIndex.fav.index
                    ? HomeSection.favorites
                    : HomeSection.all;
          }
          final id = current?.peer.id;
          final favorite =
              favorites && gFFI.favoritePeersModel.peers.any((p) => p.id == id);
          final canFavorite = favorites &&
              (favorite ||
                  recent && gFFI.recentPeersModel.peers.any((p) => p.id == id));
          final dark = Theme.of(context).brightness == Brightness.dark;
          final duration = MediaQuery.disableAnimationsOf(context)
              ? Duration.zero
              : const Duration(milliseconds: 190);

          return LayoutBuilder(builder: (context, box) {
            final width = box.maxWidth < 580
                ? 60.0
                : (box.maxWidth * 0.26).clamp(176.0, 240.0).toDouble();
            return ColoredBox(
              color: mainWindowBackground(context),
              child: Row(children: [
                SizedBox(
                    width: width,
                    child: DeviceSidebar(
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
                      selectedId: id,
                      section: section,
                      showFavorites: favorites,
                      showAll: tabs.any((i) => i != PeerTabIndex.fav.index) ||
                          tabs.isEmpty && _canRestoreTabs,
                      onSelect: _navigate,
                      onSettings: bind.isDisableSettings()
                          ? null
                          : DesktopTabPage.onAddSetting,
                      notices: width >= 160
                          ? widget.notices
                          : const SizedBox.shrink(),
                    )),
                Expanded(
                    child: Container(
                  clipBehavior: Clip.antiAlias,
                  decoration: BoxDecoration(
                    color: dark
                        ? const Color(0xff101621)
                        : const Color(0xfff8fafc),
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
                    Expanded(
                        child: Stack(fit: StackFit.expand, children: [
                      // This page owns the desktop window listener and both ID
                      // editors. Keep them alive without leaving focus offstage.
                      Visibility(
                        visible: section == HomeSection.assist,
                        maintainState: true,
                        child: ExcludeFocus(
                          excluding: section != HomeSection.assist,
                          child: Focus(
                            canRequestFocus: false,
                            onFocusChange: (focused) {
                              if (focused) _section ??= HomeSection.assist;
                            },
                            child: widget.assistance,
                          ),
                        ),
                      ),
                      if (section != HomeSection.assist)
                        TweenAnimationBuilder<double>(
                          key: ValueKey(id),
                          tween: Tween(begin: 0, end: 1),
                          duration: duration,
                          curve: Curves.easeOutCubic,
                          builder: (context, t, child) => Opacity(
                            opacity: t,
                            child: Transform.translate(
                                offset: Offset(0, (1 - t) * 8), child: child),
                          ),
                          child: current == null
                              ? Padding(
                                  padding:
                                      const EdgeInsets.only(left: 16, top: 18),
                                  child: _directory,
                                )
                              : LumaPierDeviceDetail(
                                  peer: current.peer,
                                  tab: current.tab,
                                  isFavorite: canFavorite ? favorite : null,
                                ),
                        ),
                    ])),
                  ]),
                )),
              ]),
            );
          });
        }),
      );
}
