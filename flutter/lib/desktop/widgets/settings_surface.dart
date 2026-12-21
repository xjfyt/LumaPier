import 'package:flutter/material.dart';

Color settingsAccent(BuildContext context) =>
    Theme.of(context).brightness == Brightness.dark
        ? const Color(0xFF79ABFF)
        : const Color(0xFF246BFD);

class SettingsDestination {
  const SettingsDestination(this.label, this.icon, this.selectedIcon);

  final String label;
  final IconData icon;
  final IconData selectedIcon;
}

/// The page view stays mounted across transitions so an open editor or an
/// unlocked settings page keeps its own state. Only the destination moves in.
class SettingsSurface extends StatefulWidget {
  const SettingsSurface({
    super.key,
    required this.title,
    required this.destinations,
    required this.selectedIndex,
    required this.onSelected,
    required this.child,
    this.onBack,
  });

  final String title;
  final List<SettingsDestination> destinations;
  final int selectedIndex;
  final ValueChanged<int> onSelected;
  final VoidCallback? onBack;
  final Widget child;

  @override
  State<SettingsSurface> createState() => _SettingsSurfaceState();
}

class _SettingsSurfaceState extends State<SettingsSurface>
    with SingleTickerProviderStateMixin {
  late final _motion = AnimationController(
    vsync: this,
    value: 1,
    duration: const Duration(milliseconds: 195),
  );
  late final _entrance = _motion.drive(CurveTween(curve: Curves.easeOutCubic));
  double _offset = 0;
  bool _reduceMotion = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _reduceMotion = MediaQuery.disableAnimationsOf(context);
    if (_reduceMotion) _motion.value = 1;
  }

  @override
  void didUpdateWidget(SettingsSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!_reduceMotion && widget.selectedIndex != oldWidget.selectedIndex) {
      _offset = widget.selectedIndex > oldWidget.selectedIndex ? 12 : -12;
      _motion.forward(from: 0);
    }
  }

  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return LayoutBuilder(builder: (context, constraints) {
      final compact = constraints.maxWidth < 640;
      final sidebarWidth = compact
          ? 64.0
          : (constraints.maxWidth * .26).clamp(172.0, 240.0).toDouble();
      return Material(
        color: dark ? const Color(0xFF1C2431) : const Color(0xFFEFF4F7),
        child: Row(
          children: [
            SizedBox(
              width: sidebarWidth,
              child: Column(
                children: [
                  SizedBox(
                    height: 60,
                    child: Row(
                      mainAxisAlignment: MainAxisAlignment.center,
                      children: [
                        if (widget.onBack != null)
                          BackButton(onPressed: widget.onBack)
                        else if (compact)
                          Tooltip(
                            message: widget.title,
                            child: const Icon(Icons.tune_rounded),
                          )
                        else
                          const SizedBox(width: 20),
                        if (!compact)
                          Expanded(
                            child: Text(
                              widget.title,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(
                                fontSize: 20,
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                          ),
                      ],
                    ),
                  ),
                  Expanded(
                    child: ListView(
                      primary: false,
                      padding: const EdgeInsets.symmetric(horizontal: 6),
                      children: [
                        for (var i = 0; i < widget.destinations.length; i++)
                          _destination(i, compact),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            Expanded(
              child: Container(
                clipBehavior: Clip.antiAlias,
                decoration: BoxDecoration(
                  color:
                      dark ? const Color(0xFF131B26) : const Color(0xFFF8FAFC),
                  borderRadius: const BorderRadiusDirectional.only(
                    topStart: Radius.circular(10),
                  ),
                  border: Border.all(
                    color: dark ? Colors.white10 : const Color(0xFFE4EAF0),
                  ),
                ),
                child: Center(
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 820),
                    child: AnimatedBuilder(
                      animation: _entrance,
                      child: widget.child,
                      builder: (context, child) => Transform.translate(
                        offset: Offset(0, _offset * (1 - _entrance.value)),
                        child: Opacity(
                          opacity: .55 + .45 * _entrance.value,
                          child: child,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      );
    });
  }

  Widget _destination(int index, bool compact) {
    final item = widget.destinations[index];
    final selected = widget.selectedIndex == index;
    final accent = settingsAccent(context);
    final foreground = Theme.of(context).colorScheme.onSurface;
    final color = selected ? accent : foreground.withOpacity(.86);
    final duration =
        _reduceMotion ? Duration.zero : const Duration(milliseconds: 160);
    return Padding(
      padding: const EdgeInsets.only(bottom: 4),
      child: Tooltip(
        message: item.label,
        excludeFromSemantics: true,
        child: Semantics(
          button: true,
          selected: selected,
          label: compact ? item.label : null,
          child: Material(
            animationDuration: duration,
            borderRadius: BorderRadius.circular(8),
            color: selected ? accent.withOpacity(.10) : Colors.transparent,
            child: InkWell(
              borderRadius: BorderRadius.circular(8),
              hoverColor: foreground.withOpacity(.05),
              onTap: () {
                if (!selected) widget.onSelected(index);
              },
              child: SizedBox(
                height: 42,
                child: Row(
                  children: [
                    AnimatedContainer(
                      duration: duration,
                      curve: Curves.easeOutCubic,
                      width: 3,
                      height: selected ? 18 : 0,
                      decoration: BoxDecoration(
                        color: accent,
                        borderRadius: BorderRadius.circular(3),
                      ),
                    ),
                    SizedBox(width: compact ? 13 : 12),
                    Icon(selected ? item.selectedIcon : item.icon,
                        color: color, size: 20),
                    if (!compact) ...[
                      const SizedBox(width: 12),
                      Expanded(
                        child: AnimatedDefaultTextStyle(
                          duration: duration,
                          style: TextStyle(
                            fontSize: 14,
                            color: color,
                            fontWeight:
                                selected ? FontWeight.w600 : FontWeight.w400,
                          ),
                          child: Text(item.label,
                              maxLines: 1, overflow: TextOverflow.ellipsis),
                        ),
                      ),
                      const SizedBox(width: 8),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
