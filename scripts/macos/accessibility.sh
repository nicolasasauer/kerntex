#!/usr/bin/env bash
# Makes sure UI scripting (System Events → Accessibility) works for the
# shell running the macOS menu test, on a GitHub-hosted runner.
#
#   scripts/macos/accessibility.sh
#
# 1. Checks whether it works already (the runner image may grant it).
# 2. If not, adds Accessibility entries for the shells, osascript and the
#    runner's processes to the user's TCC database, then to the system's
#    (only possible where System Integrity Protection is off, as on the
#    hosted runners), and checks again after each.
# Prints which way worked; exits with 1 if none did.
set -uo pipefail

probe() {
  # Reading another app's menu bar needs Accessibility; Finder is always running.
  osascript -e 'tell application "System Events" to get name of menu bar item 2 of menu bar 1 of process "Finder"' > /dev/null 2>&1
}

echo "macOS $(sw_vers -productVersion), $(csrutil status 2> /dev/null || echo 'csrutil: unknown')"
if probe; then
  echo "UI scripting works as is (the runner image grants Accessibility)."
  exit 0
fi
echo "UI scripting is blocked; adding Accessibility entries to TCC."

# The process that asks is the one TCC holds responsible: the shell, or the
# runner that started it. Grant all of them.
clients=(/bin/bash /bin/zsh /bin/sh /usr/bin/osascript /usr/bin/env)
while read -r exe; do [ -n "$exe" ] && clients+=("$exe"); done < <(ps -axo comm= | grep -E 'Runner\.(Listener|Worker)|provisioner' | sort -u)
command -v bash > /dev/null && clients+=("$(command -v bash)")
now=$(date +%s)
sql=""
for c in "${clients[@]}"; do
  for s in kTCCServiceAccessibility kTCCServicePostEvent; do
    sql+="INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags, last_modified) VALUES ('$s', '$c', 1, 2, 4, 1, 'UNUSED', 0, $now);"
  done
done

user_db="$HOME/Library/Application Support/com.apple.TCC/TCC.db"
if [ -f "$user_db" ] && sqlite3 "$user_db" "$sql" 2> /dev/null; then
  sleep 2
  if probe; then
    echo "UI scripting works after adding entries to the user TCC database."
    exit 0
  fi
  echo "The user TCC database took the entries, but UI scripting is still blocked."
else
  echo "Couldn't write the user TCC database."
fi

system_db="/Library/Application Support/com.apple.TCC/TCC.db"
if sudo sqlite3 "$system_db" "$sql" 2> /dev/null; then
  sleep 2
  if probe; then
    echo "UI scripting works after adding entries to the system TCC database."
    exit 0
  fi
  echo "The system TCC database took the entries, but UI scripting is still blocked."
else
  echo "Couldn't write the system TCC database (System Integrity Protection?)."
fi

echo "::error title=macOS menu::UI scripting (Accessibility) is not available on this runner"
echo "Accessibility entries in the system database:"
sudo sqlite3 "$system_db" "SELECT client, auth_value FROM access WHERE service = 'kTCCServiceAccessibility'" 2> /dev/null
exit 1
