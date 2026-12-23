<div align="center">
<img src="crates/app/assets/icon.svg" width="88" alt="">

# Docnux

**See what is filling your Linux disk, and clean it without breaking anything.**

[![CI](https://github.com/falaaaaaaafel/docnux/actions/workflows/ci.yml/badge.svg)](https://github.com/falaaaaaaafel/docnux/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/falaaaaaaafel/docnux?color=45d6a0)](https://github.com/falaaaaaaafel/docnux/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-45d6a0)](LICENSE)

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/smart-light.webp">
  <img src="docs/smart-dark.webp" alt="Docnux Smart Care: 1.47 GB can be freed, split into Developer, Privacy, System and Apps">
</picture>
</div>

Docnux is a desktop cleaner written in Rust with a [Slint](https://slint.dev) interface. It rates everything it finds by risk, preselects only what is safe, and keeps the rest in a quarantine you can restore from. It has no account and no telemetry.

## What it does

| | |
|---|---|
| **Smart Care** | One scan, one number, one button. Safe items are already selected. |
| **System Junk** | App, Flatpak, Snap and GPU caches, logs, crash dumps, trash, package caches, orphaned packages, unused Docker images, and stale `node_modules`, `target` and `.venv` folders |
| **Privacy** | Browser caches, recent files, shell history |
| **Malware** | Scans your home folder with ClamAV |
| **Space Lens** | Your folders as bubbles, sized by the space they take. Click one to burst it open. |
| **Large & Old Files**, **Duplicates**, **Media & Downloads** | The files you forgot about. Duplicates are compared by full content. |
| **Linux Doctor** | Checks disk, memory, temperature, services, package locks, time and DNS. Shows the exact command before any fix runs. |
| **Monitor**, **Startup**, **Uninstaller**, **Updates** | Live usage, autostart programs, apps with their leftovers, pending updates |

<img src="docs/motion.webp" alt="A scan running in Smart Care, then a folder bubble opening in Space Lens">

<table>
<tr>
<td><img src="docs/junk-dark.webp" alt="System Junk: each category with its rating, risk and size"></td>
<td><img src="docs/lens-dark.webp" alt="Space Lens: the home folder as bubbles, with a list of exact sizes"></td>
</tr>
</table>

### Dark, light, six accents

<img src="docs/accents.webp" alt="System Junk in Mint, Blue, Violet, Rose, Orange and Graphite">

Change them under **Settings → Appearance**. You can also turn animations and sounds off there. Movement stops by itself when the window is in the background. The interface follows `$LANG` and comes in English and Indonesian.

## Install

**Any distribution** (64-bit PC, from about 2022 on):

```sh
curl -fLO https://github.com/falaaaaaaafel/docnux/releases/download/v1.0.0/docnux-1.0.0-x86_64-linux.tar.gz && tar xf docnux-1.0.0-x86_64-linux.tar.gz && sudo ./docnux-1.0.0-x86_64-linux/install.sh
```

**Debian and Ubuntu:** download the `.deb` from the [latest release](https://github.com/falaaaaaaafel/docnux/releases/latest) and run `sudo apt install ./docnux_*.deb`.

**From source**, with a [Rust toolchain](https://rustup.rs):

```sh
git clone https://github.com/falaaaaaaafel/docnux && cd docnux && cargo build --release && sudo ./install.sh
```

The installer uses `/usr/local`. To remove Docnux, run it again as `sudo ./install.sh --uninstall`. Recipes for Arch, RPM, AppImage and Flatpak are in [`packaging/`](packaging/README.md).

Docnux runs on X11 and Wayland. If it does not open on a machine without a working GPU driver, start it with `SLINT_BACKEND=winit-software docnux`.

<details>
<summary><b>Coming from CleanMyLinux?</b></summary>

Docnux is the new name. On first start it moves your settings, history and quarantine to the new folders and replaces the old scheduled scan. `install.sh` removes the old program files from the same prefix.
</details>

## Command line

```sh
docnux --scan               # list what can be cleaned, delete nothing
docnux --clean --dry-run    # show what a clean would remove
docnux --clean --user-only  # clean safe items, skip system folders
```

Run `docnux --help` for the rest.

## How it stays safe

1. **Every path is checked before it is touched.** It must be absolute, resolve inside a known cleanup root, and not be a protected folder. `~/.ssh` and `~/.gnupg` are never touched.
2. **Anything that might matter goes to Quarantine first**, where you can restore it. It is deleted for good after 7 days by default. Safe caches that rebuild themselves are deleted directly. Restoring never overwrites a newer file.
3. **The app runs as your user, not as root.** System folders go through a small helper, authorised by polkit, that accepts only a fixed list of folders and commands and never uses a shell. It refuses to uninstall a package when others would go with it.
4. **Mounted folders are left alone**, so a network share or phone is never emptied.
5. **Apps in use raise the risk.** The cache of a running browser is not preselected.
6. **Dry run** in Settings shows the outcome without deleting anything.

Deleting files always carries some risk. Look at the list before you clean, and keep backups.

<details>
<summary><b>How the numbers are calculated</b></summary>

| Part | Model |
|---|---|
| Item risk | `σ(−3.2 + 3.4(1−regen) + 2.6·sens + 3.0·in_use + 1.4·e^(−age/14d) + 0.5·ln(1+MB)/ln(1+10240))`. Safe is below 25%, Review below 60%, the rest is Risky. |
| Health score | `100·e^(−9w)·(1 − 0.35σ(14(p−0.85)))`, where `w` is the share of the disk that is safe to free and `p` is how full the disk is |
| Pick by size | Greedy knapsack by `bytes / (risk + 0.05)`, then redundant picks are dropped |
| Duplicates | Size, then a 64 KiB hash, then a full BLAKE3 hash. Hard links are ignored. |
| Space Lens | Circle packing, largest folder first |
| Disk forecast | Least-squares line through past disk use |
</details>

## Development

| Crate | Role |
|---|---|
| `crates/core` | Scanning, risk model, path guard, quarantine, doctor. No interface code. |
| `crates/helper` | The privileged helper |
| `crates/app` | The Slint interface, tray icon and command line |

```sh
cargo test --workspace
python3 crates/app/tests/contrast.py   # text contrast of every theme and accent
```

To translate Docnux, run `python3 gen_pot.py` in `crates/app`, then add `lang/<language>/LC_MESSAGES/docnux.po`. The script lists what a translation is missing. See [CONTRIBUTING.md](CONTRIBUTING.md) for the rest.

## License

[MIT](LICENSE). Icons are from [Lucide](https://lucide.dev) (ISC). The font is a subset of [Inter](https://rsms.me/inter/), renamed as its [licence](crates/app/assets/fonts/OFL.txt) requires.
