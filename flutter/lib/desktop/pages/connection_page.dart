// main window right pane

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common/widgets/connection_page_title.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/desktop/widgets/popup_menu.dart';
import 'package:flutter_hbb/models/state_model.dart';
import 'package:get/get.dart';
import 'package:url_launcher/url_launcher_string.dart';
import 'package:window_manager/window_manager.dart';
import 'package:flutter_hbb/models/peer_model.dart';

import '../../common.dart';
import '../../common/formatter/id_formatter.dart';
import '../../common/widgets/peer_tab_page.dart';
import '../../common/widgets/autocomplete.dart';
import '../../models/platform_model.dart';
import '../../models/peer_tab_model.dart';
import '../../desktop/widgets/material_mod_popup_menu.dart' as mod_menu;

class OnlineStatusWidget extends StatefulWidget {
  const OnlineStatusWidget(
      {Key? key, this.onSvcStatusChanged, this.compact = false})
      : super(key: key);

  final VoidCallback? onSvcStatusChanged;
  final bool compact;

  @override
  State<OnlineStatusWidget> createState() => _OnlineStatusWidgetState();
}

/// State for the connection page.
class _OnlineStatusWidgetState extends State<OnlineStatusWidget> {
  final _svcStopped = Get.find<RxBool>(tag: 'stop-service');
  final _svcIsUsingPublicServer = true.obs;
  Timer? _updateTimer;

  double get em => 14.0;
  double? get height => bind.isIncomingOnly() ? null : em * 3;

  void onUsePublicServerGuide() {
    const url = "https://rustdesk.com/pricing";
    canLaunchUrlString(url).then((can) {
      if (can) {
        launchUrlString(url);
      }
    });
  }

  @override
  void initState() {
    super.initState();
    _updateTimer = periodic_immediate(Duration(seconds: 1), () async {
      updateStatus();
    });
  }

  @override
  void dispose() {
    _updateTimer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final isIncomingOnly = bind.isIncomingOnly();
    startServiceWidget() => Offstage(
          offstage: !_svcStopped.value,
          child: InkWell(
                  onTap: () async {
                    await start_service(true);
                  },
                  child: Text(translate("Start service"),
                      style: TextStyle(
                          decoration: TextDecoration.underline, fontSize: em)))
              .marginOnly(left: em),
        );

    setupServerWidget() => Flexible(
          child: Offstage(
            offstage: !(!_svcStopped.value &&
                stateGlobal.svcStatus.value == SvcStatus.ready &&
                _svcIsUsingPublicServer.value),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.center,
              children: [
                Text(', ', style: TextStyle(fontSize: em)),
                Flexible(
                  child: InkWell(
                    onTap: onUsePublicServerGuide,
                    child: Row(
                      children: [
                        Flexible(
                          child: Text(
                            translate('setup_server_tip'),
                            style: TextStyle(
                                decoration: TextDecoration.underline,
                                fontSize: em),
                          ),
                        ),
                      ],
                    ),
                  ),
                )
              ],
            ),
          ),
        );

