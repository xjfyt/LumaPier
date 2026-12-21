import 'package:flutter/material.dart';

import '../../common.dart';
import '../../common/formatter/id_formatter.dart';
import '../../common/widgets/dialog.dart' show renameDialog;
import '../../common/widgets/peer_card.dart' show connectInPeerTab;
import '../../consts.dart';
import '../../models/peer_model.dart';
import '../../models/peer_tab_model.dart';
import '../../models/platform_model.dart' show bind;
import 'device_tools.dart';
import 'quick_start_panel.dart';

class LumaPierDeviceDetail extends StatelessWidget {
  static const _quickLaunchKey = 'quick-launch';
  static const _toolbarKey = 'device-tool-order';

  const LumaPierDeviceDetail({
    super.key,
    required this.peer,
    required this.onRefresh,
    required this.hasLocalRecord,
    this.tab = PeerTabIndex.recent,
    this.isFavorite,
  });

  final Peer peer;
  final VoidCallback onRefresh;
  final bool hasLocalRecord;
  final PeerTabIndex tab;
  // Null when the device cannot be stored in local favorites.
  final bool? isFavorite;

  String get _name => peer.alias.trim().isNotEmpty
      ? peer.alias
      : peer.hostname.trim().isNotEmpty
          ? peer.hostname
          : formatID(peer.id);

  // A directory refresh may replace an address-book device with a recent
  // record of the same ID. Do not reuse a pending action across sources.
  bool _isCurrent(BuildContext context, {bool requireLocal = false}) {
    if (!context.mounted) return false;
    final current = context.widget;
    return current is LumaPierDeviceDetail &&
        current.peer.id == peer.id &&
        current.tab == tab &&
        (!requireLocal || current.hasLocalRecord);
  }

