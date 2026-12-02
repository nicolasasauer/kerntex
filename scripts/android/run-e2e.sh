#!/usr/bin/env bash
# Installs the test APK on the running emulator and runs the end-to-end test.
#   scripts/android/run-e2e.sh <out-dir>
set -uo pipefail
OUT="${1:-e2e-out}"
mkdir -p "$OUT"
adb wait-for-device
adb install -r -g dist-e2e/KernTeX-e2e.apk
adb logcat -c
adb logcat > "$OUT/logcat.txt" 2>&1 &
LOGCAT=$!
adb shell wm size | tee "$OUT/device.txt"
adb shell getprop ro.build.version.release >> "$OUT/device.txt"
node scripts/android/e2e.mjs --out "$OUT"
status=$?
kill "$LOGCAT" 2>/dev/null
# Crashes and kills land in the job log, so they can be read without the artifacts.
echo "::group::Crashes and process deaths (logcat)"
grep -E "FATAL EXCEPTION|Fatal signal|backtrace:|#0[0-9] pc|lowmemorykiller|Renderer process|render process|kerntex" "$OUT/logcat.txt" \
  | grep -E "FATAL|Fatal|backtrace|#0[0-9] pc|lowmemorykiller|[Rr]ender|Kill|died|crash|AndroidRuntime" | head -60 || true
echo "::endgroup::"
echo "::group::Free memory"
adb shell cat /proc/meminfo | head -5 || true
echo "::endgroup::"
exit $status
