# Packaging

Run from this directory's repo root unless noted. Only native packages (deb/rpm/Arch) ship the polkit helper, so only they can clean system areas; AppImage and Flatpak clean user areas only.

- Arch: `cd packaging/arch && makepkg -f`
- Debian/Ubuntu: `cp -r packaging/deb/debian . && dpkg-buildpackage -us -uc -b` (then `rm -r debian`)
- RPM: `rpmbuild -bb --build-in-place --define "_topdir $PWD/rpmbuild" packaging/rpm/cleanmylinux.spec`
- AppImage: `packaging/appimage/build.sh` (needs `appimagetool`)
- Flatpak: generate `packaging/flatpak/cargo-sources.json` with flatpak-cargo-generator.py, then `flatpak-builder --user --install build packaging/flatpak/org.cleanmylinux.CleanMyLinux.yml`
