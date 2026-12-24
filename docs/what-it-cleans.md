# What Docnux cleans

Every category Docnux knows, with the exact folders. A category appears only when its folder exists on your system. [Back to the README](../README.md)

- **Id** is the name for `docnux --clean --only <id>`.
- **Age** is how long something must be unused before it is offered. An item counts as old only if it was also placed on this disk that long ago.
- **Usual rating** is for something unused for a month. Fresh or very large items rate higher, and a running program raises the rating of its own cache a lot.
- 🔑 marks system items. They ask for your password and do not go to Quarantine.

## System

| Id | What | Where | Age | Usual rating |
|---|---|---|---|---|
| `trash` | Trash | `~/.local/share/Trash` | – | 🟡 Review |
| `tmp` | Your own temporary files, if no program has them open | `/tmp` | 10 days | 🟢 Safe |
| `vartmp` 🔑 | System temporary files | `/var/tmp` | 30 days | 🟢 Safe |
| `varlog` 🔑 | Rotated logs (`.gz`, `.1`, `.old`). Logs in use stay. | `/var/log` | 1 day | 🟢 Safe |
| `journal` 🔑 | The systemd journal, trimmed to 200 MB | `journalctl --vacuum-size` | – | 🟢 Safe |
| `xsession` | Session logs | `~/.xsession-errors`, `~/.wayland-errors` | – | 🟢 Safe |
| `xorglog` | X server logs | `~/.local/share/xorg` | 2 days | 🟢 Safe |
| `coredump` 🔑 | Crash dumps | `/var/lib/systemd/coredump`, `/var/crash` | – | 🟢 Safe |
| `usercrash` | Crash reports of desktop apps | `~/.local/share/sentry`, `~/.local/share/abrt`, `~/.cache/drkonqi` | – | 🟢 Safe |

## Packages

| Id | What | Where | Age | Usual rating |
|---|---|---|---|---|
| `pkg-pacman` 🔑 | pacman cache | `/var/cache/pacman/pkg` | 30 days | 🟢 Safe |
| `pkg-apt` 🔑 | apt cache | `/var/cache/apt/archives` | – | 🟢 Safe |
| `pkg-dnf` 🔑 | dnf, yum and PackageKit cache | `/var/cache/dnf`, `/var/cache/yum`, `/var/cache/PackageKit` | – | 🟢 Safe |
| `pkg-zypper` 🔑 | zypper cache | `/var/cache/zypp/packages` | – | 🟢 Safe |
| `pkg-apk` 🔑 | apk cache | `/var/cache/apk` | – | 🟢 Safe |
| `pkg-xbps` 🔑 | xbps cache | `/var/cache/xbps` | – | 🟢 Safe |
| `aur` | paru and yay build folders | `~/.cache/paru/clone`, `~/.cache/yay` | 14 days | 🟢 Safe |
| `orphans` 🔑 | Packages installed as dependencies that nothing needs any more (pacman, apt) | package manager | – | 🟡 Review |
| `oldkernels` 🔑 | Kernels other than the running and the newest one (apt) | package manager | – | 🟡 Review |
| `flatpak-unused` 🔑 | Flatpak runtimes no app uses | `flatpak uninstall --unused` | – | 🟢 Safe |
| `snap-old` 🔑 | Old, disabled Snap revisions | `snap remove --revision` | – | 🟢 Safe |
| `snap-cache` 🔑 | Snap downloads | `/var/lib/snapd/cache` | – | 🟢 Safe |

## Apps

| Id | What | Where | Age | Usual rating |
|---|---|---|---|---|
| `thumbs` | Image previews | `~/.cache/thumbnails` | – | 🟢 Safe |
| `flatpak-cache` | Caches of Flatpak apps | `~/.var/app/*/cache` | – | 🟢 Safe |
| `snap-user` | Caches of Snap apps | `~/snap/*/common/.cache` | – | 🟢 Safe |
| `electron` | Cache folders of VS Code, VSCodium, Cursor, Slack, Discord, Obsidian, Signal, Spotify and Element | `~/.config/<app>/Cache`, `GPUCache` and similar | – | 🟢 Safe |
| `ms-cache` | Shader caches of Mesa, AMD and NVIDIA | `~/.cache/mesa_shader_cache`, `~/.cache/nvidia` and similar | 7 days | 🟢 Safe |
| `user-cache` | Anything else in your cache folder | `~/.cache` | 7 days | 🟡 Review |

