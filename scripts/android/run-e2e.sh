#!/usr/bin/env bash
# Installs the test APK on the running emulator and runs the end-to-end test.
#   scripts/android/run-e2e.sh <out-dir>
set -uo pipefail
OUT="${1:-e2e-out}"
mkdir -p "$OUT"
adb wait-for-device
# Emulators sometimes report "booted" before the package manager answers, and
# an install can hang: wait for it, then install with a time limit and retries.
for i in $(seq 1 60); do adb shell pm path android > /dev/null 2>&1 && break; sleep 5; done
installed=0
for i in 1 2 3; do
  if timeout 240 adb install -r -g dist-e2e/KernTeX-e2e.apk; then installed=1; break; fi
  echo "install attempt $i failed or hung; retrying"
  adb kill-server > /dev/null 2>&1 || true
  adb wait-for-device
  sleep 10
done
[ "$installed" = 1 ] || { echo "::error::couldn't install the APK on the emulator"; exit 1; }
adb logcat -c
adb logcat > "$OUT/logcat.txt" 2>&1 &
LOGCAT=$!
adb shell wm size | tee "$OUT/device.txt"
adb shell getprop ro.build.version.release >> "$OUT/device.txt"
timeout 3000 node scripts/android/e2e.mjs --out "$OUT"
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
