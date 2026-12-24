#!/bin/sh
# Build DocMac.app and its DMG into dist/. Runs on a Mac, and needs Rust and dmgbuild (pip install dmgbuild).
# The app runs on Apple silicon and on Intel. DOCMAC_SIGN is the certificate to sign with; without it the signature is ad hoc.
set -eu
cd "$(dirname "$0")/../.."
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' crates/docmac/Cargo.toml | head -1)"
SIGN="${DOCMAC_SIGN:--}"
APP=dist/DocMac.app
export MACOSX_DEPLOYMENT_TARGET=15.0
grep -q "^## DocMac $VERSION\$" CHANGELOG.md || { echo "CHANGELOG.md has no entry for DocMac $VERSION" >&2; exit 1; }
grep -q "^VERSION=$VERSION\$" packaging/docmac/install.sh || { echo "install.sh does not install $VERSION" >&2; exit 1; }

rm -rf dist; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
for cpu in aarch64 x86_64; do cargo build --release --locked -p docmac --target "$cpu-apple-darwin"; done
lipo -create -output "$APP/Contents/MacOS/docmac" target/aarch64-apple-darwin/release/docmac target/x86_64-apple-darwin/release/docmac
sed "s/@VERSION@/$VERSION/" packaging/docmac/Info.plist > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" packaging/docmac/id.lproj/InfoPlist.strings
cp packaging/docmac/DocMac.icns LICENSE "$APP/Contents/Resources/"
cp -R packaging/docmac/id.lproj "$APP/Contents/Resources/"
xattr -cr "$APP"

# The certificate is the same in every version, so macOS recognises an update and keeps Full Disk Access.
codesign --force --options runtime --timestamp=none --sign "$SIGN" "$APP"
codesign --verify --strict --verbose=2 "$APP"
codesign --display --requirements - "$APP"

DMG="DocMac-$VERSION.dmg"
dmgbuild -s packaging/docmac/dmg.py DocMac "dist/$DMG"
cd dist
shasum -a 256 "$DMG" > SHA256SUMS
cat SHA256SUMS
