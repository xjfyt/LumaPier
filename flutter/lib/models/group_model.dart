import 'package:flutter/widgets.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/hbbs/hbbs.dart';
import 'package:flutter_hbb/common/widgets/peers_view.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/peer_model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:get/get.dart';
import 'dart:convert';
import 'account_directory.dart';
import '../utils/http_service.dart' as http;

class GroupModel {
  final RxBool groupLoading = false.obs;
  final RxString groupLoadError = "".obs;
  final RxList<DeviceGroupPayload> deviceGroups = RxList.empty(growable: true);
  final RxList<UserPayload> users = RxList.empty(growable: true);
  final RxList<Peer> peers = RxList.empty(growable: true);
  final RxBool isSelectedDeviceGroup = false.obs;
  final RxString selectedAccessibleItemName = ''.obs;
  final RxString searchAccessibleItemNameText = ''.obs;
  WeakReference<FFI> parent;
  var initialized = false;
  int _generation = 0;
  final ownedIds = <String>{}.obs;
  final accountFavoriteIds = <String>{}.obs;
  Future<void> _queue = Future.value();
  Iterable<Peer> get ownedPeers => peers.where((p) => ownedIds.contains(p.id));
  Iterable<Peer> get sharedPeers =>
      peers.where((p) => !ownedIds.contains(p.id));

  final Map<String, VoidCallback> _peerIdUpdateListeners = {};

  bool get emtpy => deviceGroups.isEmpty && users.isEmpty && peers.isEmpty;

  late final Peers peersModel;

  GroupModel(this.parent) {
    peersModel = Peers(
        name: PeersModelName.group,
        getInitPeers: () => peers,
        loadEvent: LoadEvent.group);
  }

  // Never restore the old token-only cache; it cannot identify the site or
  // distinguish account ownership from administrator visibility.
  Future<void> loadCache() async {
    try {
      await bind.mainClearGroup();
    } catch (error) {
      // A read-only cache must not block startup or restore old records.
      debugPrint('Unable to remove old group cache (${error.runtimeType})');
    }
  }

  void invalidate() {
    ++_generation;
    initialized = false;
    groupLoading.value = false;
    groupLoadError.value = '';
    selectedAccessibleItemName.value = '';
    searchAccessibleItemNameText.value = '';
    _clear();
  }

  void _clear() {
    peers.clear();
    ownedIds.clear();
    accountFavoriteIds.clear();
    deviceGroups.clear();
    users.clear();
    _callbackPeerUpdate();
  }

  Future<void> reset() async {
    invalidate();
    await bind.mainClearGroup();
  }

  Future<void> refresh() async {
    if (gFFI.userModel.networkError.isNotEmpty) {
      await gFFI.userModel.refreshCurrentUser();
    } else {
      await pull();
    }
  }

  Future<bool> _active(int generation, String server, String token) async =>
      directoryServer(await bind.mainGetApiServer()) == server &&
      generation == _generation &&
      bind.mainGetLocalOption(key: 'access_token') == token &&
      gFFI.userModel.hasDirectorySession(server, token);

  AccountDirectory _directory(
          int generation, String server, String token, String localId) =>
      AccountDirectory(
          server: server,
          account: gFFI.userModel.userName.value,
          guid: gFFI.userModel.accountGuid,
          localId: localId,
          get: (uri) {
            // A previous session may still have a pending native request for
            // the same URL. Wait for it to finish before issuing the next one.
            final result = _queue.then<DirectoryJson>((_) async {
              if (!await _active(generation, server, token)) {
                throw StateError('Account changed');
              }
              final response = await http
                  .get(uri, headers: {'Authorization': 'Bearer $token'});
              if (!await _active(generation, server, token)) {
                throw StateError('Account changed');
              }
              if (response.statusCode == 401) {
                await gFFI.userModel.reset(resetOther: true);
              }
              if (response.statusCode != 200) {
                throw RequestException(response.statusCode, '');
              }
              return jsonDecode(decode_http_response(response))
                  as DirectoryJson;
            });
            _queue = result.then<void>((_) {}, onError: (Object _) {});
            return result;
          });

