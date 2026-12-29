import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../widgets/mobile_home.dart';
import '../widgets/mobile_palette.dart';
import 'desktop_viewer_service.dart';

const viewerRouteNotice = '优先直连，连接时可能经站点中转。';

String viewerDeviceNumber(String id) =>
    '${id.substring(0, 3)} ${id.substring(3, 6)} ${id.substring(6)}';

typedef _Request = Future<void> Function(ViewerDevice);

class ViewerComputer extends StatelessWidget {
  const ViewerComputer(
      {super.key,
      required this.device,
      required this.service,
      required this.compact});

  final bool compact;
  static double height(BuildContext context) =>
      76 +
      (MediaQuery.textScalerOf(context).scale(15) - 15)
              .clamp(0, double.infinity) *
          2.5;

  final ViewerDevice device;
  final DesktopViewerService service;

  String get _id => viewerDeviceNumber(device.id);

  Future<void> _details(BuildContext context) async {
    FocusScope.of(context).unfocus();
    final request = await showModalBottomSheet<_Request>(
      context: context,
      useSafeArea: true,
      isScrollControlled: true,
      backgroundColor: MobilePalette.of(context).surface,
      shape: const RoundedRectangleBorder(
          borderRadius: BorderRadius.vertical(top: Radius.circular(24))),
      builder: _sheet,
    );
    if (context.mounted && request != null) await request(device);
  }

