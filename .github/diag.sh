# TEMPORARY
T="$RUNNER_TEMP"
cat > "$T/win.swift" <<'S'
import Cocoa
let l = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as! [[String: Any]]
for w in l where ((w[kCGWindowOwnerName as String] as? String) ?? "").lowercased() == "docmac" {
    let b = w[kCGWindowBounds as String] as! [String: Any]
    print("window", w[kCGWindowNumber as String]!, "layer", w[kCGWindowLayer as String]!, "onscreen", w[kCGWindowIsOnscreen as String] ?? "no", "alpha", w[kCGWindowAlpha as String]!, b["X"]!, b["Y"]!, b["Width"]!, b["Height"]!)
}
S
swiftc -o "$T/win" "$T/win.swift"
try() {
  n=$1; shift
  echo "===== $n: $*"
  env "$@" /Applications/DocMac.app/Contents/MacOS/docmac > "$T/$n.txt" 2>&1 & p=$!
  sleep 9; "$T/win"; ps -o %cpu=,rss=,stat= -p $p
  sample $p 2 -file "$T/$n.sample" >/dev/null 2>&1
  sed -n '/Call graph/,/Total number/p' "$T/$n.sample" | head -${LINES_MAX:-70} | cut -c1-190
  kill $p; wait $p 2>/dev/null; echo "--- output"; head -40 "$T/$n.txt"
}
try default X=1
LINES_MAX=25 try software SLINT_BACKEND=winit-software
LINES_MAX=25 try femtovg SLINT_BACKEND=winit-femtovg
