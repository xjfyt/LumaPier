import 'package:flutter/material.dart';

import 'mobile_palette.dart';

/// Tab icons are supplied by the app so the native shell can omit actions
/// unavailable in incoming-only and outgoing-only builds.
class MobileNavigation extends StatelessWidget {
  const MobileNavigation({
    super.key,
    required this.destinations,
    required this.selected,
    required this.onSelect,
  });

  final List<BottomNavigationBarItem> destinations;
  final int selected;
  final ValueChanged<int> onSelect;

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    final floating = Theme.of(context).platform == TargetPlatform.iOS;
    final width = MediaQuery.sizeOf(context).width;
    final reduced = MediaQuery.disableAnimationsOf(context);
    final scaled = MediaQuery.textScalerOf(context).scale(11);
    Widget item(int index) {
      final tab = destinations[index];
      final active = index == selected;
      final color = active ? colors.primary : colors.muted;
      return Expanded(
        child: Semantics(
          selected: active,
          button: true,
          child: AnimatedContainer(
            duration: Duration(milliseconds: reduced ? 0 : 200),
            curve: Curves.easeOutCubic,
            decoration: BoxDecoration(
              color: floating && active
                  ? colors.primary.withOpacity(colors.dark ? .2 : .12)
                  : Colors.transparent,
              borderRadius: BorderRadius.circular(40),
            ),
            child: Material(
              color: Colors.transparent,
              child: InkWell(
                onTap: () => onSelect(index),
                borderRadius: BorderRadius.circular(floating ? 40 : 8),
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    IconTheme(
                      data: IconThemeData(size: 22, color: color),
                      child: active ? tab.activeIcon : tab.icon,
                    ),
                    SizedBox(height: floating ? 2 : 1),
                    Text(
                      tab.label!,
                      textAlign: TextAlign.center,
                      overflow: TextOverflow.ellipsis,
                      maxLines: 1,
                      style: TextStyle(
                        color: color,
                        fontSize: floating ? 11 : 10,
                        height: 1.2,
                        fontWeight: active && !floating
                            ? FontWeight.w600
                            : FontWeight.w500,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    }

    return ColoredBox(
      color: floating ? colors.background : colors.surface,
      child: SafeArea(
        top: false,
        maintainBottomViewPadding: true,
        minimum: floating
            ? const EdgeInsets.fromLTRB(16, 4, 16, 12)
            : EdgeInsets.zero,
        child: Center(
          heightFactor: 1,
          child: Container(
            constraints: BoxConstraints(
              maxWidth: width < 600
                  ? double.infinity
                  : floating
                      ? 420
                      : 520,
            ),
            height: (floating ? 64 : 59) +
                (scaled - 11).clamp(0, double.infinity) * 1.2,
            padding: floating ? const EdgeInsets.all(5) : EdgeInsets.zero,
            decoration: floating
                ? BoxDecoration(
                    color: colors.surface,
                    borderRadius: BorderRadius.circular(48),
                    boxShadow: const [
                      BoxShadow(
                          color: Color(0x12000000),
                          blurRadius: 16,
                          offset: Offset(0, 3)),
                    ],
                  )
                : null,
            child: Row(children: List.generate(destinations.length, item)),
          ),
        ),
      ),
    );
  }
}

class MobileHeader extends StatelessWidget {
  const MobileHeader({super.key, required this.title, this.actions = const []});
  final String title;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final tablet = MediaQuery.sizeOf(context).shortestSide >= 600;
    final inset = tablet ? 24.0 : 16.0;
    return Padding(
      padding: EdgeInsets.fromLTRB(inset, 9, inset, 9),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 44),
        child: Row(
          children: [
            Expanded(
              child: Semantics(
                header: true,
                child: Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: tablet ? 24 : 22,
                    height: 28 / 22,
                    fontWeight: FontWeight.w500,
                    color: MobilePalette.of(context).ink,
                  ),
                ),
              ),
            ),
            ...actions,
          ],
        ),
      ),
    );
  }
}

class MobileDeviceGroup extends StatefulWidget {
  const MobileDeviceGroup({
    super.key,
    required this.title,
    required this.count,
    required this.grid,
    this.initiallyExpanded = true,
  });
  final String title;
  final int count;
  final Widget grid;
  final bool initiallyExpanded;

