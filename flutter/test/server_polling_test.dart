import 'dart:async';

import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/server_model.dart';
import 'package:flutter_test/flutter_test.dart';

class _Owner extends Fake implements FFI {}

class _Bridge extends Fake implements RustdeskImpl {
  int checks = 0;
  int cmChecks = 0;
  int cmReads = 0;
  String? cmSnapshot;
  int passwordReads = 0;
  int syncChecks = 0;
  int rotations = 0;
  bool synced = true;
  String length = '6';
  Completer<String>? status;
  Completer<String>? password;

  @override
  String translate(
          {required String name, required String locale, dynamic hint}) =>
      name;

  @override
  Future<bool> optionSynced({dynamic hint}) async {
    syncChecks++;
    return synced;
  }

  @override
  Future<String> mainGetConnectStatus({dynamic hint}) async {
    checks++;
    if (status != null) return status!.future;
    return '{"status_num":1}';
  }

  @override
  Future<String?> cmCheckClientsLength(
      {required int length, dynamic hint}) async {
    cmChecks++;
    return cmSnapshot;
  }

  @override
  Future<String> cmGetClientsState({dynamic hint}) async {
    cmReads++;
    return '[]';
  }

  @override
  Future<String> mainGetTemporaryPassword({dynamic hint}) async {
    passwordReads++;
    if (password != null) return password!.future;
    return 'temporary';
  }

  @override
  Future<String> mainGetOption({required String key, dynamic hint}) async {
    if (key == 'temporary-password-length') return length;
    if (key == kOptionApproveMode) return 'password';
    if (key == kOptionVerificationMethod) return kUseTemporaryPassword;
    return '';
  }

  @override
  Future<void> mainUpdateTemporaryPassword({dynamic hint}) async {
    rotations++;
  }
}

void main() {
  const tick = Duration(milliseconds: 500);
  late _Bridge bridge;
  late ServerModel server;
  final owner = _Owner();

  setUp(() {
    desktopType = DesktopType.main;
    bridge = _Bridge();
    platformFFI.setBindingForTesting(bridge);
    server = ServerModel(WeakReference(owner));
  });

  tearDown(() {
    desktopType = null;
    server.dispose();
  });

  testWidgets('outgoing session models never start a local server poll',
      (tester) async {
    for (var i = 0; i < 20; i++) {
      final session = ServerModel(WeakReference(owner));
      session.dispose();
    }
    await tester.pump(tick * 3);
    expect(bridge.syncChecks, 0);
    expect(bridge.checks, 0);
    expect(bridge.passwordReads, 0);
  });

  testWidgets('outgoing window globals do not poll either', (tester) async {
    for (final type in DesktopType.values) {
      desktopType = type;
      if (!isMainDesktopWindow) server.startPolling();
    }
    await tester.pump(tick * 2);
    expect(bridge.syncChecks, 0);
    expect(bridge.checks, 0);
  }, skip: !isDesktop);

  testWidgets('a slow initial poll does not overlap ticks or another start',
      (tester) async {
    bridge.status = Completer<String>();
    server.startPolling();
    server.startPolling();
    await tester.pump();
    await tester.pump(tick * 3);
    expect(bridge.syncChecks, 1);
    expect(bridge.checks, 1);
    bridge.status!.complete('{"status_num":1}');
    await tester.pump();
    expect(server.connectStatus, 1);
    expect(bridge.passwordReads, 1);
    await tester.pump(tick);
    expect(bridge.checks, 2);
    server.stopPolling();
    await tester.pump(tick * 2);
    expect(bridge.checks, 2);
  });

  testWidgets('CM still checks incoming clients after options sync',
      (tester) async {
    desktopType = DesktopType.cm;
    bridge.synced = false;
    server.startPolling();
    await tester.pump();
    expect(bridge.checks, 0);
    bridge.synced = true;
    await tester.pump(tick);
    expect(bridge.cmChecks, 1);
    expect(server.approveMode, 'password');
    expect(server.serverPasswd.text, 'temporary');
    server.stopPolling();
  });

  testWidgets('CM consumes the snapshot returned with a length mismatch',
      (tester) async {
    desktopType = DesktopType.cm;
    bridge.cmSnapshot = '[]';
    server.startPolling();
    await tester.pump();
    expect(bridge.cmChecks, 1);
    expect(bridge.cmReads, 0);
    expect(bridge.passwordReads, 1);
    await server.updateClientState();
    expect(bridge.cmReads, 1);
    server.stopPolling();
  });

  testWidgets('invalid bridge status recovers on the next tick',
      (tester) async {
    bridge.status = Completer<String>()..complete('{}');
    server.startPolling();
    await tester.pump();
    expect(bridge.checks, 1);
    expect(bridge.passwordReads, 0);
    bridge.status = null;
    await tester.pump(tick);
    expect(server.connectStatus, 1);
    expect(bridge.passwordReads, 1);
    server.stopPolling();
  });

  testWidgets('stopping during a status read prevents late CM and UI updates',
      (tester) async {
    desktopType = DesktopType.cm;
    bridge.status = Completer<String>();
    server.startPolling();
    await tester.pump();
    server.stopPolling();
    bridge.status!.complete('{"status_num":1}');
    await tester.pump(tick);
    expect(server.connectStatus, 0);
    expect(bridge.cmChecks, 0);
    expect(bridge.passwordReads, 0);
  });

  testWidgets('a setting edit coalesces during a slow password poll',
      (tester) async {
    server.startPolling();
    await tester.pump();
    expect(bridge.passwordReads, 1);
    bridge.password = Completer<String>();
    await tester.pump(tick);
    bridge.length = '8';
    final first = server.updatePasswordModel();
    final second = server.updatePasswordModel();
    await tester.pump(tick * 2);
    expect(bridge.checks, 2);
    expect(bridge.passwordReads, 2);
    bridge.password!.complete('temporary');
    await tester.pump();
    await Future.wait([first, second]);
    expect(bridge.passwordReads, 3);
    expect(bridge.rotations, 1);
    expect(server.temporaryPasswordLength, '8');
    server.stopPolling();
  });

  testWidgets('late password responses cannot update a stopped model',
      (tester) async {
    bridge.password = Completer<String>();
    final before = server.serverPasswd.text;
    server.startPolling();
    await tester.pump();
    server.stopPolling();
    bridge.password!.complete('late');
    await tester.pump(tick);
    expect(server.serverPasswd.text, before);
    expect(bridge.passwordReads, 1);
    expect(bridge.rotations, 0);
  });
}
