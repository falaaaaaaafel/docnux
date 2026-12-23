# Build from repo root: rpmbuild -bb --build-in-place --define "_topdir $PWD/rpmbuild" packaging/rpm/cleanmylinux.spec
Name:           cleanmylinux
Version:        0.1.0
Release:        1%{?dist}
Summary:        Smart Linux cleaner: junk, duplicates, privacy, monitor
License:        MIT
URL:            https://github.com/falaaaaaaafel/cleanmylinux
BuildRequires:  cargo
Requires:       polkit
%global debug_package %{nil}

%description
Cleans junk, finds duplicates, protects privacy and monitors the system.
System-area cleanup runs through a polkit-authorised helper.

%build
cargo build --release --locked

%install
install -Dm755 target/release/cleanmylinux %{buildroot}%{_bindir}/cleanmylinux
install -Dm755 target/release/cleanmylinux-helper %{buildroot}%{_libexecdir}/cleanmylinux/cleanmylinux-helper
install -Dm644 packaging/cleanmylinux.desktop %{buildroot}%{_datadir}/applications/cleanmylinux.desktop
install -Dm644 crates/app/assets/icon-256.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/cleanmylinux.png
install -Dm644 crates/app/assets/icon-512.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/cleanmylinux.png
install -Dm644 crates/app/assets/icon.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/cleanmylinux.svg
install -d %{buildroot}%{_datadir}/polkit-1/actions
sed 's|@HELPER@|%{_libexecdir}/cleanmylinux/cleanmylinux-helper|' packaging/org.cleanmylinux.helper.policy.in \
  > %{buildroot}%{_datadir}/polkit-1/actions/org.cleanmylinux.helper.policy

%files
%{_bindir}/cleanmylinux
%{_libexecdir}/cleanmylinux/
%{_datadir}/applications/cleanmylinux.desktop
%{_datadir}/icons/hicolor/*/apps/cleanmylinux.*
%{_datadir}/polkit-1/actions/org.cleanmylinux.helper.policy

%changelog
* Tue Dec 22 2026 CleanMyLinux Maintainers <maintainers@cleanmylinux.invalid> - 0.1.0-1
- Initial release
