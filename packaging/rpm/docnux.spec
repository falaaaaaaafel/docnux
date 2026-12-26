# Build from repo root: rpmbuild -bb --build-in-place --define "_topdir $PWD/rpmbuild" packaging/rpm/docnux.spec
Name:           docnux
Version:        1.2.0
Release:        1%{?dist}
Summary:        Smart Linux cleaner: junk, duplicates, privacy, monitor
License:        MIT
URL:            https://github.com/falaaaaaaafel/docnux
BuildRequires:  cargo
Requires:       polkit libxkbcommon libxkbcommon-x11 libXcursor libXi libglvnd-egl
Obsoletes:      cleanmylinux < 0.2.0
%global debug_package %{nil}

%description
Cleans junk, finds duplicates, protects privacy and monitors the system.
System-area cleanup runs through a polkit-authorised helper.

%build
cargo build --release --locked

%install
install -Dm755 target/release/docnux %{buildroot}%{_bindir}/docnux
install -Dm755 target/release/docnux-helper %{buildroot}%{_libexecdir}/docnux/docnux-helper
install -Dm644 packaging/docnux.desktop %{buildroot}%{_datadir}/applications/docnux.desktop
install -Dm644 crates/app/assets/icon-256.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/docnux.png
install -Dm644 crates/app/assets/icon-512.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/docnux.png
install -Dm644 crates/app/assets/icon.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/docnux.svg
install -d %{buildroot}%{_datadir}/polkit-1/actions
sed 's|@HELPER@|%{_libexecdir}/docnux/docnux-helper|' packaging/org.docnux.helper.policy.in \
  > %{buildroot}%{_datadir}/polkit-1/actions/org.docnux.helper.policy

%files
%{_bindir}/docnux
%{_libexecdir}/docnux/
%{_datadir}/applications/docnux.desktop
%{_datadir}/icons/hicolor/*/apps/docnux.*
%{_datadir}/polkit-1/actions/org.docnux.helper.policy

%changelog
* Sun Dec 27 2026 Docnux Maintainers <maintainers@docnux.invalid> - 1.2.0-1
- Pick many items at once, and fixes for moving, restoring and uninstalling

* Thu Dec 24 2026 Docnux Maintainers <maintainers@docnux.invalid> - 1.1.0-1
- Redesigned interface without idle animation, tray icon that shows in every panel

* Thu Dec 24 2026 Docnux Maintainers <maintainers@docnux.invalid> - 1.0.1-1
- Monochrome tray icon, correct Quarantine wording

* Wed Dec 23 2026 Docnux Maintainers <maintainers@docnux.invalid> - 1.0.0-1
- First stable release: safer deletion, quarantine and uninstalling

* Wed Dec 23 2026 Docnux Maintainers <maintainers@docnux.invalid> - 0.3.1-1
- Simpler icon and matching mascot

* Wed Dec 23 2026 Docnux Maintainers <maintainers@docnux.invalid> - 0.3.0-1
- New icon, illustrated interface, bubble Space Lens and animation on every page

* Wed Dec 23 2026 Docnux Maintainers <maintainers@docnux.invalid> - 0.2.0-1
- Renamed from CleanMyLinux to Docnux; redesigned interface

* Tue Dec 22 2026 Docnux Maintainers <maintainers@docnux.invalid> - 0.1.0-1
- Initial release
