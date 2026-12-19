#!/bin/sh
set -eu

simulator=$1
app=$2
bundle=io.cloudwalkerlabs.kale.ioscomponentprobe

xcrun simctl install "$simulator" "$app"
container=$(xcrun simctl get_app_container "$simulator" "$bundle" data)
result=$container/Documents/probe-result.txt
rm -f "$result"
SIMCTL_CHILD_KALE_PROBE_SELF_TEST=1 xcrun simctl launch --terminate-running-process "$simulator" "$bundle"

attempt=0
while [ ! -f "$result" ] && [ "$attempt" -lt 20 ]; do
    sleep 1
    attempt=$((attempt + 1))
done

printf '%s\n' 'Swift package resource: 42' 'Swift package resource: 43' | diff -u - "$result"
cat "$result"
