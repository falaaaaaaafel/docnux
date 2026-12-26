<div align="center">

<img src="docs/banner.webp" alt="Docnux. See what is filling your Linux disk, and clean it without breaking anything.">

[![CI](https://github.com/falaaaaaaafel/docnux/actions/workflows/ci.yml/badge.svg)](https://github.com/falaaaaaaafel/docnux/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/falaaaaaaafel/docnux?color=ef8354)](https://github.com/falaaaaaaafel/docnux/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/falaaaaaaafel/docnux/total?color=ef8354)](https://github.com/falaaaaaaafel/docnux/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-ef8354)](LICENSE)
[![Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20Slint-ef8354)](https://slint.dev)

**[Install](#install)** · **[Tour](#tour)** · **[Safety](#how-it-stays-safe)** · **[Command line](#command-line)** · **[FAQ](#questions)** · **[Contribute](#contributing)**

</div>

Docnux is a desktop cleaner for Linux. One scan shows what is taking up space, rates every item by how likely you are to miss it, and preselects only what is safe. Your own files go to a quarantine first, so you can put them back.

It is free, open source, and has no account, no ads and no telemetry.

**On a Mac?** **[DocMac](docs/docmac/README.md)**, the Docnux for macOS 15 and newer, is on its way. It has no download yet.

<img src="docs/motion.webp" alt="A scan running in Smart Care. When it ends, the receipt comes out with everything that is safe to clean.">

## Install

**Any distribution** (64-bit PC, from about 2022 on). Downloads 11 MB and installs to `/usr/local`:

```sh
curl -fLO https://github.com/falaaaaaaafel/docnux/releases/download/v1.2.0/docnux-1.2.0-x86_64-linux.tar.gz && tar xf docnux-1.2.0-x86_64-linux.tar.gz && sudo ./docnux-1.2.0-x86_64-linux/install.sh
```

<details>
<summary><b>Debian and Ubuntu package</b></summary>

```sh
curl -fLO https://github.com/falaaaaaaafel/docnux/releases/download/v1.2.0/docnux_1.2.0_amd64.deb && sudo apt install ./docnux_1.2.0_amd64.deb
```
</details>

<details>
<summary><b>Build from source</b></summary>

You need a [Rust toolchain](https://rustup.rs), a C compiler, `pkg-config` and the fontconfig headers (`libfontconfig1-dev` on Debian and Ubuntu, `fontconfig-devel` on Fedora, `fontconfig` on Arch).

```sh
git clone https://github.com/falaaaaaaafel/docnux && cd docnux && cargo build --release && sudo ./install.sh
```
</details>

<details>
<summary><b>Arch, RPM, AppImage and Flatpak recipes</b></summary>

They are in [`packaging/`](packaging/README.md) for you to build. AppImage and Flatpak builds can clean your own folders only, because they cannot install the system helper.
</details>

<details>
<summary><b>Check the download, or remove Docnux</b></summary>

Every release has a `SHA256SUMS` file. Download it next to the archive and run `sha256sum -c --ignore-missing SHA256SUMS`.

To remove Docnux, run `sudo ./install.sh --uninstall` from the unpacked archive. For the `.deb`, run `sudo apt remove docnux`. Settings and quarantined files stay until you delete `~/.config/docnux` and `~/.local/share/docnux`.
</details>

### What works where

| | Arch, CachyOS, Manjaro | Debian, Ubuntu, Mint | Fedora | openSUSE | Alpine, Void | Other |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Clean your own folders | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Package cache | ✅ | ✅ | ✅ | ✅ | ✅ | – |
| Packages nothing needs | ✅ | ✅ | – | – | – | – |
| Old kernels | – | ✅ | – | – | – | – |
| Uninstall apps | ✅ | ✅ | ✅ | ✅ | – | Flatpak |
| List updates | ✅ | ✅ | ✅ | Flatpak | Flatpak | Flatpak |

Before each release, the files are installed and started automatically on Ubuntu 22.04, Debian 12, Fedora and Arch. The other columns describe what the code supports and are not tested automatically. On Arch, listing updates needs `pacman-contrib`.

## Your first clean

1. Open Docnux and press **Start scan**. The scan only reads.
2. Look at the selection. Click a category to see why it got its rating, and which files are in it.
3. Not sure yet? Turn on **Settings → Dry run** to see the result without deleting anything.
4. Press **Clean**. You are asked for your password only if system folders are included.
5. Miss something? Open **Quarantine** and press **Restore**.

## Tour

The pictures use a made-up home folder.

### Clean

<table>
<tr>
<td width="50%"><img src="docs/screens/smart.webp" alt="Smart Care: every finding in one list, and a receipt with the total"><br><b>Smart Care</b><br>One scan, one list, one button. The receipt adds up what you pick. Below it: disk use, a health score and waiting updates.</td>
<td width="50%"><img src="docs/screens/junk.webp" alt="System Junk: each category with its rating and size"><br><b>System Junk</b><br>Caches, logs, crash dumps, trash, old packages and forgotten build folders. <b>Pick by size</b> selects just enough to free what you need.</td>
</tr>
<tr>
<td><img src="docs/screens/details.webp" alt="Details of a category: risk, reasons and its largest items"><br><b>Why this rating?</b><br>Every category explains its rating and lists its largest items.</td>
<td><img src="docs/screens/privacy.webp" alt="Privacy: browser caches, recent files and shell history"><br><b>Privacy</b><br>Browser caches, recent files and shell history. History is never preselected.</td>
</tr>
<tr>
<td><img src="docs/screens/malware.webp" alt="Malware: a harmless test file reported as a threat"><br><b>Malware</b><br>Scans your home folder with ClamAV, if installed. It reports and never deletes. The picture shows a harmless test file.</td>
<td><img src="docs/screens/quarantine.webp" alt="Quarantine: past batches, each with a Restore button"><br><b>Quarantine</b><br>Everything you moved here can be restored to where it was, for 7 days unless you change it.</td>
</tr>
</table>

### Find

<table>
<tr>
<td width="50%"><img src="docs/screens/lens.webp" alt="Space Lens: folders as bubbles, with a list of exact sizes and one folder ticked"><br><b>Space Lens</b><br>Folders as bubbles, sized by the space they take. Click one to look inside, or tick what you do not need.</td>
<td width="50%"><img src="docs/screens/large.webp" alt="Large and Old Files, largest first, two selected"><br><b>Large & Old Files</b><br>Everything over 100 MB in your home folder, largest first, with its age.</td>
</tr>
<tr>
<td><img src="docs/screens/dupes.webp" alt="Duplicates: groups of identical files, one marked Keep"><br><b>Duplicates</b><br>Compared by full content, not by name. One copy is always kept.</td>
<td><img src="docs/screens/media.webp" alt="Media and Downloads: old installers, archives and screenshots"><br><b>Media & Downloads</b><br>Old screenshots, installers, archives and downloads you forgot about.</td>
</tr>
</table>

### Care

<table>
<tr>
<td width="50%"><img src="docs/screens/doctor.webp" alt="Linux Doctor: a score, one problem and two suggestions"><br><b>Linux Doctor</b><br>Checks disks, memory, temperature, services, package locks, clock and DNS. Shows the exact command before any fix runs.</td>
<td width="50%"><img src="docs/screens/monitor.webp" alt="Monitor: CPU, memory, disk, network and top processes"><br><b>Monitor</b><br>Processor, memory, network and temperature every second, with the busiest programs.</td>
</tr>
<tr>
<td><img src="docs/screens/uninstaller.webp" alt="Uninstaller: installed packages by size, three of them ticked"><br><b>Uninstaller</b><br>Removes packages and Flatpak apps, one or many at once, with the folders they leave behind.</td>
<td><img src="docs/screens/startup.webp" alt="Startup: programs with on and off switches"><br><b>Startup</b><br>Switch off programs and user services that start when you sign in.</td>
</tr>
<tr>
<td><img src="docs/screens/updates.webp" alt="Updates: packages with their old and new versions"><br><b>Updates</b><br>Lists what your package manager and Flatpak have waiting.</td>
<td><img src="docs/screens/history.webp" alt="History: disk use over 30 days and past cleanups"><br><b>History</b><br>Disk use over 7, 30 or 90 days, its trend, and every past cleanup.</td>
</tr>
</table>

### Make it yours

<img src="docs/accents.webp" alt="System Junk in Orange, Blue, Violet, Rose, Mint and Graphite">

<table>
<tr>
<td width="50%"><img src="docs/smart-light.webp" alt="Smart Care in the light theme"><br><b>Dark or light, six accents</b><br>Text contrast is measured for every combination.</td>
<td width="50%"><img src="docs/screens/indonesian.webp" alt="Smart Care in Indonesian"><br><b>English and Indonesian</b><br>Follows your system language. Names of cleanup categories are in English for now.</td>
</tr>
<tr>
<td><img src="docs/settings-light.webp" alt="Settings in the light theme"><br><b>It holds still</b><br>Only a running scan or cleanup is animated. An idle window uses no processor time. The last bits of motion, and the sounds, can be turned off.</td>
<td><img src="docs/screens/settings.webp" alt="Settings: appearance and cleaning options"><br><b>Your limits</b><br>Set how long Quarantine keeps files, what is preselected, and what counts as large or old.</td>
</tr>
</table>

<img src="docs/tray.webp" width="96" align="left" alt="The tray icon on a dark and a light panel">

**In the system tray** Docnux has a round, one-colour icon with a thin edge, so you can see it on dark and light panels. It works with any panel that shows StatusNotifier icons, such as Waybar, Quickshell and KDE Plasma. GNOME needs the AppIndicator extension.

<br clear="left">

## How it decides

Every item gets a rating from 0 to 100%. It asks: can this be recreated, is it personal, is it in use, how fresh is it, how big is it?

<img src="docs/risk.webp" alt="Ratings of common items, from thumbnails at 6% to shell history at 98%. Below 25% is Safe, below 60% Review, the rest Risky.">

| Rating | Preselected | Your files when cleaned |
|---|---|---|
| 🟢 **Safe**, below 25% | Yes, unless its program is running | Deleted, because they rebuild themselves |
| 🟡 **Review**, 25 to 60% | No | Moved to Quarantine |
| 🔴 **Risky**, 60% and up | No | Moved to Quarantine |

The complete list of what is cleaned, with folders and ages, is in **[What Docnux cleans](docs/what-it-cleans.md)**. The formulas are in **[How Docnux works](docs/how-it-works.md)**.

## How it stays safe

<p align="center"><img src="docs/diagrams/safety.webp" alt="How a file is cleaned: protected or mounted paths are refused; your files are deleted when Safe and otherwise kept in Quarantine for 7 days, from where they can be restored; system files need your password and go through a small helper" width="720"></p>

- **Checked twice.** Every path must be inside a known cleanup folder and not be protected. The app checks, and for system folders the helper checks again.
- **Never touched:** `~/.ssh`, `~/.gnupg`, password stores and keyrings.
- **Not run as root.** The app runs as you. Only a small helper gets administrator rights, through your desktop's password prompt. It accepts a fixed list of actions and never uses a shell.
- **No surprise removals.** It refuses to uninstall a package if others would go with it. The running kernel and the newest one stay.
- **Mounted folders are left alone**, so a network share or phone is never emptied.
- **Restoring never overwrites** a newer file.

> [!IMPORTANT]
> Quarantine covers files in your home folder. System items such as old logs, package caches, unused packages and Docker images are deleted directly, because they can be downloaded or created again. Look at the list before you clean, and keep backups.

## Command line

```sh
docnux --scan               # list what can be cleaned, delete nothing
docnux --clean --dry-run    # show what a clean would remove
docnux --clean --user-only  # clean safe items, skip system folders
```

| Option | Meaning |
|---|---|
| `--only id1,id2` | Clean only these categories. The ids are in [What Docnux cleans](docs/what-it-cleans.md). |
| `--risk 0.5` | Include items rated up to 50% |
| `--scheduled` | What the background timer runs |
| `--version`, `--help` | |

<details>
<summary><b>Example output, shortened</b></summary>

```text
CATEGORY                                 SIZE    RISK  TIER
Stale build artifacts                  310 MB     10%  safe
Google Chrome cache                    210 MB      9%  safe
Trash                                  180 MB     35%  review
Other user caches                      160 MB     31%  review
npm/yarn/pnpm cache                    130 MB      8%  safe
Firefox cache                          120 MB      9%  safe
Cargo cache                           95.0 MB      9%  safe
Shell & REPL history                  4.00 KB     91%  risky
```
</details>

### Scan on a schedule

**Settings → Schedule** adds a daily or weekly scan as a systemd user timer. It runs at low priority and notifies you when there is enough to clean. It deletes nothing. If you do want it to clean by itself, set `"auto_clean": true` in `~/.config/docnux/config.json`: it then removes Safe items in your own folders, and nothing else.

## Questions

<details>
<summary><b>The window does not open, or stays blank</b></summary>

Docnux draws with your graphics card. Start it with `SLINT_BACKEND=winit-software docnux` to draw with the processor instead. If that helps, please [open an issue](https://github.com/falaaaaaaafel/docnux/issues/new/choose) and name your graphics card.
</details>

<details>
<summary><b>Cleaning system folders says "authorization failed"</b></summary>

Your desktop needs a running polkit agent to show the password prompt. GNOME, KDE Plasma, Xfce and Cinnamon start one by themselves. On a window manager such as Hyprland, Sway or i3, start one yourself, for example `polkit-gnome` or `hyprpolkitagent`.
</details>

<details>
<summary><b>Free space did not change after moving files to Quarantine</b></summary>

Quarantined files still take up space so that you can restore them. Space is freed when they expire, or when you empty Quarantine.
</details>

<details>
<summary><b>Will my apps be slower after cleaning caches?</b></summary>

For a short time. An app rebuilds its cache the next time it runs, and package managers may download files again. There is no benefit in cleaning caches every day.
</details>

<details>
<summary><b>Does it send anything over the network?</b></summary>

No usage data, ever. It looks up one domain name to test DNS in Linux Doctor. Listing updates runs your package manager and Flatpak, which contact their own servers.
</details>

<details>
<summary><b>Where are my settings and quarantined files?</b></summary>

| Path | Contents |
|---|---|
| `~/.config/docnux/config.json` | Settings |
| `~/.local/share/docnux/history.json` | Disk use and past cleanups |
| `~/.local/share/docnux/quarantine/` | Quarantined files, readable only by you |
| `~/.config/systemd/user/docnux.timer` | The schedule, if you turned it on |
</details>

<details>
<summary><b>Coming from CleanMyLinux?</b></summary>

Docnux is the new name. On first start it moves your settings, history and quarantine to the new folders and replaces the old scheduled scan. `install.sh` removes the old program files from the same prefix.
</details>

## Under the hood

<p align="center"><img src="docs/diagrams/architecture.webp" alt="The app and the core run as you; a helper runs as administrator only when needed and checks everything again before touching system folders, packages or services" width="720"></p>

Three Rust crates, with the interface in [Slint](https://slint.dev). See **[How Docnux works](docs/how-it-works.md)** for the details.

## Contributing

Bug reports, ideas, translations and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build Docnux and try it on fake data.

[Report a bug](https://github.com/falaaaaaaafel/docnux/issues/new?template=bug.yml) · [Suggest something](https://github.com/falaaaaaaafel/docnux/issues/new?template=idea.yml) · [Report a security problem](SECURITY.md) · [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE). Icons are from [Lucide](https://lucide.dev) (ISC). The fonts are subsets of [Instrument Sans](https://github.com/Instrument/instrument-sans) and [IBM Plex Mono](https://github.com/IBM/plex), renamed under their [licence](crates/app/assets/fonts/OFL.txt).
