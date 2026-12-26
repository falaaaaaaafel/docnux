# Testing DocMac before a release

GitHub runs the automatic tests on Apple silicon and Intel. This list is for a person with a real Mac. Stop and report if anything differs. [Packaging](../README.md#docmac)

Get the DMG from the **DocMac** run on the pull request or commit (**Checks → DocMac → Artifacts**). Unzip it, open it, and drag DocMac to Applications.

## 1. On a made-up home folder

Nothing of yours is in reach here. In a clone of this repository:

```sh
packaging/docmac/demo.sh
```

- [ ] DocMac opens on “DocMac demo” files, and the icon is in the Dock and in the menu bar
- [ ] **Smart Care → Start scan** shows five cards. Only Cleanup has a tick. Each **Review** opens the right page, and the arrow or the sidebar leads back.
- [ ] **Review** of Cleanup: iPhone backups and Messages have an eye and no checkbox. Tick what you like, go back, tick **Files** as well, and press **Run**. The window at the end names each part, and no error appears.
- [ ] **System Junk → Select all**, then **Clean**. No error appears.
- [ ] Right-click a row, choose **Always leave alone**, and scan again: it is gone. **Settings → Ignore list** brings it back.
- [ ] **Quarantine** has the cleanup. Restore it, then scan again: the restored files are back in the list.
- [ ] **Uninstaller**: search for “Demo” and look at **Radio Demo**. Its folder “Radio Demo” is listed, but not ticked.
- [ ] Press **Select all** and uninstall the four apps with one question
- [ ] Restore them in **Quarantine**, then **Reset** only Paint Demo. The app is still there, its data is in Quarantine.
- [ ] **Uninstaller → Leftovers** shows “demogone” files, and nothing is ticked. Other leftovers there are real ones: leave them.
- [ ] Clean something in **Media & Downloads**, **Duplicates** and **Large & Old Files**. Click one row, then **Shift**-click another: all rows in between are ticked.
- [ ] **Duplicates → Similar photos** finds nothing wrong, and nothing is ticked
- [ ] **Space Lens → Select…**: move the folder Projects to Quarantine. Documents is refused.
- [ ] Close the window. DocMac stays in the menu bar. **Open DocMac** there brings it back, and so does the Dock.
- [ ] The menu shows processor, memory, disk and network, and they change while it is open. Its text next to the icon follows **Settings → Menu bar**.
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
- [ ] **Privacy → Permissions** lists your apps. Compare two of them with System Settings.
- [ ] **Updates** lists what waits, and the line below the title says how many apps cannot be checked. Compare one with the app itself.
- [ ] **Uninstaller → Plug-ins** and sorting by **Maker** and **Source** look right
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
- [ ] **Maintenance**: run all three. macOS asks once, and the window at the end says what each did. Searching with Spotlight works again after a while.
- [ ] **System Junk**: tick **System caches** and **System logs**, and clean. macOS asks once. They are in the locked Quarantine, and go back from there.
- [ ] Drag an app you can install again to the Trash. Within two minutes DocMac says what it left behind. Put the app back, and the message does not come again.

If macOS refuses to move an app, note what DocMac says about **App Management**.

## 4. After an update

Only this shows whether macOS keeps the permission. Both builds must be signed with the certificate of DocMac. The page of a build on GitHub says which one it used.

- [ ] Install a newer build over the old one. Full Disk Access still works.

## Release

When all boxes are ticked, push the tag `docmac-v` and the version, such as `docmac-v1.0.0`.
