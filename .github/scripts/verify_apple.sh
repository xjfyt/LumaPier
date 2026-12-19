#!/usr/bin/env bash
set -euo pipefail
[[ "$RUNNER_ENVIRONMENT" == github-hosted && "$GITHUB_ACTIONS" == true && "$GITHUB_REF" == refs/heads/master ]]
folder="$RUNNER_TEMP/packages/LumaPier-$TARGET"
work=$(mktemp -d "$RUNNER_TEMP/lumapier.XXXXXX")
arch=arm64
if [[ "$TARGET" == macos-* ]]; then
    if [[ "$TARGET" == macos-x64 ]]; then arch=x86_64; fi
    ditto -x -k "$folder/"*.zip "$work/extracted"
    mkdir "$work/mounted"
    hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$work/mounted" "$folder/"*.dmg
    trap 'hdiutil detach "$work/mounted"' EXIT
    app="$work/mounted/RustDesk.app/Contents"
    cmp "$app/Info.plist" "$work/extracted/RustDesk.app/Contents/Info.plist"
    cmp "$app/MacOS/RustDesk" "$work/extracted/RustDesk.app/Contents/MacOS/RustDesk"
    binary="$app/MacOS"
else
    ditto -x -k "$folder/"*.ipa "$work/extracted"
    apps=("$work/extracted/Payload/"*.app)
    test "${#apps[@]}" -eq 1
    app="${apps[0]}"
    binary="$app"
fi
test "$(plutil -extract CFBundleShortVersionString raw -o - "$app/Info.plist")" = "$ENGINE_VERSION"
test "$(plutil -extract CFBundleDisplayName raw -o - "$app/Info.plist")" = LumaPier
name=$(plutil -extract CFBundleExecutable raw -o - "$app/Info.plist")
test -x "$binary/$name"
lipo "$binary/$name" -verify_arch "$arch"
if [[ "$TARGET" == ios-arm64-unsigned ]]; then
    xcrun vtool -arch arm64 -show-build "$binary/$name" | grep -E '^[[:space:]]*platform[[:space:]]+IOS[[:space:]]*$' >/dev/null
    echo 'Verified an iOS device executable.'
fi
echo "Verified $TARGET $ENGINE_VERSION application bundle ($arch)."
if [[ "$TARGET" == macos-* && "${MACOS_UI:-}" == true ]]; then
    python3 .github/scripts/verify_macos_ui.py "$work/extracted/RustDesk.app/Contents/MacOS/RustDesk"
fi
