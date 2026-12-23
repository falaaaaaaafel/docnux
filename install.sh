#!/bin/sh
# Install Docnux. Usage: ./install.sh [PREFIX]   (default /usr/local; needs root)
set -eu
PREFIX="${1:-/usr/local}"
cd "$(dirname "$0")"
[ -x target/release/docnux ] || cargo build --release
install -Dm755 target/release/docnux "$PREFIX/bin/docnux"
install -Dm755 target/release/docnux-helper "$PREFIX/libexec/docnux/docnux-helper"
install -Dm644 packaging/docnux.desktop "$PREFIX/share/applications/docnux.desktop"
install -Dm644 crates/app/assets/icon-256.png "$PREFIX/share/icons/hicolor/256x256/apps/docnux.png"
install -Dm644 crates/app/assets/icon-512.png "$PREFIX/share/icons/hicolor/512x512/apps/docnux.png"
install -Dm644 crates/app/assets/icon.svg "$PREFIX/share/icons/hicolor/scalable/apps/docnux.svg"
POLICY="$(mktemp)"
trap 'rm -f "$POLICY"' EXIT
sed "s|@HELPER@|$PREFIX/libexec/docnux/docnux-helper|" packaging/org.docnux.helper.policy.in > "$POLICY"
install -Dm644 "$POLICY" /usr/share/polkit-1/actions/org.docnux.helper.policy

# Docnux was called CleanMyLinux before 0.2. Remove the files its installer put under this prefix.
rm -f "$PREFIX/bin/cleanmylinux" "$PREFIX/libexec/cleanmylinux/cleanmylinux-helper" \
  "$PREFIX/share/applications/cleanmylinux.desktop" /usr/share/polkit-1/actions/org.cleanmylinux.helper.policy \
  "$PREFIX/share/icons/hicolor/256x256/apps/cleanmylinux.png" "$PREFIX/share/icons/hicolor/512x512/apps/cleanmylinux.png" \
  "$PREFIX/share/icons/hicolor/scalable/apps/cleanmylinux.svg"
rmdir "$PREFIX/libexec/cleanmylinux" 2>/dev/null || true
echo "Installed to $PREFIX. Run: docnux"
