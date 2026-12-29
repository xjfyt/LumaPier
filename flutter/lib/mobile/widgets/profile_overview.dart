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
    this.avatar,
    this.onAccount,
    this.scan,
  });

  final String name;
  final String subtitle;
  final List<List<ProfileAction>> groups;
  final Widget? avatar;
  final VoidCallback? onAccount;
  final Widget? scan;

  @override
  Widget build(BuildContext context) {
    final palette = MobilePalette.of(context);
    final tablet = MediaQuery.sizeOf(context).shortestSide >= 600;
    final inset = tablet ? 24.0 : 16.0;
    return Material(
      color: palette.background,
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 640),
          child: ListView(
            padding: EdgeInsets.fromLTRB(inset, 20, inset, 24),
            children: [
              Row(children: [
                Expanded(
                  child: InkWell(
                    borderRadius: BorderRadius.circular(12),
                    onTap: onAccount,
                    child: Row(children: [
                      CircleAvatar(
                        radius: 32,
                        backgroundColor: palette.primary.withOpacity(.12),
                        child: avatar ??
                            Icon(Icons.person_rounded,
                                size: 38, color: palette.primary),
                      ),
                      SizedBox(width: tablet ? 16 : 12),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              name,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                fontSize: tablet ? 24 : 22,
                                fontWeight: FontWeight.w500,
                                height: 1.28,
                                color: palette.ink,
                              ),
                            ),
                            const SizedBox(height: 4),
                            Row(children: [
                              Flexible(
                                child: Text(
                                  subtitle,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                      fontSize: 13,
                                      height: 1.38,
                                      color: palette.muted),
                                ),
                              ),
                              if (onAccount != null)
                                Icon(Icons.chevron_right_rounded,
                                    size: 18, color: palette.muted),
                            ]),
                          ],
                        ),
                      ),
                    ]),
                  ),
                ),
                if (scan != null) ...[
                  const SizedBox(width: 8),
                  Material(
                    color: palette.surface,
                    shape: const CircleBorder(),
                    clipBehavior: Clip.antiAlias,
                    child: SizedBox.square(dimension: 44, child: scan),
                  ),
                ],
              ]),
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
}

class _ProfileRow extends StatelessWidget {
  const _ProfileRow(this.action);
  final ProfileAction action;

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    return InkWell(
      onTap: action.open,
      child: Container(
        constraints: const BoxConstraints(minHeight: 52),
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
        child: Row(children: [
          Icon(action.icon, size: 20, color: colors.ink),
          const SizedBox(width: 12),
          Expanded(
            child: LayoutBuilder(builder: (context, box) {
              final limit = (box.maxWidth * .45).clamp(0.0, 170.0).toDouble();
              return Row(children: [
                Expanded(
                  child: Text(action.label,
                      style: TextStyle(
                          fontSize: 15, height: 1.35, color: colors.ink)),
                ),
                if (action.value != null) ...[
                  const SizedBox(width: 8),
                  ConstrainedBox(
                    constraints: BoxConstraints(maxWidth: limit),
                    child: Text(action.value!,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: 13, color: colors.muted)),
                  ),
                ],
              ]);
            }),
          ),
          Icon(Icons.chevron_right_rounded, size: 20, color: colors.muted),
        ]),
      ),
    );
  }
}
