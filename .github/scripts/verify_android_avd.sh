#!/usr/bin/env bash
set -euo pipefail
[[ "$RUNNER_ENVIRONMENT" == github-hosted && "$GITHUB_ACTIONS" == true && "$GITHUB_REF" == refs/heads/master ]]
[[ "$RUNNER_OS" == Linux && "$RUNNER_ARCH" == X64 ]]
[[ "$TARGET" == android-x64 || "$TARGET" == android-universal ]]
apk=("$RUNNER_TEMP/packages/LumaPier-$TARGET/"*.apk)
[[ ${#apk[@]} -eq 1 && -s "${apk[0]}" ]]
work=$(mktemp -d "$RUNNER_TEMP/lumapier-avd.XXXXXX")
export HOME="$work/home"
export ANDROID_USER_HOME="$HOME/.android"
export ANDROID_AVD_HOME="$ANDROID_USER_HOME/avd"
mkdir -p "$ANDROID_AVD_HOME" "$work/tmp"

image='system-images;android-34;default;x86_64'
echo 'Preparing the AOSP Android 14 x86_64 system image.'
tools="$ANDROID_HOME/cmdline-tools/latest/bin"
"$tools/sdkmanager" --install emulator "$image" >/dev/null
printf 'no\n' | "$tools/avdmanager" create avd --name lumapier --package "$image" --device pixel_2 >/dev/null

# Grant only the isolated process access to KVM. Do not change accounts or /dev/kvm.
groups=(--clear-groups)
if [[ -c /dev/kvm && "$(stat -c %G /dev/kvm)" == kvm ]]; then groups=(--groups=kvm); fi
sudo unshare --net --fork --kill-child=TERM -- bash -euc 'ip link set lo up; exec "$@"' _ \
    setpriv --reuid="$(id -u)" --regid="$(id -g)" "${groups[@]}" --no-new-privs \
    env -i PATH="$ANDROID_HOME/platform-tools:/usr/sbin:/usr/bin:/bin" HOME="$HOME" \
    ANDROID_HOME="$ANDROID_HOME" ANDROID_USER_HOME="$ANDROID_USER_HOME" ANDROID_AVD_HOME="$ANDROID_AVD_HOME" \
    TMPDIR="$work/tmp" APK="${apk[0]}" bash -euo pipefail <<'AVD'
[[ -r /dev/kvm && -w /dev/kvm ]] || { echo 'KVM is unavailable to this runner.'; exit 1; }
[[ "$(ip -o link show | wc -l)" -eq 1 && -z "$(ip route show default)" && -z "$(ip -6 route show default)" ]]
ip link show lo >/dev/null
echo 'Verified loopback-only emulator network namespace.'

app=com.carriez.flutter_hbb
# adb shell otherwise consumes the remaining commands of this here-document.
device() { timeout 45 adb -s emulator-5554 "$@" </dev/null 2>/dev/null; }
adb start-server </dev/null >/dev/null 2>&1
"$ANDROID_HOME/emulator/emulator" -avd lumapier -port 5554 -accel on -gpu swiftshader \
    -no-window -no-snapshot -no-boot-anim -no-audio -camera-back none -camera-front none \
    >/dev/null 2>&1 &
emulator=$!
installed=false
cleanup() {
    if [[ "$installed" == true ]]; then
        device shell am force-stop "$app" >/dev/null || true
        device uninstall "$app" >/dev/null || true
    fi
    device emu kill >/dev/null || true
    kill "$emulator" 2>/dev/null || true
    adb kill-server >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo 'Waiting for a fresh Android boot.'
timeout 180 adb -s emulator-5554 wait-for-device </dev/null >/dev/null 2>&1
for _ in {1..90}; do
    if [[ "$(device shell getprop sys.boot_completed)" == 1 ]]; then break; fi
    kill -0 "$emulator"
    sleep 2
done
test "$(device shell getprop sys.boot_completed)" = 1
test "$(device shell getprop ro.product.cpu.abi)" = x86_64

# No guest networking is needed even during installation. Check again immediately before launch.
device shell svc wifi disable >/dev/null
device shell svc data disable >/dev/null
device shell cmd connectivity airplane-mode enable >/dev/null
offline() {
    # wifi_on can retain the pre-flight preference. Require the live radio to be off.
    device shell '
        test "$(settings get global airplane_mode_on)" = 1 || exit 11
        cmd wifi status | grep -Fxq "Wifi is disabled" || exit 12
        routes=$(ip route show table all && ip -6 route show table all) || exit 13
        # Android netd installs IPv4 and IPv6 discard routes on dummy0.
        if echo "$routes" | grep "^default " | grep -Evq "^default dev dummy0( |$)"; then exit 14; fi
        dumpsys connectivity | grep -Eq "^[[:space:]]*Active default network: none[[:space:]]*$" || exit 15
        exit 0
    ' >/dev/null
}
for _ in {1..20}; do
    if offline; then break; fi
    sleep 1
done
offline || {
    case $? in
        11) echo 'Guest airplane mode is not active.' ;;
        12) echo 'Guest Wi-Fi is not confirmed off.' ;;
        13) echo 'Guest route tables are unavailable.' ;;
        14) echo 'Guest still has an outbound default route.' ;;
        15) echo 'Guest connectivity service has not confirmed the absence of a default network.' ;;
        *) echo 'Guest network isolation could not be confirmed.' ;;
    esac
    exit 1
}
echo 'Guest radios disabled and no outbound default routes found.'

