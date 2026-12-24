#!/bin/sh
# Install DocMac without a browser: curl -fsSL <address of this file> | sh
# macOS does not check files that curl downloads, so this script checks them: the checksum, the signature and the name of the app.
# It never asks for a password. Without the right to write in /Applications, the app goes to ~/Applications.
VERSION=1.0.0

main() {
  set -eu
  fail() { echo "DocMac was not installed: $*" >&2; exit 1; }
  [ "$(uname -s)" = Darwin ] || fail "this is not a Mac. On Linux, use Docnux."
  [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 15 ] || fail "it needs macOS 15 or newer."
  [ "$(id -u)" != 0 ] || fail "please run this without sudo."
  if pgrep -xq docmac; then fail "DocMac is open. Quit it first."; fi

  url="${DOCMAC_URL:-https://github.com/falaaaaaaafel/docnux/releases/download/docmac-v$VERSION}"
  dmg="DocMac-$VERSION.dmg"
  tmp="$(mktemp -d)"
  trap 'hdiutil detach -quiet "$tmp/disk" 2>/dev/null || true; rm -rf "$tmp"' EXIT
  echo "Downloading DocMac $VERSION"
  curl -fL --progress-bar -o "$tmp/$dmg" "$url/$dmg" || fail "the download failed."
  curl -fsSL -o "$tmp/SHA256SUMS" "$url/SHA256SUMS" || fail "the download of the checksum failed."
  (cd "$tmp" && grep " $dmg\$" SHA256SUMS | shasum -a 256 -c --status -) || fail "the file is damaged, its checksum is wrong."

  mkdir "$tmp/disk"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$tmp/disk" "$tmp/$dmg" || fail "the disk image does not open."
  app="$tmp/disk/DocMac.app"
  is_docmac() { [ "$(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist" 2>/dev/null)" = io.github.falaaaaaaafel.DocMac ]; }
  is_docmac "$app" || fail "this is not DocMac."
  codesign --verify --deep --strict "$app" || fail "its signature is broken."

  dir=/Applications
  [ -w "$dir" ] || { dir="$HOME/Applications"; mkdir -p "$dir"; }
  to="$dir/DocMac.app"
  if [ -e "$to" ] && ! is_docmac "$to"; then fail "$to is another app."; fi
  # copy next to the old version first, so a failed copy leaves the old one in place
  rm -rf "$dir/.DocMac-new.app"
  ditto "$app" "$dir/.DocMac-new.app" || fail "the copy to $dir failed."
  rm -rf "$to"
  mv "$dir/.DocMac-new.app" "$to"

  bin="$HOME/.local/bin/docmac"
  if [ -L "$bin" ] || [ ! -e "$bin" ]; then mkdir -p "$HOME/.local/bin"; ln -sf "$to/Contents/MacOS/docmac" "$bin"; fi
  echo "DocMac $VERSION is in $dir. Open it from there, or with: open -a DocMac"
  echo "For the terminal: ~/.local/bin/docmac --scan"
}
main
