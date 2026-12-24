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
shot smart 0 9 DOCNUX_AUTOSCAN=1
shot junk 1 7 DOCNUX_AUTOSCAN=1
shot privacy 2 7 DOCNUX_AUTOSCAN=1
shot lens 4 5
CLICKS="1006,380" shot large 5 4
CLICKS="1006,380" shot dupes 3 4
CLICKS="400,118 t:demo 764,166 s:appsall 1006,420 s:appsask 664,505 791,337 s:appsparts" shot apps 6 100
CLICKS="545,166 s:gone" shot gone1 6 100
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
defaults delete -g AppleInterfaceStyle
# what a Mac with a graphics card uses: here it is imitated, so it takes long
open -n -a /Applications/DocMac.app --env HOME="$D" --env SLINT_BACKEND=winit-femtovg
for i in $(seq 1 40); do sleep 6; "$T/win" && break; done; echo "with OpenGL after $((i * 6)) s"
sleep 20; if id=$("$T/win"); then screencapture -x -o -l"${id%% *}" "$T/gl.png" && out gl "$T/gl.png"; fi
pkill -x docmac
