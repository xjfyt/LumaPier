import 'dart:io' show Platform;

import 'package:flutter/material.dart';

import '../widgets/mobile_palette.dart';
import 'android_host/android_host_page.dart';
import 'desktop_viewer_service.dart';
import 'viewer_computer.dart';

/// Search and collapsed sections belong to this visit to the directory.
class ViewerDirectory extends StatefulWidget {
  const ViewerDirectory(
      {super.key, required this.service, required this.allowHost});

  final DesktopViewerService service;
  final bool allowHost;

  @override
  State<ViewerDirectory> createState() => _ViewerDirectoryState();
}

class _ViewerDirectoryState extends State<ViewerDirectory> {
  final _search = TextEditingController();
  final _scroll = ScrollController(keepScrollOffset: false);
  bool _searching = false;
  bool _showOnline = true;
  bool _showOffline = true;
  DesktopViewerService get _service => widget.service;

  @override
  void dispose() {
    _scroll.dispose();
    _search.dispose();
    super.dispose();
  }

  void _resetSearch({bool close = false}) {
    _search.clear();
    if (_scroll.hasClients) _scroll.jumpTo(0);
    setState(() => _searching = !close);
  }

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    return PopScope<void>(
      canPop: !_searching && !_service.reinviting,
      onPopInvokedWithResult: (popped, _) {
        _service.cancelReinvite();
        if (!popped && _searching) _resetSearch(close: true);
      },
      child: Scaffold(
        backgroundColor: colors.background,
        appBar: AppBar(
          backgroundColor: colors.background,
          foregroundColor: colors.ink,
          elevation: 0,
          leading: _searching
              ? BackButton(onPressed: () => _resetSearch(close: true))
              : null,
          titleSpacing: _searching ? 0 : null,
          title: _searching
              ? TextField(
                  controller: _search,
                  autofocus: true,
                  autocorrect: false,
                  enableSuggestions: false,
                  textInputAction: TextInputAction.search,
                  style: TextStyle(fontSize: 16, color: colors.ink),
                  decoration: InputDecoration(
                    border: InputBorder.none,
                    hintText: '名称或设备号',
                    hintStyle: TextStyle(color: colors.muted),
                    suffixIcon: _search.text.isEmpty
                        ? null
                        : IconButton(
                            tooltip: '清空搜索',
                            icon: const Icon(Icons.cancel_rounded, size: 20),
                            color: colors.muted,
                            onPressed: _resetSearch,
                          ),
                  ),
                  onChanged: (_) {
                    if (_scroll.hasClients) _scroll.jumpTo(0);
                    setState(() {});
                  },
                )
              : Text('我的电脑',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: colors.ink, fontSize: 18)),
          actions: [
            if (!_searching)
              IconButton(
                tooltip: '搜索设备',
                onPressed: _service.reinviting ? null : _resetSearch,
                icon: const Icon(Icons.search_rounded),
              ),
            IconButton(
              tooltip: '刷新设备',
              onPressed: _service.busy ? null : _service.refresh,
              icon: const Icon(Icons.refresh_rounded),
            ),
          ],
        ),
        body: SafeArea(
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 1140),
              child: LayoutBuilder(
                  builder: (_, box) => _directory(colors, box.maxWidth)),
            ),
          ),
        ),
      ),
    );
  }

  Widget _error() => Semantics(
        liveRegion: true,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 12),
          child: Text(_service.error!,
              style: TextStyle(color: Theme.of(context).colorScheme.error)),
        ),
      );

  Widget _retryCard(MobilePalette colors,
      ({String id, String name, String mode}) retry, double width) {
    final checking = _service.reinviting;
    final details = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Semantics(
          liveRegion: true,
          child: Row(children: [
            Icon(checking ? Icons.sync_rounded : Icons.link_off_rounded,
                size: 20, color: colors.muted),
            const SizedBox(width: 8),
            Expanded(
                child: Text(checking ? '正在核对设备…' : _service.error ?? '桌面连接已断开',
                    style: TextStyle(
                        color: colors.ink, fontWeight: FontWeight.w600))),
          ]),
        ),
        const SizedBox(height: 8),
        Text(retry.name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(color: colors.ink)),
        Text('ID  ${viewerDeviceNumber(retry.id)} · ${retry.mode}',
            style: TextStyle(color: colors.muted, fontSize: 13)),
      ],
    );
    final wide =
        width >= 680 && MediaQuery.textScalerOf(context).scale(14) <= 18;
    final actions = Wrap(
      alignment: WrapAlignment.spaceBetween,
      spacing: 12,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Text('需电脑重新确认', style: TextStyle(color: colors.muted, fontSize: 12)),
        if (checking)
          TextButton(
              onPressed: _service.cancelReinvite, child: const Text('取消重邀'))
        else
          FilledButton.icon(
            style: FilledButton.styleFrom(
                backgroundColor: colors.primary, foregroundColor: Colors.white),
            onPressed:
                _service.busy || _service.hosting ? null : _service.reinvite,
            icon: const Icon(Icons.refresh_rounded, size: 18),
            label: const Text('重新邀请'),
          ),
      ],
    );
    return Material(
      color: colors.surface,
      borderRadius: BorderRadius.circular(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: wide
            ? Row(children: [
                Expanded(child: details),
                const SizedBox(width: 12),
                actions
              ])
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [details, const SizedBox(height: 8), actions]),
      ),
    );
  }

  Widget _directory(MobilePalette colors, double width) {
    final retry = _service.retryTarget;
    final query = _search.text.trim().toLowerCase();
    final digits = query.replaceAll(RegExp(r'[\s-]'), '');
    final online = <ViewerDevice>[];
    final offline = <ViewerDevice>[];
    for (final device in _service.devices) {
      if (query.isNotEmpty &&
          !device.name.toLowerCase().contains(query) &&
          (digits.isEmpty || !device.id.contains(digits))) continue;
      (device.online ? online : offline).add(device);
    }
    const gap = 12.0;
    final columns =
        ((width - 32 + gap) / (320 + gap)).floor().clamp(1, 3).toInt();
    final compact = (width - 32 - (columns - 1) * gap) / columns < 328;
    return RefreshIndicator(
      onRefresh: _service.refresh,
      child: CustomScrollView(
        controller: _scroll,
        keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
        physics: const AlwaysScrollableScrollPhysics(),
        slivers: [
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 0),
            sliver: SliverList.list(children: [
              if (!_searching) ...[
                Row(children: [
                  Icon(Icons.account_circle_outlined,
                      size: 18, color: colors.muted),
                  const SizedBox(width: 6),
                  Expanded(
                      child: Row(children: [
                    Flexible(
                      child: Text(_service.account,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                              color: colors.ink, fontWeight: FontWeight.w600)),
                    ),
                    const SizedBox(width: 10),
                    Flexible(
                      child: Text(_service.site,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(color: colors.muted, fontSize: 13)),
                    ),
                  ])),
                  IconButton(
                    tooltip: '退出登录',
                    onPressed: _service.signOut,
                    icon: Icon(Icons.logout_rounded,
                        color: colors.muted, size: 20),
                  ),
                ]),
                if (Platform.isAndroid && widget.allowHost)
                  Material(
                    color: colors.surface,
                    borderRadius: BorderRadius.circular(16),
                    clipBehavior: Clip.antiAlias,
                    child: ListTile(
                      enabled: !_service.busy && !_service.hosting,
                      leading: Icon(Icons.phone_android_rounded,
                          color: colors.primary),
                      minLeadingWidth: 24,
                      horizontalTitleGap: 12,
                      title: const Text('允许电脑连接'),
                      subtitle: const Text('同账号电脑可请求观看或操作此手机，每次都需你确认。'),
                      trailing: const Icon(Icons.chevron_right_rounded),
                      onTap: () => Navigator.of(context).push(
                        MaterialPageRoute<void>(
                          builder: (_) => AndroidHostPage(service: _service),
                        ),
                      ),
                    ),
                  ),
              ],
              if (_service.busy) const LinearProgressIndicator(),
              if (retry != null && !_searching)
                _retryCard(colors, retry, width)
              else if (_service.error != null)
                Row(children: [
                  Expanded(child: _error()),
                  TextButton(
                    onPressed: _service.busy ? null : _service.refresh,
                    child: const Text('刷新'),
                  ),
                ])
              else if (!_service.busy && _service.devices.isEmpty) ...[
                const SizedBox(height: 36),
                Icon(Icons.desktop_windows_rounded,
                    size: 46, color: colors.muted),
                const SizedBox(height: 12),
                Text('还没有 Windows 电脑',
                    textAlign: TextAlign.center,
                    style: TextStyle(
                        fontWeight: FontWeight.w600, color: colors.ink)),
                const SizedBox(height: 6),
                Text('请先在电脑上登录相同的站点和账号。',
                    textAlign: TextAlign.center,
                    style: TextStyle(color: colors.muted)),
                TextButton(
                    onPressed: _service.refresh, child: const Text('重新加载')),
              ],
              if (query.isNotEmpty &&
                  online.isEmpty &&
                  offline.isEmpty &&
                  _service.devices.isNotEmpty &&
                  !_service.busy) ...[
                const SizedBox(height: 36),
                Icon(Icons.search_off_rounded, size: 42, color: colors.muted),
                const SizedBox(height: 12),
                Text('没有匹配的电脑',
                    textAlign: TextAlign.center,
                    style: TextStyle(color: colors.ink)),
                TextButton(onPressed: _resetSearch, child: const Text('清空筛选')),
              ],
              if (online.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 12),
                  child: Text(viewerRouteNotice,
                      style: TextStyle(color: colors.muted, fontSize: 12)),
                ),
            ]),
          ),
          for (final group in [online, offline])
            if (group.isNotEmpty) ...[
              SliverToBoxAdapter(
                  child: _header(colors, group, query.isNotEmpty)),
              if (query.isNotEmpty ||
                  (group.first.online ? _showOnline : _showOffline))
                SliverPadding(
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  sliver: SliverGrid.builder(
                    gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                      crossAxisCount: columns,
                      mainAxisExtent: ViewerComputer.height(context) + 10,
                      crossAxisSpacing: gap,
                    ),
                    itemCount: group.length,
                    itemBuilder: (_, index) => ViewerComputer(
                      key: ValueKey(group[index].id),
                      compact: compact,
                      device: group[index],
                      service: _service,
                    ),
                  ),
                ),
            ],
          const SliverToBoxAdapter(child: SizedBox(height: 16)),
        ],
      ),
    );
  }

  Widget _header(
      MobilePalette colors, List<ViewerDevice> group, bool filtering) {
    final online = group.first.online;
    final expanded = online ? _showOnline : _showOffline;
    final title = '${online ? '在线' : '离线'}设备  ${group.length}';
    final label = Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
      child: Row(children: [
        if (!filtering) ...[
          AnimatedRotation(
            turns: expanded ? .25 : 0,
            duration: const Duration(milliseconds: 160),
            child: Icon(Icons.chevron_right_rounded,
                size: 20, color: colors.muted),
          ),
          const SizedBox(width: 4),
        ],
        Text(title,
            style: TextStyle(
                color: colors.ink, fontSize: 14, fontWeight: FontWeight.w600)),
        if (online &&
            (expanded || filtering) &&
            MediaQuery.textScalerOf(context).scale(12) <= 14) ...[
          const SizedBox(width: 8),
          Expanded(
              child: Text('点设备查看连接方式',
                  textAlign: TextAlign.end,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: colors.muted, fontSize: 12))),
        ],
      ]),
    );
    if (filtering) return label;
    return Semantics(
      button: true,
      expanded: expanded,
      child: InkWell(
        onTap: () => setState(() {
          if (online) {
            _showOnline = !_showOnline;
          } else {
            _showOffline = !_showOffline;
          }
        }),
        child: label,
      ),
    );
  }
}
