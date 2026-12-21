import 'package:flutter/material.dart';

import '../../common.dart';
import '../../common/formatter/id_formatter.dart';
import '../../common/widgets/peer_card.dart' show connectInPeerTab;
import '../../consts.dart';
import '../../models/peer_model.dart';
import '../../models/peer_tab_model.dart';
import '../../models/platform_model.dart' show bind;
import 'quick_start_panel.dart';

class LumaPierDeviceDetail extends StatelessWidget {
  static const _quickLaunchKey = 'quick-launch';

  const LumaPierDeviceDetail({
    super.key,
    required this.peer,
    this.tab = PeerTabIndex.recent,
    this.isFavorite,
  });

  final Peer peer;
  final PeerTabIndex tab;
  // Null when the device cannot be stored in local favorites.
  final bool? isFavorite;

  Future<void> _toggleFavorite() async {
    try {
      final ids = (await bind.mainGetFav()).toList();
      if (isFavorite == true) {
        ids.remove(peer.id);
      } else if (!ids.contains(peer.id)) {
        ids.add(peer.id);
      }
      await bind.mainStoreFav(favs: ids);
      await bind.mainLoadFavPeers();
      showToast(translate('Successful'));
    } catch (_) {
      showToast(translate('Failed'));
    }
  }

  @override
  Widget build(BuildContext context) {
    // Use the same connection policies and address book credentials as peer cards.
    QuickStartAction action(
            String id, IconData icon, String title, VoidCallback onPressed) =>
        QuickStartAction(
            id: id, icon: icon, label: translate(title), onPressed: onPressed);
    final desktop = action('desktop', Icons.desktop_windows_outlined,
        'Enter desktop', () => connectInPeerTab(context, peer, tab));
    final toolbar = [
      action('files', Icons.drive_file_move_outlined, 'File transfer',
          () => connectInPeerTab(context, peer, tab, isFileTransfer: true)),
      action('view', Icons.smart_display_outlined, 'Watch mode',
          () => connectInPeerTab(context, peer, tab, isViewOnly: true)),
      if (!isTerminalMenuHidden())
        action('terminal', Icons.terminal, 'Terminal',
            () => connectInPeerTab(context, peer, tab, isTerminal: true)),
      if (isDesktop &&
          peer.platform != kPeerPlatformAndroid &&
          !isTcpTunnelingMenuHidden())
        action('tunnel', Icons.settings_ethernet, 'Port forwarding',
            () => connectInPeerTab(context, peer, tab, isTcpTunneling: true)),
    ];
    final more = [
      if (!isViewCameraMenuHidden())
        action('camera', Icons.videocam_outlined, 'View camera',
            () => connectInPeerTab(context, peer, tab, isViewCamera: true)),
      if (isWindows &&
          peer.platform == kPeerPlatformWindows &&
          !isTcpTunnelingMenuHidden())
        action('rdp', Icons.desktop_windows_outlined, 'RDP',
            () => connectInPeerTab(context, peer, tab, isRDP: true)),
      action(
          'approval',
          Icons.front_hand_outlined,
          'Request approval',
          () => connectInPeerTab(context, peer, tab,
              loginMethod: 'request-approval')),
    ];
    final options = [
      action('copy', Icons.copy_outlined, 'Copy ID', () => onCopyId(peer.id)),
      if (isFavorite != null)
        action(
            'favorite',
            isFavorite! ? Icons.star : Icons.star_border,
            isFavorite! ? 'Remove from Favorites' : 'Add to Favorites',
            _toggleFavorite),
    ];
    return LayoutBuilder(builder: (context, constraints) {
      final inset =
          (constraints.maxWidth * .12 - 40).clamp(16.0, 40.0).toDouble();
      return SingleChildScrollView(
        key: ValueKey(peer.id),
        padding: EdgeInsets.fromLTRB(inset, 20, inset, 32),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 860),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _header(context, options),
                const SizedBox(height: 20),
                Material(
                  color: Theme.of(context).brightness == Brightness.dark
                      ? const Color(0xff1c2431)
                      : Colors.white,
                  shape: RoundedRectangleBorder(
                    side: BorderSide(
                      color: Theme.of(context)
                          .colorScheme
                          .onSurface
                          .withOpacity(.12),
                    ),
                    borderRadius: BorderRadius.circular(6),
                  ),
                  clipBehavior: Clip.antiAlias,
                  child: Column(children: [
                    _DesktopCover(action: desktop),
                    _toolbar(context, toolbar, more),
                  ]),
                ),
                const SizedBox(height: 18),
                QuickStartPanel(
                  peerId: peer.id,
                  actions: [desktop, ...toolbar, ...more],
                  localize: translate,
                  read: (id) => bind.mainGetPeerFlutterOptionSync(
                      id: id, k: _quickLaunchKey),
                  write: (id, value) => bind.mainSetPeerFlutterOptionSync(
                      id: id, k: _quickLaunchKey, v: value),
                ),
              ],
            ),
          ),
        ),
      );
    });
  }

  Widget _header(BuildContext context, List<QuickStartAction> options) {
    final name = peer.alias.trim().isNotEmpty
        ? peer.alias
        : peer.hostname.trim().isNotEmpty
            ? peer.hostname
            : formatID(peer.id);
    return Row(children: [
      Container(
        padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
        decoration: BoxDecoration(
          color: Theme.of(context).brightness == Brightness.dark
              ? const Color(0xff293950)
              : const Color(0xff1b1d22),
          borderRadius: BorderRadius.circular(20),
        ),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          Icon(Icons.circle,
              size: 8,
              color: peer.online ? const Color(0xff24efad) : Colors.white54),
          const SizedBox(width: 5),
          Text(translate(peer.online ? 'Online' : 'Offline'),
              style: const TextStyle(color: Colors.white, fontSize: 12)),
        ]),
      ),
      const SizedBox(width: 9),
      Flexible(
        child: Tooltip(
          message: [name, formatID(peer.id)].toSet().join('\n'),
          child: Text(name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                  color: Theme.of(context).colorScheme.onSurface,
                  fontSize: 25,
                  fontWeight: FontWeight.w700)),
        ),
      ),
      SizedBox.square(
        dimension: 36,
        child: _menu(context, Icons.more_vert, options),
      ),
    ]);
  }

  Widget _menu(
      BuildContext context, IconData icon, List<QuickStartAction> items) {
    return PopupMenuButton<QuickStartAction>(
      icon:
          Icon(icon, size: 19, color: Theme.of(context).colorScheme.onSurface),
      tooltip: translate('More'),
      padding: EdgeInsets.zero,
      position: PopupMenuPosition.under,
      onSelected: (item) => item.onPressed?.call(),
      itemBuilder: (context) => [
        for (final item in items)
          PopupMenuItem(
            value: item,
            height: 40,
            child: Row(children: [
              Icon(item.icon, size: 17),
              const SizedBox(width: 10),
              Flexible(
                  child:
                      Text(item.label, style: const TextStyle(fontSize: 14))),
            ]),
          ),
      ],
    );
  }

  Widget _toolbar(BuildContext context, List<QuickStartAction> actions,
      List<QuickStartAction> more) {
    final foreground = Theme.of(context).colorScheme.onSurface;
    return SizedBox(
      height: 50,
      child: Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        for (final item in actions) ...[
          Expanded(
            child: Tooltip(
              message: item.label,
              child: InkWell(
                onTap: item.onPressed,
                hoverColor: const Color(0x16347cff),
                child: LayoutBuilder(builder: (context, constraints) {
                  final compact = constraints.maxWidth < 110;
                  return Flex(
                    direction: compact ? Axis.vertical : Axis.horizontal,
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      Icon(item.icon, size: 17, color: foreground),
                      SizedBox(width: compact ? 0 : 7, height: compact ? 2 : 0),
                      Flexible(
                        child: Text(item.label,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                                fontSize: compact ? 12 : 14,
                                color: foreground)),
                      ),
                    ],
                  );
                }),
              ),
            ),
          ),
          VerticalDivider(
              color: foreground.withOpacity(.12),
              width: 1,
              indent: 15,
              endIndent: 15),
        ],
        SizedBox(width: 50, child: _menu(context, Icons.grid_view, more)),
      ]),
    );
  }
}

