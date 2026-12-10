#!/usr/bin/env bash
# macOS menu bar end-to-end test (the "macOS menu" workflow, CONTRIBUTING.md).
#
#   scripts/macos/menu-e2e.sh <KernTeX.app> [output dir]
#
# Starts the app on a fresh account (it opens the example project), then
#   1. reads the menu bar through the Accessibility API and checks its
#      structure against the command registry (check-menu.mjs);
#   2. uses it: Copy / Paste / ⌘S in the editor, File → Save from the menu,
#      Settings… and About from the app menu, ⌘, and finally ⌘Q.
# Each step prints PASS / FAIL; screenshots and the app's log go to the
# output dir. Exits with 1 if any step failed.
#
# Needs Accessibility access for the shell running it (see the workflow).
set -uo pipefail

APP=${1:?usage: menu-e2e.sh <KernTeX.app> [output dir]}
OUT=${2:-menu-e2e}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
PROJECT="$HOME/Documents/Welcome to KernTeX"
MAIN="$PROJECT/main.tex"

failed=0
results=()
pass() { echo "PASS  $1"; results+=("PASS  $1"); }
fail() { echo "::error title=macOS menu e2e::$1${2:+ – $2}"; results+=("FAIL  $1"); failed=1; }
ax() { osascript -l JavaScript "$HERE/ax.js" "$@"; }
shot() { screencapture -x "$OUT/$1.png" 2> /dev/null || echo "(no screenshot: $1)"; }
# System Events keystrokes go to the frontmost app.
front() { osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $pid) to true" > /dev/null; }
# One or more System Events commands, sent together (no gap between them).
keys() {
  front
  local script="tell application \"System Events\""
  for c in "$@"; do script+=$'\n'"$c"; done
  osascript -e "$script"$'\nend tell' > /dev/null
}
now_ms() { perl -MTime::HiRes=time -e 'printf "%d", time * 1000'; }
# Polls the file for a string for up to $3 seconds; prints how long it took.
wait_for_text() {
  local start end
  start=$(now_ms)
  end=$(($(date +%s) + $3))
  while [ "$(date +%s)" -le "$end" ]; do
    if grep -qF -- "$2" "$1" 2> /dev/null; then
      echo $(($(now_ms) - start))
      return 0
    fi
    sleep 0.1
  done
  return 1
}
# True if the focused element or one of its ancestors has this description (a dialog's aria-label).
focus_in() { ax focused "$pid" | node -e 'const c=JSON.parse(require("fs").readFileSync(0,"utf8"));process.exit(c.some(e=>e.description===process.argv[1])?0:1)' "$1"; }
focus_chain() { ax focused "$pid" | node -e 'const c=JSON.parse(require("fs").readFileSync(0,"utf8"));console.log(c.map(e=>[e.role,e.subrole,e.description].filter(Boolean).join(":")).join(" < "))'; }

finish() {
  [ -n "${pid:-}" ] && kill "$pid" 2> /dev/null
  echo
  echo "== Summary =="
  printf '%s\n' "${results[@]}"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    { echo "### macOS menu end-to-end"; echo; echo '```'; printf '%s\n' "${results[@]}"; echo '```'; } >> "$GITHUB_STEP_SUMMARY"
  fi
  exit "$failed"
}
trap finish EXIT

# --- Start ----------------------------------------------------------------------

exe=$(/usr/libexec/PlistBuddy -c 'Print CFBundleExecutable' "$APP/Contents/Info.plist")
echo "Starting $APP/Contents/MacOS/$exe"
"$APP/Contents/MacOS/$exe" > "$OUT/app.log" 2>&1 &
pid=$!

# The frontend replaces Tauri's default menu bar once it has loaded; the
# Build menu only exists in ours.
menu_ready=
for _ in $(seq 1 90); do
  if ! kill -0 "$pid" 2> /dev/null; then
    fail "the app is running" "it exited, see app.log"
    cat "$OUT/app.log"
    exit
  fi
  if ax dump "$pid" > "$OUT/menu.json" 2> "$OUT/ax-error.txt" && grep -q '"title":"Build"' "$OUT/menu.json"; then
    menu_ready=1
    break
  fi
  sleep 1
done
shot 01-started
if [ -z "$menu_ready" ]; then
  fail "the app's menu bar appears" "$(cat "$OUT/ax-error.txt")"
  exit
fi
# Enabled states follow the open project; give it a moment, then read again.
for _ in $(seq 1 30); do [ -f "$MAIN" ] && break; sleep 1; done
sleep 3
ax dump "$pid" > "$OUT/menu.json"

# --- Level 1: structure ---------------------------------------------------------

echo
echo "== Level 1: menu structure =="
if node "$HERE/check-menu.mjs" "$OUT/menu.json"; then pass "menu structure matches the registry"; else fail "menu structure matches the registry" "see the list above"; fi

# --- Level 2: using it ----------------------------------------------------------

