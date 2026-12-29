import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/common/app_identity.dart';
import 'package:flutter_hbb/mobile/pages/server_page.dart';
import 'package:flutter_hbb/mobile/pages/settings_page.dart';
import 'package:flutter_hbb/web/settings_page.dart';
import 'package:get/get.dart';
import '../../common.dart';
import '../../common/widgets/chat_page.dart';
import '../../models/platform_model.dart';
import '../../models/state_model.dart';
import '../widgets/mobile_home.dart';
import '../widgets/mobile_palette.dart';
import 'connection_page.dart';

abstract class PageShape extends Widget {
  final String title = "";
  final Widget icon = Icon(null);
  final List<Widget> appBarActions = [];
}

class HomePage extends StatefulWidget {
  static final homeKey = GlobalKey<HomePageState>();

  HomePage() : super(key: homeKey);

  @override
  HomePageState createState() => HomePageState();
}

class HomePageState extends State<HomePage> {
  var _selectedIndex = 0;
  int get selectedIndex => _selectedIndex;

  late final _canHost = isAndroid && !bind.isOutgoingOnly();
  late final _canConnect = !bind.isIncomingOnly();
  bool _chatOpen = false;
  bool get isChatPageCurrentTab => _chatOpen;

  void refreshPages() => setState(() {});

  void _select(int index) {
    if (_selectedIndex == index) return;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _selectedIndex = index);
  }

  Widget _chatAction() => IconButton(
        tooltip: translate('Chat'),
        icon: unreadTopRightBuilder(gFFI.chatModel.mobileUnreadSum,
            icon: const Icon(Icons.chat_bubble_outline_rounded)),
        onPressed: () => showChat(context),
      );

  Future<void> showChat(BuildContext context) async {
    if (!_canHost || _chatOpen) return;
    FocusManager.instance.primaryFocus?.unfocus();
    _chatOpen = true;
    final chat = gFFI.chatModel;
    chat.hideChatIconOverlay();
    chat.hideChatWindowOverlay();
    chat.mobileClearClientUnread(chat.currentKey.connId);
    try {
      final page = ChatPage(type: ChatPageType.mobileMain);
      await Navigator.of(context).push(MaterialPageRoute<void>(
        builder: (_) => Scaffold(
          appBar: AppBar(
            centerTitle: true,
            title: AnimatedBuilder(
                animation: chat, builder: (_, __) => appTitle()),
            actions: page.appBarActions,
          ),
          body: SafeArea(child: page),
        ),
      ));
    } finally {
      _chatOpen = false;
    }
  }

  Scaffold _servicePage() {
    final page = ServerPage();
    return Scaffold(
      appBar: AppBar(
        centerTitle: true,
        title: Text(page.title),
        actions: [_chatAction(), ...page.appBarActions],
      ),
      body: SafeArea(child: page),
    );
  }

  void _openService() {
    if (!_canHost) return;
    Navigator.of(context)
        .push(MaterialPageRoute<void>(builder: (_) => _servicePage()));
  }

  @override
  Widget build(BuildContext context) {
    final destinations = [
      if (_canConnect) ...[
        BottomNavigationBarItem(
          icon: const Icon(Icons.devices_outlined),
          activeIcon: const Icon(Icons.devices_rounded),
          label: translate('My devices'),
        ),
        BottomNavigationBarItem(
          icon: const Icon(Icons.swap_horiz_rounded),
          label: translate('Remote assistance'),
        ),
      ] else if (_canHost)
        BottomNavigationBarItem(
          icon: const Icon(Icons.mobile_screen_share),
          label: translate('Share screen'),
        ),
      BottomNavigationBarItem(
        icon: const Icon(Icons.person_outline_rounded),
        activeIcon: const Icon(Icons.person_rounded),
        label: translate('Me'),
      ),
    ];
    final profile = _selectedIndex == destinations.length - 1;
    final colors = MobilePalette.of(context);
    final overlay =
        colors.dark ? SystemUiOverlayStyle.light : SystemUiOverlayStyle.dark;
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: overlay.copyWith(
        statusBarColor: Colors.transparent,
        systemNavigationBarColor: colors.surface,
      ),
      child: PopScope<void>(
        canPop: _selectedIndex == 0,
        onPopInvokedWithResult: (popped, _) {
          if (!popped && _selectedIndex != 0) _select(0);
        },
        child: Scaffold(
          backgroundColor: colors.background,
          bottomNavigationBar: destinations.length < 2
              ? null
              : MobileNavigation(
                  destinations: destinations,
                  selected: _selectedIndex,
                  onSelect: _select,
                ),
          body: !_canConnect && !profile
              ? _servicePage()
              : SafeArea(
                  bottom: destinations.length < 2,
                  child: profile
                      ? SettingsPage()
                      : ConnectionPage(
                          appBarActions: [if (_canHost) _chatAction()],
                          assistance: _selectedIndex == 1,
                          onAssist: () => _select(1),
                          onShare: _canHost ? _openService : null,
                        ),
                ),
        ),
      ),
    );
  }

  Widget appTitle() {
    final currentUser = gFFI.chatModel.currentUser;
    final currentKey = gFFI.chatModel.currentKey;
    if (isChatPageCurrentTab &&
        currentUser != null &&
        currentKey.peerId.isNotEmpty) {
      final connected =
          gFFI.serverModel.clients.any((e) => e.id == currentKey.connId);
      return Row(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          Tooltip(
            message: currentKey.isOut
                ? translate('Outgoing connection')
                : translate('Incoming connection'),
            child: Icon(
              currentKey.isOut
                  ? Icons.call_made_rounded
                  : Icons.call_received_rounded,
            ),
          ),
          Expanded(
            child: Center(
              child: Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  Flexible(
                    child: Text(
                      "${currentUser.firstName}   ${currentUser.id}",
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  if (connected)
                    Container(
                      width: 10,
                      height: 10,
                      decoration: BoxDecoration(
                          shape: BoxShape.circle,
                          color: Color.fromARGB(255, 133, 246, 199)),
                    ).marginSymmetric(horizontal: 2),
                ],
              ),
            ),
          ),
        ],
      );
    }
    return Text(clientDisplayName(appName));
  }
}