    basicWidget() => Row(
          crossAxisAlignment: CrossAxisAlignment.center,
          children: [
            Container(
              height: 8,
              width: 8,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(4),
                color: _svcStopped.value ||
                        stateGlobal.svcStatus.value == SvcStatus.connecting
                    ? kColorWarn
                    : (stateGlobal.svcStatus.value == SvcStatus.ready
                        ? Color.fromARGB(255, 50, 190, 166)
                        : Color.fromARGB(255, 224, 79, 95)),
              ),
            ).marginSymmetric(horizontal: em),
            Container(
              width: isIncomingOnly ? 226 : null,
              child: _buildConnStatusMsg(),
            ),
            // stop
            if (!isIncomingOnly) startServiceWidget(),
            // ready && public
            // No need to show the guide if is custom client.
            if (!isIncomingOnly) setupServerWidget(),
          ],
        );

    if (widget.compact) {
      return Obx(() => Wrap(
            spacing: 6,
            runSpacing: 4,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Icon(Icons.circle,
                  size: 8,
                  color: _svcStopped.value
                      ? kColorWarn
                      : switch (stateGlobal.svcStatus.value) {
                          SvcStatus.ready => const Color(0xff16ba8f),
                          SvcStatus.connecting => kColorWarn,
                          _ => const Color(0xffde4f5f),
                        }),
              _buildConnStatusMsg(),
              if (_svcStopped.value) startServiceWidget(),
            ],
          ));
    }
    return Container(
      height: height,
      child: Obx(() => isIncomingOnly
          ? Column(
              children: [
                basicWidget(),
                Align(
                        child: startServiceWidget(),
                        alignment: Alignment.centerLeft)
                    .marginOnly(top: 2.0, left: 22.0),
              ],
            )
          : basicWidget()),
    ).paddingOnly(right: isIncomingOnly ? 8 : 0);
  }

  _buildConnStatusMsg() {
    widget.onSvcStatusChanged?.call();
    return Text(
      _svcStopped.value
          ? translate("Service is not running")
          : stateGlobal.svcStatus.value == SvcStatus.connecting
              ? translate("connecting_status")
              : stateGlobal.svcStatus.value == SvcStatus.notReady
                  ? translate("not_ready_status")
                  : translate('Ready'),
      style: TextStyle(fontSize: em),
    );
  }

  updateStatus() async {
    final status =
        jsonDecode(await bind.mainGetConnectStatus()) as Map<String, dynamic>;
    final statusNum = status['status_num'] as int;
    if (statusNum == 0) {
      stateGlobal.svcStatus.value = SvcStatus.connecting;
    } else if (statusNum == -1) {
      stateGlobal.svcStatus.value = SvcStatus.notReady;
    } else if (statusNum == 1) {
      stateGlobal.svcStatus.value = SvcStatus.ready;
    } else {
      stateGlobal.svcStatus.value = SvcStatus.notReady;
    }
    if (!widget.compact) {
      _svcIsUsingPublicServer.value = await bind.mainIsUsingPublicServer();
    }
    try {
      stateGlobal.videoConnCount.value = status['video_conn_count'] as int;
    } catch (_) {}
  }
}

BoxDecoration assistanceCardDecoration(ThemeData theme) => BoxDecoration(
      color: theme.brightness == Brightness.light
          ? Colors.white
          : const Color(0xff19222d),
      border: Border.all(color: theme.colorScheme.onSurface.withOpacity(.11)),
      borderRadius: BorderRadius.circular(4),
    );

/// Connection page for connecting to a remote peer.
class ConnectionPage extends StatefulWidget {
  const ConnectionPage({Key? key, this.localDevice}) : super(key: key);

  // When the desktop workspace owns the peer directory, the local device
  // panel replaces the tab list under the remote ID editor.
  final Widget? localDevice;

  @override
  State<ConnectionPage> createState() => _ConnectionPageState();
}

