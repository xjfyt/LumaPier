import 'package:desktop_multi_window/desktop_multi_window.dart'
    show WindowController;
import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/desktop/pages/desktop_home_page.dart';
import 'package:flutter_hbb/desktop/pages/desktop_setting_page.dart';
import 'package:flutter_hbb/desktop/widgets/main_window.dart';
import 'package:flutter_hbb/desktop/widgets/tabbar_widget.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/state_model.dart';
import 'package:flutter_hbb/utils/multi_window_manager.dart';
import 'package:get/get.dart';
import 'package:url_launcher/url_launcher.dart';
import 'package:window_manager/window_manager.dart';
// import 'package:flutter/services.dart';

import '../../common/shared_state.dart';

enum _MenuAction { addDevice, feedback, about, updates }

class DesktopTabPage extends StatefulWidget {
  const DesktopTabPage({Key? key}) : super(key: key);

  @override
  State<DesktopTabPage> createState() => _DesktopTabPageState();

  static void onAddSetting(
      {SettingsTabKey initialPage = SettingsTabKey.general}) {
    try {
      DesktopTabController tabController = Get.find<DesktopTabController>();
      tabController.add(TabInfo(
          key: kTabLabelSettingPage,
          label: kTabLabelSettingPage,
          selectedIcon: Icons.build_sharp,
          unselectedIcon: Icons.build_outlined,
          page: DesktopSettingPage(
            key: const ValueKey(kTabLabelSettingPage),
            initialTabkey: initialPage,
            embedded: tabController.useHomeShell,
          )));
    } catch (e) {
      debugPrintStack(label: '$e');
    }
  }
}

class _DesktopTabPageState extends State<DesktopTabPage> {
  final _sessionWindows = <int>[].obs;
  final tabController = DesktopTabController(
    tabType: DesktopTabType.main,
    useHomeShell: !bind.isIncomingOnly(),
  );

  _DesktopTabPageState() {
    RemoteCountState.init();
    Get.put<DesktopTabController>(tabController);
    tabController.add(TabInfo(
        key: kTabLabelHomePage,
        label: kTabLabelHomePage,
        selectedIcon: Icons.home_sharp,
        unselectedIcon: Icons.home_outlined,
        closable: false,
        page: DesktopHomePage(
          key: const ValueKey(kTabLabelHomePage),
        )));
    if (bind.isIncomingOnly()) {
      tabController.onSelected = (key) {
        if (key == kTabLabelHomePage) {
          windowManager.setSize(getIncomingOnlyHomeSize());
          setResizable(false);
        } else {
          windowManager.setSize(getIncomingOnlySettingsSize());
          setResizable(true);
        }
      };
    }
  }

  @override
  void initState() {
    super.initState();
    if (tabController.useHomeShell) {
      rustDeskWinManager.registerActiveWindowListener(_syncWindows);
      _syncWindows();
    }
  }

  Future<void> _syncWindows() async {
    if (!mounted) return;
    _sessionWindows.assignAll(
      rustDeskWinManager.getActiveWindows().where((id) => id != kMainWindowId),
    );
  }

  @override
  void dispose() {
    if (tabController.useHomeShell) {
      rustDeskWinManager.unregisterActiveWindowListener(_syncWindows);
    }
    Get.delete<DesktopTabController>();

    super.dispose();
  }

  Future<void> _showSession(int id) async {
    if (!mounted) return;
    if (rustDeskWinManager.getActiveWindows().contains(id)) {
      try {
        final window = WindowController.fromWindowId(id);
        await window.show();
        await window.focus();
        return;
      } catch (_) {
        // A peer can disconnect while the popup is open.
      }
    }
    if (mounted) {
      showToast(translate('This session window is no longer available'));
    }
  }

  Future<void> _openMenuAction(_MenuAction action) async {
    if (!mounted) return;
    switch (action) {
      case _MenuAction.addDevice:
        await showDialog<void>(
          context: context,
          builder: (context) => AlertDialog(
            shape:
                RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: Text(translate('How to add a device')),
            content: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 360),
              child: Text(translate(
                'Open Start Assistance under Remote Assistance and enter the device ID. Once connected, the device will appear under My Devices.',
              )),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(context).pop(),
                child: Text(translate('OK')),
              ),
            ],
          ),
        );
        return;
      case _MenuAction.about:
        DesktopSettingPage.switch2page(SettingsTabKey.about);
        return;
      case _MenuAction.feedback:
      case _MenuAction.updates:
        // Include prereleases, which GitHub excludes from /releases/latest.
        final url = Uri.https(
            'github.com',
            action == _MenuAction.feedback
                ? '/xjfyt/LumaPier/issues'
                : '/xjfyt/LumaPier/releases');
        try {
          if (await launchUrl(url, mode: LaunchMode.externalApplication)) {
            return;
          }
        } catch (_) {
          // A desktop may have no registered browser.
        }
        if (mounted) showToast(translate('Could not open the link'));
    }
  }

  Widget _homeActions() {
    final showHelp =
        bind.mainGetBuildinOption(key: kOptionHideHelpCards) != 'Y';
    final allowUpdate = !isOptionFixed(kOptionEnableCheckUpdate) ||
        mainGetLocalBoolOptionSync(kOptionEnableCheckUpdate);
    return Row(mainAxisSize: MainAxisSize.min, children: [
      Obx(() => MainWindowMenu<int>(
            label: translate('Session windows'),
            icon: Icons.devices_rounded,
            items: [
              for (final id in _sessionWindows)
                (
                  value: id,
                  label: '${translate("Session window")} $id',
                  icon: Icons.desktop_windows_outlined
                ),
            ],
            onSelected: _showSession,
          )),
      if (!bind.isDisableAccount())
        MainWindowButton(
          label: translate('Account'),
          icon: Icons.person_outline_rounded,
          onPressed: () =>
              DesktopSettingPage.switch2page(SettingsTabKey.account),
        ),
      MainWindowMenu<_MenuAction>(
        label: translate('Menu'),
        icon: Icons.menu_rounded,
        items: [
          if (showHelp) ...[
            (
              value: _MenuAction.addDevice,
              label: translate('How to add a device'),
              icon: Icons.add_to_queue_rounded
            ),
            (
              value: _MenuAction.feedback,
              label: translate('Help and feedback'),
              icon: Icons.help_outline_rounded
            ),
          ],
          (
            value: _MenuAction.about,
            label: translate('About'),
            icon: Icons.info_outline_rounded
          ),
          if (allowUpdate)
            (
              value: _MenuAction.updates,
              label: translate('Check for updates'),
              icon: Icons.system_update_alt_rounded
            ),
        ],
        onSelected: _openMenuAction,
      ),
      if (!isMacOS && !kUseCompatibleUiMode)
        const VerticalDivider(width: 8, indent: 14, endIndent: 14),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final homeShell = tabController.useHomeShell;
    final tabWidget = Scaffold(
      backgroundColor: homeShell
          ? mainWindowBackground(context)
          : Theme.of(context).colorScheme.background,
      body: DesktopTab(
        controller: tabController,
        tail: homeShell && !bind.isDisableSettings() ? _homeActions() : null,
      ),
    );
    return isMacOS || kUseCompatibleUiMode
        ? tabWidget
        : Obx(
            () => DragToResizeArea(
              resizeEdgeSize: stateGlobal.resizeEdgeSize.value,
              enableResizeEdges: windowManagerEnableResizeEdges,
              child: tabWidget,
            ),
          );
  }
}
