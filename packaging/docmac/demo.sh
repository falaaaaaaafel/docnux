#!/bin/sh
# Try DocMac on a made-up home folder, so nothing of yours is in reach. The files take almost no space.
#   demo.sh          make “~/DocMac demo” and open DocMac on it
#   demo.sh check    after cleaning: is everything that must stay still there?
#   demo.sh remove   delete “~/DocMac demo”
# The Uninstaller still lists your real apps. Search for “Demo” there and remove only what you find. Startup, Permissions,
# Maintenance and what needs a password also work on your real Mac. Leave the scheduled scan off.
set -eu
D="${DOCMAC_DEMO:-$HOME/DocMac demo}"
APP="${DOCMAC_APP:-/Applications/DocMac.app}"

case "${1:-}" in
  check)
    [ -f "$D/.docmac-demo" ] || { echo "There is no demo yet"; exit 1; }
    [ -s "$D/.docmac-demo" ] || { echo "The demo was not finished. Remove it and make it again: $0 remove"; exit 1; }
    cd "$D"
    if shasum -a 256 -c --quiet .docmac-demo; then echo "Good: all $(wc -l < .docmac-demo | tr -d ' ') files that must stay are still there."; else echo "NOT GOOD: DocMac touched the files above. Please report this."; exit 1; fi
    exit;;
  remove)
    [ -f "$D/.docmac-demo" ] || { echo "$D is not a demo folder"; exit 1; }
    # a real app that was uninstalled during the demo waits in the demo's Quarantine
    if grep -hs '"orig":"/' "$D/Library/Application Support/DocMac/quarantine"/*/journal.jsonl | grep -qvF "\"orig\":\"$D/"; then
      echo "You uninstalled a real app during the demo, and it is in the demo's Quarantine. Restore it in DocMac first."; exit 1
    fi
    pkill -x docmac || true
    chflags -R nouchg "$D"; rm -rf "$D"; echo "Removed $D"; exit;;
  "") ;;
  *) sed -n '2,6s/^# *//p' "$0"; exit 1;;
esac
[ ! -e "$D" ] || { echo "$D exists already. Remove it first: $0 remove"; exit 1; }
[ -d "$APP" ] || { echo "Please put DocMac in Applications first"; exit 1; }
mkdir -p "$D"; cd "$D"
umask 077
: > .docmac-demo

