import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'desktop_viewer_service.dart';

/// Direct touch or a relative pointer on a contain-fitted picture. Zoom and pan
/// remain available when the session has no remote input permission.
class ViewerTouch extends StatefulWidget {
  const ViewerTouch({
    super.key,
    required this.service,
    required this.child,
    required this.sourceSize,
    required this.transform,
    required this.enabled,
    this.touchpad = false,
  });

  final DesktopViewerService service;
  final Widget child;
  final Size sourceSize;
  final TransformationController transform;
  final bool enabled;
  final bool touchpad;

  @override
  State<ViewerTouch> createState() => _ViewerTouchState();
}

enum _Gesture { tap, hold, hover, drag, pan, pair, zoom, wheel, ignore }

class _ViewerTouchState extends State<ViewerTouch> with WidgetsBindingObserver {
  final _points = <int, Offset>{};
  final _cursor = ValueNotifier((const Offset(.5, .5), false));
  _Gesture _gesture = _Gesture.ignore;
  Timer? _hold;
  int? _pairFrame;
  bool _foreground = true;
  late int _generation;
  Size _viewport = Size.zero;
  Rect _picture = Rect.zero;
  double _pixel = 1;
  late Offset _origin, _anchor;
  late double _distance, _scale;
  Offset? _wheelTarget;
  double _wheel = 0;

