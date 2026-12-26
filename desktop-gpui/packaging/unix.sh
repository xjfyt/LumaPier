#!/usr/bin/env bash
# Build a portable desktop archive. Does not install files or register schemes.
set -euo pipefail
cd "$(dirname "$0")/.."
binary="$PWD/target/release/LumaPier"
[[ -x "$binary" ]] || { echo 'Run cargo build --release --locked first.' >&2; exit 1; }
python3 packaging/check_client.py "$binary"
version=$(cargo metadata --locked --no-deps --format-version 1 |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')
[[ "$version" =~ ^[0-9]+[.][0-9]+[.][0-9]+$ ]] || { echo 'Expected a numeric package version' >&2; exit 1; }
dest="$PWD/target/packages/release"
mkdir -p "$dest"
stage=$(mktemp -d "$PWD/target/stage.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
arch=$(uname -m)
case "$(uname -s)" in
  Darwin)
    app="$stage/LumaPier.app"
    contents="$app/Contents"
    mkdir -p "$contents/MacOS" "$contents/Resources"
    install -m 755 "$binary" "$contents/MacOS/LumaPier"
    cp assets/LumaPier.icns ../LICENCE "$contents/Resources/"
    sed "s/@VERSION@/$version/g" packaging/Info.plist.in > "$contents/Info.plist"
    plutil -lint "$contents/Info.plist"
    codesign --force --sign - "$app"
    codesign --verify --strict "$app"
    archive="LumaPier-macos-$arch.zip"
    ditto -c -k --keepParent "$app" "$dest/$archive"
    (cd "$dest" && shasum -a 256 "$archive" > SHA256SUMS)
    ;;
  Linux)
    prefix="$stage/LumaPier"
    icons="$prefix/share/icons/hicolor/scalable/apps"
    mkdir -p "$prefix/bin" "$prefix/share/applications" "$icons"
    install -m 755 "$binary" "$prefix/bin/LumaPier"
    cp ../LICENCE "$prefix/"
    cp ../res/scalable.svg "$icons/LumaPier.svg"
    cp packaging/LumaPier.desktop "$prefix/share/applications/"
    desktop-file-validate "$prefix/share/applications/LumaPier.desktop"
    archive="LumaPier-linux-$arch.tar.gz"
    tar -czf "$dest/$archive" -C "$stage" LumaPier
    (cd "$dest" && sha256sum "$archive" > SHA256SUMS)
    ;;
  *) echo 'Use packaging/windows.ps1 on Windows.' >&2; exit 1 ;;
esac
printf 'LumaPier %s  %s/%s\n' "$version" "$dest" "$archive"
