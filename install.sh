#!/bin/sh
# Install Docnux from a release archive or a source checkout.
#   sudo ./install.sh [PREFIX]               default /usr/local
#   sudo ./install.sh --uninstall [PREFIX]
set -eu
cd "$(dirname "$0")"
REMOVE=
[ "${1:-}" = --uninstall ] && { REMOVE=1; shift; }
PREFIX="${1:-/usr/local}"
POLICY_DIR=/usr/share/polkit-1/actions
case "$PREFIX" in /*) ;; *) echo "PREFIX must be an absolute path" >&2; exit 1 ;; esac
[ "$(id -u)" = 0 ] || { echo "Please run this with sudo." >&2; exit 1; }

# docnux, and cleanmylinux, its name before 0.2
forget() {
  rm -f "$PREFIX/bin/$1" "$PREFIX/libexec/$1/$1-helper" "$PREFIX/share/applications/$1.desktop" "$POLICY_DIR/org.$1.helper.policy" \
    "$PREFIX/share/icons/hicolor/256x256/apps/$1.png" "$PREFIX/share/icons/hicolor/512x512/apps/$1.png" "$PREFIX/share/icons/hicolor/scalable/apps/$1.svg" \
    "$PREFIX/share/icons/hicolor/symbolic/apps/$1-symbolic.svg"
  rmdir "$PREFIX/libexec/$1" 2>/dev/null || true
}
refresh() {
  if command -v gtk-update-icon-cache >/dev/null; then gtk-update-icon-cache -qtf "$PREFIX/share/icons/hicolor" 2>/dev/null || true; fi
  if command -v update-desktop-database >/dev/null; then update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null || true; fi
}

if [ -n "$REMOVE" ]; then
  forget docnux; refresh
  echo "Docnux was removed from $PREFIX. Your settings and quarantined files are still in ~/.config/docnux and ~/.local/share/docnux."
  exit 0
fi

# a release archive has the programs next to this script, a checkout builds them
BIN=.
if [ ! -f docnux ]; then
  BIN=target/release
  [ -x $BIN/docnux ] && [ -x $BIN/docnux-helper ] || { echo "Run 'cargo build --release' first, as your normal user." >&2; exit 1; }
fi
install -Dm755 $BIN/docnux "$PREFIX/bin/docnux"
install -Dm755 $BIN/docnux-helper "$PREFIX/libexec/docnux/docnux-helper"
install -Dm644 packaging/docnux.desktop "$PREFIX/share/applications/docnux.desktop"
install -Dm644 crates/app/assets/icon-256.png "$PREFIX/share/icons/hicolor/256x256/apps/docnux.png"
install -Dm644 crates/app/assets/icon-512.png "$PREFIX/share/icons/hicolor/512x512/apps/docnux.png"
install -Dm644 crates/app/assets/icon.svg "$PREFIX/share/icons/hicolor/scalable/apps/docnux.svg"
rm -f "$PREFIX/share/icons/hicolor/symbolic/apps/docnux-symbolic.svg"   # 1.0.1 had the tray icon here, now it is in the program
POLICY="$(mktemp)"
trap 'rm -f "$POLICY"' EXIT
sed "s|@HELPER@|$PREFIX/libexec/docnux/docnux-helper|" packaging/org.docnux.helper.policy.in > "$POLICY"
install -Dm644 "$POLICY" "$POLICY_DIR/org.docnux.helper.policy"
forget cleanmylinux
refresh
echo "Installed to $PREFIX. Run: docnux"
