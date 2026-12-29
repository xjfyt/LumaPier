import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'desktop_viewer_service.dart';

/// Keeps remote pixels out of Flutter's shared image cache.
class ViewerPicture extends StatefulWidget {
  const ViewerPicture({super.key, required this.service});

  final DesktopViewerService service;

  @override
  State<ViewerPicture> createState() => _ViewerPictureState();
}

class _ViewerPictureState extends State<ViewerPicture> {
  ui.Image? _image;
  Uint8List? _pending;
  int? _generation;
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
        ui.Codec? codec;
        try {
          codec = await ui.instantiateImageCodec(bytes);
          if (!mounted || epoch != _epoch) continue;
          final frame = await codec.getNextFrame();
          if (!mounted || epoch != _epoch) {
            frame.image.dispose();
            continue;
          }
          final previous = _image;
          setState(() => _image = frame.image);
          previous?.dispose();
        } on Exception {
          if (mounted && epoch == _epoch) widget.service.invalidPicture();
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
    return RawImage(image: _image, fit: BoxFit.contain);
  }
}
