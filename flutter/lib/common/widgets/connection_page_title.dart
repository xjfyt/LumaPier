import 'package:flutter/material.dart';

import '../../common.dart';

Color connectionAccent(ThemeData theme) => Color.alphaBlend(
      theme.brightness == Brightness.dark
          ? Colors.white.withOpacity(0.48)
          : Colors.black.withOpacity(0.18),
      theme.colorScheme.secondary,
    );

Widget getConnectionPageTitle(BuildContext context, bool isWeb) {
  final theme = Theme.of(context);
  final accent = connectionAccent(theme);
  return Row(
    children: [
      Icon(Icons.connected_tv, size: 22, color: accent),
      const SizedBox(width: 10),
      Flexible(
        child: Semantics(
          header: true,
          child: Text(
            translate('Control Remote Desktop'),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: theme.textTheme.titleLarge?.copyWith(
              fontWeight: FontWeight.w600,
              height: 1.25,
            ),
          ),
        ),
      ),
      Tooltip(
        waitDuration: const Duration(milliseconds: 300),
        message: translate(isWeb ? 'web_id_input_tip' : 'id_input_tip'),
        child: Padding(
          padding: const EdgeInsets.all(7),
          child: Icon(Icons.help_outline_outlined,
              size: 18, color: theme.colorScheme.onSurface.withOpacity(0.65)),
        ),
      ),
    ],
  );
}
