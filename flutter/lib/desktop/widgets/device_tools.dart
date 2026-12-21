import 'dart:async';

import 'package:flutter/material.dart';

import 'quick_start_panel.dart';

/// Key this widget by device so closing a dialog from an obsolete detail page
/// cannot launch a tool on its replacement.
class DeviceToolsToolbar extends StatefulWidget {
  final List<QuickStartAction> actions;
  final String Function(String) localize;
  final String Function() read;
  final FutureOr<void> Function(String) write;
  final Widget Function(BuildContext, List<QuickStartAction>, VoidCallback)
      builder;

  const DeviceToolsToolbar({
    super.key,
    required this.actions,
    required this.localize,
    required this.read,
    required this.write,
    required this.builder,
  });

  @override
  State<DeviceToolsToolbar> createState() => _DeviceToolsToolbarState();
}

class _DeviceToolsToolbarState extends State<DeviceToolsToolbar> {
  late List<String> _order;

  @override
  void initState() {
    super.initState();
    _order =
        widget.read().split(',').where((id) => id.isNotEmpty).toSet().toList();
  }

  List<QuickStartAction> get _tools {
    final items = {for (final tool in widget.actions) tool.id: tool};
    return [
      for (final id in _order)
        if (items.containsKey(id)) items.remove(id)!,
      ...items.values,
    ];
  }

  Future<void> _save(List<String> visible) async {
    if (!mounted) return;
    // Retain the positions of tools unavailable on this device or platform.
    var index = 0;
    final next = [
      for (final id in _order) visible.contains(id) ? visible[index++] : id,
      ...visible.skip(index),
    ];
    await widget.write(next.join(','));
    if (mounted) setState(() => _order = next);
  }

  Future<void> _open() async {
    // Keep the picker stable if its source page is replaced or disposed.
    final tools = _tools;
    final localize = widget.localize;
    final selected = await showDialog<String>(
      context: context,
      builder: (_) => _ToolDialog(
        tools: tools,
        localize: localize,
        save: _save,
      ),
    );
    if (!mounted || selected == null) return;
    // Resolve against current permissions only after the picker has closed.
    for (final tool in widget.actions) {
      if (tool.id == selected) {
        tool.onPressed?.call();
        return;
      }
    }
  }

  @override
  Widget build(BuildContext context) =>
      widget.builder(context, _tools.take(4).toList(), _open);
}

class _ToolDialog extends StatefulWidget {
  final List<QuickStartAction> tools;
  final String Function(String) localize;
  final Future<void> Function(List<String>) save;

  const _ToolDialog({
    required this.tools,
    required this.localize,
    required this.save,
  });

  @override
  State<_ToolDialog> createState() => _ToolDialogState();
}

class _ToolDialogState extends State<_ToolDialog> {
  List<QuickStartAction>? _draft;
  bool _saving = false;
  bool _failed = false;

  void _move(int from, int to) {
    final items = _draft;
    if (items == null || _saving) return;
    setState(() {
      final item = items.removeAt(from);
      items.insert(to, item);
    });
  }

  Future<void> _save() async {
    final items = _draft!;
    setState(() => _saving = true);
    try {
      await widget.save(items.map((item) => item.id).toList());
      if (mounted) Navigator.pop(context);
    } catch (_) {
      if (mounted) {
        setState(() {
          _saving = false;
          _failed = true;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final text = widget.localize;
    final colors = Theme.of(context).colorScheme;
    final editing = _draft != null;
    return PopScope(
      canPop: !_saving,
      child: Dialog(
        insetPadding: const EdgeInsets.all(16),
        backgroundColor: Theme.of(context).brightness == Brightness.dark
            ? colors.surface
            : Colors.white,
        surfaceTintColor: Colors.transparent,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
        clipBehavior: Clip.antiAlias,
        child: SizedBox(
          width: 496,
          height: 600,
          child: Column(
            children: [
              Padding(
                padding: const EdgeInsetsDirectional.fromSTEB(24, 12, 12, 8),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(text('More tools'),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                              color: colors.onSurface,
                              fontSize: 18,
                              fontWeight: FontWeight.w600)),
                    ),
                    TextButton(
                      onPressed: _saving
                          ? null
                          : editing
                              ? _save
                              : () {
                                  setState(
                                      () => _draft = widget.tools.toList());
                                },
                      child: Text(text(editing ? 'Save' : 'Reorder')),
                    ),
                  ],
                ),
              ),
              if (editing)
                Padding(
                  padding:
                      const EdgeInsets.symmetric(horizontal: 18, vertical: 4),
                  child: Text(
                    text(_failed
                        ? 'Unable to save tool order'
                        : 'The first four tools appear on the toolbar'),
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: _failed ? colors.error : colors.onSurfaceVariant,
                      fontSize: 13,
                    ),
                  ),
                ),
              Expanded(child: editing ? _editor() : _picker()),
              Padding(
                padding: const EdgeInsets.all(16),
                child: SizedBox(
                  width: 144,
                  height: 40,
                  child: FilledButton(
                    onPressed: _saving ? null : () => Navigator.pop(context),
                    child: Text(text(editing ? 'Cancel' : 'Close')),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _picker() => ListView.builder(
        itemExtent: 56,
        itemCount: widget.tools.length,
        itemBuilder: (context, i) {
          final item = widget.tools[i];
          return InkWell(
            onTap: item.onPressed == null
                ? null
                : () => Navigator.pop(context, item.id),
            child: _row(item, const Icon(Icons.chevron_right, size: 19)),
          );
        },
      );

  Widget _editor() {
    final items = _draft!;
    return ReorderableListView.builder(
      itemCount: items.length,
      itemExtent: 56,
      buildDefaultDragHandles: false,
      onReorder: (old, next) => _move(old, next > old ? next - 1 : next),
      itemBuilder: (context, i) => Material(
        key: ValueKey(items[i].id),
        color: Colors.transparent,
        child: _row(
          items[i],
          Row(mainAxisSize: MainAxisSize.min, children: [
            IconButton(
              tooltip: widget.localize('Move up'),
              onPressed: _saving || i == 0 ? null : () => _move(i, i - 1),
              icon: const Icon(Icons.keyboard_arrow_up),
              visualDensity: VisualDensity.compact,
            ),
            IconButton(
              tooltip: widget.localize('Move down'),
              onPressed: _saving || i == items.length - 1
                  ? null
                  : () => _move(i, i + 1),
              icon: const Icon(Icons.keyboard_arrow_down),
              visualDensity: VisualDensity.compact,
            ),
            ReorderableDragStartListener(
              index: i,
              enabled: !_saving,
              child: const MouseRegion(
                cursor: SystemMouseCursors.grab,
                child: Icon(Icons.drag_indicator),
              ),
            ),
          ]),
        ),
      ),
    );
  }

  Widget _row(QuickStartAction item, Widget trailing) {
    final colors = Theme.of(context).colorScheme;
    final color = item.onPressed == null
        ? Theme.of(context).disabledColor
        : colors.onSurface;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 20),
      child: Row(children: [
        Icon(item.icon, color: color, size: 21),
        const SizedBox(width: 12),
        Expanded(
          child: Text(item.label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: color, fontSize: 15)),
        ),
        trailing,
      ]),
    );
  }
}
