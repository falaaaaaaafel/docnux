<div align="center">

<img src="icon.webp" width="112" alt="The DocMac icon, a penguin on a green tile">

# DocMac

**The [Docnux](../../README.md) for macOS.** See what is filling your disk, and clean it without breaking anything.

**[Install](#install)** · **[First launch](#the-first-launch)** · **[Tour](#tour)** · **[Safety](#how-it-stays-safe)** · **[Limits](#what-it-cannot-do)** · **[FAQ](#questions)**

</div>

One scan shows what takes up space, rates every item by how likely you are to miss it, and picks only what is safe. Your own files go to a quarantine first, so you can put them back for 30 days.

Free, open source, no account, no ads, no telemetry. It asks for an administrator only when you remove something that needs one, and then macOS asks, not DocMac.

<img src="screens/smart.webp" alt="Smart Care: five cards for cleanup, protection, performance, applications and files, and a receipt with one Run button">

## Install

> [!IMPORTANT]
> **DocMac is not released yet.** It is still being tried on real Macs, so the downloads below do not work until version 1.0.0 is out.

DocMac needs **macOS 15 or newer**, on Apple silicon or Intel.

**With the disk image.** Download [DocMac-1.0.0.dmg](https://github.com/falaaaaaaafel/docnux/releases/download/docmac-v1.0.0/DocMac-1.0.0.dmg), open it, and drag DocMac to Applications. The [first launch](#the-first-launch) takes a few more clicks.

**With the terminal.** This also adds the `docmac` command:

```sh
curl -fsSL https://raw.githubusercontent.com/falaaaaaaafel/docnux/docmac-v1.0.0/packaging/docmac/install.sh | sh
```

> [!NOTE]
> macOS checks what a browser downloads, but not what `curl` downloads. The app then opens without a warning. That is not because Apple has checked it, but because macOS never looked. The script checks the checksum and the signature itself. If you want macOS to have its say, use the disk image.

### The first launch

Apple checks apps only for developers who pay for a yearly membership. DocMac is free and does without, so macOS stops it once:

<img src="open-anyway.webp" alt="1: Open DocMac once, macOS says it cannot check it, choose Done. 2: Open Privacy and Security in System Settings and scroll down. 3: Choose Open Anyway.">

1. Open DocMac. macOS says it was not opened. Choose **Done**.
2. Go to **System Settings → Privacy & Security** and scroll down.
3. Next to “DocMac was blocked”, choose **Open Anyway** and confirm.

You can check first that you have the right file: the release has a `SHA256SUMS` file, and `shasum -a 256 DocMac-1.0.0.dmg` must print the same number.

### Folders that macOS keeps locked

macOS does not let apps look into the Trash, Safari, Mail and device backups. DocMac works without them. Such a category shows a lock and an **Allow…** button. If you press it, DocMac opens the right page in System Settings, where you turn on **Full Disk Access**. You can turn it off again at any time.

macOS asks separately about Desktop, Documents and Downloads, when you open a page that looks there.

## Your first clean

1. Press **Start scan**. The scan only reads.
2. **Smart Care** shows a card for each part. **Review** opens what it found. In Cleanup, click a category to see why it got its rating, and which files are in it.
3. Not sure yet? Turn on **Settings → Dry run** to see the result without changing anything.
4. Press **Run**. It does everything that has a tick.
5. Miss something? Open **Quarantine** and press **Restore**.

| Card | What it does | Ticked at first |
|---|---|---|
| Cleanup | Removes what you selected in System Junk and Privacy | Yes, with what DocMac rates as safe |
| Protection | Looks at FileVault, Gatekeeper and System Integrity Protection. With ClamAV installed, also for malware in Downloads, Desktop and the launch folders. | Only looks |
| Performance | Runs the tasks you picked in Maintenance | No, because macOS asks for a password |
| Applications | Looks for [updates](#updates) | Only looks |
| Files | Moves extra copies of files in Downloads to Quarantine | No, because these are your files |

DocMac remembers what you tick. You can switch off the last four in **Settings → Parts of Smart Care**.

## Tour

The pictures use a made-up home folder.

<table>
<tr>
<td width="50%"><img src="screens/junk.webp" alt="System Junk: caches, logs, Xcode data and simulators with their rating and size"><br><b>System Junk</b><br>Caches, logs, Xcode data, Homebrew downloads and forgotten build folders. <b>Pick by size</b> selects just enough to free what you need.</td>
<td width="50%"><img src="screens/privacy.webp" alt="Privacy: caches, history, open tabs and cookies of browsers"><br><b>Privacy</b><br>Browser caches, history, cookies and recent items. History and cookies are never picked for you. A second tab shows <a href="#permissions">what apps may do</a>.</td>
</tr>
<tr>
<td><img src="screens/lens.webp" alt="Space Lens: folders as bubbles, with a list of exact sizes"><br><b>Space Lens</b><br>Folders as bubbles, sized by the space they take. Click one to look inside.</td>
<td><img src="screens/large.webp" alt="Large and Old Files, largest first"><br><b>Large & Old Files</b><br>Everything over 100 MB in your home folder, with its age.</td>
</tr>
<tr>
<td><img src="screens/media.webp" alt="Media and Downloads: old installers, archives and screenshots"><br><b>Media & Downloads</b><br>Old screenshots, disk images, archives and downloads you forgot about.</td>
<td><img src="screens/dupes.webp" alt="Duplicates: groups of identical files, one marked Keep"><br><b>Duplicates</b><br>Compared by full content, not by name. One copy is always kept.</td>
</tr>
<tr>
<td><img src="screens/apps.webp" alt="Uninstaller: four apps ticked, and a receipt that adds them up"><br><b>Uninstaller</b><br>One app or many, with everything they left on your Mac. <a href="#uninstalling">More below</a>.</td>
<td><img src="screens/doctor.webp" alt="Mac Doctor: a score, and a list of checks"><br><b>Mac Doctor</b><br>Looks at disk, memory, heat, battery, backups, security settings and network. It changes nothing.</td>
</tr>
<tr>
<td><img src="screens/photos.webp" alt="Similar photos: pairs of pictures with their size, the better one marked Best one, none ticked"><br><b>Similar photos</b><br>Shots that look nearly the same, side by side. You choose which one goes.</td>
<td><img src="screens/updates.webp" alt="Updates: new versions of macOS and of Homebrew packages, each with where it comes from"><br><b>Updates</b><br>New versions from Apple, Homebrew, the App Store and the makers of your apps. <a href="#updates">More below</a>.</td>
</tr>
<tr>
<td><img src="screens/monitor.webp" alt="Monitor: CPU, memory, disk, network and top processes"><br><b>Monitor</b><br>Processor, memory, network and heat every second, with the busiest programs.</td>
<td><img src="screens/quarantine.webp" alt="Quarantine: a past cleanup with a Restore button"><br><b>Quarantine</b><br>Everything you moved here can be restored to where it was.</td>
</tr>
</table>

**Picking many at once.** Tick rows one by one, or hold **Shift** and click to tick every row in between. **Select all** takes the whole list. The Uninstaller offers it only after you searched or filtered.

There is also **Malware** (with ClamAV, if you install it), **Startup** (what apps run in the background, yours and system-wide), **Maintenance** (empties the DNS cache, makes the Spotlight index anew, thins out local Time Machine snapshots) and **History**.

**Leave it alone.** Right-click a row and choose **Always leave alone**, and DocMac never offers it again. **Settings → Ignore list** shows what is on it, and takes files, folders and apps too. A right-click also shows a file in Finder, or opens it in Quick Look.

### In the menu bar

<img src="screens/menu.webp" width="331" alt="The menu of DocMac: processor, memory, disk and network, the two busiest apps, and Open DocMac, Run Smart Scan, Maintenance and Quit">

Closing the window hides DocMac. It stays in the menu bar and in the Dock until you quit it with ⌘Q. The menu shows processor, memory, disk, battery and network, and the apps that use the most, with a way to quit them. In Settings you choose what stands next to the icon. DocMac tells you when the disk is nearly full or memory runs out, and offers to clean up after an app you moved to the Trash. You can turn that off.

### Permissions

**Privacy → Permissions** lists which app may use the camera, the microphone, your files, other apps and more. Tick what you want to take back. The app then has to ask again. A few, such as those of DocMac itself, can only be changed in System Settings, and the page opens it for you. The list needs Full Disk Access.

### Updates

DocMac lists what waits for macOS, Homebrew, App Store apps, and apps that say where their maker publishes new versions. It only looks: **Open** takes you to the place where you update. Some apps cannot be checked, because they do not say it anywhere. The page counts those, so “no updates found” never pretends to be more.

## Uninstalling

Pick one app or several. DocMac shows every file that belongs to them, and you can untick what you want to keep:

| Found through | Examples | Ticked |
|---|---|---|
| The identifier of the app, and of extensions inside it | Settings, caches, containers, shared containers | Yes, unless another app uses it too |
| The installer (`.pkg`) that brought it | Commands in `/usr/local/bin`, plug-ins, folders in `/Library` | Yes, unless another installer or Homebrew uses the file too |
| Background services that start something from the app | Launch agents and daemons, helper tools | Yes |
| Only the name | A folder called like the app | **No**, look first |

<img src="screens/question.webp" alt="The question before four apps are removed, with the files of each of them">

Then one question lists all of them, with their files. An app stays when a system-wide service that starts it cannot go with it. Everything goes to [Quarantine](#two-quarantines).

- **Reset this app…** moves all data of an app away and keeps the app, so it starts like new.
- **Leftovers** lists files of apps that are no longer on your Mac. DocMac never ticks these for you.
- **Rarely used** shows apps you have not opened for six months, according to macOS.
- **Plug-ins** lists sounds, previews, screen savers, panes of System Settings and similar, which rarely come with a way to remove them. Audio drivers are not in the list.
- Sort by **Maker** or **Source** to see all apps of one company, or all from the App Store.
- Drag an app to the Trash yourself, and DocMac tells you what it left behind while it runs. Nothing goes until you confirm it.

### When something still runs

An app cannot move while a program uses it. DocMac looks before macOS asks for a password, and says who it is:

| What runs | What DocMac does |
|---|---|
| The app itself, or a part of it that shows a window, works in a terminal or runs a virtual machine | Offers a button to quit it, like ⌘Q, so it can still ask about unsaved work. If it stays open, it is skipped. |
| Its helpers, menu bar parts and background programs | Names them, then stops them for you. One that does not listen is ended after 10 seconds, unless it may still be saving something: then the app is skipped. If the app is not removed after all, DocMac starts its background programs again, or says which ones stay off until you open the app. |
| A part that someone else has open, who is logged in on the same Mac | Skips the app |
| An app that syncs files, such as Google Drive or Dropbox | Leaves it alone. Quit it from its own menu when it is done. |
| Another program that has a file of the app open | Names it, and skips the app |

Some parts of macOS read an app to check its signature, and keep it open for hours. Only these few do not count.

**Apps with a system extension**, such as Little Snitch or a VPN, are skipped while macOS uses the extension, because only Finder can take it out. Use the uninstaller of the app if it has one, or move the app to the Trash in Finder. Then look under **Leftovers** for what it left behind.

### When an administrator is needed

Apps from the App Store or a `.pkg`, and files in `/Library`, belong to the system. For these, macOS shows its own question for a password, once for each cleanup. DocMac never sees the password, and nothing of DocMac keeps those rights afterwards.

### Two quarantines

What only an administrator may move goes to a second, locked Quarantine in `/Library/DocMac/Quarantine`. Its files cannot be opened or changed without that password. You find both on the **Quarantine** page. The locked one is never emptied by itself: after 30 days it is marked, and stays until you delete it.

## How it stays safe

The first rule: **when DocMac cannot tell, it leaves the file alone.**

- **Only a short list is deleted at once.** These are caches that a known app makes again, such as Chrome's or Xcode's build data, and only while that app is closed. Everything else goes to Quarantine for at least 30 days. The list is in **[What DocMac cleans](what-it-cleans.md)**.
- **Never touched:** passwords saved in a browser, payment cards, passwords and keys (Keychain, `~/.ssh`, `~/.gnupg`, password managers, wallets), photo libraries (Photos, Aperture, Lightroom, Capture One), mail, Messages, contacts, calendars and Safari data.
- **Only shown:** iPhone and iPad backups, attachments in Messages, Safari history and Ollama models. DocMac tells you their size, and where you can delete them.
- **Nothing in the cloud.** iCloud Drive, Dropbox, Google Drive, OneDrive, Nextcloud, Syncthing and similar folders are skipped wherever they are, because a file deleted there disappears from all your devices. That includes Desktop and Documents, if iCloud keeps them.
- **Nothing that is in use, and nothing that changed.** Before each file goes, DocMac looks which apps run, which files are open, and whether anyone wrote to it since the scan.
- **Whole or not at all.** Apps, photo libraries and other packages are never taken apart. If one file in a folder is locked, someone else's, or possibly a password, the whole folder stays.
- **Only your home folder**, except when you uninstall something, or tick old system caches and logs yourself. Then a list of allowed places applies, and the folders of macOS are not on it. macOS's own apps cannot be picked at all.
- **The administrator part trusts nobody.** macOS runs it from a checked copy of DocMac that no other program can change. It looks at every path again, moves files instead of deleting them, and quits.
- **Restoring never overwrites** a newer file. What cannot go back stays in Quarantine until you delete it yourself.

> [!IMPORTANT]
> A cleaner can have bugs. Look at the list before you clean, and keep a backup, for example with Time Machine.

## What it cannot do

- **Apps from Homebrew** are removed by Homebrew, so they cannot be restored from Quarantine. Their leftover files can. If Homebrew needs your password, DocMac opens Terminal with the command, and you type it there.
- **Drivers and system extensions** are not removed, and an app whose system extension is in use is [skipped](#when-something-still-runs)
- **macOS may say no** even to an administrator. Then turn on DocMac under **System Settings → Privacy & Security → App Management**.
- **A service that you switched off** stays off after a restart, but its app can switch it on again.
- **Google Drive and OneDrive can copy your Desktop or Documents** without leaving a mark that other apps can see. If you use that, a file you pick there yourself is also removed online. DocMac still puts it in Quarantine first.
- **A sync program DocMac does not know** looks like any other folder. If yours is not skipped, please [report it](https://github.com/falaaaaaaafel/docnux/issues).
- **Updates from Homebrew** are the ones Homebrew already knew about. DocMac does not run `brew update` for you.
- **Free space can lag behind.** Time Machine keeps snapshots of deleted files for up to a day. Quarantined files take up space until they expire or you empty Quarantine.
- **Heat is a level, not degrees.** macOS does not tell apps the temperature.
- **It does not take apps apart.** Removing languages or the Intel half of an app changes the app itself, and the next update brings it all back.
- Docker, virtual machines and the caches of macOS itself are left alone.

## Command line

```sh
docmac --scan               # list what can be cleaned, delete nothing
docmac --clean --dry-run    # show what a clean would remove
docmac --clean              # clean safe items
```

`--only id1,id2` limits a clean to some categories and `--risk 0.5` includes items rated up to 50%. In a terminal, Full Disk Access is that of the terminal app. If you installed the disk image, add the command yourself:

```sh
mkdir -p ~/.local/bin && ln -s /Applications/DocMac.app/Contents/MacOS/docmac ~/.local/bin/docmac
```

**Settings → Schedule** adds a daily or weekly scan. It notifies you when there is enough to clean, and never deletes anything.

## Questions

<details>
<summary><b>The window does not open, or stays blank</b></summary>

DocMac draws with the graphics of your Mac, and with the processor in a virtual machine. Quit DocMac, then make it use the processor:

```bash
open /Applications/DocMac.app --env SLINT_BACKEND=winit-software
```

If that helps, please [open an issue](https://github.com/falaaaaaaafel/docnux/issues/new/choose) and name your Mac.
</details>

<details>
<summary><b>“DocMac is damaged and can't be opened”</b></summary>

The download is incomplete or was changed. Compare its checksum with `SHA256SUMS`, and download it again.
</details>

<details>
<summary><b>I turned on Full Disk Access, but the lock is still there</b></summary>

Quit DocMac with ⌘Q and open it again. If DocMac is in the list twice, or came from another version, remove it from the list with **−**, add it again with **+**, and turn it on. Make sure you open the one in Applications, not the one in the disk image.
</details>

<details>
<summary><b>How do I remove DocMac?</b></summary>

1. Turn off **Settings → Schedule**, if you turned it on.
2. Restore what you still need from **Quarantine**.
3. Quit DocMac and move it to the Trash.
4. Settings and quarantined files are in `~/Library/Application Support/DocMac`. Delete that folder too, and `~/.local/bin/docmac` if you installed with the terminal.
5. If you removed something that needed an administrator, also delete `/Library/DocMac` in Finder.
</details>

<details>
<summary><b>Does it send anything over the network?</b></summary>

No usage data, ever. It looks up one domain name to test DNS in Mac Doctor.

Looking for updates, also as part of Smart Care, runs `softwareupdate`, which contacts Apple, and `brew outdated`. It also asks the App Store about apps that came from there, and reads the list of versions that other makers publish. Those servers see your internet address and which app is asked about, as when the app looks for updates itself. Turn that off with **Settings → Ask app makers for new versions**.
</details>

<details>
<summary><b>How do I build it?</b></summary>

On a Mac with [Rust](https://rustup.rs): `cargo run --release -p docmac`. For the app and the disk image, see [Packaging](../../packaging/README.md#docmac).
</details>

[Report a bug](https://github.com/falaaaaaaafel/docnux/issues/new?template=bug.yml) · [Report a security problem](../../SECURITY.md) · [How the rating works](../how-it-works.md) · [Changelog](../../CHANGELOG.md)
