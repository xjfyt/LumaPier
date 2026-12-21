import 'package:flutter/material.dart';

@immutable
class QuickStartAction {
  /// Stable, comma-free identifier. Labels and callbacks come from the current
  /// device detail page, never from saved preferences.
  final String id;
  final IconData icon;
  final String label;
  final VoidCallback? onPressed;

  const QuickStartAction({
    required this.id,
    required this.icon,
    required this.label,
    required this.onPressed,
  });
}

class QuickStartPanel extends StatefulWidget {
  final String peerId;
  final List<QuickStartAction> actions;
  final String Function(String) localize;
  final String Function(String) read;
  final void Function(String, String) write;

  const QuickStartPanel({
    super.key,
    required this.peerId,
    required this.actions,
    required this.localize,
    required this.read,
    required this.write,
  });

  @override
  State<QuickStartPanel> createState() => _QuickStartPanelState();
}

class _QuickStartPanelState extends State<QuickStartPanel> {
  late Set<String> _pinned;
  bool _saveFailed = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(QuickStartPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.peerId != widget.peerId) _load();
  }

  void _load() {
    _saveFailed = false;
    final stored = widget.peerId.isEmpty ? '' : widget.read(widget.peerId);
    _pinned = stored.split(',').toSet()..remove('');
  }

  void _save(Set<String> next) {
    try {
      widget.write(widget.peerId, next.join(','));
    } catch (_) {
      setState(() => _saveFailed = true);
      return;
    }
    setState(() {
      _pinned = next;
      _saveFailed = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    if (widget.actions.isEmpty || widget.peerId.isEmpty) {
      return const SizedBox.shrink();
    }
    final colors = Theme.of(context).colorScheme;
    final text = widget.localize;
    final actions = {for (final action in widget.actions) action.id: action};
    final pinned =
        _pinned.map((id) => actions[id]).whereType<QuickStartAction>();
    final available = actions.values.where((a) => !_pinned.contains(a.id));
    final duration = MediaQuery.disableAnimationsOf(context)
        ? Duration.zero
        : const Duration(milliseconds: 180);
    final content = Container(
      constraints: const BoxConstraints(minHeight: 170),
      padding: const EdgeInsets.all(12),
      alignment:
          pinned.isEmpty ? Alignment.center : AlignmentDirectional.centerStart,
      child: Wrap(
        spacing: 8,
        runSpacing: 8,
        children: [
          for (final action in pinned) _shortcut(colors, action, duration),
          if (available.isNotEmpty) _addButton(colors, available),
        ],
      ),
    );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(text('Quick launch'),
            style: TextStyle(
                color: colors.onSurface,
                fontSize: 14,
                fontWeight: FontWeight.w400)),
        const SizedBox(height: 8),
        CustomPaint(
          painter: _DashedBorder(colors.onSurface.withOpacity(.10)),
          // A zero-duration AnimatedSize can invalidate its own layout
          // when the shortcuts wrap as the desktop window is resized.
          child: duration == Duration.zero
              ? content
              : AnimatedSize(
                  duration: duration, curve: Curves.easeOut, child: content),
        ),
        if (_saveFailed)
          Text(text('Unable to save shortcuts'),
              style: TextStyle(color: colors.error)),
      ],
    );
  }

  Widget _addButton(ColorScheme colors, Iterable<QuickStartAction> available) {
    final peer = widget.peerId;
    final label = widget.localize('Add');
    return PopupMenuButton<String>(
      key: ValueKey(peer),
      tooltip: label,
      onSelected: (id) {
        // The menu can outlive an automatic device or permissions refresh.
        if (mounted &&
            peer == widget.peerId &&
            widget.actions.any((a) => a.id == id)) {
          _save({..._pinned, id});
        }
      },
      itemBuilder: (_) => [
        for (final action in available)
          PopupMenuItem(
            value: action.id,
            child: Row(
              children: [
                Icon(action.icon, size: 18),
                const SizedBox(width: 12),
                Flexible(child: Text(action.label)),
              ],
            ),
          ),
      ],
      child: _tile(colors, label, Icons.add, add: true),
    );
  }

  Widget _shortcut(
      ColorScheme colors, QuickStartAction action, Duration duration) {
    return TweenAnimationBuilder<double>(
      key: ValueKey((widget.peerId, action.id)),
      tween: Tween(begin: 0.0, end: 1.0),
      duration: duration,
      curve: Curves.easeOut,
      builder: (_, value, child) => Opacity(
        opacity: value,
        child: Transform.scale(scale: .9 + .1 * value, child: child),
      ),
      child: Stack(
        children: [
          InkWell(
            onTap: action.onPressed,
            borderRadius: BorderRadius.circular(8),
            child: _tile(colors, action.label, action.icon,
                enabled: action.onPressed != null),
          ),
          PositionedDirectional(
            top: 0,
            end: 0,
            child: IconButton(
              tooltip: '${widget.localize('Remove')} ${action.label}',
              onPressed: () => _save({..._pinned}..remove(action.id)),
              constraints: const BoxConstraints.tightFor(width: 28, height: 28),
              padding: EdgeInsets.zero,
              icon: const Icon(Icons.close, size: 15),
            ),
          ),
        ],
      ),
    );
  }

  Widget _tile(ColorScheme colors, String label, IconData icon,
      {bool enabled = true, bool add = false}) {
    const blue = Color(0xff347cff);
    final foreground = colors.onSurface.withOpacity(enabled ? 1 : .38);
    return SizedBox(
      width: 104,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 18),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            CircleAvatar(
              radius: 24,
              backgroundColor: add || !enabled
                  ? colors.onSurface.withOpacity(.06)
                  : blue.withOpacity(.11),
              child: Icon(icon,
                  size: 24,
                  color: add || !enabled
                      ? colors.onSurface.withOpacity(.5)
                      : blue),
            ),
            const SizedBox(height: 6),
            Tooltip(
              message: label,
              child: Text(label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: foreground, fontSize: 14)),
            ),
          ],
        ),
      ),
    );
  }
}

class _DashedBorder extends CustomPainter {
  const _DashedBorder(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final border = Path()
      ..addRRect(RRect.fromRectAndRadius(
          (Offset.zero & size).deflate(.5), const Radius.circular(4)));
    final dashes = Path();
    for (final edge in border.computeMetrics()) {
      for (double start = 0; start < edge.length; start += 11) {
        dashes.addPath(edge.extractPath(start, start + 6), Offset.zero);
      }
    }
    canvas.drawPath(
        dashes,
        Paint()
          ..style = PaintingStyle.stroke
          ..color = color);
  }

  @override
  bool shouldRepaint(_DashedBorder oldDelegate) => color != oldDelegate.color;
}