  @override
  State<MobileDeviceGroup> createState() => _MobileDeviceGroupState();
}

class _MobileDeviceGroupState extends State<MobileDeviceGroup> {
  late bool expanded = widget.initiallyExpanded;

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    return SliverMainAxisGroup(slivers: [
      SliverToBoxAdapter(
        child: Material(
          color: Colors.transparent,
          child: InkWell(
            onTap: () => setState(() => expanded = !expanded),
            borderRadius: BorderRadius.circular(8),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 46),
              child: Row(children: [
                Expanded(
                    child: Text('${widget.title}  ${widget.count}',
                        style: TextStyle(
                            fontSize: 13,
                            height: 18 / 13,
                            color: colors.muted))),
                AnimatedRotation(
                  turns: expanded ? .5 : 0,
                  duration: Duration(
                      milliseconds:
                          MediaQuery.disableAnimationsOf(context) ? 0 : 180),
                  child: Icon(Icons.keyboard_arrow_down_rounded,
                      color: colors.muted, size: 20),
                ),
              ]),
            ),
          ),
        ),
      ),
      if (expanded) widget.grid,
    ]);
  }
}

/// A logical list on phones and a grid on larger viewports. Slivers keep
/// long directories lazy even when online/offline groups both expand.
class MobileDeviceGrid extends StatelessWidget {
  const MobileDeviceGrid({
    super.key,
    required this.count,
    required this.itemBuilder,
  });

  final int count;
  final Widget Function(BuildContext, int, bool) itemBuilder;

  @override
  Widget build(BuildContext context) => SliverLayoutBuilder(
        builder: (context, constraints) {
          final viewport = MediaQuery.sizeOf(context).width;
          final cols = viewport >= 900
              ? 3
              : viewport >= 600
                  ? 2
                  : 1;
          final tileWidth =
              (constraints.crossAxisExtent - (cols - 1) * 10) / cols;
          final tileHeight = (MediaQuery.textScalerOf(context).scale(15) - 15)
                  .clamp(0, double.infinity) *
              1.3;
          return SliverGrid(
            gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
              crossAxisCount: cols,
              mainAxisSpacing: 10,
              crossAxisSpacing: 10,
              mainAxisExtent:
                  (cols == 1 ? 72 : tileWidth * .6 + 48) + tileHeight,
            ),
            delegate: SliverChildBuilderDelegate(
              (context, index) => itemBuilder(context, index, cols > 1),
              childCount: count,
            ),
          );
        },
      );
}

class MobileDeviceTile extends StatelessWidget {
  const MobileDeviceTile({
    super.key,
    required this.name,
    required this.platform,
    required this.onTap,
    required this.seed,
    required this.vertical,
    this.online,
    this.subtitle,
    this.favorite = false,
    this.onLongPress,
  });

