import 'package:flutter/material.dart';

/// Local viewport only. No input model, remote controller or session settings.
class ViewerSurface extends StatefulWidget {
  const ViewerSurface({
    super.key,
    required this.child,
    required this.fullscreen,
    required this.onFullscreen,
    required this.onDisconnect,
    required this.translate,
  });

  final Widget child;
  final bool fullscreen;
  final VoidCallback onFullscreen;
  final VoidCallback onDisconnect;
  final String Function(String) translate;

  @override
  State<ViewerSurface> createState() => _ViewerSurfaceState();
}

class _ViewerSurfaceState extends State<ViewerSurface> {
  static const _maximum = 5.0;
  final _transform = TransformationController();
  bool _pan = true;

  @override
  void dispose() {
    _transform.dispose();
    super.dispose();
  }

  void _zoom(Size size, double target) {
    final scale = target.clamp(1.0, _maximum).toDouble();
    final center = size.center(Offset.zero);
    final anchor = _transform.toScene(center);
    final translation = center - anchor * scale;
    // Keep the same point under the viewport center, even after a drag.
    _transform.value = Matrix4.identity()
      ..translate(
        translation.dx.clamp(size.width * (1 - scale), 0.0),
        translation.dy.clamp(size.height * (1 - scale), 0.0),
      )
      ..scale(scale);
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(builder: (context, constraints) {
      final size = constraints.biggest;
      return Stack(fit: StackFit.expand, children: [
        MouseRegion(
          cursor: _pan ? SystemMouseCursors.grab : SystemMouseCursors.basic,
          child: InteractiveViewer(
            transformationController: _transform,
            panEnabled: _pan,
            minScale: 1,
            maxScale: _maximum,
            child: IgnorePointer(child: widget.child),
          ),
        ),
        Positioned(
          bottom: 20,
          left: 8,
          right: 8,
          child: Center(
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: ValueListenableBuilder<Matrix4>(
                valueListenable: _transform,
                builder: (context, matrix, _) =>
                    _toolbar(size, matrix.getMaxScaleOnAxis()),
              ),
            ),
          ),
        ),
      ]);
    });
  }

  Widget _toolbar(Size size, double scale) {
    Widget action(String label, IconData icon, VoidCallback? onPressed,
        {bool selected = false, Color? color}) {
      return Material(
        color: selected ? const Color(0xff286aff) : Colors.transparent,
        borderRadius: BorderRadius.circular(9),
        child: IconButton(
          tooltip: widget.translate(label),
          iconSize: 19,
          color: color ?? Colors.white,
          disabledColor: Colors.white30,
          hoverColor: Colors.white12,
          splashRadius: 17,
          constraints: const BoxConstraints.tightFor(width: 36, height: 36),
          onPressed: onPressed,
          icon: Icon(icon),
        ),
      );
    }

    const divider = SizedBox(
      height: 18,
      child: VerticalDivider(width: 14, thickness: 1, color: Colors.white24),
    );
    return Material(
      elevation: 8,
      color: const Color(0xf21c2433),
      surfaceTintColor: Colors.transparent,
      borderRadius: BorderRadius.circular(14),
      child: Padding(
        padding: const EdgeInsets.all(5),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          action('Pan image', Icons.pan_tool_outlined,
              () => setState(() => _pan = !_pan),
              selected: _pan),
          divider,
          action('Zoom out', Icons.remove_rounded,
              scale > 1 ? () => _zoom(size, scale / 1.25) : null),
          SizedBox(
            width: 44,
            child: Text('${(scale * 100).round()}%',
                textAlign: TextAlign.center,
                style: const TextStyle(
                    color: Colors.white,
                    fontSize: 12,
                    fontWeight: FontWeight.w600)),
          ),
          action('Zoom in', Icons.add_rounded,
              scale < _maximum ? () => _zoom(size, scale * 1.25) : null),
          action('Scale adaptive', Icons.fit_screen_outlined,
              () => _transform.value = Matrix4.identity()),
          action(
              widget.fullscreen ? 'Exit Fullscreen' : 'Fullscreen',
              widget.fullscreen ? Icons.fullscreen_exit : Icons.fullscreen,
              widget.onFullscreen),
          divider,
          action('Disconnect', Icons.power_settings_new, widget.onDisconnect,
              color: const Color(0xffff727c)),
        ]),
      ),
    );
  }
}
