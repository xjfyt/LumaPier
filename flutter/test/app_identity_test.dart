import 'package:flutter_hbb/common/app_identity.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('source builds show LumaPier while keeping native desktop titles', () {
    expect(clientDisplayName('RustDesk'), 'LumaPier');
    expect(
        clientAppTitle('RustDesk', isDesktop: true, isWeb: false), 'RustDesk');
    expect(
        clientAppTitle('RustDesk', isDesktop: false, isWeb: false), 'LumaPier');
    expect(clientAppTitle('RustDesk', isDesktop: false, isWeb: true),
        'LumaPier Web Client V2 (Preview)');
  });

  test('custom names remain intact, even if they contain RustDesk', () {
    const customName = 'RustDesk Support';
    expect(clientDisplayName(customName), customName);
    expect(clientAppTitle(customName, isDesktop: false, isWeb: true),
        '$customName Web Client V2 (Preview)');
  });
}
