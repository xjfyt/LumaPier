import 'package:flutter/material.dart';

import '../../common/formatter/id_formatter.dart';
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

/// Suggestions are part of the scrollable form so they cannot cover the
/// confirmation button or extend behind the system keyboard.
class MobilePartnerField extends StatelessWidget {
  const MobilePartnerField({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.hint,
    required this.clearLabel,
    required this.onSubmit,
    required this.matches,
    this.onChanged,
  });

  final IDTextEditingController controller;
  final FocusNode focusNode;
  final String hint;
  final String clearLabel;
  final VoidCallback onSubmit;
  final Iterable<MobilePartnerMatch> Function(String) matches;
  final ValueChanged<String>? onChanged;

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    final border = OutlineInputBorder(
      borderRadius: BorderRadius.circular(10),
      borderSide: BorderSide.none,
    );
    return TextFieldTapRegion(
      child: Column(
        children: [
          TextField(
            controller: controller,
            focusNode: focusNode,
            autocorrect: false,
            enableSuggestions: false,
            keyboardType: TextInputType.visiblePassword,
            inputFormatters: [IDTextInputFormatter()],
            textInputAction: TextInputAction.go,
            scrollPadding: const EdgeInsets.fromLTRB(16, 16, 16, 88),
            onChanged: onChanged,
            onSubmitted: (_) {
              if (controller.id.isNotEmpty) onSubmit();
            },
            onTapOutside: (_) => focusNode.unfocus(),
            style: TextStyle(color: colors.ink, fontSize: 16, height: 1.25),
            cursorColor: colors.primary,
            decoration: InputDecoration(
              filled: true,
              fillColor: colors.subtle,
              contentPadding:
                  const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
              border: border,
              enabledBorder: border,
              focusedBorder: border.copyWith(
                  borderSide: BorderSide(color: colors.primary)),
              hintText: hint,
              hintStyle: TextStyle(fontSize: 15, color: colors.muted),
              suffixIcon: ValueListenableBuilder<TextEditingValue>(
                valueListenable: controller,
                builder: (_, value, __) => value.text.isEmpty
                    ? const SizedBox.shrink()
                    : IconButton(
                        tooltip: clearLabel,
                        icon: Icon(Icons.cancel_rounded,
                            size: 18, color: colors.muted),
                        onPressed: () {
                          controller.clear();
                          onChanged?.call('');
                          focusNode.requestFocus();
                        },
                      ),
              ),
            ),
          ),
          ListenableBuilder(
            listenable: Listenable.merge([focusNode, controller]),
            builder: (_, __) {
              if (!focusNode.hasFocus ||
                  controller.id.isEmpty ||
                  !controller.value.composing.isCollapsed) {
                return const SizedBox.shrink();
              }
              final entries = matches(controller.text).take(5).toList();
              if (entries.isEmpty) return const SizedBox.shrink();
              return ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 164),
                child: ListView.builder(
                  primary: false,
                  shrinkWrap: true,
                  padding: EdgeInsets.zero,
                  itemCount: entries.length,
                  itemBuilder: (context, index) {
                    final entry = entries[index];
                    return ListTile(
                      contentPadding:
                          const EdgeInsetsDirectional.only(start: 8, end: 8),
                      title: Text(
                          entry.name.isEmpty ? formatID(entry.id) : entry.name,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: 14, color: colors.ink)),
                      subtitle: entry.name.isEmpty
                          ? null
                          : Text(formatID(entry.id),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style:
                                  TextStyle(fontSize: 12, color: colors.muted)),
                      trailing: Row(mainAxisSize: MainAxisSize.min, children: [
                        if (entry.online) ...[
                          Icon(Icons.circle, color: colors.online, size: 7),
                          const SizedBox(width: 6),
                        ],
                        Icon(Icons.north_west_rounded,
                            color: colors.muted, size: 18),
                      ]),
                      onTap: () {
                        focusNode.unfocus();
                        controller.id = entry.id;
                      },
                    );
                  },
                ),
              );
            },
          ),
        ],
      ),
    );
  }
}

typedef MobilePartnerMatch = ({String id, String name, bool online});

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
