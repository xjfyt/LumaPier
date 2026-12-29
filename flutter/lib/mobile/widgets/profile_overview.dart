import 'package:flutter/material.dart';

import 'mobile_palette.dart';

/// Profile shortcuts use the same handlers as the corresponding settings.
class ProfileAction {
  const ProfileAction(this.icon, this.label, this.open, {this.value});

  final IconData icon;
  final String label;
  final VoidCallback open;
  final String? value;
}

class ProfileOverview extends StatelessWidget {
  const ProfileOverview({
    super.key,
    required this.name,
    required this.subtitle,
    required this.groups,
    this.accountHint,
    this.avatar,
    this.onAccount,
    this.scan,
  });

  final String name;
  final String subtitle;
  final String? accountHint;
  final List<List<ProfileAction>> groups;
  final Widget? avatar;
  final VoidCallback? onAccount;
  final Widget? scan;

  @override
  Widget build(BuildContext context) {
    final palette = MobilePalette.of(context);
    final tablet = MediaQuery.sizeOf(context).shortestSide >= 600;
    final largeText = MediaQuery.textScalerOf(context).scale(13) > 18;
    final inset = tablet ? 24.0 : 16.0;
    return Material(
      color: palette.background,
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 640),
          child: ListView(
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            padding: EdgeInsets.fromLTRB(inset, 20, inset, 24),
            children: [
              _header(context, palette, tablet),
              if (accountHint != null && onAccount != null) ...[
                const SizedBox(height: 12),
                Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  if (tablet || !largeText) ...[
                    Icon(Icons.info_outline_rounded,
                        size: 18, color: palette.muted),
                    const SizedBox(width: 8),
                  ],
                  Expanded(
                    child: Text(accountHint!,
                        style: TextStyle(
                            fontSize: 13, height: 1.4, color: palette.muted)),
                  ),
                ]),
              ],
              for (final group in groups)
                if (group.isNotEmpty) ...[
                  const SizedBox(height: 16),
                  Material(
                    color: palette.surface,
                    borderRadius: BorderRadius.circular(10),
                    clipBehavior: Clip.antiAlias,
                    child: Column(children: [
                      for (var i = 0; i < group.length; i++) ...[
                        if (i > 0)
                          Divider(
                              height: .5,
                              thickness: .5,
                              indent: 46,
                              color: palette.divider),
                        _ProfileRow(group[i]),
                      ],
                    ]),
                  ),
                ],
            ],
          ),
        ),
      ),
    );
  }

  Widget _header(BuildContext context, MobilePalette colors, bool tablet) {
    final portrait = CircleAvatar(
      radius: 32,
      backgroundColor: colors.primary.withOpacity(.12),
      child:
          avatar ?? Icon(Icons.person_rounded, size: 38, color: colors.primary),
    );
    Widget label({bool stacked = false}) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(name,
                maxLines: stacked ? 2 : 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: tablet ? 24 : 22,
                  fontWeight: FontWeight.w500,
                  height: 1.28,
                  color: colors.ink,
                )),
            const SizedBox(height: 4),
            Row(children: [
              Flexible(
                child: Text(subtitle,
                    style: TextStyle(
                        fontSize: 13, height: 1.38, color: colors.muted)),
              ),
              if (onAccount != null)
                Icon(Icons.chevron_right_rounded,
                    size: 18, color: colors.muted),
            ]),
          ],
        );
    final qr = scan == null
        ? null
        : Material(
            color: colors.surface,
            shape: const CircleBorder(),
            clipBehavior: Clip.antiAlias,
            child: SizedBox.square(dimension: 44, child: scan),
          );
    Widget account(Widget child) => Semantics(
          button: onAccount != null,
          child: InkWell(
            borderRadius: BorderRadius.circular(12),
            onTap: onAccount,
            child: child,
          ),
        );
    final fontSize = MediaQuery.textScalerOf(context).scale(13);
    return LayoutBuilder(builder: (context, space) {
      final available = space.maxWidth - 80 - (qr == null ? 0 : 52);
      // Preserve the account scope at large text scales and in split screen.
      if (available < fontSize * 10) {
        return Stack(children: [
          account(
              Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            portrait,
            const SizedBox(height: 10),
            label(stacked: true),
          ])),
          if (qr != null) PositionedDirectional(top: 10, end: 0, child: qr),
        ]);
      }
      return Row(children: [
        Expanded(
          child: account(Row(children: [
            portrait,
            SizedBox(width: tablet ? 16 : 12),
            Expanded(child: label()),
          ])),
        ),
        if (qr != null) ...[const SizedBox(width: 8), qr],
      ]);
    });
  }
}

class _ProfileRow extends StatelessWidget {
  const _ProfileRow(this.action);
  final ProfileAction action;

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    final label = Text(action.label,
        style: TextStyle(fontSize: 15, height: 1.35, color: colors.ink));
    return Semantics(
      button: true,
      child: InkWell(
          onTap: action.open,
          child: Container(
            constraints: const BoxConstraints(minHeight: 52),
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
            child: Row(children: [
              Icon(action.icon, size: 20, color: colors.ink),
              const SizedBox(width: 12),
              Expanded(
                child: action.value == null
                    ? label
                    : OverflowBar(
                        alignment: MainAxisAlignment.spaceBetween,
                        overflowAlignment: OverflowBarAlignment.start,
                        spacing: 8,
                        overflowSpacing: 2,
                        children: [
                          label,
                          Text(action.value!,
                              style:
                                  TextStyle(fontSize: 13, color: colors.muted)),
                        ],
                      ),
              ),
              Icon(Icons.chevron_right_rounded, size: 20, color: colors.muted),
            ]),
          )),
    );
  }
}
