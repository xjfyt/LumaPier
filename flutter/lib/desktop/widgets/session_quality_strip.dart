import 'package:flutter/material.dart';

/// Read-only overlay. It sits in a right-positioned Stack child with no
/// horizontal constraints, so cap the width using the actual window size.
class SessionQualityStrip extends StatelessWidget {
  final Duration? elapsed;
  final String? connection, transport, fps, speed, delay, targetBitrate;
  final String? codec, chroma;
  final int? width, height;

  const SessionQualityStrip({
    super.key,
    this.elapsed,
    this.connection,
    this.transport,
    this.fps,
    this.speed,
    this.delay,
    this.targetBitrate,
    this.codec,
    this.chroma,
    this.width,
    this.height,
  });

  static String _duration(Duration value) {
    String two(int n) => n.toString().padLeft(2, '0');
    return '${two(value.inHours)}:${two(value.inMinutes % 60)}:${two(value.inSeconds % 60)}';
  }

  static String? _value(String? raw) {
    final value = raw?.trim();
    return value == null || value.isEmpty || value == '-' ? null : value;
  }

  static int? _number(String? raw) {
    final n = int.tryParse(raw ?? '');
    return n == null || n < 0 ? null : n;
  }

  @override
  Widget build(BuildContext context) {
    final rates = _value(fps)?.split(RegExp(r'\s+')) ?? const <String>[];
    final latency = _number(delay);
    final bitrate = _number(targetBitrate);
    final route =
        [_value(transport), _value(connection)].whereType<String>().join(' · ');
    final format =
        [_value(codec), _value(chroma)].whereType<String>().join(' ');
    final items = <Widget>[];

    void add(IconData icon, String value, {Color? accent}) {
      if (value.isEmpty) return;
      items.add(Row(mainAxisSize: MainAxisSize.min, children: [
        Icon(icon, size: 14, color: accent ?? const Color(0xFFACCFFF)),
        const SizedBox(width: 4),
        Flexible(
          child: Text(value,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(
                  color: Colors.white,
                  fontSize: 12,
                  height: 1.3,
                  fontFeatures: [FontFeature.tabularFigures()])),
        ),
      ]));
    }

    if (elapsed != null) add(Icons.timer_outlined, _duration(elapsed!));
    add(Icons.hub_outlined, route);
    if (latency != null) {
      add(Icons.network_check, '$latency ms',
          accent: latency < 100
              ? const Color(0xFF65E1BB)
              : const Color(0xFFFFC76A));
    }
    for (var i = 0; i < rates.length; i++) {
      final value = _number(rates[i]);
      if (value != null) {
        final prefix = rates.length == 1 ? '' : '#${i + 1}  ';
        add(Icons.speed, '$prefix$value FPS');
      }
    }
    add(Icons.south_rounded, _value(speed) ?? '');
    if ((width ?? 0) > 0 && (height ?? 0) > 0) {
      add(Icons.desktop_windows_outlined, '$width×$height');
    }
    add(Icons.movie_outlined, format);
    if (bitrate != null) add(Icons.track_changes, '$bitrate kbps');
    final window = MediaQuery.sizeOf(context);
    if (items.isEmpty || window.width < 90 || window.height < 55) {
      return const SizedBox.shrink();
    }
    return IgnorePointer(
      child: Container(
        constraints: BoxConstraints(
            maxWidth: (window.width - 26).clamp(0.0, 540.0),
            maxHeight: window.height - 20),
        decoration: BoxDecoration(
            color: const Color(0xE019232E),
            borderRadius: BorderRadius.circular(12),
            border: Border.all(color: Colors.white12)),
        clipBehavior: Clip.antiAlias,
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        child: Wrap(
            spacing: 14,
            runSpacing: 6,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: items),
      ),
    );
  }
}