  final String name;
  final IconData platform;
  final VoidCallback onTap;
  final VoidCallback? onLongPress;
  final int seed;
  final bool vertical;
  final String? online;
  final String? subtitle;
  final bool favorite;

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    // A null label means no presence information. The empty string is
    // reserved for a confirmed offline device.
    final offline = online == '';
    final title = Text(
      name,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        color: offline ? colors.muted : colors.ink,
        fontSize: 15,
        height: 1.3,
        fontWeight: FontWeight.w400,
      ),
    );
    final cover = Stack(
      fit: StackFit.expand,
      children: [
        CustomPaint(painter: _DeviceCover(seed, offline)),
        if (online != null && !offline)
          PositionedDirectional(
            start: 4,
            top: 4,
            end: 4,
            child: Align(
              alignment: AlignmentDirectional.centerStart,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: colors.ink,
                  borderRadius: BorderRadius.circular(30),
                ),
                child: Padding(
                  padding:
                      const EdgeInsets.symmetric(horizontal: 3, vertical: 1),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Icon(Icons.circle, size: 5, color: colors.online),
                      const SizedBox(width: 3),
                      Flexible(
                        child: Text(
                          online!,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                              color: colors.surface,
                              fontSize: 9,
                              height: 12 / 9,
                              fontWeight: FontWeight.w600),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
      ],
    );
    final system = Container(
      width: vertical ? 18 : 16,
      height: vertical ? 18 : 16,
      decoration: BoxDecoration(
        color: offline ? colors.muted : colors.primary,
        borderRadius: BorderRadius.circular(4.5),
      ),
      child: Icon(platform, color: Colors.white, size: vertical ? 14 : 12),
    );
    final arrow =
        Icon(Icons.chevron_right_rounded, color: colors.muted, size: 20);
    final star =
        Icon(Icons.star_rounded, color: Colors.amber.shade700, size: 18);
    return Material(
      color: colors.surface,
      borderRadius: BorderRadius.circular(10),
      clipBehavior: Clip.antiAlias,
      child: Stack(
        fit: StackFit.expand,
        children: [
          if (vertical)
            Column(children: [
              Expanded(child: cover),
              Padding(
                padding: const EdgeInsets.all(12),
                child: Row(children: [
                  system,
                  const SizedBox(width: 8),
                  Expanded(child: title),
                  if (favorite) star,
                  arrow,
                ]),
              ),
            ])
          else
            Row(children: [
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 124),
                child: SizedBox(
                    width: MediaQuery.sizeOf(context).width * .34,
                    child: cover),
              ),
              const SizedBox(width: 16),
              Expanded(
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    title,
                    const SizedBox(height: 4),
                    Row(children: [
                      system,
                      if (subtitle != null) ...[
                        const SizedBox(width: 6),
                        Flexible(
                          child: Text(subtitle!,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                  fontSize: 12,
                                  height: 1.2,
                                  color: colors.muted)),
                        ),
                      ],
                      if (favorite) star,
                    ]),
                  ],
                ),
              ),
              Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  child: arrow),
            ]),
          Material(
            color: Colors.transparent,
            child: InkWell(onTap: onTap, onLongPress: onLongPress),
          ),
        ],
      ),
    );
  }
}

/// Local abstract wallpaper. No device snapshots are collected or stored.
class _DeviceCover extends CustomPainter {
  const _DeviceCover(this.seed, this.offline);
  final int seed;
  final bool offline;

  @override
  void paint(Canvas canvas, Size size) {
    final hue = const [214.0, 251.0, 177.0, 336.0, 192.0][seed % 5];
    Color tone(double shift, double light) =>
        HSLColor.fromAHSL(1, (hue + shift) % 360, offline ? .06 : .68, light)
            .toColor();
    final bounds = Offset.zero & size;
    canvas.drawRect(
        bounds,
        Paint()
          ..shader = LinearGradient(
            begin: Alignment.topLeft,
            end: Alignment.bottomRight,
            colors: [tone(-24, .85), tone(18, .49)],
          ).createShader(bounds));
    for (var i = 0; i < 3; i++) {
      final h = size.height, w = size.width;
      final crest = (seed % 5) * .04;
      final y = h * (.24 + .17 * i);
      final wave = Path()
        ..moveTo(0, y)
        ..cubicTo(.3 * w, y + h * (.45 - crest), .66 * w, y - h * (.31 - crest),
            w, y + h * .04)
        ..lineTo(w, h)
        ..lineTo(0, h)
        ..close();
      canvas.drawPath(
          wave,
          Paint()
            ..shader = LinearGradient(
              begin: Alignment.topLeft,
              end: Alignment.bottomRight,
              colors: [tone(i * 8.0, .7 - i * .17), tone(24, .34 - i * .09)],
            ).createShader(bounds));
    }
  }

  @override
  bool shouldRepaint(_DeviceCover oldDelegate) =>
      seed != oldDelegate.seed || offline != oldDelegate.offline;
}
