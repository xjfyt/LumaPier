import 'package:flutter/widgets.dart';

import '../../common.dart' show WakelockManager;
import '../../models/platform_model.dart' show bind;
import '../desktop_viewer/desktop_viewer_page.dart';

WidgetBuilder? get desktopViewerBuilder => (_) => DesktopViewerPage(
      allowHost: !bind.isOutgoingOnly(),
      setAwake: (key, active) {
        if (active) {
          WakelockManager.enable(key);
        } else {
          WakelockManager.disable(key);
        }
      },
    );