  Future<bool> _confirm(BuildContext context,
      {required String title,
      required String message,
      required String button,
      bool destructive = false}) async {
    return await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: Text(title, maxLines: 2, overflow: TextOverflow.ellipsis),
            scrollable: true,
            content: Text(translate(message)),
            actions: [
              TextButton(
                autofocus: true,
                onPressed: () => Navigator.pop(context, false),
                child: Text(translate('Cancel')),
              ),
              FilledButton(
                style: destructive
                    ? FilledButton.styleFrom(
                        backgroundColor: Theme.of(context).colorScheme.error,
                        foregroundColor: Theme.of(context).colorScheme.onError)
                    : null,
                onPressed: () => Navigator.pop(context, true),
                child: Text(translate(button)),
              ),
            ],
          ),
        ) ??
        false;
  }

  Future<void> _removeLocal(BuildContext context) async {
    final confirmed = await _confirm(context,
        title: {formatID(peer.id), _name}.join(' · '),
        message:
            'Remove this local record and its saved settings? The device will stay on the server.',
        button: 'Remove device',
        destructive: true);
    if (!confirmed ||
        !context.mounted ||
        !_isCurrent(context, requireLocal: true)) return;
    try {
      // Never remove an address book entry, even if it shadows a recent peer.
      final ids = (await bind.mainGetFav()).toList();
      await bind.mainRemovePeer(id: peer.id);
      if (ids.remove(peer.id)) await bind.mainStoreFav(favs: ids);
      showToast(translate('Successful'));
    } catch (_) {
      showToast(translate('Failed'));
    } finally {
      if (context.mounted) onRefresh();
    }
  }

  void _rename(BuildContext context) {
    final book = tab == PeerTabIndex.ab ? gFFI.abModel.current : null;
    final oldName = peer.alias;
    renameDialog(
      oldName: oldName,
      onSubmit: (name) async {
        if (!_isCurrent(context) || oldName == name) return;
        try {
          if (book != null &&
              (!identical(book, gFFI.abModel.current) ||
                  !book.canWrite() ||
                  !await gFFI.abModel.changeAlias(id: peer.id, alias: name))) {
            showToast(translate('Failed'));
            return;
          }
          await bind.mainSetPeerAlias(id: peer.id, alias: name);
          if (context.mounted) onRefresh();
          showToast(translate('Successful'));
        } catch (_) {
          showToast(translate('Failed'));
        }
      },
    );
  }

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
    // Presence is advisory. Require an explicit retry before starting any
    // offline connection, including shortcuts and items in the tools dialog.
    final book = tab == PeerTabIndex.ab ? gFFI.abModel.current : null;
    QuickStartAction connection(
            String id, IconData icon, String title, VoidCallback onPressed) =>
        action(id, icon, title, () async {
          if (!context.mounted) return;
          if (!peer.online &&
              !await _confirm(context,
                  title: _name,
                  message:
                      'This device appears offline. Try connecting anyway?',
                  button: 'Retry')) return;
          if (!context.mounted ||
              !_isCurrent(context) ||
              (book != null && !identical(book, gFFI.abModel.current))) return;
          onPressed();
        });
    final desktop = connection('desktop', Icons.desktop_windows_outlined,
        'Enter desktop', () => connectInPeerTab(context, peer, tab));
    final tools = [
      connection('files', Icons.drive_file_move_outlined, 'File transfer',
          () => connectInPeerTab(context, peer, tab, isFileTransfer: true)),
      connection('view', Icons.smart_display_outlined, 'Watch mode',
          () => connectInPeerTab(context, peer, tab, isViewOnly: true)),
      if (!isTerminalMenuHidden())
        connection('terminal', Icons.terminal, 'Terminal',
            () => connectInPeerTab(context, peer, tab, isTerminal: true)),
      if (isDesktop &&
          peer.platform != kPeerPlatformAndroid &&
          !isTcpTunnelingMenuHidden())
        connection('tunnel', Icons.settings_ethernet, 'Port forwarding',
            () => connectInPeerTab(context, peer, tab, isTcpTunneling: true)),
      if (!isViewCameraMenuHidden())
        connection('camera', Icons.videocam_outlined, 'View camera',
            () => connectInPeerTab(context, peer, tab, isViewCamera: true)),
      if (isWindows &&
          peer.platform == kPeerPlatformWindows &&
          !isTcpTunnelingMenuHidden())
        connection('rdp', Icons.desktop_windows_outlined, 'RDP',
            () => connectInPeerTab(context, peer, tab, isRDP: true)),
      connection(
          'approval',
          Icons.front_hand_outlined,
          'Request approval',
          () => connectInPeerTab(context, peer, tab,
              loginMethod: 'request-approval')),
    ];
    final options = [
      action('refresh', Icons.refresh, 'Refresh device', onRefresh),
      if (tab == PeerTabIndex.recent ||
          tab == PeerTabIndex.fav ||
          (book != null && book.canWrite()))
        action('rename', Icons.edit_outlined, 'Rename', () => _rename(context)),
      action('copy', Icons.copy_outlined, 'Copy ID', () => onCopyId(peer.id)),
      if (isFavorite != null)
        action(
            'favorite',
            isFavorite! ? Icons.star : Icons.star_border,
            isFavorite! ? 'Remove from Favorites' : 'Add to Favorites',
            _toggleFavorite),
      if (hasLocalRecord)
        action('remove', Icons.delete_outline, 'Remove device',
            () => _removeLocal(context)),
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
                    _DesktopCover(action: desktop, online: peer.online),
                    DeviceToolsToolbar(
                      key: ValueKey(peer.id),
                      actions: tools,
                      localize: translate,
                      read: () => bind.getLocalFlutterOption(k: _toolbarKey),
                      write: (value) =>
                          bind.setLocalFlutterOption(k: _toolbarKey, v: value),
                      builder: _toolbar,
                    ),
                  ]),
                ),
                const SizedBox(height: 18),
                QuickStartPanel(
                  peerId: peer.id,
                  actions: [desktop, ...tools],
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
    final name = _name;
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
          message: {name, formatID(peer.id)}.join('\n'),
          child: Text(name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                  color: Theme.of(context)
                      .colorScheme
                      .onSurface
                      .withOpacity(peer.online ? 1 : .65),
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
      color: Theme.of(context).brightness == Brightness.dark
          ? const Color(0xff1c2431)
          : Colors.white,
      shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(8),
          side: BorderSide(
              color: Theme.of(context).colorScheme.onSurface.withOpacity(.1))),
      padding: EdgeInsets.zero,
      position: PopupMenuPosition.under,
      onSelected: (item) {
        // Re-check the current menu in case permissions changed while open.
        for (final current in items) {
          if (current.id == item.id && current.label == item.label) {
            current.onPressed?.call();
            break;
          }
        }
      },
      itemBuilder: (context) => [
        for (final item in items)
          PopupMenuItem(
            value: item,
            height: 40,
            child: Row(children: [
              Icon(item.icon,
                  size: 17,
                  color: item.id == 'remove'
                      ? Theme.of(context).colorScheme.error
                      : null),
              const SizedBox(width: 10),
              Flexible(
                  child:
                      Text(item.label, style: const TextStyle(fontSize: 14))),
            ]),
          ),
      ],
    );
  }

  Widget _toolbar(
      BuildContext context, List<QuickStartAction> actions, VoidCallback open) {
    final foreground = Theme.of(context)
        .colorScheme
        .onSurface
        .withOpacity(peer.online ? 1 : .65);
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
        SizedBox(
            width: 50,
            child: IconButton(
                tooltip: translate('More tools'),
                onPressed: open,
                icon: const Icon(Icons.grid_view, size: 19))),
      ]),
    );
  }
}

class _DesktopCover extends StatefulWidget {
  const _DesktopCover({required this.action, required this.online});

  final QuickStartAction action;
  final bool online;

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
                fit: BoxFit.cover,
                excludeFromSemantics: true,
                color: widget.online ? null : const Color(0xff8695a5),
                colorBlendMode: BlendMode.saturation),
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
                if (!widget.online)
                  const Icon(Icons.refresh, size: 20, color: Colors.white)
                else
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
