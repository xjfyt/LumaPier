// Only map the default client name in the UI. Native names also identify
// existing windows, configuration directories and installed services.
String clientDisplayName(String nativeName) =>
    nativeName == 'RustDesk' ? 'LumaPier' : nativeName;

String clientAppTitle(String nativeName,
    {required bool isDesktop, required bool isWeb}) {
  if (isDesktop) return nativeName;
  final name = clientDisplayName(nativeName);
  return isWeb ? '$name Web Client V2 (Preview)' : name;
}
