# How Docnux works

For the curious and for contributors. [Back to the README](../README.md)

## From scan to clean

```mermaid
sequenceDiagram
    actor You
    participant App
    participant Core
    participant Helper as Helper (administrator)
    You->>App: Start scan
    App->>Core: run every rule in parallel
    Core-->>App: items with size, age and rating
    You->>App: Clean
    App->>Core: selected items
    Core->>Core: check each path again
    Core->>Core: delete Safe, quarantine the rest
    opt system items selected
        Core->>Helper: one request, after your password
        Helper->>Helper: check each path itself
        Helper-->>Core: freed bytes and errors
    end
    Core-->>App: report
```

## The rating

<img src="risk.webp" alt="Ratings of common items, from thumbnails at 6% to shell history at 98%">

The rating estimates how likely you are to regret removing an item. The weights are chosen by hand, not learned from user data.

```math
\text{risk} = \sigma\left(-3.2 + 3.4\,(1 - \text{regen}) + 2.6\,\text{sens} + 3.0\,\text{in use} + 1.4\,e^{-\text{age}/14} + 0.5\,\frac{\ln(1 + \text{MB})}{\ln(10241)}\right)
```

| Term | Meaning |
|---|---|
| `regen` | How completely the item comes back by itself, 0 to 1. Thumbnails 0.97, shell history 0.05. |
| `sens` | How personal it is, 0 to 1 |
| `in use` | 1 while the program that owns it is running |
| `age` | Days since it changed or arrived, whichever is later |
| `MB` | Its size. This term stops growing at 10 GB. |

Below 25% is Safe, below 60% Review, the rest Risky.

## Other formulas

| Part | Method |
|---|---|
| Health score | `100·e^(−9w)·(1 − 0.35σ(14(p−0.85)))`, where `w` is the share of the disk that is safe to free and `p` is how full the disk is |
| Doctor score | `100·e^(−(0.28·problems + 0.07·suggestions))` |
| Pick by size | Takes items by `bytes / (risk + 0.05)` until your target is met, then drops the ones that turned out unnecessary |
| Duplicates | Same size, then the same hash of the first 64 KiB, then the same BLAKE3 hash of the whole file. Hard links are ignored. |
| Space Lens | Circle packing, largest folder first |
| Disk trend | Least-squares line through past disk use |

## Quarantine

Each cleanup gets its own folder in `~/.local/share/docnux/quarantine`, readable only by you.

```text
quarantine/1766520000/
├── journal.jsonl    written before each file moves, so an interrupted cleanup can be undone
├── manifest.json    where every file came from
├── 0                the files themselves
└── 1
```

Files on the same disk are moved. Files on another disk are copied with their permissions and dates, then removed. Restoring puts each file back and skips any place where a newer file exists now. An SQLite database and the files beside it that hold its newest changes only go and come back together. Batches older than your limit are deleted when Docnux starts.

## The helper

`docnux-helper` is the only part that runs as administrator. It reads one JSON request, does it, answers and exits. polkit asks for your password first.

| Request | What it runs |
|---|---|
| Delete | Removes paths strictly inside 14 fixed folders such as `/var/cache/apt/archives` and `/var/log` |
| Remove packages | `pacman`, `apt-get`, `dnf`, `zypper`, `apk` or `xbps-remove`. It asks first what else would go, and leaves a package that would take others along. Dependencies that are not needed any more stay until you pick them. |
| Trim the journal | `journalctl --vacuum-size` |
| Docker | `docker image prune -f` and `docker builder prune -f` |
| Flatpak, Snap | `flatpak uninstall --unused`, `snap remove --revision` for disabled revisions |
| Doctor fixes | `systemctl restart` or `reset-failed`, `dpkg --configure -a`, `timedatectl set-ntp true`, `fstrim -av`, `smartctl -H`, removing a stale pacman lock |
| Free page cache | `/proc/sys/vm/drop_caches` |

Package and service names are checked against a strict pattern. Commands are started directly, never through a shell.

## Checks before anything is deleted