class WebHomePage extends StatelessWidget {
  final connectionPage =
      ConnectionPage(appBarActions: <Widget>[const WebSettingsPage()]);

  @override
  Widget build(BuildContext context) {
    stateGlobal.isInMainPage = true;
    handleUnilink(context);
    return Scaffold(
      // backgroundColor: MyTheme.grayBg,
      appBar: AppBar(
        centerTitle: true,
        title: Text("${clientDisplayName(appName)} (Preview)"),
        actions: connectionPage.appBarActions,
      ),
      body: connectionPage,
    );
  }

  handleUnilink(BuildContext context) {
    if (webInitialLink.isEmpty) {
      return;
    }
    final link = webInitialLink;
    webInitialLink = '';
    final splitter = ["/#/", "/#", "#/", "#"];
    var fakelink = '';
    for (var s in splitter) {
      if (link.contains(s)) {
        var list = link.split(s);
        if (list.length < 2 || list[1].isEmpty) {
          return;
        }
        list.removeAt(0);
        fakelink = "rustdesk://${list.join(s)}";
        break;
      }
    }
    if (fakelink.isEmpty) {
      return;
    }
    final uri = Uri.tryParse(fakelink);
    if (uri == null) {
      return;
    }
    final args = urlLinkToCmdArgs(uri);
    if (args == null || args.isEmpty) {
      return;
    }
    bool isFileTransfer = false;
    bool isViewCamera = false;
    bool isTerminal = false;
    String? id;
    String? password;
    var loginMethod = '';
    for (int i = 0; i < args.length; i++) {
      switch (args[i]) {
        case '--connect':
        case '--play':
          id = args[i + 1];
          i++;
          break;
        case '--file-transfer':
          isFileTransfer = true;
          id = args[i + 1];
          i++;
          break;
        case '--view-camera':
          isViewCamera = true;
          id = args[i + 1];
          i++;
          break;
        case '--terminal':
          isTerminal = true;
          id = args[i + 1];
          i++;
          break;
        case '--terminal-admin':
          setEnvTerminalAdmin();
          isTerminal = true;
          id = args[i + 1];
          i++;
          break;
        case '--password':
          password = args[i + 1];
          i++;
          break;
        case '--request-approval':
          loginMethod = 'request-approval';
          break;
        default:
          break;
      }
    }
    if (id != null) {
      connect(context, id,
          isFileTransfer: isFileTransfer,
          isViewCamera: isViewCamera,
          isTerminal: isTerminal,
          loginMethod: loginMethod,
          password: password);
    }
  }
}
