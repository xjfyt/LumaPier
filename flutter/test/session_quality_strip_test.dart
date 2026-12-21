import 'package:flutter/material.dart';
import 'package:flutter_hbb/desktop/widgets/session_quality_strip.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Widget host(Widget child, {double width = 920}) => MaterialApp(
        home: MediaQuery(
          data: MediaQueryData(size: Size(width, 500)),
          child:
              Stack(children: [Positioned(top: 10, right: 10, child: child)]),
        ),
      );

  testWidgets('absent telemetry never becomes placeholder measurements',
      (tester) async {
    await tester.pumpWidget(host(const SessionQualityStrip(
      chroma: '-',
      speed: ' ',
      delay: '-1',
      targetBitrate: '-',
      width: 0,
      height: 1080,
    )));
    expect(find.byType(Text), findsNothing);
  });

  testWidgets('idle desktop keeps the actual latency and stream details',
      (tester) async {
    await tester.pumpWidget(host(const SessionQualityStrip(
      elapsed: Duration(hours: 25, minutes: 3, seconds: 4),
      connection: 'Direct',
      transport: 'UDP',
      fps: '0',
      delay: '68',
      speed: '5.14kB/s',
      width: 1920,
      height: 1080,
      codec: 'VP9',
      chroma: '4:2:0',
      targetBitrate: '1024',
    )));
    for (final value in [
      '25:03:04',
      'UDP · Direct',
      '0 FPS',
      '68 ms',
      '5.14kB/s',
      '1920×1080',
      'VP9 4:2:0',
      '1024 kbps'
    ]) {
      expect(find.text(value), findsOneWidget);
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('narrow floating viewport wraps per-display frame rates',
      (tester) async {
    await tester.pumpWidget(host(
        const SessionQualityStrip(
          connection: 'Relay',
          fps: '24  0 - 60',
          delay: '156',
          speed: '888.24kB/s',
        ),
        width: 165));
    expect(find.text('#1  24 FPS'), findsOneWidget);
    expect(find.text('#2  0 FPS'), findsOneWidget);
    expect(find.text('#3  0 FPS'), findsNothing);
    expect(find.text('#4  60 FPS'), findsOneWidget);
    expect(
        tester.getSize(find.byType(SessionQualityStrip)).width, lessThan(165));
    expect(tester.takeException(), isNull);
  });
}
