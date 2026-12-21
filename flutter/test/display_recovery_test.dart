import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_test/flutter_test.dart';

Display _screen(String name, int x, {int width = 1920}) => Display()
  ..name = name
  ..x = x.toDouble()
  ..width = width
  ..height = 1080;

void main() {
  final left = _screen('left', -1920);
  final main = _screen('main', 0);
  final right = _screen('right', 1920);

  test('an empty or incomplete snapshot waits without renumbering', () {
    for (final snapshot in <List<Display>>[
      [],
      [_screen('left', -1920, width: 0), main],
    ]) {
      expect(planDisplayRecovery([left, main], snapshot, 1, resuming: false),
          isNull);
    }
  });

  test('same monitor resumes once, duplicate events send no request', () {
    final screens = [left, main];
    for (final resume in [true, false]) {
      final plan = planDisplayRecovery(screens, screens, 1, resuming: resume)!;
      expect(plan.selected, 1);
      expect(plan.subscribe, resume);
    }
  });

  test('a monitor follows its identity after a lower index is unplugged', () {
    final plan = planDisplayRecovery([left, main, right], [main, right], 1,
        resuming: false)!;
    expect(plan.selected, 0);
    expect(plan.subscribe, isTrue);
  });

  test('a removed monitor falls back to the origin, not a reused slot', () {
    final plan = planDisplayRecovery([right, left, main], [left, main], 0,
        resuming: false)!;
    expect(plan.selected, 1);
    expect(plan.primary, 1);
    expect(plan.subscribe, isTrue);
  });

  test('unnamed or mirrored devices avoid guessing a different index', () {
    for (final name in ['', 'clone']) {
      final screens = [_screen(name, 0), _screen(name, 1920)];
      expect(
          planDisplayRecovery(screens, screens, 1, resuming: false)!.selected,
          1);
      expect(
          planDisplayRecovery(screens, [screens.last], 1, resuming: false)!
              .selected,
          0);
    }
  });

  test('all displays expands, shrinks and updates equal-size bounding boxes',
      () {
    final previous = [main, right];
    for (final screens in [
      [main],
      [left, main, right]
    ]) {
      final plan = planDisplayRecovery(previous, screens, kAllDisplayValue,
          resuming: false)!;
      expect(plan.selected, kAllDisplayValue);
      expect(plan.subscribe, isTrue);
    }
    final plan = planDisplayRecovery(
        previous,
        [_screen('main', 0, width: 1280), _screen('right', 1280, width: 2560)],
        kAllDisplayValue,
        resuming: false)!;
    expect(plan.refreshSizes, isTrue);
    expect(plan.subscribe, isFalse);
  });
}
