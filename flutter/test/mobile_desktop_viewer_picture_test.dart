import 'dart:typed_data';

import 'package:flutter/widgets.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_picture.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image/image.dart' as img;

void main() {
  testWidgets('viewer drops stale work and clears the displayed JPEG on stop',
      (tester) async {
    final service = DesktopViewerService()
      ..target =
          const ViewerDevice(id: '0000000001', name: 'Test', online: true)
      ..phase = ViewerPhase.watching;
    addTearDown(service.dispose);
    await tester.pumpWidget(ViewerPicture(service: service));
    final cached = imageCache.currentSizeBytes;
    final picture = img.encodeJpg(img.Image(width: 16, height: 8));

    // The engine codec completes outside the test binding's fake clock.
    await tester.runAsync(() async {
      service.latestFrame.value = Uint8List(1);
      service.latestFrame.value = null;
      service.latestFrame.value = picture;
      final wait = Stopwatch()..start();
      while (!tester.binding.hasScheduledFrame && wait.elapsed.inSeconds < 5) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
    });
    await tester.pump();
    RawImage current() => tester.widget<RawImage>(find.byType(RawImage));
    final shown = current().image;
    expect(shown?.width, 16);
    expect(shown?.height, 8);
    expect(imageCache.currentSizeBytes, cached);

    service.stop();
    expect(shown?.debugDisposed, isTrue);
    await tester.pump();
    expect(current().image, isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
