#!/bin/sh
# Pasang CleanMyLinux. Pemakaian: ./install.sh [PREFIX]   (default /usr/local; butuh root)
set -eu
PREFIX="${1:-/usr/local}"
cd "$(dirname "$0")"
[ -x target/release/cleanmylinux ] || cargo build --release
install -Dm755 target/release/cleanmylinux "$PREFIX/bin/cleanmylinux"
install -Dm755 target/release/cleanmylinux-helper "$PREFIX/libexec/cleanmylinux/cleanmylinux-helper"
install -Dm644 packaging/cleanmylinux.desktop "$PREFIX/share/applications/cleanmylinux.desktop"
install -Dm644 crates/app/assets/icon.png "$PREFIX/share/icons/hicolor/256x256/apps/cleanmylinux.png"
install -Dm644 crates/app/assets/icon-512.png "$PREFIX/share/icons/hicolor/512x512/apps/cleanmylinux.png"
install -Dm644 crates/app/assets/icon.svg "$PREFIX/share/icons/hicolor/scalable/apps/cleanmylinux.svg"
sed "s|@HELPER@|$PREFIX/libexec/cleanmylinux/cleanmylinux-helper|" packaging/org.cleanmylinux.helper.policy.in \
  > /tmp/org.cleanmylinux.helper.policy
install -Dm644 /tmp/org.cleanmylinux.helper.policy /usr/share/polkit-1/actions/org.cleanmylinux.helper.policy
echo "Terpasang di $PREFIX. Jalankan: cleanmylinux"
