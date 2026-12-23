#!/bin/sh
# Build CleanMyLinux-x86_64.AppImage. Needs cargo and appimagetool on PATH (network only for appimagetool download, not done here).
# NOTE: the polkit helper cannot work inside an AppImage (read-only squashfs, no
# system policy install), so system-area cleanup needs a native package.
set -eu
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/target/appimage"; APPDIR="$OUT/CleanMyLinux.AppDir"
cd "$ROOT"
cargo build --release --locked
rm -rf "$APPDIR"; mkdir -p "$APPDIR/usr/bin"
install -m755 target/release/cleanmylinux "$APPDIR/usr/bin/cleanmylinux"
install -m644 packaging/cleanmylinux.desktop "$APPDIR/cleanmylinux.desktop"
install -m644 crates/app/assets/icon-256.png "$APPDIR/cleanmylinux.png"
ln -s usr/bin/cleanmylinux "$APPDIR/AppRun"
ARCH="$(uname -m)" appimagetool "$APPDIR" "$OUT/CleanMyLinux-$(uname -m).AppImage"
