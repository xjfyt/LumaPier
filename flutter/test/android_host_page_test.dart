import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/android_host/android_host_page.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/desktop_viewer_service.dart';
import 'package:flutter_hbb/mobile/desktop_viewer/viewer_transport.dart';
import 'package:flutter_test/flutter_test.dart';

const _sid = '00000000-0000-4000-8000-000000000003';
const _channel = MethodChannel('lumapier/android_host');

class _Viewer extends DesktopViewerService {
  final events = StreamController<String>(sync: true);
  final sent = <String>[];

  @override
  String get localId => '1000000001';

  @override
  Future<ViewerLink> connectAndroidHost() async {
    return ViewerLink(events.stream,
        (text) => sent.add(jsonDecode(text)['type']), events.close);
  }

  void invite({required bool control}) {
    events.add(jsonEncode({
      'type': 'offer',
      'sid': _sid,
      'id': '2000000002',
      'name': 'Studio',
      'same': true,
      'mobile': true,
      'watch': !control,
    }));
  }
}

void main() {
  late _Viewer service;
  late List<String> native;

  Future<void> open(WidgetTester tester,
      {bool enabled = false,
      Completer<bool>? permission,
      bool modern = false}) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    service = _Viewer()..phase = ViewerPhase.directory;
    native = [];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(_channel, (call) async {
      native.add(call.method);
      if (call.method == 'isControlEnabled') return enabled;
      if (call.method == 'start') return permission?.future ?? true;
      return null;
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(_channel, null);
      service.dispose();
    });
    await tester.pumpWidget(MaterialApp(
      theme: enabled ? ThemeData.light() : ThemeData.dark(),
      initialRoute: '/host',
      routes: {
        '/': (_) => const SizedBox.shrink(),
        '/host': (_) => AndroidHostPage(service: service),
      },
    ));
    await tester.pumpAndSettle();
    service.events.add(jsonEncode({
      'type': 'ready',
      'android_host': true,
      'id': service.localId,
      if (modern) 'android_authorizing': true,
    }));
    await tester.pumpAndSettle();
    expect(find.text('100 000 0001'), findsOneWidget);
  }

  testWidgets('copying the local ID is explicit and unavailable for callers',
      (tester) async {
    final writes = <String>[];
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        writes.add(call.arguments['text']);
      }
      return null;
    });
    addTearDown(() =>
        messenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await open(tester);
    expect(writes, isEmpty);
    await tester.tap(find.text('复制 ID'));
    await tester.pumpAndSettle();
    expect(writes, ['1000000001']);
    expect(find.text('已复制'), findsOneWidget);
    await tester.pump(const Duration(seconds: 2));
    expect(find.text('复制 ID'), findsOneWidget);
    service.invite(control: true);
    await tester.pumpAndSettle();
    expect(find.text('复制 ID'), findsNothing);
    expect(find.textContaining('LumaPier Input'), findsOneWidget);
    expect(service.sent, isNot(contains('accept')));
  });

  for (final (modern, seconds) in [(true, 6), (true, 45), (false, 6)]) {
    testWidgets('permission after 30 s, dialog ${seconds}s, modern=$modern',
        (tester) async {
      final grant = Completer<bool>();
      await open(tester, permission: grant, modern: modern);
      service.invite(control: false);
      await tester.pump();
      expect(find.text('邀请剩余 35 秒'), findsOneWidget);
      Future<void> elapse(int seconds) async {
        while (seconds >= 5) {
          await tester.pump(const Duration(seconds: 5));
          service.events.add('{"type":"pong"}');
          seconds -= 5;
        }
        await tester.pump(Duration(seconds: seconds));
      }

      await elapse(30);
      expect(find.text('邀请剩余 5 秒'), findsOneWidget);
      await tester.tap(find.text('允许本次观看'));
      await tester.pump();
      if (modern) {
        expect(service.sent.last, 'authorizing');
        expect(native, isNot(contains('start')));
        service.events.add(jsonEncode({'type': 'authorizing', 'sid': _sid}));
        await tester.pump();
        expect(find.text('授权剩余 45 秒'), findsOneWidget);
      } else {
        expect(service.sent, isNot(contains('authorizing')));
      }
      expect(native, contains('start'));
      final beforeExpiry = modern ? 44 : 4;
      if (seconds > beforeExpiry) {
        await elapse(beforeExpiry);
        expect(find.text('授权剩余 1 秒'), findsOneWidget);
        await tester.pump(Duration(seconds: seconds - beforeExpiry));
      } else {
        await elapse(seconds);
      }
      expect(service.sent, isNot(contains('accept')));
      grant.complete(true);
      await tester.pump();
      if (modern && seconds < 45) {
        expect(service.sent.last, 'accept');
        await tester.tap(find.text('取消连接'));
      } else {
        expect(service.sent.last, 'end');
        expect(native, contains('stop'));
        expect(find.text('开启连接'), findsOneWidget);
      }
    });
  }

  testWidgets('an unattended invitation closes when leaving the foreground',
      (tester) async {
    await open(tester);
    service.invite(control: false);
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('200 000 0002'), findsOneWidget);
    expect(find.text('允许本次观看'), findsOneWidget);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(find.text('开启连接'), findsOneWidget);
    expect(find.text('Studio'), findsNothing);
    expect(service.events.isClosed, isTrue);
    expect(service.sent, isNot(contains('accept')));
    expect(native, isNot(contains('start')));
  });

  testWidgets('control without accessibility requires a fresh invitation',
      (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    await open(tester);
    service.invite(control: true);
    await tester.pumpAndSettle();
    expect(find.text('请求控制手机'), findsOneWidget);
    expect(find.text('允许本次观看和控制'), findsNothing);
    final settings = find.text('拒绝并打开无障碍设置');
    await tester.ensureVisible(settings);
    await tester.tap(settings);
    await tester.pumpAndSettle();
    expect(native, contains('openControlSettings'));
    expect(service.events.isClosed, isTrue);
    expect(service.sent, isNot(contains('accept')));
    expect(find.text('开启连接'), findsOneWidget);
  });

  testWidgets('approved sharing continues in background and ends on back',
      (tester) async {
    await open(tester, enabled: true);
    service.invite(control: true);
    await tester.pumpAndSettle();
    expect(native, isNot(contains('start')));
    await tester.tap(find.text('允许本次观看和控制'));
    await tester.pumpAndSettle();
    expect(native, contains('start'));
    expect(service.sent, contains('accept'));
    service.events.add(jsonEncode({
      'type': 'started',
      'sid': _sid,
      'same': true,
      'mobile': true,
      'control': true,
      'v': 2,
    }));
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(find.text('停止共享'), findsOneWidget);
    expect(service.events.isClosed, isFalse);
    await tester.binding.handlePopRoute();
    expect(service.events.isClosed, isTrue);
    await tester.pumpAndSettle();
    expect(native, contains('stop'));
  });
}
