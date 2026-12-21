import 'package:flutter/material.dart';

enum HomeSection { device, all, assist, favorites, settings }

// Only the display fields needed by the sidebar leave the peer models.
typedef SidebarDevice = ({
  String id,
  String name,
  String platform,
  bool online
});

class DeviceSidebar extends StatefulWidget {
  final String heading;
  final List<SidebarDevice> devices;
  final String Function(String) translate;
  final String? selectedId;
  final HomeSection section;
  final bool showAll;
  final bool showFavorites;
  final Widget notices;
  final void Function(HomeSection, [String? id]) onSelect;
  final VoidCallback? onSettings;

  const DeviceSidebar({
    super.key,
    this.heading = 'My devices',
    required this.devices,
    required this.translate,
    required this.selectedId,
    required this.section,
    required this.showAll,
    required this.showFavorites,
    required this.onSelect,
    required this.onSettings,
    this.notices = const SizedBox.shrink(),
  });

  @override
  State<DeviceSidebar> createState() => _DeviceSidebarState();
}

class _DeviceSidebarState extends State<DeviceSidebar> {
  bool _devicesOpen = true;
  bool _assistOpen = true;

  @override
  void didUpdateWidget(DeviceSidebar oldWidget) {
    super.didUpdateWidget(oldWidget);
    if ((oldWidget.section == HomeSection.all ||
            oldWidget.section == HomeSection.favorites) &&
        widget.section == HomeSection.device) {
      _devicesOpen = true;
    }
  }

  IconData _platformIcon(String platform) => switch (platform.toLowerCase()) {
        'windows' => Icons.window_rounded,
        'mac os' || 'macos' || 'ios' => Icons.apple,
        'android' => Icons.android,
        'linux' => Icons.terminal_rounded,
        _ => Icons.computer_outlined,
      };

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final compact = box.maxWidth < 120;
        final dark = Theme.of(context).brightness == Brightness.dark;
        final text = dark ? const Color(0xffedf2fd) : const Color(0xff12263e);
        final blue = dark ? const Color(0xff79abff) : const Color(0xff307aff);
        final duration = MediaQuery.disableAnimationsOf(context)
            ? Duration.zero
            : const Duration(milliseconds: 170);

        Widget tile(String label, IconData icon, VoidCallback onTap,
            {bool selected = false,
            bool? expanded,
            SidebarDevice? peer,
            bool topLevel = false,
            Key? key}) {
          final offline = peer != null && !peer.online;
          final iconColor = offline ? text.withOpacity(.42) : blue;
          return Semantics(
            key: key,
            selected: selected,
            button: true,
            child: Tooltip(
              message: peer == null
                  ? label
                  : '$label · ${peer.id} · ${widget.translate(peer.online ? "Online" : "Offline")}',
              waitDuration: const Duration(milliseconds: 450),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
                child: Material(
                  animationDuration: duration,
                  color: selected
                      ? text.withOpacity(dark ? .11 : .06)
                      : Colors.transparent,
                  borderRadius: BorderRadius.circular(5),
                  child: InkWell(
                    onTap: onTap,
                    borderRadius: BorderRadius.circular(5),
                    hoverColor: blue.withOpacity(.08),
                    focusColor: blue.withOpacity(.14),
                    child: SizedBox(
                      height: 36,
                      child: Row(children: [
                        AnimatedContainer(
                          duration: duration,
                          width: 4,
                          height: selected ? 16 : 0,
                          decoration: BoxDecoration(
                              color: blue,
                              borderRadius: BorderRadius.circular(2)),
                        ),
                        if (!topLevel) ...[
                          SizedBox(width: compact ? 4 : 19),
                          AnimatedContainer(
                            duration: duration,
                            width: 6,
                            height: 6,
                            decoration: BoxDecoration(
                                shape: BoxShape.circle,
                                color: peer?.online == true
                                    ? const Color(0xff23ca55)
                                    : Colors.transparent),
                          ),
                          SizedBox(width: compact ? 4 : 8),
                          Container(
                            width: 20,
                            height: 20,
                            alignment: Alignment.center,
                            decoration: BoxDecoration(
                              color: peer == null ? null : iconColor,
                              borderRadius: BorderRadius.circular(4),
                            ),
                            child: Icon(icon,
                                size: peer == null ? 20 : 16,
                                color: peer == null ? blue : Colors.white),
                          ),
                        ] else ...[
                          SizedBox(width: compact ? 13 : 9),
                          Icon(icon, size: 18, color: text),
                        ],
                        if (!compact) ...[
                          SizedBox(width: topLevel ? 8 : 12),
                          Expanded(
                              child: Text(label,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                      fontSize: 14,
                                      fontWeight: selected
                                          ? FontWeight.w600
                                          : FontWeight.w400,
                                      color: offline && !selected
                                          ? text.withOpacity(.64)
                                          : text))),
                          if (expanded != null)
                            AnimatedRotation(
                              duration: duration,
                              turns: expanded ? .5 : 0,
                              child: Icon(Icons.keyboard_arrow_down_rounded,
                                  size: 17, color: text),
                            ),
                          const SizedBox(width: 12),
                        ],
                      ]),
                    ),
                  ),
                ),
              ),
            ),
          );
        }

        Widget device(SidebarDevice peer) {
          return tile(peer.name, _platformIcon(peer.platform),
              () => widget.onSelect(HomeSection.device, peer.id),
              peer: peer,
              key: ValueKey('device-${peer.id}'),
              selected: widget.section == HomeSection.device &&
                  widget.selectedId == peer.id);
        }

        Widget group(bool open, List<Widget> children) {
          final child = open
              ? Column(children: children)
              : const SizedBox(width: double.infinity);
          if (duration == Duration.zero) return child;
          return AnimatedSize(
            duration: duration,
            alignment: Alignment.topCenter,
            curve: Curves.easeOutCubic,
            child: child,
          );
        }

        return Column(children: [
          Expanded(
              child: SingleChildScrollView(
            primary: false,
            padding: const EdgeInsets.only(top: 6, bottom: 12),
            child: Column(children: [
              widget.notices,
              if (widget.showAll || widget.devices.isNotEmpty) ...[
                tile(widget.translate(widget.heading), Icons.devices_outlined,
                    () => setState(() => _devicesOpen = !_devicesOpen),
                    topLevel: true, expanded: _devicesOpen),
                group(_devicesOpen, [
                  ...widget.devices.map(device),
                  if (widget.showAll)
                    tile(widget.translate('All devices'), Icons.widgets_rounded,
                        () => widget.onSelect(HomeSection.all),
                        selected: widget.section == HomeSection.all),
                ]),
              ],
              tile(widget.translate('Remote assistance'), Icons.forum_outlined,
                  () => setState(() => _assistOpen = !_assistOpen),
                  topLevel: true, expanded: _assistOpen),
              group(_assistOpen, [
                tile(
                    widget.translate('Start assistance'),
                    Icons.screen_share_rounded,
                    () => widget.onSelect(HomeSection.assist),
                    selected: widget.section == HomeSection.assist),
                if (widget.showFavorites)
                  tile(
                      widget.translate('Favorite devices'),
                      Icons.bookmark_rounded,
                      () => widget.onSelect(HomeSection.favorites),
                      selected: widget.section == HomeSection.favorites),
              ]),
            ]),
          )),
          if (widget.onSettings != null) ...[
            Divider(height: 1, color: text.withOpacity(.08)),
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 7),
              child: tile(widget.translate('Settings'), Icons.settings_outlined,
                  widget.onSettings!,
                  selected: widget.section == HomeSection.settings,
                  topLevel: true),
            ),
          ],
        ]);
      });
}
