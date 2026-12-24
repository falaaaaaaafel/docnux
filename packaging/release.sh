#!/bin/sh
# Build the release files into dist/: a .tar.gz for any distribution, a .deb, and checksums.
# Needs cargo, dpkg-dev and debhelper. Built on an old distribution, the programs also run on newer ones.
set -eu
cd "$(dirname "$0")/.."
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH="$(uname -m)"
DIST="$PWD/dist"; NAME="docnux-$VERSION-$ARCH-linux"
[ ! -e debian ] || { echo "debian/ exists, please move it away first" >&2; exit 1; }
grep -q "^## $VERSION\$" CHANGELOG.md || { echo "CHANGELOG.md has no entry for $VERSION" >&2; exit 1; }
for f in packaging/arch/PKGBUILD packaging/rpm/docnux.spec packaging/deb/debian/changelog packaging/flatpak/*.metainfo.xml; do
  grep -q "$VERSION" "$f" || { echo "$f does not mention $VERSION" >&2; exit 1; }
done

rm -rf "$DIST"; mkdir -p "$DIST/$NAME/packaging" "$DIST/$NAME/crates/app/assets"
cargo build --release --locked
cp target/release/docnux target/release/docnux-helper install.sh LICENSE README.md CHANGELOG.md "$DIST/$NAME/"
cp packaging/docnux.desktop packaging/org.docnux.helper.policy.in "$DIST/$NAME/packaging/"
cp crates/app/assets/tray.svg crates/app/assets/icon.svg crates/app/assets/icon-256.png crates/app/assets/icon-512.png "$DIST/$NAME/crates/app/assets/"
tar -C "$DIST" --owner=0 --group=0 --numeric-owner -czf "$DIST/$NAME.tar.gz" "$NAME"
rm -r "${DIST:?}/$NAME"

cp -r packaging/deb/debian .
trap 'rm -rf "$DIST/../debian"' EXIT
DOCNUX_PREBUILT=1 dpkg-buildpackage -us -uc -b -d
mv ../docnux_"$VERSION"_*.deb "$DIST/"
rm -f ../docnux_"$VERSION"_*.buildinfo ../docnux_"$VERSION"_*.changes ../docnux-dbgsym_"$VERSION"_*

cd "$DIST"
sha256sum -- *.tar.gz *.deb > SHA256SUMS
cat SHA256SUMS
