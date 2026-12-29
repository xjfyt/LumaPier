import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'desktop_viewer_service.dart';
import 'viewer_touch.dart';

/// Keeps remote pixels out of Flutter's shared image cache.
class ViewerPicture extends StatefulWidget {
  const ViewerPicture({
    super.key,
    required this.service,
    this.transform,
    this.inputEnabled = false,
    this.touchpad = false,
    this.onRouteDisplayed,
  });

  final DesktopViewerService service;
  final TransformationController? transform;
  final bool inputEnabled;
  final bool touchpad;
  final ValueChanged<int>? onRouteDisplayed;

  @override
  State<ViewerPicture> createState() => _ViewerPictureState();
}

class _ViewerPictureState extends State<ViewerPicture> {
  ui.Image? _image;
  Uint8List? _pending;
  int? _generation;
  int _displayedRoute = 0;
  int _epoch = 0;
  bool _decoding = false;

  @override
  void initState() {
    super.initState();
    widget.service.latestFrame.addListener(_onFrame);
    _onFrame();
  }

  @override
  void didUpdateWidget(ViewerPicture oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.service == widget.service) return;
    oldWidget.service.latestFrame.removeListener(_onFrame);
    _generation = null;
    widget.service.latestFrame.addListener(_onFrame);
    _onFrame();
  }

  void _onFrame() {
    final service = widget.service;
    _pending = service.latestFrame.value;
    if (_pending == null || _generation != service.generation) {
      _generation = service.generation;
      _displayedRoute = 0;
      _epoch++;
      if (_image != null) {
        _image!.dispose();
        setState(() => _image = null);
      }
    }
    if (!_decoding && _pending != null) unawaited(_drain());
  }

  // Full JPEG frames are independent. Keep only the newest arrival while
  // decoding and invalidate even in-flight work when the session ends.
  Future<void> _drain() async {
    _decoding = true;
    try {
      while (mounted && _pending != null) {
        final bytes = _pending!;
        _pending = null;
        final epoch = _epoch;
        final route = widget.service.pictureRoute;
        bool current() =>
            mounted && epoch == _epoch && route == widget.service.pictureRoute;
        ui.Codec? codec;
        try {
          codec = await ui.instantiateImageCodec(bytes);
          if (!current()) continue;
          final frame = await codec.getNextFrame();
          if (!current()) {
            frame.image.dispose();
            continue;
          }
          final previous = _image;
          setState(() => _image = frame.image);
          previous?.dispose();
          if (_displayedRoute != route) {
            _displayedRoute = route;
            // A tap must never target the frozen preview during cutover.
            WidgetsBinding.instance.addPostFrameCallback((_) {
              if (current()) widget.onRouteDisplayed?.call(route);
            });
          }
        } on Exception {
          if (current()) widget.service.invalidPicture();
        } finally {
          codec?.dispose();
        }
      }
    } finally {
      _decoding = false;
    }
  }

  @override
  void dispose() {
    widget.service.latestFrame.removeListener(_onFrame);
    _pending = null;
    _image?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final image = _image;
    final picture = RawImage(image: image, fit: BoxFit.contain);
    final transform = widget.transform;
    if (transform == null) return picture;
    return ViewerTouch(
      service: widget.service,
      transform: transform,
      // Only use the dimensions of a frame that was actually decoded.
      sourceSize: image == null
          ? Size.zero
          : Size(image.width.toDouble(), image.height.toDouble()),
      enabled: widget.inputEnabled &&
          image != null &&
          _displayedRoute == widget.service.pictureRoute,
      touchpad: widget.touchpad,
      child: image == null
          ? const Center(
              child: Text('正在解码首帧…',
                  textDirection: TextDirection.ltr,
                  style: TextStyle(color: Color(0xfff4f7ff))))
          : picture,
    );
  }
}
