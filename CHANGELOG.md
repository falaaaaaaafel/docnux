# Changelog

## DocMac 1.0.0

The first release of DocMac, the Docnux for macOS. It runs on Apple silicon and Intel, from macOS 15.

- The same pages as Docnux: Smart Care, System Junk, Privacy, Space Lens, Large & Old Files, Duplicates, Media, Malware, Uninstaller, Updates, Startup, Monitor, Mac Doctor, Quarantine and History
- Smart Care has a card for cleanup, protection, performance, applications and files. Each says what it found, and one button runs all that you ticked.
- An ignore list for files, folders and apps. Lists can be searched and sorted, and a right-click shows a file in Finder or Quick Look.
- Old caches, logs and reports of the whole Mac, broken login items and settings, the Trash on other disks, and logs and models of AI tools. Nothing that needs an administrator or cannot be restored is ever picked for you.
- History, cookies and tabs of browsers, and recent items. The Permissions tab shows what each app may do, and takes it back.
- Duplicates also finds photos that look nearly the same, and ticks none of them
- Maintenance: empties the DNS cache, makes the Spotlight index anew, and thins out local Time Machine snapshots
- Updates also lists new versions from the App Store and from the makers of apps, and says how many apps cannot be checked
- Only a short, fixed list of caches is deleted at once. Everything else goes to Quarantine and can be restored for 30 days.
- iPhone backups and Messages attachments are shown with their size, and never touched
- Files in iCloud Drive, Dropbox, Google Drive and OneDrive are left alone
- The Uninstaller finds what an app left in your Library, in `/Library`, and what its `.pkg` installed. It shows why each file is listed, can reset an app, and lists files of apps that are gone. It sorts by maker and source, and removes plug-ins.
- When you drag an app to the Trash, DocMac says what it left behind
- Helpers that an app leaves running are stopped before it moves, and an app that is open gets a button to quit it. When something else uses the app, DocMac names it.
- macOS asks for an administrator only when you remove something that needs one. Those files go to a locked Quarantine.
- It asks for Full Disk Access only when you want to look into a folder that needs it
- A menu bar icon with processor, memory, disk, battery, network and the busiest apps, and warnings when the disk or memory runs out
- A `docmac` command, and a scheduled scan that deletes nothing

## Unreleased

- Pick many at once: tick rows on every page, with **Shift** for all rows in between
- The Uninstaller removes several apps with one question and one password. Apps that are open are skipped and listed.
- Space Lens can move whole folders to Quarantine, except standard folders, synced folders and folders in use
- With Quarantine turned off, the pages now say that files are deleted for good, and Docnux asks first
- Fixed: pressing Move twice in Duplicates, with other ticks the second time, could remove every copy of a file. Each copy is now checked right before it goes, and the lists wait until the move is done.
- Fixed: uninstalling with pacman or dnf also removed dependencies that nothing else needed, without naming them. They stay now. On Arch they show up as unused packages in the next scan.
- Fixed: removing a Flatpak could take the settings of the same app from a package
- Fixed: when one package could not be removed, the message was the same for all of them. The others now go, and each one that stays has its own reason.
- Fixed: a file that changed after the scan could still be moved
- Fixed: what you had unticked was ticked again after a cleanup
- Fixed: **Select all**, **Select safe** and **Clear** on one page also changed the ticks on the others
- Fixed: Large & Old Files listed files that were already in Quarantine
- Fixed: a cleanup in Quarantine was shown as deleted, also when part of it could not be
- Fixed: Quarantine could leave out an item for a moment, or refuse to restore it, when something else was reading it too
- Fixed: restoring a batch while its cleanup was still running could lose the files that came in last
- Fixed: the Uninstaller could remove another app than the one it asked about, if the list was read again while the question was open
- Fixed: Docnux Doctor could run another fix than the one it showed, if the checks ran again while the question was open
- Fixed: a database could be moved or restored without the files that belong to it, and lose its newest changes. They now go and come back together.
- Fixed: Quarantine deleted for good while dry run was on
- Fixed: `docnux --clean --dry-run` said "Removed", although nothing was
- Fixed: files in Quarantine counted as freed space right after a cleanup, although they still take up room
- Fixed: Duplicates left out all groups after the first 400 without saying so. The total now counts them.
- Fixed: Duplicates said there were none when it was not allowed to read a folder

## 1.1.0

