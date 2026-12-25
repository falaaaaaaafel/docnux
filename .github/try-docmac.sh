#!/bin/bash
# Try an installed DocMac on a Mac that is thrown away afterwards. It makes an administrator account, so do not run it on yours.
set -euo pipefail
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "This runs only on GitHub" >&2; exit 1; }
docmac=~/.local/bin/docmac
"$docmac" --version && "$docmac" --scan

echo "== It is signed with a certificate"
codesign --verify --strict --verbose=2 /Applications/DocMac.app
codesign --display --requirements - /Applications/DocMac.app 2>/dev/null | grep certificate

echo "== It opens and stays open"
open /Applications/DocMac.app
sleep 15
pgrep -x docmac
# running is not enough: its window has to be on the screen
swift packaging/docmac/window.swift
screencapture -x "$RUNNER_TEMP/screen.png"
sips -Z 1400 "$RUNNER_TEMP/screen.png" >/dev/null
echo "PNG-BEGIN screen"; base64 -i "$RUNNER_TEMP/screen.png" -b 200; echo "PNG-END"
if [ -n "$(find ~/Library/Logs/DiagnosticReports -iname "docmac*" 2>/dev/null)" ]; then echo "it crashed"; exit 1; fi
pkill -x docmac

echo "== It cleans a demo folder, and leaves alone what must stay"
packaging/docmac/demo.sh
sleep 5; pkill -x docmac
HOME="$HOME/DocMac demo" "$docmac" --clean --risk 1
packaging/docmac/demo.sh check
test ! -e "$HOME/DocMac demo/.npm/_cacache/content.bin"
packaging/docmac/demo.sh remove

echo "== The administrator part runs only from an unchanged DocMac"
says() { tee /dev/stderr | grep "$1" >/dev/null; }
json='{"op":"service","label":"org.example.none","on":true}'
"$docmac" --admin-command "$json" > "$RUNNER_TEMP/admin.sh"
sudo -n sh "$RUNNER_TEMP/admin.sh" | says 'not a service that DocMac may switch'
# the same without rights, and with a program that is not the one that asked
"$docmac" --admin "$json" | says 'not an administrator'
sed -E 's/cdhash H"[0-9a-f]{40}"/cdhash H"0123456789012345678901234567890123456789"/' "$RUNNER_TEMP/admin.sh" > "$RUNNER_TEMP/other.sh"
if sudo -n sh "$RUNNER_TEMP/other.sh"; then exit 1; fi
test -z "$(sudo -n find /private/var/root -maxdepth 1 -name 'docmac.*')"

echo "== The way macOS does it, with a password"
pw="$(uuidgen)"
sudo -n sysadminctl -addUser docmactrial -fullName "DocMac Trial" -password "$pw" -admin 2>&1 | tail -1
osascript -e 'on run argv' -e 'with timeout of 60 seconds' \
  -e 'return do shell script (item 1 of argv) user name (item 3 of argv) password (item 2 of argv) with administrator privileges without altering line endings' \
  -e 'end timeout' -e 'end run' -- "$(cat "$RUNNER_TEMP/admin.sh")" "$pw" docmactrial | says 'not a service that DocMac may switch'
sudo -n sysadminctl -deleteUser docmactrial 2>&1 | tail -1
