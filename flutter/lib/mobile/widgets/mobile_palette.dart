import 'package:flutter/material.dart';

/// Colours used by the native phone and tablet surfaces.
class MobilePalette {
  const MobilePalette._(this.dark);

  factory MobilePalette.of(BuildContext context) =>
      MobilePalette._(Theme.of(context).brightness == Brightness.dark);

  final bool dark;

  Color get background => Color(dark ? 0xff141518 : 0xfff2f4f7);
  Color get surface => Color(dark ? 0xff1f2024 : 0xffffffff);
  Color get subtle => Color(dark ? 0xff26282d : 0xfff6f7f9);
  Color get primary => Color(dark ? 0xff4c8dff : 0xff3378f6);
  Color get ink => Color(dark ? 0xfff2f3f5 : 0xff16181d);
  Color get muted => Color(dark ? 0xffa3a8b2 : 0xff5c6370);
  Color get divider => Color(dark ? 0xff2a2c31 : 0xffeceef1);
  Color get online => Color(dark ? 0xff34d399 : 0xff22c55e);
}
