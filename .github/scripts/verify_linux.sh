#!/usr/bin/env bash
set -euo pipefail
[[ "$RUNNER_ENVIRONMENT" == github-hosted && "$GITHUB_ACTIONS" == true && "$GITHUB_REF" == refs/heads/master ]]
folder="$RUNNER_TEMP/packages/LumaPier-$TARGET"
deb=("$folder/"*.deb)
test "$(dpkg-deb -f "${deb[0]}" Architecture)" = "$(dpkg --print-architecture)"
sudo apt-get -o Acquire::Retries=3 update
sudo apt-get -o Acquire::Retries=3 install -y --no-install-recommends \
    xvfb xauth xdotool openbox wmctrl dbus-x11 rpm libgtk-3-0 libayatana-appindicator3-1 \
    libxdo3 libxcb-randr0 libxfixes3 libxcb-shape0 libxcb-xfixes0 libasound2 libpulse0 \
    libva2 libva-drm2 libva-x11-2 libgstreamer-plugins-base1.0-0 gstreamer1.0-pipewire \
    libdrm2 libegl1 libgles2 libgl1-mesa-dri fonts-dejavu-core
for package in "$folder/"*.rpm; do
    test "$(rpm -qp --qf '%{ARCH}' "$package")" = "$(uname -m)"
done

# Extract only. Installing this package would run service setup scripts.
work=$(mktemp -d "$RUNNER_TEMP/lumapier.XXXXXX")
dpkg-deb -x "${deb[0]}" "$work/unpacked"
mkdir -m 700 "$work/home" "$work/runtime"
cd "$work/unpacked/usr/share/rustdesk"
sudo unshare --net --fork -- setpriv --reuid="$(id -u)" --regid="$(id -g)" \
    --clear-groups --no-new-privs env -i PATH=/usr/sbin:/usr/bin:/bin HOME="$work/home" \
    XDG_RUNTIME_DIR="$work/runtime" LIBGL_ALWAYS_SOFTWARE=1 ENGINE_VERSION="$ENGINE_VERSION" \
    xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' dbus-run-session -- bash -euo pipefail <<'CHECK'
test "$(ip -o link show | wc -l)" -eq 1
ip link show lo >/dev/null
test -z "$(ip route show default)"
version=$(timeout 20 ./rustdesk --version 2>"$HOME/version.err")
grep -Fxq "$ENGINE_VERSION" <<< "$version"
echo "Checked Linux $ENGINE_VERSION."

openbox >"$HOME/openbox.log" 2>&1 &
wm=$!
./rustdesk --no-server >"$HOME/ui.log" 2>&1 &
client=$!
trap 'kill "$client" "$wm" 2>/dev/null || true' EXIT
for _ in {1..45}; do
    if ! kill -0 "$client" 2>/dev/null; then
        echo 'Client exited before displaying its main window.'
        exit 1
    fi
    window=$(xdotool search --onlyvisible --pid "$client" 2>/dev/null | head -1 || true)
    if [[ -n "$window" ]] && xdotool getwindowgeometry --shell "$window" | grep -Eq '^WIDTH=[0-9]{3,}$'; then
        sleep 3
        xdotool search --onlyvisible --pid "$client" | grep -Fxq "$window"
        echo 'The offline RustDesk window is visible on the private X display.'
        wmctrl -ic "$window"
        sleep 2
        exit 0
    fi
    sleep 1
done
echo 'Timed out waiting for the RustDesk main window.'
exit 1
CHECK
