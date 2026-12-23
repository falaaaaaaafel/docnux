#!/bin/sh
# Build Docnux-x86_64.AppImage. Needs cargo and appimagetool on PATH (network only for appimagetool download, not done here).
# NOTE: the polkit helper cannot work inside an AppImage (read-only squashfs, no
# system policy install), so system-area cleanup needs a native package.
set -eu
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/target/appimage"; APPDIR="$OUT/Docnux.AppDir"
cd "$ROOT"
cargo build --release --locked
rm -rf "$APPDIR"; mkdir -p "$APPDIR/usr/bin"
install -m755 target/release/docnux "$APPDIR/usr/bin/docnux"
install -m644 packaging/docnux.desktop "$APPDIR/docnux.desktop"
install -m644 crates/app/assets/icon-256.png "$APPDIR/docnux.png"
ln -s usr/bin/docnux "$APPDIR/AppRun"
ARCH="$(uname -m)" appimagetool "$APPDIR" "$OUT/Docnux-$(uname -m).AppImage"
