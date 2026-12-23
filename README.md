# CleanMyLinux

A smart Linux cleaner in the style of CleanMyMac, written in Rust. Slint UI (lightweight, GPU with software fallback, X11 + Wayland),
iOS × Material You look.

## Features
- **Smart Scan** – health score 0–100, spring-animated ring, safe items auto-selected.
- **System Junk** – user/app/Flatpak/Snap/Electron/GPU caches, thumbnails, rotated logs, journald, crash dumps,
  trash, `/tmp`, package caches (pacman/apt/dnf/zypper/apk/xbps), orphaned packages, old kernels (apt), Docker, unused Flatpak runtimes.
- **Developer** – Cargo/npm/pip/Go/Gradle/Maven/JetBrains/ccache caches and **stale build artifacts** (`node_modules`, `target`, `.venv`…)
  from projects untouched for a long time.
- **Privacy** – browser caches (Chrome/Chromium/Brave/Edge/Vivaldi/Opera/Firefox/LibreWolf), recent files, shell history.
- **Duplicates** – size → 64 KiB hash → full BLAKE3, hardlinks ignored, automatically suggests which copy to keep.
- **Space Lens** – interactive squarified (Bruls) treemap. **Large & old files** – top‑N with a min‑heap.
- **Uninstaller** (apps + leftover files), **Startup** (XDG autostart + systemd user), **Monitor** (CPU/RAM/disk/network/temperature/battery), **Quarantine** (undo).
- **Malware Removal** (ClamAV) and **Updater** (pacman/apt/dnf + Flatpak), plus an optional tray icon (StatusNotifier).
- UI language follows `$LANG` (English default, Indonesian bundled; add one with `crates/app/gen_pot.py` + a `.po` in `crates/app/lang/<lang>/LC_MESSAGES/`).
- CLI mode without a display: `cleanmylinux --scan`, `--clean [--dry-run]`.

## Math
| Part | Model |
|---|---|
| Item risk | `σ(−3.2 + 3.4(1−regen) + 2.6·sens + 3.0·in_use + 1.4·e^(−age/14d) + 0.5·ln(1+MB)/ln(1+10240))` → Safe <25%, Review <60%, Risky |
| Health score | `100·e^(−9w)·(1 − 0.35σ(14(p−0.85)))`, w = share of the disk that is safe to free, p = disk fullness |
| Free-space target | greedy fractional knapsack: sort by `bytes/(risk+0.05)` + redundant-pick pruning |
| Treemap | squarified, worst aspect ratio minimized |
| Monitor | EWMA α=0.4 for CPU; `/proc` tick deltas per process |
| Animation | critically damped spring (k=120), 60 fps ticker only while moving → idle ≈ 0% CPU |

## Safety (layered)
1. Every path is checked by `guard`: absolute, no `..`, not a protected directory, must be a direct child of a rule root (symlinks are canonicalized), `~/.ssh`/`~/.gnupg` are never touched.
2. Risky items go to **Quarantine** (rename, restorable; permanently deleted after N days). Regenerable caches are deleted directly.
3. System areas go through a separate **`cleanmylinux-helper`** via polkit/`pkexec`: fixed root allowlist, commands from a fixed table (no shell), validated package names.
4. A running app (e.g. Firefox) raises the risk of its cache → not auto-selected. **Dry-run** mode is available.

## Build & install
```sh
cargo build --release
sudo ./install.sh            # or ./install.sh /usr
cargo test -p cleanmylinux-core
```
Runtime dependencies: fontconfig, X11 or Wayland. Without a GPU: `SLINT_BACKEND=winit-software cleanmylinux`.

## More features

- **Linux Doctor**: diagnoses disk, inodes, /boot, memory, swap, temperature, systemd services, package locks, time sync, DNS, boot time. One-click fixes come only from a fixed list (reset-failed, restart unit, remove pacman/apt lock when no such process runs, `dpkg --configure -a`, NTP, TRIM, SMART). The exact command is shown before it runs, through the allowlisted no-shell helper.
- **Media & Downloads**: old screenshots, installers/archives (.AppImage .deb .iso .zip), old downloads. Moved to Quarantine.
- **History**: disk usage chart, least-squares linear regression for a "full in N days" forecast, cleanup log.
- **Scheduled scan**: systemd *user* timer (`cleanmylinux --scheduled`), notifies when safe junk exceeds the threshold.
- **Sound effects**: synthesized in code (no audio files), played via pw-play/paplay/aplay/play when available. Can be turned off in Settings.