  Future<bool> canLaunchOwnedDevice({
    required String apiServer,
    required String account,
    required String deviceId,
    required int rowId,
    String? accountGuid,
  }) async {
    try {
      final user = gFFI.userModel;
      final server = directoryServer(apiServer);
      final token = bind.mainGetLocalOption(key: 'access_token');
      final generation = _generation;
      if (bind.isDisableGroupPanel() ||
          bind.isDisableAccount() ||
          server.isEmpty ||
          account.isEmpty ||
          account != user.userName.value ||
          (accountGuid != null && accountGuid != user.accountGuid) ||
          !await _active(generation, server, token)) return false;
      final localId = await bind.mainGetMyId();
      final actor = await user.currentUser(server, token, localId);
      if (actor.statusCode != 200 ||
          !await _active(generation, server, token)) {
        return false;
      }
      return await _directory(generation, server, token, localId).verifyTarget(
              jsonDecode(decode_http_response(actor)), deviceId, rowId) &&
          await _active(generation, server, token);
    } catch (_) {
      return false;
    }
  }

  Future<void> pull({force = true, quiet = false}) async {
    if (bind.isDisableGroupPanel() ||
        !gFFI.userModel.isLogin ||
        groupLoading.value ||
        gFFI.userModel.networkError.isNotEmpty ||
        (!force && initialized)) return;
    final generation = _generation;
    groupLoading.value = true;
    groupLoadError.value = '';
    try {
      final token = bind.mainGetLocalOption(key: 'access_token');
      final server = directoryServer(await bind.mainGetApiServer());
      final localId = await bind.mainGetMyId();
      if (!await _active(generation, server, token)) {
        if (_generation == generation) invalidate();
        return;
      }
      final snapshot =
          await _directory(generation, server, token, localId).load();
      if (!await _active(generation, server, token)) {
        if (_generation == generation) invalidate();
        return;
      }
      final online = {
        for (final p in peers)
          if (p.online) p.id
      };
      final next = <Peer>[];
      final owned = <String>{};
      final favorites = <String>{};
      final names = <String>{};
      final groups = <String>{};
      for (final device in snapshot) {
        final row = device.row;
        final peer = PeerPayload.toPeer(PeerPayload.fromJson(row));
        peer.online =
            row['online'] is bool ? row['online'] : online.contains(peer.id);
        final preference = row['preference'];
        if (device.owned) {
          owned.add(peer.id);
          if (preference is DirectoryJson) {
            if (preference['favorite'] == true) favorites.add(peer.id);
            if (preference['alias'] is String) peer.alias = preference['alias'];
            if (preference['note'] is String) peer.note = preference['note'];
          }
        }
        if (peer.loginName.isNotEmpty) names.add(peer.loginName);
        if (peer.device_group_name.isNotEmpty) {
          groups.add(peer.device_group_name);
        }
        next.add(peer);
      }
      // The legacy group filter only needs names that actually have devices.
      // No user-management or address-book endpoint is needed for discovery.
      final self = gFFI.userModel.userName.value;
      final sortedNames = names.toList()..sort();
      if (sortedNames.remove(self)) sortedNames.insert(0, self);
      users.value = [
        for (final name in sortedNames) UserPayload.fromJson({'name': name})
      ];
      deviceGroups.value = [
        for (final name in (groups.toList()..sort())) DeviceGroupPayload(name)
      ];
      if (!(isSelectedDeviceGroup.value ? groups : names)
          .contains(selectedAccessibleItemName.value)) {
        selectedAccessibleItemName.value = '';
      }
      ownedIds
        ..clear()
        ..addAll(owned);
      accountFavoriteIds
        ..clear()
        ..addAll(favorites);
      peers.value = next;
      initialized = true;
      _callbackPeerUpdate();
    } catch (error) {
      if (generation == _generation) {
        initialized = false;
        _clear();
        groupLoadError.value = translate('pull_group_failed_tip');
        debugPrint('Device directory unavailable (${error.runtimeType})');
      }
    } finally {
      if (generation == _generation) {
        groupLoading.value = false;
        platformFFI.tryHandle({'name': LoadEvent.group});
      }
    }
  }

  void _callbackPeerUpdate() {
    for (var listener in _peerIdUpdateListeners.values) {
      listener();
    }
  }

  void addPeerUpdateListener(String key, VoidCallback listener) {
    _peerIdUpdateListeners[key] = listener;
  }

  void removePeerUpdateListener(String key) {
    _peerIdUpdateListeners.remove(key);
  }
}
