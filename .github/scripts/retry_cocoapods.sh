#!/usr/bin/env bash
set -euo pipefail

log="$RUNNER_TEMP/cocoapods-build.log"
# Only final CocoaPods errors count. Intermediate download attempts end in ", retries: N".
cdn="CDN: [^ ]+ URL couldn't be downloaded: https://(cdn[.]jsdelivr[.]net/cocoa|cdn[.]cocoapods[.]org)/[^ ]+ Response: "
transient="Couldn't resolve host name|Could not resolve host|Temporary failure in name resolution|Timeout was reached|(Resolving|Connection|Operation) timed out"

for delay in 30 90 0; do
    if "$@" 2>&1 | tee "$log"; then
        exit 0
    else
        status=("${PIPESTATUS[@]}")
    fi
    if (( status[0] == 0 )); then exit "${status[1]}"; fi
    if (( delay == 0 || status[1] != 0 )) || ! grep -Eiq "$cdn($transient)[[:space:]]*$" "$log"; then
        exit "${status[0]}"
    fi
    echo "::warning::CocoaPods CDN name resolution or timeout error. Retrying in $delay seconds."
    sleep "$delay"
done