**New look**
- Every page is redesigned around a receipt. It lists what you picked and what it adds up to, and holds the one button that acts on it.
- Nothing moves on its own any more. Icons, pictures and lists stay still, and only a running scan or cleanup is animated. An idle window uses no processor time.
- Smart Care shows every finding in one list instead of four cards
- In small windows the receipt becomes a bar at the bottom
- Orange is the new default accent. The other five are still in Settings. If you had kept the old default, Mint, pick it again there.

**Fixed**
- The tray icon did not load in Quickshell and in other panels that could not find its file. It is now part of the program, so every panel gets it.
- The tray icon was hard to see on light panels
- When Docnux started before the panel at login, the tray icon never appeared. It now waits for the panel.

## 1.0.1

- A new tray icon: a round, one-colour penguin face in place of the coloured app icon. It is white unless your desktop recolours symbolic icons.
- Fixed: the app said all Review and Risky items go to Quarantine. System items, such as unused packages and old kernels, are deleted directly, and it now says so.

## 1.0.0

The first stable release. Everything that deletes was reviewed, and each problem found now has a fix and, where possible, a test.

**Safer**
- Two cleanups in the same second could overwrite each other's files in Quarantine. Each now has its own folder, and an interrupted cleanup can still be restored.
- Restoring works for files that came from another disk, keeps permissions and dates, and never overwrites a newer file
- A folder with something mounted inside it (a network share, a phone) is left alone instead of emptied
- Uninstalling on Debian, Ubuntu, Fedora and openSUSE stops if other packages would be removed too
- App leftovers are matched by exact name, so removing `code` no longer takes the data of `codex`
- Docker cleanup removes only dangling images and build cache, never stopped containers
- The newest kernel is kept even when an older one is running
- Files count as old only if they also arrived long ago. Something unpacked today with an old date is not stale.
- `/tmp` is cleaned after 10 days and `/var/tmp` after 30, and files a program has open are skipped
- Python environments, the Maven repository and recent-file lists go to Quarantine and are no longer preselected
- Before duplicates are removed, Docnux checks that the copy you keep is still there

**Fixed**
- "Other user caches" never found anything. It now lists forgotten folders in `~/.cache`, not preselected.
- Quarantine is readable only by you

**New**
- Ready-made downloads: an archive with an installer for any 64-bit PC distribution, and a `.deb`
- `sudo ./install.sh --uninstall`

**Known limits**
- Not yet tried on a wide range of graphics cards. If the window does not open, start Docnux with `SLINT_BACKEND=winit-software docnux`.
- The AppImage and Flatpak recipes cannot clean system folders, so no such files are published

## 0.3.1

- A simpler icon: the green tile is the penguin, and only its face is drawn on it
- The Smart Care mascot is redrawn as the same green penguin, with all of its movement kept

## 0.3.0

**New**
- A new icon: a penguin with a doctor's cross. The window now identifies itself as `docnux`, so docks and task bars show it.
- Every page has its own colour and an animated illustration, drawn in code
- Space Lens shows folders as bubbles sized by the space they take. Click one and it grows, then bursts into its contents. A list beside it gives the exact sizes.
- Smart Care has a mascot, a ring that fills during the scan, numbers that count up, and confetti after a clean
- Cards, charts and lists animate in on every page. Movement stops when the window is in the background, and **Settings → Animations** turns all of it off.

**Changed**
- Lists use separate rounded cards with a bar that compares sizes at a glance
- Sidebar, header and footer are floating rounded panels

## 0.2.0

CleanMyLinux is now **Docnux**. Settings, history, quarantine and the scheduled scan are carried over on first start.

**New**
- Redesigned interface: flat surfaces, one accent, aligned columns, and the same layout on every page
- Six accent colours, a light theme that is measured for contrast, and a switch that turns animations off
- Confirmation before emptying Quarantine, deleting from it, uninstalling an app or ending a process
- Keyboard focus is visible, and Escape closes panels and dialogs
- The sidebar collapses to icons in narrow windows

**Fixed**
- Disk bar filled from the middle, charts did not fill their card, and stepper labels were off-centre
- Sidebar entries were hidden at the default window size
- Panels were see-through while opening, and pages flashed when switching
- Files moved to Quarantine were reported as freed
- `install.sh` used a predictable temporary file

## 0.1.0

First version, as CleanMyLinux.