1. The path is absolute and has no `..` in it.
2. It is not protected: system folders, your home folder and its main folders, `~/.ssh`, `~/.gnupg`, `~/.password-store`, keyrings, and Docnux's own data.
3. After following symbolic links in its parent, it is still inside a folder that its rule names.
4. Nothing is mounted at it or below it.
5. Folders are removed without following the symbolic links inside them.

## The same on a Mac

[DocMac](docmac/README.md) stays in your home folder, except when you uninstall an app, tick old system caches and logs, or empty your Trash on another disk. Its data is in `~/Library/Application Support/DocMac`. Every file passes these checks right before it moves, in `crates/core/src/mac/vet.rs`:

1. The path is absolute, plain, inside your home folder, and does not lead through a link.
2. It is not on the list of things that are never touched, whether written in upper or lower case.
3. No part of it is in the cloud. macOS and sync programs leave marks on such folders and files in them, and any one mark is enough. DocMac also tells macOS never to download a file on its behalf.
4. It is not a part of an app, a photo library or another package. DocMac asks macOS which folders are packages, and has a list of its own.
5. Everything inside it is yours, on the same disk, not locked, readable, and does not look like a password store.
6. No disk is mounted below it, no program has a file open in it, and the app it belongs to is closed.
7. Nobody changed it since the scan, unless it is a cache on the fixed list.

If a check cannot be made, the answer is no. Files only ever move by a rename on the same disk that fails if the target exists, so nothing is copied or overwritten.

### As administrator

Uninstalling some apps, old caches and logs of the whole Mac, Maintenance, the locked Quarantine and services of the whole Mac need more rights. Nothing of DocMac is installed for that. Instead:

```mermaid
sequenceDiagram
    participant App as DocMac (you)
    participant macOS
    participant Root as Copy of DocMac (administrator)
    App->>macOS: one request, as a list of paths
    macOS->>macOS: asks for a password
    macOS->>Root: copies DocMac where only root can write,<br/>and compares its signature with the running one
    Root->>Root: checks every path again
    Root->>App: what moved, what stayed and why
    macOS->>Root: deletes the copy
```

There are six requests: remove, restore, delete for good, clear old caches and logs, run a maintenance task, and switch a service. A maintenance task is one of three fixed commands of macOS. The root side (`crates/core/src/mac/admin.rs`) does not believe the app. It works out for itself which files a package installed, refuses places that are not on [its list](docmac/what-it-cleans.md#where-the-administrator-part-may-go), and never follows a link.

A system-wide service never outlives its app, because anyone could then put another program in that place and have the system start it. So the service goes first, the app stays if that fails, and restoring brings the service back last, and only when everything else is back.

The locked Quarantine is `/Library/DocMac/Quarantine`. You can see what is in it, and only an administrator can open or change it.

## Linux Doctor checks

Disk space, `/boot`, inodes, read-only root, memory, swap, temperature, zombie processes, failed systemd services, clock sync, boot time, package manager lock or status, waiting updates, SSD TRIM, SMART, and DNS. A check is skipped where it does not apply.

## Code map

| Crate | Role | Start reading at |
|---|---|---|
| [`crates/core`](../crates/core/src) | Everything without a window | `catalog.rs` (rules), `scan.rs`, `risk.rs`, `guard.rs`, `quarantine.rs`, `clean.rs` |
| [`crates/helper`](../crates/helper/src) | The administrator part | `main.rs` |
| [`crates/app`](../crates/app) | Window, tray icon, command line | `ui/app.slint`, `ui/pages.slint`, `src/lib.rs`, `src/cli.rs` |
| [`crates/docmac`](../crates/docmac) | DocMac, the same app for macOS | `crates/core/src/mac`, `crates/app/src/mac.rs` |

Tests are in `crates/core/tests`. `safety.rs` covers everything that must never be deleted, `mac_safety.rs` does so for DocMac, and `mac_admin.rs` installs a real package and removes it as administrator, only on the Macs of GitHub. Interface colours are checked by `crates/app/tests/contrast.py`.
