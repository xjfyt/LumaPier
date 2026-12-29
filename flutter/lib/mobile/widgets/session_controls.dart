import 'package:flutter/material.dart';

/// Local controls sit above the remote canvas without resizing its coordinates.
/// Keep disconnect and collapse reachable even in split-screen windows.
class MobileSessionControls extends StatelessWidget {
  const MobileSessionControls({
    super.key,
    required this.expanded,
    required this.viewOnly,
    required this.label,
    required this.onToggle,
    required this.onDisconnect,
    required this.onMore,
    this.onQuality,
    this.onKeyboard,
    this.onGestures,
    this.onAndroidActions,
    this.onChat,
    this.touchMode = false,
  });

  final bool expanded;
  final bool viewOnly;
  final String Function(String) label;
  final VoidCallback onToggle;
  final VoidCallback onDisconnect;
  final VoidCallback onMore;
  final VoidCallback? onQuality;
  final VoidCallback? onKeyboard;
  final VoidCallback? onGestures;
  final VoidCallback? onAndroidActions;
  final VoidCallback? onChat;
  final bool touchMode;

  static const _blue = Color(0xFFA9CBFF);
  static const _red = Color(0xFFFFAAAA);
  static const _light = Color(0xFFF4F7FF);

  @override
  Widget build(BuildContext context) {
    final landscape =
        MediaQuery.orientationOf(context) == Orientation.landscape;
    return SafeArea(
      minimum: const EdgeInsets.all(8),
      child: LayoutBuilder(builder: (context, constraints) {
        // Leave enough space for both fixed controls above a floating IME.
        final side = landscape && constraints.maxHeight >= 152;
        final axis = side ? Axis.vertical : Axis.horizontal;
        final extent = side ? constraints.maxHeight : constraints.maxWidth;
        final actions = <(String, IconData, VoidCallback?)>[
          if (viewOnly) ('View Mode', Icons.visibility_outlined, null),
          if (expanded) ...[
            if (onQuality != null)
              ('Image Quality', Icons.tune_rounded, onQuality),
            if (!viewOnly && onKeyboard != null)
              ('Keyboard', Icons.keyboard_outlined, onKeyboard),
            if (!viewOnly && onGestures != null)
              touchMode
                  ? ('Touch mode', Icons.touch_app_outlined, onGestures)
                  : ('Mouse mode', Icons.mouse_outlined, onGestures),
            if (!viewOnly && onAndroidActions != null)
              ('Mobile Actions', Icons.phone_android_rounded, onAndroidActions),
            if (onChat != null)
              ('Chat', Icons.chat_bubble_outline_rounded, onChat),
            ('More', Icons.more_horiz_rounded, onMore),
          ],
        ];
        final captions = expanded &&
            extent >= 340 &&
            MediaQuery.textScalerOf(context).scale(11) <= 14;
        final buttonSize = captions
            ? ((extent - 8) / (actions.length + 2)).clamp(48.0, 58.0).toDouble()
            : 48.0;
        Widget item(String key, IconData icon, VoidCallback? onTap,
            {Color color = _blue, bool caption = true}) {
          final title = label(key);
          return Tooltip(
            message: title,
            excludeFromSemantics: true,
            child: Semantics(
              label: title,
              button: onTap != null,
              child: InkWell(
                onTap: onTap,
                borderRadius: BorderRadius.circular(14),
                child: SizedBox.square(
                  dimension: buttonSize,
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      Icon(icon, color: color, size: 23),
                      if (captions && caption) ...[
                        const SizedBox(height: 3),
                        ExcludeSemantics(
                          child: Text(
                            title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 11,
                              height: 1.2,
                              fontWeight: FontWeight.w500,
                              color: onTap == null || color == _red
                                  ? color
                                  : _light,
                            ),
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            ),
          );
        }

        final toggle = expanded
            ? item('Hide Toolbar',
                side ? Icons.chevron_right : Icons.expand_more, onToggle,
                caption: false)
            : item('Show Toolbar',
                side ? Icons.chevron_left : Icons.expand_less, onToggle);
        return Align(
          alignment: side
              ? Alignment.centerRight
              : expanded
                  ? Alignment.bottomCenter
                  : Alignment.bottomRight,
          child: Listener(
            // Gaps between buttons must never become remote clicks.
            behavior: HitTestBehavior.opaque,
            child: Material(
              color: const Color(0xF21A2436),
              elevation: 6,
              shadowColor: Colors.black45,
              shape: RoundedRectangleBorder(
                borderRadius: BorderRadius.circular(20),
                side: const BorderSide(color: Color(0x26FFFFFF)),
              ),
              child: Padding(
                padding: const EdgeInsets.all(4),
                child: Flex(
                  direction: axis,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (expanded)
                      item('Disconnect', Icons.power_settings_new_rounded,
                          onDisconnect,
                          color: _red),
                    if (actions.isNotEmpty)
                      Flexible(
                        child: SingleChildScrollView(
                          primary: false,
                          scrollDirection: axis,
                          child: Flex(
                            direction: axis,
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              for (final (name, icon, onTap) in actions)
                                item(name, icon, onTap),
                            ],
                          ),
                        ),
                      ),
                    toggle,
                  ],
                ),
              ),
            ),
          ),
        );
      }),
    );
  }
}