  bool get _control =>
      _foreground && widget.enabled && widget.service.controlling;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _generation = widget.service.generation;
    widget.service.addListener(_checkSession);
    widget.transform.addListener(_checkTransform);
  }

  @override
  void didUpdateWidget(ViewerTouch oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.service != widget.service ||
        oldWidget.enabled != widget.enabled ||
        oldWidget.touchpad != widget.touchpad ||
        oldWidget.transform != widget.transform) {
      _points.clear();
      _cancel(oldWidget.service);
    }
    if (oldWidget.service != widget.service ||
        oldWidget.touchpad != widget.touchpad) {
      final center = _picture.isEmpty
          ? const Offset(.5, .5)
          : _remote(_viewport.center(Offset.zero)) ?? const Offset(.5, .5);
      _cursor.value = (center, false);
    }
    if (oldWidget.service != widget.service) {
      oldWidget.service.removeListener(_checkSession);
      _generation = widget.service.generation;
      widget.service.addListener(_checkSession);
    }
    if (oldWidget.transform != widget.transform) {
      oldWidget.transform.removeListener(_checkTransform);
      widget.transform.addListener(_checkTransform);
    }
  }

  void _checkSession() {
    if (!_control || _generation != widget.service.generation) {
      _points.clear();
      _cancel();
    }
    _generation = widget.service.generation;
  }

  void _checkTransform() {
    if (_points.length == 1 && _gesture != _Gesture.pan) _cancel();
    if (widget.touchpad && !_picture.isEmpty) {
      _cursor.value = (_shiftCursor(Offset.zero), false);
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _foreground = state == AppLifecycleState.resumed;
    if (!_foreground) {
      _points.clear();
      _cancel();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    widget.service.removeListener(_checkSession);
    widget.transform.removeListener(_checkTransform);
    _cancel();
    _cursor.dispose();
    super.dispose();
  }

  void _cancel([DesktopViewerService? previous]) {
    _hold?.cancel();
    if (_cursor.value.$2) _cursor.value = (_cursor.value.$1, false);
    if (_pairFrame != null) {
      WidgetsBinding.instance.cancelFrameCallbackWithId(_pairFrame!);
      _pairFrame = null;
    }
    final dragging = _gesture == _Gesture.drag;
    _gesture = _Gesture.ignore;
    if (dragging) (previous ?? widget.service).release();
  }

  // Match the desktop's last addressable physical pixel at fractional DPR.
  // Test the transformed picture, never clamp a tap in a letterbox onto it.
  Offset? _remote(Offset local) {
    if (!_viewport.contains(local)) return null;
    final rect = MatrixUtils.transformRect(widget.transform.value, _picture);
    final delta = local - rect.topLeft;
    if (rect.width < _pixel ||
        rect.height < _pixel ||
        !(Offset.zero & rect.size).contains(delta)) return null;
    double axis(double value, double extent) =>
        (value / math.max(_pixel, extent - _pixel)).clamp(0.0, 1.0);
    return Offset(axis(delta.dx, rect.width), axis(delta.dy, rect.height));
  }

  // Keep the pointer in the visible part of the picture, even after a pinch.
  Offset _shiftCursor(Offset delta) {
    final rect = MatrixUtils.transformRect(widget.transform.value, _picture);
    final point = _cursor.value.$1;
    double axis(double value, double shift, double start, double size,
        double viewport) {
      final span = math.max(_pixel, size - _pixel);
      final position = (value * span + start + shift)
          .clamp(0.0, math.max(0.0, viewport - _pixel));
      return ((position - start) / span).clamp(0.0, 1.0);
    }

    return Offset(
      axis(point.dx, delta.dx, rect.left, rect.width, _viewport.width),
      axis(point.dy, delta.dy, rect.top, rect.height, _viewport.height),
    );
  }

  Offset? _target(Offset local) => widget.touchpad
      ? (_viewport.contains(local) ? _cursor.value.$1 : null)
      : _remote(local);

  void _place(Offset focus, double zoom) {
    final shift = focus - _anchor * zoom;
    double axis(double value, double viewport, double extent) {
      final center = viewport * (1 - zoom) / 2;
      final travel = math.max(0.0, (extent * zoom - viewport) / 2);
      return value.clamp(center - travel, center + travel);
    }

    widget.transform.value = Matrix4.identity()
      ..translate(axis(shift.dx, _viewport.width, _picture.width),
          axis(shift.dy, _viewport.height, _picture.height))
      ..scale(zoom, zoom, 1.0);
  }

  void _click(Offset at, int button) {
    if (!_control) return;
    widget.service.button(at.dx, at.dy, button, true);
    if (_control) widget.service.button(at.dx, at.dy, button, false);
  }

  void _down(PointerDownEvent event) {
    if (!_foreground || _picture.isEmpty) return;
    _points[event.pointer] = event.localPosition;
    _cancel();
    if (_points.length > 2) return;
    _scale = widget.transform.value.getMaxScaleOnAxis();
    if (_points.length == 2) {
      final a = _points.values.first, b = _points.values.last;
      _distance = math.max(1.0, (a - b).distance);
      _origin = (a + b) / 2;
      _anchor = widget.transform.toScene(_origin);
      _wheelTarget =
          _control && _scale == 1 && _target(a) != null && _target(b) != null
              ? _target(_origin)
              : null;
      _wheel = 0;
      _gesture = _Gesture.pair;
      return;
    }
    _origin = event.localPosition;
    if (!_control) {
      _anchor = widget.transform.toScene(_origin);
      _gesture = _Gesture.pan;
      return;
    }
    final point = _target(_origin);
    if (point == null || event.buttons != kPrimaryButton) return;
    _gesture = _Gesture.tap;
    _hold = Timer(kLongPressTimeout, () {
      if (_gesture != _Gesture.tap) return;
      if (widget.touchpad) {
        _gesture = _Gesture.hold;
        _cursor.value = (point, true);
        return;
      }
      _gesture = _Gesture.ignore;
      _click(point, 1);
    });
  }

  void _move(PointerMoveEvent event) {
    if (!_points.containsKey(event.pointer)) return;
    final local = event.localPosition;
    _points[event.pointer] = local;
    if (_gesture == _Gesture.ignore) return;
    if (_points.length == 2) {
      // Read both fingers together. The first of two simultaneous scroll
      // events can otherwise look like a pinch.
      _pairFrame ??= WidgetsBinding.instance.scheduleFrameCallback((_) {
        _pairFrame = null;
        _pairMove();
      });
      return;
    }
    if (_gesture == _Gesture.pan) {
      if (_scale > 1) _place(local, _scale);
      return;
    }
    final at = _target(local);
    if (!_control || at == null) {
      _cancel();
      return;
    }
    if (widget.touchpad) {
      final delta = local - _origin;
      if (_gesture == _Gesture.tap || _gesture == _Gesture.hold) {
        if (delta.distance < 4) return;
        _hold?.cancel();
        if (_gesture == _Gesture.hold) {
          _gesture = _Gesture.drag;
          widget.service.button(at.dx, at.dy, 0, true);
        } else {
          _gesture = _Gesture.hover;
        }
      }
      if (!_control) return;
      final point = _shiftCursor(delta);
      _origin = local;
      _cursor.value = (point, _gesture == _Gesture.drag);
      widget.service.move(point.dx, point.dy);
      return;
    }
    if (_gesture == _Gesture.tap) {
      if ((local - _origin).distance < kTouchSlop / 2) return;
      _hold?.cancel();
      final start = _remote(_origin);
      if (start == null) {
        _cancel();
        return;
      }
      _gesture = _Gesture.drag;
      widget.service.button(start.dx, start.dy, 0, true);
    }
    if (_gesture == _Gesture.drag && _control) {
      widget.service.move(at.dx, at.dy);
    }
  }

  void _pairMove() {
    final a = _points.values.first, b = _points.values.last;
    final focus = (a + b) / 2;
    final span = (a - b).distance;
    final delta = focus - _origin;
    if (_gesture == _Gesture.pair) {
      final spread = (span - _distance).abs();
      if (_wheelTarget != null &&
          delta.dy.abs() >= kTouchSlop / 2 &&
          delta.dy.abs() > math.max(delta.dx.abs(), spread)) {
        _gesture = _Gesture.wheel;
      } else if (spread >= kTouchSlop / 2 ||
          (_scale > 1 && delta.distance >= kTouchSlop / 2)) {
        _gesture = _Gesture.zoom;
      } else {
        return;
      }
    }
    if (_gesture == _Gesture.zoom) {
      _place(focus, (_scale * span / _distance).clamp(1.0, 6.0));
      return;
    }
    final at = _wheelTarget;
    if (at == null || !_control || _target(a) == null || _target(b) == null) {
      _cancel();
      return;
    }
    _wheel += delta.dy / 48;
    _origin = focus;
    final ticks = _wheel.truncate();
    if (ticks != 0) {
      _wheel -= ticks;
      widget.service.scroll(at.dx, at.dy, ticks.clamp(-10, 10));
    }
  }

  void _up(PointerUpEvent event) {
    if (!_points.containsKey(event.pointer)) return;
    if (_pairFrame != null) _pairMove();
    _points.remove(event.pointer);
    final gesture = _gesture;
    final at = _target(event.localPosition);
    if (_control && at != null) {
      if (gesture == _Gesture.tap || gesture == _Gesture.hold) {
        _click(at, gesture == _Gesture.hold ? 1 : 0);
      } else if (gesture == _Gesture.drag) {
        _gesture = _Gesture.ignore;
        widget.service.button(at.dx, at.dy, 0, false);
      }
    }
    _cancel();
  }

  Widget _pointer(Matrix4 matrix) {
    final rect = MatrixUtils.transformRect(matrix, _picture);
    return ValueListenableBuilder(
      valueListenable: _cursor,
      builder: (context, cursor, _) {
        final (at, held) = cursor;
        return Positioned(
          left: rect.left + at.dx * (rect.width - _pixel) - 11,
          top: rect.top + at.dy * (rect.height - _pixel) - 11,
          child: IgnorePointer(
            child: Container(
              width: 22,
              height: 22,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: held ? const Color(0xccffab36) : const Color(0x443378f6),
                border: Border.all(color: Colors.white, width: 1.5),
                boxShadow: const [
                  BoxShadow(color: Colors.black54, blurRadius: 4)
                ],
              ),
              child: const Icon(Icons.add_rounded,
                  size: 14,
                  color: Colors.white,
                  textDirection: TextDirection.ltr),
            ),
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    _pixel = 1 /
        (MediaQuery.maybeDevicePixelRatioOf(context) ??
            View.of(context).devicePixelRatio);
    return LayoutBuilder(builder: (context, constraints) {
      final viewport = constraints.biggest;
      final size =
          applyBoxFit(BoxFit.contain, widget.sourceSize, viewport).destination;
      // A new resolution with the same fitted bounds preserves the zoom.
      if (_viewport != viewport || _picture.size != size) {
        _points.clear();
        _cancel();
        final refit = _viewport != viewport ||
            (_picture.width - size.width).abs() > _pixel ||
            (_picture.height - size.height).abs() > _pixel;
        if (refit &&
            !_viewport.isEmpty &&
            !widget.transform.value.isIdentity()) {
          widget.transform.value = Matrix4.identity();
        }
      }
      _viewport = viewport;
      _picture = Alignment.center.inscribe(size, Offset.zero & _viewport);
      return Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: _down,
        onPointerMove: _move,
        onPointerUp: _up,
        onPointerCancel: (event) {
          _points.remove(event.pointer);
          _cancel();
        },
        child: ClipRect(
          child: ValueListenableBuilder<Matrix4>(
            valueListenable: widget.transform,
            child: SizedBox.expand(child: widget.child),
            builder: (context, matrix, child) {
              final picture = Transform(
                transform: matrix,
                transformHitTests: false,
                child: child,
              );
              if (!widget.touchpad || !_control || _picture.isEmpty) {
                return picture;
              }
              return Stack(
                  alignment: Alignment.topLeft,
                  fit: StackFit.expand,
                  children: [
                    RepaintBoundary(child: picture),
                    _pointer(matrix),
                  ]);
            },
          ),
        ),
      );
    });
  }
}
