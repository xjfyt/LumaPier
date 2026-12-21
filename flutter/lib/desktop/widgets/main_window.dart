import 'package:flutter/material.dart';

const mainWindowBarHeight = 48.0;

Color mainWindowBackground(BuildContext context) =>
    Theme.of(context).brightness == Brightness.dark
        ? const Color(0xFF19222D)
        : const Color(0xFFEFF4F7);

class MainWindowTitle extends StatelessWidget {
  final Widget logo;
  final String title;
  final String backLabel;
  final VoidCallback? onBack;

  const MainWindowTitle({
    super.key,
    required this.logo,
    required this.title,
    required this.backLabel,
    this.onBack,
  });

  @override
  Widget build(BuildContext context) {
    return Row(children: [
      if (onBack != null)
        MainWindowButton(
          label: backLabel,
          icon: Icons.arrow_back_rounded,
          onPressed: onBack,
        )
      else
        const SizedBox(width: 16),
      logo,
      const SizedBox(width: 8),
      Expanded(
        child: Text(
          title,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600),
        ),
      ),
    ]);
  }
}

class MainWindowButton extends StatelessWidget {
  final String label;
  final IconData icon;
  final double iconSize;
  final VoidCallback? onPressed;
  final bool isClose;

  const MainWindowButton({
    super.key,
    required this.label,
    required this.icon,
    required this.onPressed,
    this.iconSize = 19,
    this.isClose = false,
  });

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    bool highlighted(Set<WidgetState> states) =>
        states.contains(WidgetState.hovered) ||
        states.contains(WidgetState.focused) ||
        states.contains(WidgetState.pressed);

    return Tooltip(
      message: label,
      child: SizedBox.square(
        dimension: mainWindowBarHeight,
        child: TextButton(
          onPressed: onPressed,
          style: ButtonStyle(
            animationDuration: MediaQuery.disableAnimationsOf(context)
                ? Duration.zero
                : const Duration(milliseconds: 120),
            shape: const WidgetStatePropertyAll(RoundedRectangleBorder()),
            padding: const WidgetStatePropertyAll(EdgeInsets.zero),
            overlayColor: const WidgetStatePropertyAll(Colors.transparent),
            backgroundColor: WidgetStateProperty.resolveWith((states) {
              if (!highlighted(states)) return Colors.transparent;
              if (isClose) return const Color(0xFFC42B1C);
              return dark ? Colors.white12 : const Color(0xFFDDE7EE);
            }),
            foregroundColor: WidgetStateProperty.resolveWith((states) {
              if (states.contains(WidgetState.disabled)) {
                return Theme.of(context).disabledColor;
              }
              if (isClose && highlighted(states)) return Colors.white;
              return dark ? Colors.white : const Color(0xFF1C2837);
            }),
          ),
          child: Icon(icon, size: iconSize),
        ),
      ),
    );
  }
}

/// Keep the home page mounted, including unfinished connection input.
/// Only the visible page can animate or accept keyboard focus.
class MainWindowPages extends StatefulWidget {
  final int selected;
  final List<Widget> pages;

  const MainWindowPages({
    super.key,
    required this.selected,
    required this.pages,
  });

  @override
  State<MainWindowPages> createState() => _MainWindowPagesState();
}

class _MainWindowPagesState extends State<MainWindowPages>
    with SingleTickerProviderStateMixin {
  late final _motion = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 180),
    value: 1,
  );
  double _direction = 1;

  @override
  void didUpdateWidget(MainWindowPages oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.selected != widget.selected) {
      _direction = oldWidget.selected < widget.selected ? 1 : -1;
      if (!MediaQuery.disableAnimationsOf(context)) {
        _motion.forward(from: 0);
      }
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) _motion.value = 1;
  }

  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ClipRect(
      child: AnimatedBuilder(
        animation: _motion,
        builder: (_, child) {
          final progress = Curves.easeOutCubic.transform(_motion.value);
          return Transform.translate(
            offset: Offset(_direction * 10 * (1 - progress), 0),
            child: child,
          );
        },
        child: IndexedStack(
          sizing: StackFit.expand,
          index: widget.selected,
          children: [
            for (var i = 0; i < widget.pages.length; i++)
              TickerMode(
                enabled: i == widget.selected,
                child: ExcludeFocus(
                  excluding: i != widget.selected,
                  child: widget.pages[i],
                ),
              ),
          ],
        ),
      ),
    );
  }
}