class _DesktopCover extends StatefulWidget {
  const _DesktopCover({required this.action});

  final QuickStartAction action;

  @override
  State<_DesktopCover> createState() => _DesktopCoverState();
}

class _DesktopCoverState extends State<_DesktopCover> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final duration = MediaQuery.disableAnimationsOf(context)
        ? Duration.zero
        : const Duration(milliseconds: 170);
    return AspectRatio(
      aspectRatio: 2.5,
      child: Stack(fit: StackFit.expand, children: [
        const ColoredBox(color: Color(0xff16465e)),
        ClipRect(
          child: AnimatedScale(
            scale: _hovered ? 1.025 : 1,
            duration: duration,
            curve: Curves.easeOut,
            child: Image.asset('assets/lumapier-landscape.webp',
                fit: BoxFit.cover, excludeFromSemantics: true),
          ),
        ),
        Material(
          type: MaterialType.transparency,
          child: InkWell(
            hoverColor: Colors.transparent,
            focusColor: Colors.black26,
            onTap: widget.action.onPressed,
            onHover: (value) => setState(() => _hovered = value),
            child: Align(
              alignment: const Alignment(0, .64),
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                Flexible(
                  child: Text(widget.action.label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                          color: Colors.white,
                          fontSize: 16,
                          shadows: [
                            Shadow(color: Colors.black87, blurRadius: 5)
                          ])),
                ),
                const SizedBox(width: 10),
                AnimatedSlide(
                  offset: Offset(_hovered ? .24 : 0, 0),
                  duration: duration,
                  child: const Icon(Icons.arrow_forward,
                      size: 20, color: Colors.white),
                ),
              ]),
            ),
          ),
        ),
      ]),
    );
  }
}