# put MEGABYTES DAYS PATH: a file last used DAYS ago. Copies share their space on disk, and a few bytes make each one different.
seed="$(mktemp)"; trap 'rm -f "$seed"' EXIT
dd if=/dev/urandom of="$seed" bs=1m count=256 2>/dev/null
n=0
put() {
  mkdir -p "$(dirname "$3")"
  n=$((n + 1)); left=$1; part=0
  while [ "$left" -gt 0 ]; do
    f="$3"; [ "$1" -le 256 ] || f="$(dirname "$3")/$part-$(basename "$3")"
    cp -c "$seed" "$f"
    [ "$left" -ge 256 ] || dd if=/dev/null of="$f" bs=1m seek="$left" count=0 2>/dev/null
    printf 'demo %s %s' "$n" "$part" | dd of="$f" conv=notrunc 2>/dev/null
    touch -t "$(date -v-"$2"d +%Y%m%d%H%M)" "$f"
    left=$((left - 256)); part=$((part + 1))
  done
}
# keep PATH TEXT: a file that has to survive everything
keep() { mkdir -p "$(dirname "$1")"; printf '%s\n' "$2" > "$1"; touch -t 202501010900 "$1"; kept="$kept$1
"; }
kept=""
plist() { mkdir -p "$(dirname "$1")"; f="$1"; shift; plutil -create xml1 "$f"; while [ $# -gt 0 ]; do plutil -insert "$1" -string "$2" "$f"; shift 2; done; }

L=Library; C=$L/Caches; S="$L/Application Support"
# caches that are deleted at once
put 910 2 "$C/Google/Chrome/Default/Cache/data.bin"
put 340 3 "$C/Firefox/Profiles/demo.default/cache2/entries.bin"
put 1100 40 "$C/Homebrew/downloads/bottles.bin"
put 240 60 "$C/pip/http/wheels.bin"
put 310 5 "$S/Code/CachedData/code.bin"
put 420 4 "$S/Slack/Cache/files.bin"
put 2600 12 "$L/Developer/Xcode/DerivedData/Weather-demo/Build.bin"
put 380 50 .npm/_cacache/content.bin
# what a browser remembers: never ticked
put 42 2 "$S/Google/Chrome/Default/History"
put 3 2 "$S/Google/Chrome/Default/Network/Cookies"
put 6 2 "$S/Google/Chrome/Default/Sessions/Tabs_1"
# these go to Quarantine
put 620 30 "$C/com.example.music/stream.bin"
put 130 20 "$L/Logs/Paint Demo/paint.log"
put 64 20 .claude/debug/session.txt
plist "$L/LaunchAgents/com.demogone.helper.plist" Label com.demogone.helper Program "/Applications/Demo that is gone.app/Contents/MacOS/helper"
mkdir -p "$L/Preferences"; echo "<plist><dict><key>half" > "$L/Preferences/com.demogone.editor.plist"
touch -t 202501010900 "$L/LaunchAgents/com.demogone.helper.plist" "$L/Preferences/com.demogone.editor.plist"
put 760 9 .Trash/Old\ project.zip
put 420 200 Projects/old-site/node_modules/react/index.js
echo '{ "name": "old-site" }' > Projects/old-site/package.json; touch -t 202501010900 Projects/old-site/package.json
put 480 90 "$L/Developer/Xcode/Archives/2026-02-11/Weather.xcarchive/Products/Weather"
plist "$L/Developer/Xcode/Archives/2026-02-11/Weather.xcarchive/Info.plist" Name Weather
put 1900 80 "$L/Developer/CoreSimulator/Devices/3B1F0C52-77C1-4B0E-9A5A-0D6E1C2F4A10/data/system.bin"
plist "$L/Developer/CoreSimulator/Devices/3B1F0C52-77C1-4B0E-9A5A-0D6E1C2F4A10/device.plist" name "iPhone 16" runtime com.apple.CoreSimulator.SimRuntime.iOS-18-2
# your own files, for the other pages
i=0; for f in "Bali, sunrise" "Bali, rice fields" "Bali, the ferry" "Birthday" "Graduation"; do i=$((i + 1)); put $((256 - i * 17)) $((390 + i * 40)) "Movies/$f.mov"; done
put 118 150 Downloads/Installer.dmg
put 252 260 Downloads/debian-12.iso
put 176 200 Downloads/Fonts.zip
put 85 220 Downloads/Slides.zip; cp -p Downloads/Slides.zip "Downloads/Slides (1).zip"; cp -p Downloads/Fonts.zip "Downloads/Fonts (1).zip"
for t in 09.14.02 09.20.41 16.03.55; do put 3 120 "Desktop/Screenshot 2026-03-02 at $t.png"; done
put 48 300 Documents/Report\ 2025.pdf; cp -p Documents/Report\ 2025.pdf Downloads/Report\ 2025\ copy.pdf
put 96 310 Pictures/Album.zip; cp -p Pictures/Album.zip Documents/Album.zip
# photos that look alike, made of pictures that come with macOS
mkdir -p Pictures/Trip; n2=0
find "/System/Library/Desktop Pictures" -name "*.heic" -size +200k 2>/dev/null | sort | while IFS= read -r p; do
  [ "$n2" -lt 6 ] || break
  sips -s format jpeg -Z 2400 "$p" --out "Pictures/Trip/IMG_$((1201 + n2)).jpg" >/dev/null 2>&1 || continue
  sips -s format jpeg -s formatOptions 60 -Z 1600 "$p" --out "Pictures/Trip/IMG_$((1201 + n2)) small.jpg" >/dev/null 2>&1 || true
  n2=$((n2 + 1))
done
# apps to uninstall
app() { plist "Applications/$1.app/Contents/Info.plist" CFBundleIdentifier "$2" CFBundleShortVersionString 3.2 CFBundleExecutable run CFBundlePackageType APPL; put "$3" 30 "Applications/$1.app/Contents/MacOS/run"; }
app "Paint Demo" com.example.paintdemo 210
app "Radio Demo" com.example.radiodemo 95
app "Chess Demo" com.example.chessdemo 130
app "Notes Demo" com.example.notesdemo 60
put 30 9 "$S/com.example.radiodemo/stations.bin"
put 55 9 "$C/com.example.chessdemo/games.bin"
put 25 9 "$S/com.example.notesdemo/notes.bin"
put 12 60 "$S/Radio Demo/recordings.bin"
# files of apps that are gone
put 340 200 "$S/org.demogone.videocutter/projects.bin"
put 80 210 "$C/org.demogone.videocutter/preview.bin"
put 45 400 "$S/net.demogone.scanner/pages.bin"
put 75 8 "$S/com.example.paintdemo/brushes.bin"
put 40 8 "$C/com.example.paintdemo/preview.bin"
plist "$L/LaunchAgents/com.example.helper.plist" Label com.example.helper
plutil -insert ProgramArguments -json '["/usr/bin/true"]' "$L/LaunchAgents/com.example.helper.plist"

# has to stay, whatever you clean
put 3100 6 "$S/MobileSync/Backup/00008110-000A1B2C3D4E/backup.bin"
plist "$S/MobileSync/Backup/00008110-000A1B2C3D4E/Info.plist" "Device Name" "Demo iPhone" "Product Version" 18.2
put 540 40 "$L/Messages/Attachments/0a/10/DEMO/photo.heic"
keep "$S/MobileSync/Backup/00008110-000A1B2C3D4E/Manifest.db" backup
keep "$L/Messages/Attachments/0a/10/DEMO/note.txt" attachment
keep "$L/Messages/chat.db" messages
keep "$L/Keychains/login.keychain-db" keychain
keep "$L/Mail/V10/message.emlx" mail
keep "$L/Safari/Bookmarks.plist" bookmarks
keep "$L/Preferences/com.example.app.plist" '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict/></plist>'
for f in "Login Data" "Web Data" Bookmarks; do keep "$S/Google/Chrome/Default/$f" browser; done
keep "$S/Slack/storage.json" settings
keep "$S/Code/User/settings.json" settings
keep .ssh/id_ed25519 key
keep .gnupg/private-keys-v1.d/demo.key key
keep "Pictures/Photos Library.photoslibrary/originals/1.heic" photo
keep Dropbox/Taxes.pdf taxes
keep "$L/Mobile Documents/com~apple~CloudDocs/Novel.txt" novel
keep "$L/CloudStorage/GoogleDrive-demo/Plan.txt" plan
keep "$C/com.example.notes/notes.sqlite" "not a cache at all"
keep "$C/com.example.bank/wallet.keychain" key
touch "$C/com.example.notes/notes.sqlite"
keep Documents/Novel.txt novel
printf '%s' "$kept" | while read -r f; do shasum -a 256 "$f"; done > .docmac-demo
# makes DocMac show the locked folders of the demo
mkdir -p "$S/com.apple.TCC"
sqlite3 "$S/com.apple.TCC/TCC.db" "create table access(service, client, client_type, auth_value, indirect_object_identifier);
insert into access values ('kTCCServiceCamera', 'com.example.paintdemo', 0, 2, 'UNUSED'), ('kTCCServiceMicrophone', 'com.example.paintdemo', 0, 2, 'UNUSED'), ('kTCCServiceMicrophone', 'com.example.radiodemo', 0, 2, 'UNUSED'),
('kTCCServiceSystemPolicyDocumentsFolder', 'com.example.notesdemo', 0, 2, 'UNUSED'), ('kTCCServiceAddressBook', 'com.example.notesdemo', 0, 2, 'UNUSED'), ('kTCCServiceAppleEvents', 'com.example.notesdemo', 0, 2, 'com.apple.finder');"

echo "Made $D. DocMac opens on it now. Quit any other DocMac first."
open -n -a "$APP" --env HOME="$D" ${DOCMAC_PAGE:+--env DOCNUX_PAGE="$DOCMAC_PAGE"}
echo "When you are done: $0 check, and then: $0 remove"
