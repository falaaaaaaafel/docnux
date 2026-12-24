# What DocMac cleans

Every category DocMac knows, with the exact folders. A category appears only when its folder exists on your Mac. [Back to DocMac](README.md)

- **Id** is the name for `docmac --clean --only <id>`.
- **Age** is how long something must be unused before it is offered.
- ⚡ is the fixed list that is **deleted at once**, if it is rated Safe and its app is closed. Everything without ⚡ goes to **Quarantine**.
- 👁 is **only shown**. DocMac never removes it.
- ✋ is **never picked for you**. You have to tick it yourself.
- 🔒 needs Full Disk Access.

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
| `artifacts` | `node_modules`, `target`, `.venv` and similar in projects you left alone | your home folder | 45 days, adjustable | |

## Privacy

| Id | What | Where | Age | |
|---|---|---|---|---|
| `b-chrome`, `b-chromium`, `b-brave`, `b-edge`, `b-vivaldi`, `b-opera`, `b-arc`, `b-firefox` | Browser caches. Never passwords, bookmarks, cookies or open tabs. | the browser's folder in `~/Library/Caches` | – | ⚡ |
| `b-safari` | Safari cache | Safari's cache folder | – | 🔒 |
| `saved-state` | Which windows a closed app had open | `~/Library/Saved Application State` | 30 days | |
| `shellhist`, `fishhist` | History of shells and tools such as Python, Node, SQLite and less | `~/.zsh_history`, `~/.bash_history` and similar | – | ✋ |

## Other pages

| Page | Looks at | Then |
|---|---|---|
| Large & Old Files | Files over 100 MB (adjustable) in your home folder, not in Library | Quarantine |
| Duplicates | Files over 256 KB (adjustable) in Documents, Downloads, Pictures, Music, Movies and Desktop | Quarantine, one copy stays |
| Media & Downloads | Old screenshots, disk images, archives and downloads | Quarantine |
| Space Lens | Any folder you open | Quarantine, for your own files |
| Uninstaller | Apps in Applications. Leftovers are matched by the exact identifier of the app. | Quarantine. Homebrew removes its own apps. |
