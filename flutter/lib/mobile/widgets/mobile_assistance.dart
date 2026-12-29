import 'package:flutter/material.dart';

import 'mobile_palette.dart';

/// Hosts the existing ID formatter, discovery suggestions and connect action.
class MobileAssistance extends StatelessWidget {
  const MobileAssistance({
    super.key,
    required this.title,
    required this.description,
    required this.label,
    required this.field,
    required this.controller,
    required this.onConnect,
    this.fieldLabel,
    this.shortcuts = const [],
  });

  final String title;
  final String description;
  final String label;
  final Widget field;
  final TextEditingController controller;
  final VoidCallback onConnect;
  final String? fieldLabel;
  final List<Widget> shortcuts;

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    return Material(
      color: colors.surface,
      borderRadius: BorderRadius.circular(10),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(20, 24, 20, 30),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(title,
                style: TextStyle(
                  fontSize: 16,
                  height: 1.25,
                  fontWeight: FontWeight.w500,
                  color: colors.ink,
                )),
            const SizedBox(height: 10),
            Text(description,
                style: TextStyle(
                  fontSize: 13,
                  height: 18 / 13,
                  color: colors.muted,
                )),
            const SizedBox(height: 24),
            if (fieldLabel != null) ...[
              Text(fieldLabel!,
                  style: TextStyle(
                    fontSize: 13,
                    height: 18 / 13,
                    color: colors.ink,
                  )),
              const SizedBox(height: 10),
            ],
            field,
            const SizedBox(height: 24),
            ValueListenableBuilder<TextEditingValue>(
              valueListenable: controller,
              builder: (_, value, __) => FilledButton(
                onPressed: value.text.trim().isEmpty ? null : onConnect,
                style: FilledButton.styleFrom(
                  foregroundColor: Colors.white,
                  backgroundColor: colors.primary,
                  disabledBackgroundColor: colors.primary.withOpacity(.45),
                  disabledForegroundColor: Colors.white,
                  minimumSize: const Size.fromHeight(48),
                  shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(10)),
                  textStyle: Theme.of(context).textTheme.labelLarge?.copyWith(
                        fontSize: 16,
                        height: 1.25,
                        fontWeight: FontWeight.w500,
                      ),
                ),
                child: Text(label, textAlign: TextAlign.center),
              ),
            ),
            if (shortcuts.isNotEmpty) ...[
              const SizedBox(height: 10),
              Wrap(
                alignment: WrapAlignment.center,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 12,
                children: shortcuts,
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class MobileAction extends StatelessWidget {
  const MobileAction({
    super.key,
    required this.icon,
    required this.title,
    required this.onTap,
    this.subtitle,
    this.trailing,
  });

  final IconData icon;
  final String title;
  final String? subtitle;
  final VoidCallback onTap;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    return Material(
      color: colors.surface,
      borderRadius: BorderRadius.circular(10),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 64),
          child: Padding(
            padding: const EdgeInsetsDirectional.fromSTEB(16, 14, 12, 14),
            child: Row(children: [
              Container(
                width: 36,
                height: 36,
                decoration: BoxDecoration(
                  color: colors.primary.withOpacity(.1),
                  borderRadius: BorderRadius.circular(10),
                ),
                child: Icon(icon, color: colors.primary, size: 21),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(title,
                        style: TextStyle(
                            color: colors.ink,
                            fontSize: 15,
                            height: 1.3,
                            fontWeight: FontWeight.w500)),
                    if (subtitle != null) ...[
                      const SizedBox(height: 4),
                      Text(subtitle!,
                          style: TextStyle(
                              color: colors.muted, fontSize: 12, height: 1.35)),
                    ],
                  ],
                ),
              ),
              const SizedBox(width: 6),
              trailing ??
                  Icon(Icons.chevron_right_rounded,
                      size: 20, color: colors.muted),
            ]),
          ),
        ),
      ),
    );
  }
}
