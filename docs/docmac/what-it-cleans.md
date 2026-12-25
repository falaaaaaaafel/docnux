# What DocMac cleans

Every category DocMac knows, with the exact folders. A category appears only when its folder exists on your Mac. [Back to DocMac](README.md)

- **Id** is the name for `docmac --clean --only <id>`.
- **Age** is how long something must be unused before it is offered.
- ⚡ is the fixed list that is **deleted at once**, if it is rated Safe and its app is closed. Everything without ⚡ goes to **Quarantine**.
- 👁 is **only shown**. DocMac never removes it.
- ✋ is **never picked for you**. You have to tick it yourself.
- 🔒 needs Full Disk Access.
- 🔑 needs an administrator, and goes to the locked Quarantine.

Something that changed after the scan stays, unless it is on the ⚡ list. Quarantine keeps a batch for 30 days (adjustable), then DocMac deletes it when it opens, a day after it first noticed. A batch with files that could not be restored is kept until you delete it.

## System

| Id | What | Where | Age | |
|---|---|---|---|---|
| `trash` | Trash | `~/.Trash` | – | 🔒 |
| `logs` | Logs of apps, not of macOS | `~/Library/Logs` | 7 days | |
| `crash` | Crash reports | `~/Library/Logs/DiagnosticReports` | 7 days | |
| `ios-update` | Update files for iPhone and iPad | `~/Library/iTunes/* Software Updates` | – | |
| `brew` | Homebrew downloads | `~/Library/Caches/Homebrew` | – | ⚡ |
| `ios-backup` | iPhone and iPad backups | `~/Library/Application Support/MobileSync/Backup` | – | 👁 🔒 |
| `messages` | Attachments in Messages | `~/Library/Messages/Attachments` | – | 👁 🔒 |
| `trash-disks` | Your Trash on other disks that are plugged in. **Deleted for good**, after a question, because Quarantine is on your Mac. Not on backup disks and network drives. | `/Volumes/*/.Trashes` | – | ✋ 🔒 |
| `sys-cache` | Caches for everyone on this Mac, never Apple's | `/Library/Caches` | 7 days | ✋ 🔑 |
| `sys-logs` | Logs for everyone on this Mac, and logs that macOS already put aside | `/Library/Logs`, `/var/log/*.gz` and `*.bz2` | 7 days | ✋ 🔑 |
| `sys-crash` | Reports about programs that stopped or got stuck | `/Library/Logs/DiagnosticReports` | 7 days | ✋ 🔑 |
| `sys-broken` | Services that start with the Mac, but whose program is gone | `/Library/LaunchDaemons`, `/Library/LaunchAgents` | 1 day | ✋ 🔑 |
| `broken-login` | Login items whose program is gone | `~/Library/LaunchAgents` | 1 day | |
| `broken-prefs` | Settings files that are empty or damaged, so macOS cannot read them | `~/Library/Preferences` | 1 day | ✋ |
| `mail-downloads` | Copies of mail attachments you opened. The message keeps its own. | Mail Downloads | – | ✋ 🔒 |

## Apps

| Id | What | Where | Age | |
|---|---|---|---|---|
| `app-vscode`, `app-vscodium`, `app-cursor`, `app-slack`, `app-discord`, `app-obsidian`, `app-signal`, `app-element`, `app-notion`, `app-figma`, `app-postman`, `app-github` | Cache folders of these apps, never their data | `Cache`, `Code Cache`, `GPUCache` and similar in `~/Library/Application Support/<app>` | – | ⚡ |
| `adobe-media` | Previews of Premiere Pro and After Effects | `~/Library/Application Support/Adobe/Common` | 7 days | |
| `container-cache` | Caches of App Store apps | `~/Library/Containers/*/Data/Library/Caches` | 7 days | 🔒 |
| `user-cache` | Everything else in your cache folder, except what macOS made | `~/Library/Caches` | 7 days | |

## Developer

| Id | What | Where | Age | |
|---|---|---|---|---|
| `xcode-derived` | Xcode build data | `~/Library/Developer/Xcode/DerivedData` | – | ⚡ |
| `xcode-cache` | Xcode and Swift package caches | `~/Library/Caches/com.apple.dt.Xcode`, `org.swift.swiftpm` | – | ⚡ |
| `xcode-support` | Symbols of devices you connected | `~/Library/Developer/Xcode/* DeviceSupport` | – | ✋ |
| `xcode-archives` | Xcode archives | `~/Library/Developer/Xcode/Archives` | – | ✋ |
| `simulators` | Simulated devices with their apps and data | `~/Library/Developer/CoreSimulator/Devices` | – | ✋ |
| `cargo` | Cargo registry and checkouts | `~/.cargo/registry`, `~/.cargo/git/checkouts` | 30 days | ⚡ |
| `npm` | npm, Yarn and Bun | `~/.npm/_cacache`, `~/Library/Caches/Yarn` and similar | 14 days | ⚡ |
| `pnpm` | pnpm store | `~/Library/pnpm/store` | 14 days | |
| `pip` | pip, Poetry and uv | `~/Library/Caches/pip`, `~/.cache/uv` and similar | 14 days | ⚡ |
| `go` | Go build and module cache | `~/Library/Caches/go-build`, `~/go/pkg/mod/cache` | 14 days | ⚡ |
| `jvm` | Gradle and Ivy | `~/.gradle/caches`, `~/.gradle/daemon`, `~/.ivy2/cache` | 30 days | ⚡ |
| `maven` | Maven repository. May hold files you installed locally. | `~/.m2/repository` | 30 days | |
| `pods` | CocoaPods and Carthage | `~/Library/Caches/CocoaPods` and similar | 14 days | ⚡ |
| `ccache` | ccache and sccache. Your `ccache.conf` stays. | `~/Library/Caches/ccache`, `Mozilla.sccache`, `~/.ccache` | 14 days | ⚡ |
| `jetbrains` | JetBrains IDEs and Android Studio. The local history of your files stays. | `~/Library/Caches/JetBrains`, `~/Library/Caches/Google/AndroidStudio*` | 7 days | |
| `ai-logs` | Logs of Claude Code, Codex and ChatGPT. Conversations stay. | `~/.claude/debug`, `~/.codex/log` and their caches | 7 days | |
| `ai-hf`, `ai-lmstudio`, `ai-gpt4all`, `ai-jan` | AI models you downloaded | the model folders of Hugging Face, LM Studio, GPT4All and Jan | – | ✋ |
| `ai-ollama` | AI models of Ollama. They share files, so remove one with `ollama rm`. | `~/.ollama/models` | – | 👁 |
| `artifacts` | `node_modules`, `target`, `.venv` and similar in projects you left alone | your home folder | 45 days, adjustable | |