echo
echo "== Level 2: using the menu =="
if [ ! -f "$MAIN" ]; then
  fail "the example project opened" "no $MAIN"
  exit
fi
pass "the example project opened"

# The window is wider than the runner's screen and starts partly off it: move it to the top left.
front
echo "window: $(ax place "$pid" 0 30)"
sleep 0.5
# Click into the editor (CodeMirror's text area), found in the page's accessibility tree.
if editor=$(ax find "$pid" AXTextArea 2> "$OUT/ax-error.txt"); then
  echo "editor: $editor"
  read -r cx cy < <(node -e 'const e=JSON.parse(process.argv[1]);console.log(Math.max(1,Math.round(e.x+Math.min(e.w/2,200))),Math.max(1,Math.round(e.y+Math.min(e.h/2,60))))' "$editor")
  osascript -e "tell application \"System Events\" to tell (first process whose unix id is $pid) to click at {$cx, $cy}" > /dev/null
  sleep 0.5
else
  echo "no editor in the accessibility tree: $(cat "$OUT/ax-error.txt")"
fi
echo "focus: $(focus_chain)"
if ax focused "$pid" | grep -q '"role":"AXTextArea"'; then pass "the editor has the focus"; else fail "the editor has the focus" "$(focus_chain)"; fi
shot 02-editor

# ⌘A ⌘C: the web view only copies through the native Edit → Copy item.
echo "(clipboard before)" | pbcopy
keys 'keystroke "a" using command down'
keys 'keystroke "c" using command down'
sleep 0.5
# Exactly the file: with the focus elsewhere, ⌘A would select the whole page.
if [ "$(pbpaste)" = "$(cat "$MAIN")" ]; then pass "⌘A ⌘C copies the editor's text (Edit → Copy)"; else fail "⌘A ⌘C copies the editor's text (Edit → Copy)" "clipboard: $(pbpaste | head -c 120 | tr '\n' ' ')"; fi

# ⌘V at the end of the document, then ⌘S right away. Autosave would only
# write after 1.5 s, so a file on disk within a second is ⌘S.
marker="% pasted-by-ci-$RANDOM"
printf '%s' "$marker" | pbcopy
# ⌘↓ (end of document), Return, ⌘V, ⌘S.
keys 'key code 125 using command down' 'key code 36' 'keystroke "v" using command down' 'keystroke "s" using command down'
if ms=$(wait_for_text "$MAIN" "$marker" 1); then
  pass "⌘V pastes and ⌘S saves (on disk after $ms ms)"
elif wait_for_text "$MAIN" "$marker" 5 > /dev/null; then
  fail "⌘V pastes and ⌘S saves" "the text reached the disk only after more than a second (autosave, not ⌘S?)"
else
  fail "⌘V pastes and ⌘S saves" "the pasted text never reached $MAIN"
fi
shot 03-pasted

# File → Save (and compile), clicked in the menu: a menu event the frontend runs.
typed="% typed-by-ci-$RANDOM"
keys "keystroke \"  $typed\""
if ax click "$pid" File "Save (and compile)" > /dev/null && ms=$(wait_for_text "$MAIN" "$typed" 1); then
  pass "File → Save (and compile) saves (on disk after $ms ms)"
else
  fail "File → Save (and compile) saves" "$(grep -cF -- "$typed" "$MAIN") match(es) in main.tex"
fi

# App menu → Settings… opens the settings dialog (it takes the focus).
ax click "$pid" @app "Settings…" > /dev/null
sleep 1
shot 04-settings-from-menu
if focus_in Settings; then pass "KernTeX → Settings… opens Settings"; else fail "KernTeX → Settings… opens Settings" "focus: $(focus_chain)"; fi
keys 'key code 53' # Escape
sleep 0.5
if focus_in Settings; then fail "Escape closes Settings"; fi

# ⌘, opens it too (the page's shortcut, or the menu's key equivalent).
keys 'keystroke "," using command down'
sleep 1
shot 05-settings-from-key
if focus_in Settings; then pass "⌘, opens Settings"; else fail "⌘, opens Settings" "focus: $(focus_chain)"; fi
keys 'key code 53'
sleep 0.5

# App menu → About KernTeX.
ax click "$pid" @app "About KernTeX" > /dev/null
sleep 1
shot 06-about
if focus_in "About KernTeX"; then pass "KernTeX → About KernTeX opens About"; else fail "KernTeX → About KernTeX opens About" "focus: $(focus_chain)"; fi
keys 'key code 53'
sleep 0.5

# ⌘Q is the native Quit: the app exits.
keys 'keystroke "q" using command down'
for _ in $(seq 1 20); do kill -0 "$pid" 2> /dev/null || break; sleep 0.5; done
if kill -0 "$pid" 2> /dev/null; then
  shot 07-after-quit
  fail "⌘Q quits the app"
else
  pass "⌘Q quits the app"
  pid=
fi
