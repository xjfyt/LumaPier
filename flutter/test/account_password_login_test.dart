import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/login.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/generated_bridge.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/user_model.dart';
import 'package:flutter_test/flutter_test.dart';

class _Binding extends Fake implements RustdeskImpl {
  String hidePasswordLogin = '';
  String? authenticatedProvider;
  Future<String?>? loginOptionsResponse;
  String authResult = '';
  final verificationRequests = <Map<String, dynamic>>[];
  final savedOptions = <String, String>{};
  Future<String?>? verificationResponse;

  @override
  Future<String> mainGetMyId({dynamic hint}) async => 'demo';
  @override
  Future<String> mainGetUuid({dynamic hint}) async => 'demo-device';
  @override
  String mainGetLoginDeviceInfo({dynamic hint}) => '{}';
  @override
  Future<void> mainSetLocalOption(
      {required String key, required String value, dynamic hint}) async {
    savedOptions[key] = value;
  }

  @override
  String translate(
          {required String name, required String locale, dynamic hint}) =>
      name.replaceAll('{', '').replaceAll('}', '');

  @override
  String mainGetBuildinOption({required String key, dynamic hint}) =>
      key == kOptionHideAccountPasswordLogin ? hidePasswordLogin : '';

  @override
  String mainGetLocalOption({required String key, dynamic hint}) =>
      key == kOptionEnableFlutterHttpOnRust ? 'Y' : '';

  @override
  String getLocalFlutterOption({required String k, dynamic hint}) => '';

  @override
  bool isDisableAb({dynamic hint}) => false;

  @override
  bool isDisableAccount({dynamic hint}) => false;

  @override
  bool isDisableGroupPanel({dynamic hint}) => false;

  @override
  Future<String> mainGetApiServer({dynamic hint}) async =>
      'https://example.com';

  @override
  Future<void> mainHttpRequest(
      {required String url,
      required String method,
      String? body,
      required String header,
      dynamic hint}) async {
    if (Uri.parse(url).path == '/api/login') {
      expectSync(method.toLowerCase(), 'post');
      verificationRequests.add(jsonDecode(body!));
    } else {
      expectSync(Uri.parse(url).path, '/api/login-options');
    }
  }

  @override
  Future<String?> mainGetHttpStatus({required String url, dynamic hint}) async {
    if (Uri.parse(url).path == '/api/login') return await verificationResponse;
    return await loginOptionsResponse ??
        jsonEncode(
            {'body': '["oidc/azure"]', 'headers': {}, 'status_code': 200});
  }

  @override
  Future<void> mainAccountAuth(
      {required String op, required bool rememberMe, dynamic hint}) async {
    authenticatedProvider = op;
  }

  @override
  Future<void> mainAccountAuthCancel({dynamic hint}) async {}

  @override
  Future<String> mainAccountAuthResult({dynamic hint}) async => authResult;
}