## Privacy

| Id | What | Where | Age | |
|---|---|---|---|---|
| `b-chrome`, `b-chromium`, `b-brave`, `b-edge`, `b-vivaldi`, `b-opera`, `b-arc`, `b-firefox` | Browser caches. Never passwords, bookmarks, cookies or open tabs. | the browser's folder in `~/Library/Caches` | – | ⚡ |
| `h-<browser>` | History of Chrome, Chromium, Brave, Edge, Vivaldi, Opera and Arc: pages, searches, list of downloads | the profile folders of the browser | – | ✋ |
| `c-<browser>` | Cookies of these browsers and Firefox. Websites sign you out. | the same | – | ✋ |
| `t-<browser>` | Tabs of the last session of these browsers and Firefox | the same | – | ✋ |
| `h-firefox` | What you typed into forms. Firefox keeps its history in one file with your bookmarks, so clear that in Firefox. | the profile folders of Firefox | – | ✋ |
| `h-safari` | Safari history. iCloud would bring it back, so clear it in Safari. | `~/Library/Safari` | – | 👁 🔒 |
| `recent-items` | Lists of what you opened last, never the favourites in Finder | `~/Library/Application Support/com.apple.sharedfilelist` | – | ✋ 🔒 |
| `b-safari` | Safari cache | Safari's cache folder | – | 🔒 |
| `saved-state` | Which windows a closed app had open | `~/Library/Saved Application State` | 30 days | |
| `shellhist`, `fishhist` | History of shells and tools such as Python, Node, SQLite and less | `~/.zsh_history`, `~/.bash_history` and similar | – | ✋ |

## Other pages

| Page | Looks at | Then |
|---|---|---|
| Large & Old Files | Files over 100 MB (adjustable) in your home folder, not in Library | Quarantine |
| Duplicates | Files over 256 KB (adjustable) in Documents, Downloads, Pictures, Music, Movies and Desktop | Quarantine, one copy stays |
| Duplicates, similar photos | Photos in Pictures, Desktop, Downloads and Documents that look nearly the same. Never the library of the Photos app. | Quarantine, only what you tick, and one of each group stays |
| Smart Care, Files | The same files in Downloads | Quarantine, one copy stays. Only when you tick this card. |
| Privacy, permissions | What apps may do, as macOS wrote it down 🔒 | macOS forgets the permission, and the app has to ask again. What macOS does not let go here, you switch off in System Settings. |
| Maintenance | The DNS cache, the Spotlight index, and local Time Machine snapshots 🔑 | macOS does this itself. Snapshots are gone for good, after a question. |
| Media & Downloads | Old screenshots, disk images, archives and downloads | Quarantine |
| Space Lens | Any folder you open | Quarantine, for your own files and folders. Not for standard folders such as Documents and Library. |
| Uninstaller | Apps in Applications, [what belongs to them](README.md#uninstalling), and plug-ins | Quarantine, the locked one for what needs an administrator. Homebrew removes its own apps. |

## Where the administrator part may go

It is used only by the Uninstaller, the 🔑 lines above, Maintenance, the locked Quarantine, and the Startup page for services of the whole Mac.

| Where | What |
|---|---|
| `/Applications` | The app you picked, never one of Apple's |
| `/Library/Application Support`, `Caches`, `Logs`, `Preferences`, `LaunchAgents`, `LaunchDaemons`, `PrivilegedHelperTools` | Files and folders of that app. Never Apple's, and never a folder that many apps share. |
| `/Library/Audio/Plug-Ins`, `QuickLook`, `PreferencePanes`, `Screen Savers`, `Input Methods`, `Keyboard Layouts`, `ColorPickers`, `Internet Plug-Ins`, `Spotlight` | The plug-in you picked, never one of Apple's |
| `/Library/Caches`, `/Library/Logs`, `/var/log` | The 🔑 lines above. It checks the place and the age of each file again. |
| Other places in `/Library` such as `Fonts` and `Audio`, `/usr/local`, `/opt`, `/etc/paths.d` | Only files that the `.pkg` of that app wrote down, and that no other package or Homebrew uses |

Everything else is refused, whatever the app asks for: `/System`, `/usr/bin`, `/etc`, `/Library/Keychains`, drivers, and the home folders of other people.