## Developer

| Id | What | Where | Age | Usual rating |
|---|---|---|---|---|
| `artifacts` | `node_modules`, `target`, `__pycache__` and similar in projects you left alone | your home folder | 45 days, adjustable | 🟢 Safe |
| | Python environments (`.venv`, `venv`) | your home folder | 45 days, adjustable | 🟡 Review |
| `cargo` | Cargo registry and checkouts | `~/.cargo/registry`, `~/.cargo/git/checkouts` | 30 days | 🟢 Safe |
| `npm` | npm, yarn and pnpm | `~/.npm/_cacache`, `~/.cache/yarn`, `~/.local/share/pnpm/store` and similar | 14 days | 🟢 Safe |
| `pip` | pip, Poetry, uv and pre-commit | `~/.cache/pip`, `~/.cache/uv` and similar | 14 days | 🟢 Safe |
| `go` | Go build and module cache | `~/.cache/go-build`, `~/go/pkg/mod/cache` | 14 days | 🟢 Safe |
| `jvm` | Gradle and Ivy | `~/.gradle/caches`, `~/.gradle/daemon`, `~/.ivy2/cache` | 30 days | 🟢 Safe |
| `maven` | Maven repository. May hold files you installed locally. | `~/.m2/repository` | 30 days | 🟡 Review |
| `jetbrains` | JetBrains IDEs and Android Studio | `~/.cache/JetBrains`, `~/.cache/Google` | 7 days | 🟢 Safe |
| `ccache` | ccache and sccache | `~/.cache/ccache`, `~/.cache/sccache`, `~/.ccache` | 14 days | 🟢 Safe |
| `docker` 🔑 | Dangling images and build cache. Never containers or volumes. | `docker image prune`, `docker builder prune` | – | 🟢 Safe or 🟡 Review, by size |
| `podman` | Podman and Buildah caches | `~/.cache/containers`, `~/.cache/buildah` | 14 days | 🟢 Safe |

## Privacy

| Id | What | Where | Usual rating |
|---|---|---|---|
| `b-chrome`, `b-chromium`, `b-brave`, `b-edge`, `b-vivaldi`, `b-opera` | Browser caches. Never passwords, bookmarks, cookies or open tabs. | the browser's folder in `~/.cache` | 🟢 Safe, 🔴 Risky while it runs |
| `b-firefox`, `b-librewolf` | Firefox, LibreWolf and Zen caches | `cache2` folders in `~/.cache` | 🟢 Safe, 🔴 Risky while it runs |
| `recent`, `recent-kde` | List of recently opened files | `~/.local/share/recently-used.xbel`, `RecentDocuments` | 🟡 Review, 🔴 Risky when recent |
| `shellhist`, `fishhist` | History of shells and tools such as Python, Node, SQLite and less | `~/.bash_history`, `~/.zsh_history`, `~/.local/share/fish/fish_history` and similar | 🔴 Risky |

## Other pages

| Page | Looks at | Then |
|---|---|---|
| Large & Old Files | Files over 100 MB (adjustable) in your home folder | Quarantine |
| Duplicates | Files over 256 KB (adjustable) in Documents, Downloads, Pictures, Music, Videos and Desktop | Quarantine, one copy stays |
| Media & Downloads | Old screenshots, installers, archives and downloads | Quarantine |
| Space Lens | Any folder you open | Quarantine, for files and folders in your home. Not for standard folders such as Documents. |
| Uninstaller | Packages and Flatpak apps. Leftover folders are matched by exact name. | The package manager removes the app, leftovers go to Quarantine |
