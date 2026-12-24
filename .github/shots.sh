# TEMPORARY: pictures of every page on a real Mac, printed into the log
set -u
T="$RUNNER_TEMP"
cat > "$T/win.swift" <<'S'
import Cocoa
let a = CommandLine.arguments
let l = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
for w in l where (w[kCGWindowOwnerName as String] as? String) == "DocMac" || (w[kCGWindowOwnerName as String] as? String) == "docmac" {
    let b = w[kCGWindowBounds as String] as! [String: Any]
    print(w[kCGWindowNumber as String]!, w[kCGWindowLayer as String]!, b["X"]!, b["Y"]!, b["Width"]!, b["Height"]!)
}
if a.count > 1 { for s in NSScreen.screens { print("screen", s.frame, s.backingScaleFactor) } }
S
cat > "$T/click.swift" <<'S'
import Cocoa
let a = CommandLine.arguments.dropFirst().compactMap { Double($0) }
let p = CGPoint(x: a[0], y: a[1])
for t in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] { CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap); usleep(80000) }
S
swiftc -o "$T/win" "$T/win.swift"; swiftc -o "$T/click" "$T/click.swift"
"$T/win" x; system_profiler SPDisplaysDataType | grep -i "resolution\|metal\|chipset"
out() { echo "PNG-BEGIN $1"; base64 -i "$2" -b 4000; echo PNG-END; }
time packaging/docmac/demo.sh
sleep 6; "$T/win" x; pkill -x docmac; sleep 1
D="$HOME/DocMac demo"
~/.local/bin/docmac --version
HOME="$D" "/Applications/DocMac.app/Contents/MacOS/docmac" --scan
shot() { # NAME PAGE WAIT env...
  n=$1 p=$2 w=$3; shift 3
  e=""; for x in "$@"; do e="$e --env $x"; done
  open -n -a /Applications/DocMac.app --env HOME="$D" --env DOCNUX_PAGE=$p $e
  sleep "$w"
  # CLICKS="x,y x,y": inside the window, below its title bar
  for c in ${CLICKS:-}; do
    set -- $("$T/win" | awk '$2 == 0 { print $3, $4; exit }'); "$T/click" $(($1 + ${c%,*})) $(($2 + 28 + ${c#*,})); sleep 3
  done
  id=$("$T/win" | awk '$2 == 0 { print $1; exit }')
  if [ -n "$id" ]; then screencapture -x -o -l"$id" "$T/$n.png" && out "$n" "$T/$n.png"; else echo "no window for $n"; fi
  [ "$n" != smart ] || { screencapture -x "$T/full.png"; out full "$T/full.png"; }
  ps -o %cpu=,rss= -p "$(pgrep -x docmac)"
  pkill -x docmac; sleep 0.7
}
shot smart 0 9 DOCNUX_AUTOSCAN=1
shot junk 1 7 DOCNUX_AUTOSCAN=1
shot privacy 2 7 DOCNUX_AUTOSCAN=1
shot lens 4 5
CLICKS="1006,380" shot large 5 4
CLICKS="1006,380" shot dupes 3 4
CLICKS="540,200" shot apps 6 9
CLICKS="750,516" shot grant 0 8 DOCNUX_AUTOSCAN=1
shot startup 7 3
shot monitor 8 8
shot quarantine 9 3
shot settings 10 3
shot media 11 5 DOCNUX_MEDIA=1
shot doctor 12 10 DOCNUX_DOCTOR=1
shot malware 14 3
defaults write io.github.falaaaaaaafel.DocMac AppleLanguages -array id
shot indonesian 0 9 DOCNUX_AUTOSCAN=1
defaults delete io.github.falaaaaaaafel.DocMac AppleLanguages
defaults write -g AppleInterfaceStyle Dark
shot updates 15 25
packaging/docmac/demo.sh check
