# TEMPORARY: pictures of every page on a real Mac, printed into the log
set -u
T="$RUNNER_TEMP"
cat > "$T/click.swift" <<'S'
import Cocoa
let a = CommandLine.arguments.dropFirst().compactMap { Double($0) }
let p = CGPoint(x: a[0], y: a[1])
for t in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] { CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap); usleep(80000) }
S
cat > "$T/type.swift" <<'S'
import Cocoa
for c in CommandLine.arguments[1].utf16 { for down in [true, false] { let e = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down); var u = c; e?.keyboardSetUnicodeString(stringLength: 1, unicodeString: &u); e?.post(tap: .cghidEventTap); usleep(40000) } }
S
swiftc -o "$T/type" "$T/type.swift"
swiftc -o "$T/win" packaging/docmac/window.swift; swiftc -o "$T/click" "$T/click.swift"
system_profiler SPDisplaysDataType | grep -i "resolution\|metal\|chipset"
out() { echo "PNG-BEGIN $1"; base64 -i "$2" -b 4000; echo PNG-END; }
time packaging/docmac/demo.sh
sleep 6; "$T/win"; pkill -x docmac; sleep 1
D="$HOME/DocMac demo"
~/.local/bin/docmac --version
HOME="$D" "/Applications/DocMac.app/Contents/MacOS/docmac" --scan
shot() { # NAME PAGE WAIT env...
  n=$1 p=$2 w=$3; shift 3
  e=""; for x in "$@"; do e="$e --env $x"; done
  open -n -a /Applications/DocMac.app --env HOME="$D" --env DOCNUX_PAGE=$p $e
  sleep "$w"
  # CLICKS="x,y x,y": inside the window, below its title bar. "t:word" types it, "s:name" takes a picture on the way
  for c in ${CLICKS:-}; do
    case $c in
      w:*) sleep "${c#w:}"; continue;;
      t:*) "$T/type" "${c#t:}"; sleep 2; continue;;
      s:*) if id=$("$T/win"); then screencapture -x -o -l"${id%% *}" "$T/${c#s:}.png" && out "${c#s:}" "$T/${c#s:}.png"; fi; continue;;
    esac
    read -r _ x y _ < <("$T/win") || continue; "$T/click" $((x + ${c%,*})) $((y + 28 + ${c#*,})); sleep 3
  done
  if id=$("$T/win"); then id=${id%% *}; screencapture -x -o -l"$id" "$T/$n.png" && out "$n" "$T/$n.png"; else echo "no window for $n"; fi
  [ "$n" != smart ] || { screencapture -x "$T/full.png"; out full "$T/full.png"; }
  ps -o %cpu=,rss= -p "$(pgrep -x docmac)"
  pkill -x docmac; sleep 0.7
}
shot smart 0 60 DOCNUX_AUTOSCAN=1
shot junk 1 14 DOCNUX_AUTOSCAN=1
shot privacy 2 14 DOCNUX_AUTOSCAN=1
CLICKS="471,117" shot permissions 2 6
shot lens 4 8
CLICKS="1006,375" shot large 5 6
shot media 11 8 DOCNUX_MEDIA=1
CLICKS="1006,375 w:25" shot dupes 3 5
CLICKS="471,117 1006,370 w:15" shot photos 3 6
CLICKS="1006,380 w:80" shot updates 15 4
shot care 16 6
shot doctor 12 14 DOCNUX_DOCTOR=1
shot monitor 8 10
shot startup 7 4
CLICKS="545,166 w:30 s:gone 640,166 s:looking w:20" shot plugs 6 110
CLICKS="400,118 t:demo 764,117 s:apps 1006,420 s:question 792,577 w:5 s:after" shot held 6 110
shot quarantine 9 5
defaults write io.github.falaaaaaaafel.DocMac AppleLanguages -array id
shot indonesian 0 14 DOCNUX_AUTOSCAN=1
defaults delete io.github.falaaaaaaafel.DocMac AppleLanguages
open -n -a /Applications/DocMac.app --env HOME="$D" --env DOCNUX_MENU=1
open -a Safari; open -a Maps; sleep 11; screencapture -x "$T/menu.png"; out menu "$T/menu.png"
pkill -x docmac
packaging/docmac/demo.sh check
