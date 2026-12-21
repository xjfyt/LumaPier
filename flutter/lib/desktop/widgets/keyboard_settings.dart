import 'package:flutter/material.dart';
import '../../common/widgets/keyboard_shortcuts/shortcut_actions.dart';
import 'settings_surface.dart';

/// Desktop presentation only. The shared shortcut editor owns validation,
/// conflict handling, confirmation and persistence.
class KeyboardSettings extends StatelessWidget {
  const KeyboardSettings({
    super.key,
    required this.groups,
    required this.passThrough,
    required this.readOnly,
    required this.localize,
    required this.bindingFor,
    required this.onEdit,
    required this.onClear,
    required this.onReset,
  });

  final List<KeyboardShortcutActionGroup> groups;
  final bool passThrough;
  final bool readOnly;
  final String Function(String) localize;
  final String? Function(String) bindingFor;
  final ValueChanged<KeyboardShortcutActionEntry> onEdit;
  final ValueChanged<KeyboardShortcutActionEntry> onClear;
  final VoidCallback onReset;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return SettingsCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Wrap(
                  alignment: WrapAlignment.spaceBetween,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  spacing: 8,
                  children: [
                    Row(mainAxisSize: MainAxisSize.min, children: [
                      const Icon(Icons.keyboard_alt_outlined, size: 20),
                      const SizedBox(width: 12),
                      Flexible(
                          child: Text(localize('Function shortcuts'),
                              style: const TextStyle(
                                  fontSize: 14, fontWeight: FontWeight.w600))),
                    ]),
                    OutlinedButton(
                      onPressed: readOnly ? null : onReset,
                      style: OutlinedButton.styleFrom(
                        shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(4)),
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        foregroundColor: theme.colorScheme.onSurface,
                        minimumSize: const Size(0, 32),
                        textStyle:
                            theme.textTheme.labelLarge?.copyWith(fontSize: 13),
                      ),
                      child: Text(localize('Restore default shortcuts')),
                    ),
                  ],
                ),
                Text(
                  localize(passThrough
                      ? 'shortcut-passthrough-tip'
                      : 'local-shortcuts-tip'),
                  style: TextStyle(
                      fontSize: 12,
                      color: passThrough
                          ? settingsAccent(context)
                          : theme.colorScheme.onSurface.withOpacity(.72)),
                ),
              ],
            ),
          ),
          for (final group in groups) ...[
            _section(context, group.titleKey),
            for (final item in group.children)
              if (item is KeyboardShortcutActionEntry)
                _shortcut(context, item)
              else if (item is KeyboardShortcutActionSubgroup) ...[
                _section(context, item.titleKey, nested: true),
                for (final entry in item.entries) _shortcut(context, entry),
              ],
          ],
        ],
      ),
    );
  }

  Widget _section(BuildContext context, String name, {bool nested = false}) {
    final color = Theme.of(context).colorScheme.onSurface;
    return Semantics(
      header: true,
      child: Container(
        color: nested ? null : color.withOpacity(.035),
        padding: EdgeInsetsDirectional.fromSTEB(nested ? 26 : 16, 8, 12, 8),
        child: Text(localize(name),
            style: TextStyle(
              fontSize: 13,
              fontWeight: nested ? FontWeight.normal : FontWeight.w600,
              color: color.withOpacity(.75),
            )),
      ),
    );
  }

  Widget _shortcut(BuildContext context, KeyboardShortcutActionEntry entry) {
    final binding = bindingFor(entry.id);
    final label = localize(entry.labelKey);
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    final title = Text(label, style: const TextStyle(fontSize: 14));
    final controls = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Flexible(
          child: binding == null
              ? Text('—', style: TextStyle(color: theme.hintColor))
              : Wrap(
                  alignment: WrapAlignment.end,
                  spacing: 4,
                  runSpacing: 4,
                  children: [
                    for (final key in binding.split('+'))
                      DecoratedBox(
                        decoration: BoxDecoration(
                          color: dark
                              ? const Color(0xFF243F61)
                              : const Color(0xFFE6F1FF),
                          borderRadius: BorderRadius.circular(4),
                        ),
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                              horizontal: 7, vertical: 4),
                          child: Text(key,
                              style: TextStyle(
                                  fontSize: 12,
                                  color: dark
                                      ? const Color(0xFFB9D6FF)
                                      : const Color(0xFF215FAE))),
                        ),
                      ),
                  ],
                ),
        ),
        const SizedBox(width: 6),
        IconButton(
          visualDensity: VisualDensity.compact,
          tooltip: '${localize('Edit')} · $label',
          onPressed: readOnly ? null : () => onEdit(entry),
          icon: const Icon(Icons.edit_outlined, size: 17),
        ),
        if (binding != null)
          IconButton(
            visualDensity: VisualDensity.compact,
            tooltip: '${localize('Clear')} · $label',
            onPressed: readOnly ? null : () => onClear(entry),
            icon: const Icon(Icons.clear, size: 17),
          )
        else
          const SizedBox(width: 40),
      ],
    );

    return Container(
      key: ValueKey(entry.id),
      constraints: const BoxConstraints(minHeight: 56),
      decoration: BoxDecoration(
          border: Border(
        top: BorderSide(color: theme.colorScheme.onSurface.withOpacity(.09)),
      )),
      padding: const EdgeInsetsDirectional.fromSTEB(20, 6, 6, 6),
      alignment: AlignmentDirectional.centerStart,
      child: LayoutBuilder(builder: (context, box) {
        if (box.maxWidth < 390 ||
            MediaQuery.textScalerOf(context).scale(14) > 19) {
          return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                title,
                Align(
                    alignment: AlignmentDirectional.centerEnd, child: controls),
              ]);
        }
        return Row(children: [
          Expanded(flex: 4, child: title),
          const SizedBox(width: 8),
          Expanded(
              flex: 5,
              child: Align(
                  alignment: AlignmentDirectional.centerEnd, child: controls)),
        ]);
      }),
    );
  }
}
