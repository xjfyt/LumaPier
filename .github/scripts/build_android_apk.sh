#!/usr/bin/env bash
set -euo pipefail
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64
# Universal builds use the runner's JDK without the per-ABI apt install.
if [[ ! -x "$JAVA_HOME/bin/java" ]]; then
    export JAVA_HOME="${JAVA_HOME_17_X64:?A hosted JDK 17 is required}"
fi
export PATH="$JAVA_HOME/bin:$PATH"
export GRADLE_USER_HOME="${GRADLE_USER_HOME:-$HOME/.gradle}"
mkdir -p "$GRADLE_USER_HOME/init.d"
cp .github/scripts/lumapier-central.gradle "$GRADLE_USER_HOME/init.d/"

cd flutter
sed -i 's/org.gradle.jvmargs=-Xmx1024M/org.gradle.jvmargs=-Xmx2g/' android/gradle.properties
# The runner's temporary debug certificate is for installation tests only.
sed -i 's/signingConfigs.release/signingConfigs.debug/g' android/app/build.gradle

build_apk() {
    flutter build apk --release --no-pub --target-platform "$PLATFORMS"
}

log="$RUNNER_TEMP/apk-build.log"
if ! build_apk 2>&1 | tee "$log"; then
    if ! grep -Eiq 'status code (429|50[0234])|connection (reset|timed out)|read timed out|temporary failure in name resolution' "$log"; then
        exit 1
    fi
    echo '::warning::Temporary dependency download failure. Retrying once in 45 seconds.'
    sleep 45
    build_apk
fi
verifier=$(find "$ANDROID_HOME/build-tools" -name apksigner | sort -V | tail -1)
"$verifier" verify build/app/outputs/flutter-apk/app-release.apk