/// State for the connection page.
class _ConnectionPageState extends State<ConnectionPage>
    with SingleTickerProviderStateMixin, WindowListener {
  /// Controller for the id input bar.
  final _idController = IDTextEditingController();

  final RxBool _idInputFocused = false.obs;
  final FocusNode _idFocusNode = FocusNode();
  final TextEditingController _idEditingController = TextEditingController();

  String selectedConnectionType = 'Connect';

  bool isWindowMinimized = false;

  final AllPeersLoader _allPeersLoader = AllPeersLoader();

  // https://github.com/flutter/flutter/issues/157244
  Iterable<Peer> _autocompleteOpts = [];

  final _menuOpen = false.obs;

  @override
  void initState() {
    super.initState();
    _allPeersLoader.init(setState);
    _idFocusNode.addListener(onFocusChanged);
    if (_idController.text.isEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) async {
        final lastRemoteId = await bind.mainGetLastRemoteId();
        if (mounted &&
            !_idFocusNode.hasFocus &&
            _idController.text.isEmpty &&
            lastRemoteId.isNotEmpty) {
          setState(() {
            _idController.id = lastRemoteId;
          });
        }
      });
    }
    Get.put<TextEditingController>(_idEditingController);
    Get.put<IDTextEditingController>(_idController);
    windowManager.addListener(this);
  }

  @override
  void dispose() {
    _idController.dispose();
    windowManager.removeListener(this);
    _allPeersLoader.clear();
    _idFocusNode.removeListener(onFocusChanged);
    _idFocusNode.dispose();
    _idEditingController.dispose();
    if (Get.isRegistered<IDTextEditingController>()) {
      Get.delete<IDTextEditingController>();
    }
    if (Get.isRegistered<TextEditingController>()) {
      Get.delete<TextEditingController>();
    }
    super.dispose();
  }

  @override
  void onWindowEvent(String eventName) {
    super.onWindowEvent(eventName);
    if (eventName == 'minimize') {
      isWindowMinimized = true;
    } else if (eventName == 'maximize' || eventName == 'restore') {
      if (isWindowMinimized && isWindows) {
        // windows can't update when minimized.
        Get.forceAppUpdate();
      }
      isWindowMinimized = false;
    }
  }

  @override
  void onWindowEnterFullScreen() {
    // Remove edge border by setting the value to zero.
    stateGlobal.resizeEdgeSize.value = 0;
  }

  @override
  void onWindowLeaveFullScreen() {
    // Restore edge border to default edge size.
    stateGlobal.resizeEdgeSize.value = stateGlobal.isMaximized.isTrue
        ? kMaximizeEdgeSize
        : windowResizeEdgeSize;
  }

  @override
  void onWindowClose() {
    super.onWindowClose();
    bind.mainOnMainWindowClose();
  }

  void onFocusChanged() {
    _idInputFocused.value = _idFocusNode.hasFocus;
    if (_idFocusNode.hasFocus) {
      if (_allPeersLoader.needLoad) {
        _allPeersLoader.getAllPeers();
      }

      final textLength = _idEditingController.value.text.length;
      // Select all to facilitate removing text, just following the behavior of address input of chrome.
      _idEditingController.selection =
          TextSelection(baseOffset: 0, extentOffset: textLength);
    }
  }

  @override
  Widget build(BuildContext context) {
    final isOutgoingOnly = bind.isOutgoingOnly();
    return Column(
      children: [
        Expanded(
          child: widget.localDevice == null
              ? Column(
                  children: [
                    Align(
                      alignment: AlignmentDirectional.centerStart,
                      child: _buildRemoteIDTextField(context),
                    ).marginOnly(top: 16, right: 12, bottom: 16),
                    const Expanded(child: PeerTabPage()),
                  ],
                ).paddingOnly(left: 12.0)
              : _assistance(context),
        ),
        if (!isOutgoingOnly && widget.localDevice == null) ...[
          const Divider(height: 1),
          const OnlineStatusWidget(),
        ],
      ],
    );
  }

  Widget _assistance(BuildContext context) {
    return LayoutBuilder(builder: (context, box) {
      final side = box.maxWidth >= 620
          ? 40.0
          : box.maxWidth >= 420
              ? 24.0
              : 12.0;
      return SingleChildScrollView(
        primary: false,
        padding: EdgeInsets.symmetric(horizontal: side, vertical: 24),
        child: Align(
          alignment: Alignment.topCenter,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 860),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Semantics(
                  header: true,
                  child: Text(translate('Remote assistance'),
                      style: TextStyle(
                          fontSize: 24,
                          height: 1.25,
                          fontWeight: FontWeight.bold,
                          color: Theme.of(context).colorScheme.onSurface)),
                ),
                const SizedBox(height: 20),
                _buildRemoteIDTextField(context),
                const SizedBox(height: 16),
                widget.localDevice!,
              ],
            ),
          ),
        ),
      );
    });
  }

  Widget _recentConnections(BuildContext context) {
    final tabs = gFFI.peerTabModel;
    final recent = gFFI.recentPeersModel;
    final theme = Theme.of(context);
    return AnimatedBuilder(
      animation: Listenable.merge([tabs, recent]),
      builder: (context, _) {
        final index = PeerTabIndex.recent.index;
        if (!tabs.visibleEnabledOrderedIndexs.contains(index) ||
            (isOptionFixed(kOptionPeerTabIndex) && tabs.currentTab != index)) {
          return const SizedBox.shrink();
        }
        final peers =
            recent.peers.where((p) => p.id.isNotEmpty && p.id != '...').take(3);
        if (peers.isEmpty) return const SizedBox.shrink();
        return Padding(
          padding: const EdgeInsets.only(top: 14),
          child: Wrap(
            spacing: 8,
            runSpacing: 6,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text(translate('Recent connections'),
                  style: TextStyle(
                      fontSize: 12,
                      color: theme.colorScheme.onSurface.withOpacity(.68))),
              for (final peer in peers)
                Tooltip(
                  message: formatID(peer.id),
                  child: OutlinedButton(
                    key: ValueKey('recent-${peer.id}'),
                    style: OutlinedButton.styleFrom(
                      foregroundColor: theme.colorScheme.onSurface,
                      side: BorderSide(
                          color: theme.colorScheme.onSurface.withOpacity(.12)),
                      shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(4)),
                      minimumSize: const Size(0, 30),
                      padding: const EdgeInsets.symmetric(horizontal: 10),
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    ),
                    // A shortcut fills the destination. Users can still choose
                    // a transfer or approval request before starting a session.
                    onPressed: () {
                      _idFocusNode.unfocus();
                      setState(() => _idController.id = peer.id);
                    },
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 112),
                      child: Text(
                        [peer.alias, peer.hostname, formatID(peer.id)]
                            .firstWhere((s) => s.trim().isNotEmpty,
                                orElse: () => peer.id),
                        overflow: TextOverflow.ellipsis,
                        maxLines: 1,
                        style: const TextStyle(fontSize: 12),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        );
      },
    );
  }

  /// Callback for the connect button.
  /// Connects to the selected peer.
  void onConnect(
      {bool isFileTransfer = false,
      bool isViewCamera = false,
      bool isTerminal = false,
      bool isTcpTunneling = false}) {
    final id = _idController.id;
    if (widget.localDevice != null && id.isEmpty) return;
    connect(context, id,
        isFileTransfer: isFileTransfer,
        isViewCamera: isViewCamera,
        isTerminal: isTerminal,
        isTcpTunneling: isTcpTunneling);
  }

  MenuEntrySubMenu<String> _requestApprovalMenu(BuildContext context) {
    MenuEntryButton<String> action(String title,
            {bool isFileTransfer = false,
            bool isViewCamera = false,
            bool isTerminal = false,
            bool isTcpTunneling = false}) =>
        MenuEntryButton<String>(
          childBuilder: (style) => Text(translate(title), style: style),
          proc: () => connect(context, _idController.id,
              loginMethod: 'request-approval',
              isFileTransfer: isFileTransfer,
              isViewCamera: isViewCamera,
              isTerminal: isTerminal,
              isTcpTunneling: isTcpTunneling),
          padding: EdgeInsets.symmetric(horizontal: kDesktopMenuPadding.left),
          dismissOnClicked: true,
        );

    return MenuEntrySubMenu<String>(
      text: translate('Request approval'),
      dismissParentOnCanceled: true,
      padding: EdgeInsets.symmetric(horizontal: kDesktopMenuPadding.left),
      arrowScale: MenuConfig.iconScale,
      entries: [
        action('Connect'),
        action('Transfer file', isFileTransfer: true),
        if (!isViewCameraMenuHidden())
          action('View camera', isViewCamera: true),
        if (!isTerminalMenuHidden())
          action('${translate('Terminal')} (beta)', isTerminal: true),
        if (isDesktop && !isTcpTunnelingMenuHidden())
          action('TCP tunneling', isTcpTunneling: true),
      ],
    );
  }

  /// UI for the remote ID TextField.
  /// Search for a peer.
  Widget _buildRemoteIDTextField(BuildContext context) {
    final theme = Theme.of(context);
    final workspace = widget.localDevice != null;
    final accent =
        workspace ? const Color(0xff377fff) : connectionAccent(theme);
    final inputBorder = OutlineInputBorder(
      borderRadius: BorderRadius.circular(workspace ? 4 : 10),
      borderSide: BorderSide(
          color:
              theme.colorScheme.onSurface.withOpacity(workspace ? .21 : .46)),
    );
    return Container(
      constraints: workspace ? null : const BoxConstraints(maxWidth: 720),
      padding: EdgeInsets.all(workspace ? 20 : 16),
      decoration: workspace
          ? assistanceCardDecoration(theme)
          : BoxDecoration(
              color: Color.alphaBlend(
                  accent.withOpacity(0.055), theme.scaffoldBackgroundColor),
              borderRadius: BorderRadius.circular(16),
              border: Border.all(color: accent.withOpacity(0.18)),
            ),
      child: LayoutBuilder(builder: (context, constraints) {
        final width = constraints.maxWidth;
        final inline = width >= (workspace ? 430 : 500);
        final actionsWidth = inline ? (workspace ? 160.0 : 180.0) : width;
        final fieldWidth = inline ? width - actionsWidth - 12 : width;
        return Column(
          crossAxisAlignment:
              workspace ? CrossAxisAlignment.start : CrossAxisAlignment.center,
          children: [
            if (workspace) ...[
              Row(children: [
                Flexible(
                    child: Text(translate('Control a partner device'),
                        style: const TextStyle(
                            fontSize: 16, fontWeight: FontWeight.w600))),
                const SizedBox(width: 8),
                Tooltip(
                    message: translate('id_input_tip'),
                    child: Icon(Icons.help_outline,
                        size: 16,
                        color: theme.colorScheme.onSurface.withOpacity(.55))),
              ]),
              const SizedBox(height: 6),
              Text(
                  translate(
                      'Enter the device ID and follow the prompts to connect.'),
                  style: TextStyle(
                      fontSize: 13,
                      color: theme.colorScheme.onSurface.withOpacity(.65))),
              const SizedBox(height: 16),
            ] else
              getConnectionPageTitle(context, false).marginOnly(bottom: 12),
            Wrap(
              spacing: 12,
              runSpacing: 12,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                SizedBox(
                    width: fieldWidth,
                    child: RawAutocomplete<Peer>(
                      optionsBuilder: (TextEditingValue textEditingValue) {
                        if (textEditingValue.text == '') {
                          _autocompleteOpts = const Iterable<Peer>.empty();
                        } else if (_allPeersLoader.peers.isEmpty &&
                            !_allPeersLoader.isPeersLoaded) {
                          Peer emptyPeer = Peer(
                            id: '',
                            username: '',
                            hostname: '',
                            alias: '',
                            platform: '',
                            tags: [],
                            hash: '',
                            password: '',
                            forceAlwaysRelay: false,
                            rdpPort: '',
                            rdpUsername: '',
                            loginName: '',
                            device_group_name: '',
                            note: '',
                          );
                          _autocompleteOpts = [emptyPeer];
                        } else {
                          String textWithoutSpaces =
                              textEditingValue.text.replaceAll(" ", "");
                          if (int.tryParse(textWithoutSpaces) != null) {
                            textEditingValue = TextEditingValue(
                              text: textWithoutSpaces,
                              selection: textEditingValue.selection,
                            );
                          }
                          String textToFind =
                              textEditingValue.text.toLowerCase();
                          _autocompleteOpts = _allPeersLoader.peers
                              .where((peer) =>
                                  peer.id.toLowerCase().contains(textToFind) ||
                                  peer.username
                                      .toLowerCase()
                                      .contains(textToFind) ||
                                  peer.hostname
                                      .toLowerCase()
                                      .contains(textToFind) ||
                                  peer.alias.toLowerCase().contains(textToFind))
                              .toList();
                          _allPeersLoader.queryOnlines(_autocompleteOpts);
                        }
                        return _autocompleteOpts;
                      },
                      focusNode: _idFocusNode,
                      textEditingController: _idEditingController,
                      fieldViewBuilder: (
                        BuildContext context,
                        TextEditingController fieldTextEditingController,
                        FocusNode fieldFocusNode,
                        VoidCallback onFieldSubmitted,
                      ) {
                        updateTextAndPreserveSelection(
                            fieldTextEditingController, _idController.text);
                        return Obx(() => TextField(
                              autocorrect: false,
                              enableSuggestions: false,
                              keyboardType: TextInputType.visiblePassword,
                              focusNode: fieldFocusNode,
                              style: const TextStyle(
                                fontFamily: 'WorkSans',
                                fontSize: 22,
                                fontWeight: FontWeight.w600,
                                height: 1.25,
                              ),
                              maxLines: 1,
                              cursorColor: accent,
                              decoration: InputDecoration(
                                  filled: true,
                                  fillColor: theme.scaffoldBackgroundColor,
                                  enabledBorder: inputBorder,
                                  focusedBorder: inputBorder.copyWith(
                                      borderSide:
                                          BorderSide(color: accent, width: 2)),
                                  counterText: '',
                                  hintStyle: TextStyle(
                                    fontSize: 17,
                                    fontWeight: FontWeight.normal,
                                    color: theme.colorScheme.onSurface
                                        .withOpacity(0.62),
                                  ),
                                  hintText: _idInputFocused.value
                                      ? null
                                      : translate(workspace
                                          ? 'Partner device ID'
                                          : 'Enter Remote ID'),
                                  contentPadding: const EdgeInsets.symmetric(
                                      horizontal: 14, vertical: 10)),
                              controller: fieldTextEditingController,
                              inputFormatters: [IDTextInputFormatter()],
                              onChanged: (v) {
                                _idController.id = v;
                              },
                              onSubmitted: (_) {
                                onConnect();
                              },
                            ).workaroundFreezeLinuxMint());
                      },
                      onSelected: (option) {
                        setState(() {
                          _idController.id = option.id;
                          FocusScope.of(context).unfocus();
                        });
                      },
                      optionsViewBuilder: (BuildContext context,
                          AutocompleteOnSelected<Peer> onSelected,
                          Iterable<Peer> options) {
                        options = _autocompleteOpts;
                        double maxHeight = options.length * 50;
                        if (options.length == 1) {
                          maxHeight = 52;
                        } else if (options.length == 3) {
                          maxHeight = 146;
                        } else if (options.length == 4) {
                          maxHeight = 193;
                        }
                        maxHeight = maxHeight.clamp(0, 200);

                        return Align(
                          alignment: AlignmentDirectional.topStart,
                          child: Container(
                              decoration: BoxDecoration(
                                boxShadow: [
                                  BoxShadow(
                                    color: theme.shadowColor.withOpacity(0.16),
                                    blurRadius: 12,
                                    offset: const Offset(0, 4),
                                  ),
                                ],
                              ),
                              child: ClipRRect(
                                  borderRadius: BorderRadius.circular(10),
                                  child: Material(
                                    color: theme.scaffoldBackgroundColor,
                                    child: ConstrainedBox(
                                      constraints: BoxConstraints(
                                        maxHeight: maxHeight,
                                        maxWidth: fieldWidth,
                                      ),
                                      child: _allPeersLoader.peers.isEmpty &&
                                              !_allPeersLoader.isPeersLoaded
                                          ? Container(
                                              height: 80,
                                              child: Center(
                                                child:
                                                    CircularProgressIndicator(
                                                  strokeWidth: 2,
                                                ),
                                              ))
                                          : Padding(
                                              padding:
                                                  const EdgeInsets.only(top: 5),
                                              child: ListView(
                                                children: options
                                                    .map((peer) =>
                                                        AutocompletePeerTile(
                                                            onSelect: () =>
                                                                onSelected(
                                                                    peer),
                                                            peer: peer))
                                                    .toList(),
                                              ),
                                            ),
                                    ),
                                  ))),
                        );
                      },
                    )),
                SizedBox(
                  width: actionsWidth,
                  child: workspace
                      ? ValueListenableBuilder(
                          valueListenable: _idController,
                          builder: (context, value, _) => _connectionActions(
                              context,
                              enabled: _idController.id.isNotEmpty),
                        )
                      : _connectionActions(context),
                ),
              ],
            ),
            if (workspace) _recentConnections(context),
          ],
        );
      }),
    );
  }

  Widget _connectionActions(BuildContext context, {bool enabled = true}) {
    final theme = Theme.of(context);
    final workspace = widget.localDevice != null;
    final accent =
        workspace ? const Color(0xff377fff) : connectionAccent(theme);
    final radius = BorderRadius.circular(workspace ? 4 : 10);
    return Row(
      children: [
        Expanded(
          child: ElevatedButton(
            style: ElevatedButton.styleFrom(
              foregroundColor:
                  workspace ? Colors.white : theme.scaffoldBackgroundColor,
              backgroundColor: accent,
              elevation: 0,
              minimumSize: const Size(0, 48),
              visualDensity: VisualDensity.standard,
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
              shape: RoundedRectangleBorder(borderRadius: radius),
            ),
            onPressed: enabled ? () => onConnect() : null,
            child: Text(translate('Connect'),
                textAlign: TextAlign.center,
                style:
                    const TextStyle(fontSize: 16, fontWeight: FontWeight.w600)),
          ),
        ),
        const SizedBox(width: 8),
        SizedBox.square(
          dimension: 48,
          child: Tooltip(
            message: translate('More'),
            child: Semantics(
              button: true,
              child: Builder(
                builder: (context) {
                  return Obx(() => Material(
                        color: _menuOpen.value
                            ? accent.withOpacity(0.12)
                            : theme.scaffoldBackgroundColor,
                        shape: RoundedRectangleBorder(
                          side: BorderSide(
                              color: accent.withOpacity(enabled ? 0.7 : .2)),
                          borderRadius: radius,
                        ),
                        child: InkWell(
                          borderRadius: radius,
                          hoverColor: accent.withOpacity(0.10),
                          focusColor: accent.withOpacity(0.16),
                          highlightColor: accent.withOpacity(0.22),
                          child: AnimatedRotation(
                            duration: MediaQuery.disableAnimationsOf(context)
                                ? Duration.zero
                                : const Duration(milliseconds: 180),
                            curve: Curves.easeOutCubic,
                            turns: _menuOpen.value ? .5 : 0,
                            child: Icon(IconFont.more,
                                size: 18,
                                color: enabled ? accent : theme.disabledColor),
                          ),
                          onTap: !enabled
                              ? null
                              : () async {
                                  final button =
                                      context.findRenderObject() as RenderBox;
                                  final overlay = Navigator.of(context)
                                      .overlay!
                                      .context
                                      .findRenderObject() as RenderBox;
                                  final origin = button.localToGlobal(
                                      Offset(0, button.size.height),
                                      ancestor: overlay);
                                  _menuOpen.value = true;
                                  await mod_menu
                                      .showMenu(
                                    context: context,
                                    position: RelativeRect.fromRect(
                                        origin & Size(button.size.width, 0),
                                        Offset.zero & overlay.size),
                                    items: [
                                      (
                                        'Transfer file',
                                        () => onConnect(isFileTransfer: true)
                                      ),
                                      if (!isViewCameraMenuHidden())
                                        (
                                          'View camera',
                                          () => onConnect(isViewCamera: true)
                                        ),
                                      if (!isTerminalMenuHidden())
                                        (
                                          '${translate('Terminal')} (beta)',
                                          () => onConnect(isTerminal: true)
                                        ),
                                      // `connect` routes this through the
                                      // desktop path only; the peer card gates
                                      // it the same way.
                                      if (isDesktop &&
                                          !isTcpTunnelingMenuHidden())
                                        (
                                          'TCP tunneling',
                                          () => onConnect(isTcpTunneling: true)
                                        ),
                                    ]
                                        .map<MenuEntryBase<String>>((e) =>
                                            MenuEntryButton<String>(
                                              childBuilder:
                                                  (TextStyle? style) => Text(
                                                translate(e.$1),
                                                style: style,
                                              ),
                                              proc: () => e.$2(),
                                              padding: EdgeInsets.symmetric(
                                                  horizontal:
                                                      kDesktopMenuPadding.left),
                                              dismissOnClicked: true,
                                            ))
                                        .followedBy([
                                          MenuEntryDivider<String>(),
                                          _requestApprovalMenu(context),
                                        ])
                                        .map((e) => e.build(
                                            context,
                                            const MenuConfig(
                                                commonColor:
                                                    CustomPopupMenuTheme
                                                        .commonColor,
                                                height:
                                                    CustomPopupMenuTheme.height,
                                                dividerHeight:
                                                    CustomPopupMenuTheme
                                                        .dividerHeight)))
                                        .expand((i) => i)
                                        .toList(),
                                    elevation: 8,
                                  )
                                      .then((_) {
                                    _menuOpen.value = false;
                                  });
                                },
                        ),
                      ));
                },
              ),
            ),
          ),
        ),
      ],
    );
  }
}
