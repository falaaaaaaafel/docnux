# Packaging

To publish a release, set the version in `Cargo.toml`, the files below and `CHANGELOG.md`, then push a tag such as `v1.0.0`. GitHub Actions runs `packaging/release.sh` and publishes the archive, the `.deb` and their checksums.

Run from this directory's repo root unless noted. Only native packages (deb/rpm/Arch) ship the polkit helper, so only they can clean system areas; AppImage and Flatpak clean user areas only.

- Arch: `cd packaging/arch && makepkg -f`
- Debian/Ubuntu: `cp -r packaging/deb/debian . && dpkg-buildpackage -us -uc -b` (then `rm -r debian`)
- RPM: `rpmbuild -bb --build-in-place --define "_topdir $PWD/rpmbuild" packaging/rpm/docnux.spec`
- AppImage: `packaging/appimage/build.sh` (needs `appimagetool`)
- Flatpak: generate `packaging/flatpak/cargo-sources.json` with flatpak-cargo-generator.py, then `flatpak-builder --user --install build packaging/flatpak/io.github.falaaaaaaafel.Docnux.yml`

## DocMac

DocMac has its own version in `crates/docmac/Cargo.toml` and its own tags. To publish it, set the version there, in `packaging/docmac/install.sh` and in the [download links](../docs/docmac/README.md#install), add a `## DocMac <version>` part to `CHANGELOG.md`, go through [TESTING.md](docmac/TESTING.md), then push a tag such as `docmac-v1.0.0`. The release does not become the “latest” one of this repository, which stays that of Docnux.

| File in `packaging/docmac` | |
|---|---|
| `build.sh` | Builds `DocMac.app` and the DMG into `dist/`, on a Mac. Needs `pip install dmgbuild`. |
| `make-certificate.sh` | Run once by the owner: makes the free certificate and stores it in the GitHub secrets `DOCMAC_CERTIFICATE` and `DOCMAC_CERTIFICATE_PASSWORD`. Without them, a build to try is signed with a certificate that is thrown away, and a release is refused. |
| `keychain.sh` | Hands the certificate to `codesign` on GitHub |
| `install.sh` | What the `curl` command runs |
| `demo.sh` | Tries DocMac on a made-up home folder |
| `art.py` | Draws the icon and the picture in the DMG |
