import 'dart:ui' show PointerDeviceKind;
import 'package:flutter/material.dart';

Color settingsAccent(BuildContext context) =>
    Theme.of(context).brightness == Brightness.dark
        ? const Color(0xFF79ABFF)
        : const Color(0xFF246BFD);

/// Keeps the existing page view mounted when moving between categories, so
/// draft values, scroll positions and unlocked panels survive the transition.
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
  final List<String> destinations;
  final int selectedIndex;
  final ValueChanged<int> onSelected;
  final VoidCallback? onBack;
  final Widget child;

  @override
  State<SettingsSurface> createState() => _SettingsSurfaceState();
}

class _SettingsSurfaceState extends State<SettingsSurface>
    with TickerProviderStateMixin {
  static const _duration = Duration(milliseconds: 185);
  late TabController _tabs;
  late final _motion = AnimationController(
    vsync: this,
    value: 1,
    duration: _duration,
  );
  late final _entrance = _motion.drive(CurveTween(curve: Curves.easeOutCubic));
  double _offset = 0;
  bool _reduceMotion = false;

  TabController _makeTabs() => TabController(
        vsync: this,
        length: widget.destinations.length,
        initialIndex: widget.selectedIndex,
        animationDuration: _reduceMotion ? Duration.zero : _duration,
      );

  @override
  void initState() {
    super.initState();
    _tabs = _makeTabs();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final reduce = MediaQuery.disableAnimationsOf(context);
    if (reduce == _reduceMotion) return;
    _reduceMotion = reduce;
    if (reduce) _motion.value = 1;
    _tabs.dispose();
    _tabs = _makeTabs();
  }

  @override
  void didUpdateWidget(SettingsSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_tabs.length != widget.destinations.length) {
      _tabs.dispose();
      _tabs = _makeTabs();
    }
    if (widget.selectedIndex == oldWidget.selectedIndex) return;
    // Also follow deep links opened via the window menu or another screen.
    _tabs.animateTo(widget.selectedIndex);
    if (!_reduceMotion) {
      _offset = widget.selectedIndex > oldWidget.selectedIndex ? 10 : -10;
      _motion.forward(from: 0);
    }
  }

  @override
  void dispose() {
    _tabs.dispose();
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    final text = dark ? const Color(0xFFF3F6FA) : const Color(0xFF11151C);
    final accent = settingsAccent(context);
    return Material(
      color: dark ? const Color(0xFF131B26) : const Color(0xFFF8FAFC),
      child: LayoutBuilder(builder: (context, constraints) {
        final narrow = constraints.maxWidth < 580;
        final short = constraints.maxHeight < 400;
        final scroll = ScrollConfiguration.of(context);
        return Padding(
          padding: EdgeInsets.fromLTRB(
              narrow ? 16 : 40, short ? 8 : 24, narrow ? 16 : 40, 0),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(children: [
                if (widget.onBack != null) BackButton(onPressed: widget.onBack),
                Expanded(
                  child: Text(
                    widget.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: text,
                      fontSize: 24,
                      height: 4 / 3,
                      fontWeight: FontWeight.w700,
                    ),
                  ),
                ),
              ]),
              SizedBox(height: short ? 0 : 12),
              ScrollConfiguration(
                behavior: scroll.copyWith(
                  dragDevices: {...scroll.dragDevices, PointerDeviceKind.mouse},
                ),
                child: TabBar(
                  controller: _tabs,
                  tabAlignment: TabAlignment.start,
                  isScrollable: true,
                  indicatorSize: TabBarIndicatorSize.label,
                  indicatorColor: accent,
                  indicatorWeight: 2,
                  dividerColor: Colors.transparent,
                  labelPadding:
                      EdgeInsetsDirectional.only(end: narrow ? 20 : 30),
                  labelColor: accent,
                  unselectedLabelColor: text,
                  labelStyle: Theme.of(context)
                      .textTheme
                      .bodyMedium
                      ?.copyWith(fontSize: 14, fontWeight: FontWeight.w600),
                  unselectedLabelStyle: Theme.of(context)
                      .textTheme
                      .bodyMedium
                      ?.copyWith(fontSize: 14, fontWeight: FontWeight.w400),
                  onTap: widget.onSelected,
                  tabs: [
                    for (final label in widget.destinations)
                      Tab(height: 42, text: label),
                  ],
                ),
              ),
              SizedBox(height: short ? 8 : 16),
              Expanded(
                child: ClipRect(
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
            ],
          ),
        );
      }),
    );
  }
}

class SettingsCard extends StatelessWidget {
  const SettingsCard({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return Card(
      margin: const EdgeInsets.only(bottom: 4),
      elevation: 0,
      color: dark ? const Color(0xFF202A38) : Colors.white,
      shape: RoundedRectangleBorder(
        side: BorderSide(
          color: dark ? Colors.white10 : const Color(0xFFE5E9EE),
        ),
        borderRadius: BorderRadius.circular(4),
      ),
      child: child,
    );
  }
}

class SettingsRow extends StatelessWidget {
  const SettingsRow({
    super.key,
    required this.icon,
    required this.title,
    required this.trailing,
    this.description,
    this.onTap,
  });

  final IconData icon;
  final String title;
  final String? description;
  final Widget trailing;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final foreground = Theme.of(context).colorScheme.onSurface;
    return SettingsCard(
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(4),
        child: Container(
          constraints: const BoxConstraints(minHeight: 72),
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
          child: LayoutBuilder(builder: (context, constraints) {
            return Row(children: [
              Icon(icon, size: 18, color: foreground),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(title, style: const TextStyle(fontSize: 14)),
                    if (description != null) ...[
                      const SizedBox(height: 3),
                      Text(
                        description!,
                        style: TextStyle(
                          fontSize: 12,
                          color: foreground.withOpacity(.62),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              const SizedBox(width: 12),
              ConstrainedBox(
                constraints:
                    BoxConstraints(maxWidth: constraints.maxWidth * .44),
                child: trailing,
              ),
            ]);
          }),
        ),
      ),
    );
  }
}

class SettingsSwitch extends StatelessWidget {
  const SettingsSwitch({
    super.key,
    required this.value,
    required this.label,
    required this.onChanged,
  });

  final bool value;
  final String label;
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Row(mainAxisSize: MainAxisSize.min, children: [
      Text(
        label,
        style: TextStyle(
          fontSize: 12,
          color: onChanged == null
              ? theme.disabledColor
              : theme.colorScheme.onSurface.withOpacity(.70),
        ),
      ),
      SizedBox(
        width: 48,
        child: Transform.scale(
          scale: .75,
          child: Switch(
            value: value,
            onChanged: onChanged,
            activeTrackColor: settingsAccent(context),
            activeColor: Colors.white,
          ),
        ),
      ),
    ]);
  }
}