device install "$APK" | grep -q '^Success'
installed=true
device shell pm list packages "$app" | grep -Fxq "package:$app"
echo 'Verified installation without granting runtime permissions.'
launch() {
    offline
    device shell am start -W -n "$app/.MainActivity" | grep '^Status: ok' >/dev/null
}
no_control_service() {
    device shell '
        services=$(dumpsys activity services com.carriez.flutter_hbb) || exit 1
        test -n "$services" || exit 1
        echo "$services" | grep -Eq "\\.(MainService|InputService|FloatingWindowService|AndroidHostService)" && exit 1
        exit 0
    ' >/dev/null
}
foreground() {
    device shell 'dumpsys activity activities | grep -Eq "(topResumedActivity|mResumedActivity).*com\\.carriez\\.flutter_hbb/\\.MainActivity"' >/dev/null &&
        no_control_service
}
launch
foreground || { echo 'Expected the main activity in the foreground without a control service.'; exit 1; }
sleep 5
offline
foreground || { echo 'The offline main activity did not remain in the foreground.'; exit 1; }
echo 'The offline main activity remained in the foreground for five seconds.'

initial=$(device shell pidof "$app")
[[ "$initial" =~ ^[0-9]+$ ]]
device shell am start -W -a android.intent.action.MAIN -c android.intent.category.HOME | grep '^Status: ok' >/dev/null
device shell 'dumpsys activity activities | grep -Eq "(topResumedActivity|mResumedActivity).*com\\.android\\.launcher[0-9]*/"' >/dev/null
no_control_service
launch
test "$(device shell pidof "$app")" = "$initial"
foreground
offline
echo 'The offline main activity resumed from the Android home screen in the same process.'

device shell am force-stop "$app" >/dev/null
launch
sleep 3
restarted=$(device shell pidof "$app")
[[ "$restarted" =~ ^[0-9]+$ && "$restarted" != "$initial" ]]
foreground
offline
echo 'The offline main activity cold-started in a new process without a control service.'

device shell am force-stop "$app" >/dev/null
device uninstall "$app" | grep -q '^Success'
packages=$(device shell pm list packages "$app")
test -z "$packages"
installed=false
echo 'Verified removal of the test package.'
touch "$TMPDIR/complete"
AVD
[[ -f "$work/tmp/complete" ]] || { echo 'The offline installation, launch and removal checks did not finish.'; exit 1; }
