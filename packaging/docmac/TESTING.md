# Testing DocMac before a release

GitHub runs the automatic tests on Apple silicon and Intel. This list is for a person with a real Mac. Stop and report if anything differs. [Packaging](../README.md#docmac)

Get the DMG from the **DocMac** run on the pull request or commit (**Checks → DocMac → Artifacts**). Unzip it, open it, and drag DocMac to Applications.

## 1. On a made-up home folder

Nothing of yours is in reach here. In a clone of this repository:

```sh
packaging/docmac/demo.sh
```

- [ ] DocMac opens on “DocMac demo” files, and the icon is in the Dock and in the menu bar
- [ ] **Smart Care → Start scan** finds things. iPhone backups and Messages have an eye and no checkbox.
- [ ] **Select all**, then **Clean**. No error appears.
- [ ] **Quarantine** has the cleanup. Restore it, then scan again: the restored files are back in the list.
- [ ] **Uninstaller**: search for “Demo” and look at **Radio Demo**. Its folder “Radio Demo” is listed, but not ticked.
- [ ] Press **Select all** and uninstall the four apps with one question
- [ ] Restore them in **Quarantine**, then **Reset** only Paint Demo. The app is still there, its data is in Quarantine.
- [ ] **Uninstaller → Leftovers** shows “demogone” files, and nothing is ticked. Other leftovers there are real ones: leave them.
- [ ] Clean something in **Media & Downloads**, **Duplicates** and **Large & Old Files**. Click one row, then **Shift**-click another: all rows in between are ticked.
- [ ] **Space Lens → Select…**: move the folder Projects to Quarantine. Documents is refused.
- [ ] Close the window. DocMac stays in the menu bar. **Open DocMac** there brings it back, and so does the Dock.
- [ ] ⌘Q quits it

Then check that everything that must stay is still there, and clean up:

```sh
packaging/docmac/demo.sh check
```

```sh
packaging/docmac/demo.sh remove
```

## 2. On your own files, without deleting

- [ ] Open DocMac from Applications. The first time, macOS stops it, and **Open Anyway** in System Settings works as the picture says.
- [ ] Turn on **Settings → Dry run** first
- [ ] Scan. Locked rows have a lock. Open a few categories and read the files: is there anything you would not want to lose?
- [ ] Press **Allow…** and follow the steps. DocMac reopens, and the locks are gone.
- [ ] **Clean** with Dry run on. It says what it would free, and nothing is gone.
- [ ] Look at every page once. Text fits, nothing is empty that should not be.

## 3. As administrator

Choose an app you can install again: one from a `.pkg`, and one from the App Store.

- [ ] **Uninstaller**: tick both. DocMac says that macOS will ask for a password. Read the list of files: is there anything that is not of these apps?
- [ ] Uninstall. macOS asks once, and names DocMac's reason. Press **Cancel** first: nothing is gone.
- [ ] Do it again with the password. Both apps are gone from Applications.
- [ ] Open an app you can install again, and choose it. The question says that it is open. The button quits it, and the line disappears.
- [ ] Choose one that keeps something running after you quit it, such as Microsoft Teams. The question names what DocMac stops, and nothing of it runs afterwards.
- [ ] If you have an app with a system extension, such as Little Snitch: tick it, and the question says that only Finder can remove it. Press **Cancel**.
- [ ] **Quarantine** shows a locked cleanup. Restore it: macOS asks again, and both apps open as before.
- [ ] Uninstall them again, and delete the locked cleanup for good
- [ ] **Startup**: switch a system-wide service off and on again

If macOS refuses to move an app, note what DocMac says about **App Management**.

## 4. After an update

Only this shows whether macOS keeps the permission. Both builds must be signed with the certificate, not ad hoc.

- [ ] Install a newer build over the old one. Full Disk Access still works.

## Release

When all boxes are ticked, push the tag `docmac-v` and the version, such as `docmac-v1.0.0`.