void main() {
  final binding = _Binding();

  setUpAll(() async {
    isTest = true;
    platformFFI.setBindingForTesting(binding);
    await initGlobalFFI();
  });

  setUp(() {
    binding.savedOptions.clear();
    binding.verificationRequests.clear();
    binding.verificationResponse = null;
    binding.authResult = '';
    binding.hidePasswordLogin = '';
  });

  Future<void> openLogin(WidgetTester tester) async {
    await tester.pumpWidget(MaterialApp(
      navigatorKey: globalKey,
      home: const Scaffold(),
    ));
    loginDialog();
    addTearDown(gFFI.dialogManager.dismissAll);
    await tester.pumpAndSettle();
  }

  for (final option in ['', 'N', 'Y']) {
    testWidgets('account password visibility with option "$option"',
        (tester) async {
      binding.hidePasswordLogin = option;
      binding.authenticatedProvider = null;
      await openLogin(tester);
      final hidden = option == 'Y';
      expect(find.byType(TextField), hidden ? findsNothing : findsNWidgets(2));
      expect(find.widgetWithText(ElevatedButton, 'Login'),
          hidden ? findsNothing : findsOneWidget);
      expect(find.text('Single sign-on'), findsOneWidget);
      expect(find.text('Continue with Microsoft'), findsOneWidget);
      final dialog =
          tester.widget<CustomAlertDialog>(find.byType(CustomAlertDialog));
      expect(dialog.onSubmit, hidden ? isNull : isNotNull);
      await tester.tap(find.text('Continue with Microsoft'));
      await tester.pump();
      expect(binding.authenticatedProvider, 'azure');
      gFFI.dialogManager.dismissAll();
      await tester.pumpAndSettle();
    });
  }

  test('SSO discovery deduplicates names and preserves custom provider IDs',
      () {
    final common = jsonEncode([
      {'name': 'webauth'},
      {'name': 'Corporate-ID', 'icon': '<svg/>'},
      {'name': 'Corporate-ID'},
    ]);
    expect(
      UserModel.parseOidcLoginOptions(jsonEncode([
        'common-oidc/$common',
        'oidc/Corporate-ID',
        'oidc/webauth',
      ])),
      [
        {'name': 'Corporate-ID', 'icon': '<svg/>'},
        {'name': 'webauth'},
      ],
    );
    expect(
      UserModel.parseOidcLoginOptions(
          '["common-oidc/not-json","oidc/A","oidc/A","oidc/"]'),
      [
        {'name': 'A'}
      ],
    );
    expect(() => UserModel.parseOidcLoginOptions('["common-oidc/not-json"]'),
        throwsFormatException);
  });

  testWidgets('browser approval errors allow retry with a direct SSO provider',
      (tester) async {
    binding.hidePasswordLogin = '';
    binding.loginOptionsResponse = Future.value(jsonEncode({
      'body': '["oidc/webauth","oidc/Corporate-ID"]',
      'headers': {},
      'status_code': 200,
    }));
    binding.authResult = jsonEncode({
      'state_msg': 'Waiting account auth',
      'failed_msg': 'timeout',
    });
    addTearDown(() {
      binding.loginOptionsResponse = null;
      binding.authResult = '';
    });
    await openLogin(tester);
    await tester.tap(find.text('Sign in with browser'));
    await tester.pumpAndSettle();
    expect(binding.authenticatedProvider, 'webauth');
    expect(find.text('OauthExpired'), findsOneWidget);
    binding.authResult = jsonEncode({
      'state_msg': 'Login account auth',
      'failed_msg': '',
      'auth_body': {'type': 'access_token', 'access_token': ''},
    });
    await tester.tap(find.text('Continue with Corporate-ID'));
    await tester.pumpAndSettle();
    expect(binding.authenticatedProvider, 'Corporate-ID');
    expect(find.text('Invalid auth response'), findsOneWidget);
    expect(find.text('OauthExpired'), findsNothing);
    expect(find.byType(CustomAlertDialog), findsOneWidget);
    gFFI.dialogManager.dismissAll();
    await tester.pumpAndSettle();
  });

  testWidgets('cancelling browser approval restores the login controls',
      (tester) async {
    binding.hidePasswordLogin = '';
    binding.loginOptionsResponse = Future.value(jsonEncode({
      'body': '["oidc/webauth"]',
      'headers': {},
      'status_code': 200,
    }));
    binding.authResult = jsonEncode({
      'state_msg': 'Waiting account auth',
      'failed_msg': '',
      'url': 'https://example.com/approve',
      'url_launched': true,
    });
    addTearDown(() {
      binding.loginOptionsResponse = null;
      binding.authResult = '';
    });
    await openLogin(tester);
    await tester.tap(find.text('Sign in with browser'));
    await tester.pump();
    // Let both the status and provider section expand. The progress indicator
    // remains active until cancellation, so pumpAndSettle cannot be used here.
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 120));
    }
    expect(find.text('Waiting account auth'), findsOneWidget);
    await tester.ensureVisible(find.text('Cancel'));
    await tester.pump();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.text('Waiting account auth'), findsNothing);
    expect(find.text('Cancel'), findsNothing);
    expect(tester.widget<ElevatedButton>(find.byType(ElevatedButton)).enabled,
        isTrue);
    gFFI.dialogManager.dismissAll();
    await tester.pumpAndSettle();
  });

  testWidgets('OIDC-only login shows loading before an empty provider response',
      (tester) async {
    binding.hidePasswordLogin = 'Y';
    final response = Completer<String?>();
    binding.loginOptionsResponse = response.future;
    addTearDown(() async {
      binding.loginOptionsResponse = null;
      gFFI.dialogManager.dismissAll();
      await tester.pumpAndSettle();
    });
    await tester.pumpWidget(MaterialApp(
      navigatorKey: globalKey,
      home: const Scaffold(),
    ));
    loginDialog();
    final unavailable = find.text('username-login-disabled-oidc-unavailable');

    // Render the first frame before the zero-delay fetch timer runs.
    await tester.pump();
    expect(find.byType(LinearProgressIndicator), findsOneWidget);
    expect(unavailable, findsNothing);

    await tester.pump(const Duration(milliseconds: 100));
    expect(find.byType(LinearProgressIndicator), findsOneWidget);
    expect(unavailable, findsNothing);

    response.complete(
        jsonEncode({'body': '[]', 'headers': {}, 'status_code': 200}));
    await tester.pumpAndSettle();
    expect(find.byType(LinearProgressIndicator), findsNothing);
    expect(unavailable, findsOneWidget);
    expect(find.text('Retry'), findsNothing);
  });

  String verificationReply(Map<String, dynamic> body, [int status = 200]) =>
      jsonEncode(
          {'body': jsonEncode(body), 'headers': {}, 'status_code': status});

  for (final kind in ['email_check', 'tfa_check']) {
    testWidgets(
        'SSO $kind waits for verification and ignores a cancelled reply',
        (tester) async {
      binding.hidePasswordLogin = 'Y';
      binding.authResult = jsonEncode({
        'state_msg': 'Login account auth',
        'failed_msg': '',
        'auth_body': {
          'type': 'email_check',
          'tfa_type': kind,
          'access_token': '',
          'secret': 'synthetic-challenge',
          'user': {'name': 'demo', 'email': 'demo@example.com'},
        }
      });
      final reply = Completer<String?>();
      binding.verificationResponse = reply.future;
      await openLogin(tester);
      final result = loginDialog();
      await tester.tap(find.text('Continue with Microsoft'));
      await tester.pumpAndSettle();
      expect(find.text('synthetic-challenge'), findsNothing);
      expect(find.text('demo@example.com'),
          kind == 'email_check' ? findsOneWidget : findsNothing);
      expect(binding.savedOptions.containsKey('access_token'), isFalse);
      await tester.enterText(find.byType(TextField).last, '123456');
      await tester.pump();
      final request = binding.verificationRequests.single;
      expect(request['secret'], 'synthetic-challenge');
      expect(
          request['verificationCode'], kind == 'email_check' ? '123456' : null);
      expect(request['tfaCode'], kind == 'tfa_check' ? '123456' : null);
      expect(request.containsKey('password'), isFalse);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(await result, isFalse);
      reply.complete(verificationReply({
        'type': 'access_token',
        'access_token': 'late',
        'user': {'name': 'demo'}
      }));
      await tester.pumpAndSettle();
      expect(binding.savedOptions.containsKey('access_token'), isFalse);
      expect(binding.savedOptions.containsKey('user_info'), isFalse);
    });
  }

  testWidgets('verification retries bad codes and only saves a final token',
      (tester) async {
    await tester.pumpWidget(MaterialApp(
      navigatorKey: globalKey,
      home: const Scaffold(),
    ));
    binding.verificationResponse =
        Future.value(verificationReply({'error': 'TotpCodeInvalid'}, 400));
    final result = verificationCodeDialog(null, 'synthetic-challenge', false);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, '111111');
    await tester.pumpAndSettle();
    expect(find.text('The verification code is incorrect or has expired'),
        findsOneWidget);
    expect(binding.savedOptions.containsKey('access_token'), isFalse);
    binding.verificationResponse = Future.value(verificationReply({
      'type': 'access_token',
      'access_token': 'synthetic-final-token',
    }));
    await tester.enterText(find.byType(TextField).last, '222222');
    await tester.pumpAndSettle();
    expect(await result, isTrue);
    expect(binding.verificationRequests, hasLength(2));
    expect(binding.savedOptions['access_token'], 'synthetic-final-token');
  });
}