  @override
  Widget build(BuildContext context) {
    final colors = MobilePalette.of(context);
    final scaler = MediaQuery.textScalerOf(context);
    final available = !service.busy && !service.hosting;
    final shortcut =
        device.online && !device.busy && device.mobileControl != false;
    final compact = this.compact || scaler.scale(15) > 18;
    final status = !device.online
        ? '离线'
        : device.busy
            ? '忙碌'
            : '在线';

    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: Material(
        color: colors.surface,
        borderRadius: BorderRadius.circular(12),
        clipBehavior: Clip.antiAlias,
        child: SizedBox(
          height: height(context),
          child: Row(children: [
            Expanded(
              child: InkWell(
                onTap: available ? () => _details(context) : null,
                child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      CustomPaint(
                        painter: MobileDeviceCover(
                            int.parse(device.id), !device.online),
                        child: SizedBox(
                          width: compact ? 72 : 108,
                          child: Align(
                            alignment: Alignment.topLeft,
                            child: Container(
                              margin: const EdgeInsets.all(5),
                              padding: const EdgeInsets.symmetric(
                                  horizontal: 5, vertical: 2),
                              decoration: BoxDecoration(
                                color: Colors.black.withOpacity(.62),
                                borderRadius: BorderRadius.circular(20),
                              ),
                              child: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    Icon(Icons.circle,
                                        size: 6,
                                        color: !device.online
                                            ? Colors.white60
                                            : device.busy
                                                ? Colors.amber
                                                : colors.online),
                                    const SizedBox(width: 3),
                                    Flexible(
                                        child: Text(status,
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: const TextStyle(
                                                color: Colors.white,
                                                fontSize: 10,
                                                height: 1.25))),
                                  ]),
                            ),
                          ),
                        ),
                      ),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          mainAxisAlignment: MainAxisAlignment.center,
                          children: [
                            Text(device.name,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  color:
                                      device.online ? colors.ink : colors.muted,
                                  fontSize: 15,
                                  height: 1.3,
                                  fontWeight: FontWeight.w500,
                                )),
                            const SizedBox(height: 6),
                            Row(children: [
                              Icon(Icons.window_rounded,
                                  size: 16,
                                  color: device.online
                                      ? colors.primary
                                      : colors.muted),
                              const SizedBox(width: 5),
                              Flexible(
                                  child: Text(
                                      compact &&
                                              shortcut &&
                                              scaler.scale(12) > 14
                                          ? '… ${device.id.substring(6)}'
                                          : _id,
                                      semanticsLabel: _id,
                                      textDirection: TextDirection.ltr,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: TextStyle(
                                          color: colors.muted,
                                          fontSize: 12,
                                          height: 1.25))),
                            ]),
                          ],
                        ),
                      ),
                      if (!shortcut)
                        Padding(
                            padding: const EdgeInsets.only(right: 12),
                            child: Icon(Icons.chevron_right_rounded,
                                color: colors.muted, size: 20)),
                    ]),
              ),
            ),
            if (shortcut)
              Padding(
                padding: const EdgeInsets.only(left: 6, right: 12),
                child: FilledButton(
                  style: FilledButton.styleFrom(
                    minimumSize: const Size(60, 36),
                    tapTargetSize: MaterialTapTargetSize.padded,
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    backgroundColor: colors.primary,
                    foregroundColor: Colors.white,
                  ),
                  onPressed: available ? () => service.control(device) : null,
                  child: const Text('操作'),
                ),
              ),
          ]),
        ),
      ),
    );
  }

  Widget _sheet(BuildContext context) {
    final colors = MobilePalette.of(context);
    final available = device.online && !device.busy;
    final modes = [device.mobileControl, device.watch, device.display];
    final notice = !device.online
        ? '电脑已离线，请先在电脑上登录。'
        : device.busy
            ? '电脑正在使用中，稍后请刷新设备列表。'
            : modes.contains(false)
                ? '连接方式受限，请检查电脑版本及站点配置。'
                : null;
    Widget action(IconData icon, String label, String description,
        bool? supported, _Request request) {
      final enabled = available && supported != false;
      return ListTile(
        enabled: enabled,
        contentPadding: EdgeInsets.zero,
        leading: Icon(icon, color: enabled ? colors.primary : colors.muted),
        title: Text(label),
        subtitle: Text(
            available && supported == false ? '暂不支持$label' : description,
            style: TextStyle(color: colors.muted, fontSize: 13)),
        trailing: enabled
            ? Icon(Icons.chevron_right_rounded, color: colors.muted)
            : null,
        onTap: enabled ? () => Navigator.of(context).pop(request) : null,
      );
    }

    return SafeArea(
      top: false,
      child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(20, 12, 20, 24),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            Expanded(
                child: Text(device.name,
                    style: TextStyle(
                        color: colors.ink,
                        fontSize: 18,
                        fontWeight: FontWeight.w600))),
            IconButton(
                tooltip: '关闭详情',
                onPressed: () => Navigator.of(context).pop(),
                icon: const Icon(Icons.close_rounded)),
          ]),
          Wrap(crossAxisAlignment: WrapCrossAlignment.center, children: [
            Text('ID  $_id',
                textDirection: TextDirection.ltr,
                style: TextStyle(color: colors.muted)),
            CopyViewerId(id: device.id),
          ]),
          Divider(color: colors.divider),
          if (notice != null)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 8),
              child: Text(notice, style: TextStyle(color: colors.muted)),
            ),
          action(Icons.touch_app_outlined, '操作', '通过触控和键盘操作电脑',
              device.mobileControl, service.control),
          action(Icons.visibility_outlined, '观看', '只查看电脑画面', device.watch,
              service.watch),
          action(Icons.tablet_android_rounded, '副屏', '显示电脑的扩展屏，不发送键鼠输入',
              device.display, service.display),
          if (available && modes.any((mode) => mode != false))
            Padding(
              padding: const EdgeInsets.only(top: 12),
              child: Text('电脑确认后优先直连，预览可能经站点中转。',
                  style: TextStyle(
                      color: colors.muted, fontSize: 13, height: 1.5)),
            ),
        ]),
      ),
    );
  }
}

class CopyViewerId extends StatefulWidget {
  const CopyViewerId({super.key, required this.id});
  final String id;

  @override
  State<CopyViewerId> createState() => _CopyIdState();
}

class _CopyIdState extends State<CopyViewerId> {
  String _label = '复制 ID';
  Timer? _reset;

  @override
  void dispose() {
    _reset?.cancel();
    super.dispose();
  }

  Future<void> _copy() async {
    final id = widget.id;
    var result = '已复制';
    try {
      await Clipboard.setData(ClipboardData(text: id));
    } on PlatformException {
      result = '复制失败';
    }
    if (!mounted || widget.id != id) return;
    _reset?.cancel();
    setState(() => _label = result);
    _reset = Timer(
        const Duration(seconds: 2), () => setState(() => _label = '复制 ID'));
  }

  @override
  Widget build(BuildContext context) => TextButton.icon(
      onPressed: _copy,
      style: TextButton.styleFrom(
          foregroundColor: MobilePalette.of(context).primary),
      icon: const Icon(Icons.copy_rounded, size: 16),
      label: Semantics(liveRegion: true, child: Text(_label)));
}
