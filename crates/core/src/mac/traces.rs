//! What browsers and macOS remember of what you did. Only files with names from a fixed list, because passwords, cards
//! and bookmarks are in the same folders. Nothing here is ever picked for you.
use crate::catalog::{rule, subdirs, Cat::Privacy, Filter, Rule, Scope::User, Source};
use crate::paths::home;
use crate::scan::GuardMode;
use super::rules::Known;
use std::path::PathBuf;

/// id, name, folder in Application Support, and the names the browser runs under
const CHROMIUM: &[Known] = &[
    ("chrome", "Google Chrome", "Google/Chrome", &["com.google.chrome", "google chrome"]), ("chromium", "Chromium", "Chromium", &["org.chromium.chromium", "chromium"]),
    ("brave", "Brave", "BraveSoftware/Brave-Browser", &["com.brave.browser", "brave browser"]), ("edge", "Microsoft Edge", "Microsoft Edge", &["com.microsoft.edgemac", "microsoft edge"]),
    ("vivaldi", "Vivaldi", "Vivaldi", &["com.vivaldi.vivaldi", "vivaldi"]), ("opera", "Opera", "com.operasoftware.Opera", &["com.operasoftware.opera", "opera"]),
    ("arc", "Arc", "Arc/User Data", &["company.thebrowser.browser", "arc"]),
];
/// Next to these are "Login Data" (passwords), "Web Data" (cards and addresses) and "Bookmarks", which never go.
const HISTORY: &[&str] = &["History", "History-journal", "History-wal", "History-shm", "Visited Links", "Top Sites", "Top Sites-journal", "Shortcuts", "Shortcuts-journal", "Network Action Predictor", "Network Action Predictor-journal", "Favicons", "Favicons-journal"];
const COOKIES: &[&str] = &["Cookies", "Cookies-journal", "Cookies-wal", "Cookies-shm"];
const TABS: &[&str] = &["Sessions", "Sessions_Encrypted"];

/// "Default" and "Profile 1" hold what one person did. The folders next to them belong to the browser itself.
fn profiles(base: PathBuf) -> Vec<PathBuf> {
    subdirs(base, "").into_iter().filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n == "Default" || n.strip_prefix("Profile ").is_some_and(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())))).collect()
}

pub const RECENT: &str = "recent-items";
const LISTS: &str = "Library/Application Support/com.apple.sharedfilelist";
const EACH: &str = "com.apple.LSSharedFileList.ApplicationRecentDocuments";

/// The lists of the Recent Items menu and of each app. The favourites of Finder are kept in the same folder.
fn recent_items() -> Vec<PathBuf> {
    let base = home().join(LISTS);
    let of = |d: PathBuf| std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).collect::<Vec<_>>();
    [of(base.clone()), of(base.join(EACH))].concat().into_iter().filter(|p| p.strip_prefix(home()).is_ok_and(|r| recent(&r.to_string_lossy().to_lowercase()))).collect()
}

/// Is this one of those lists? `rel` is below the home folder, in lower case.
pub(super) fn recent(rel: &str) -> bool {
    let Some(x) = rel.strip_prefix(&LISTS.to_lowercase()).and_then(|r| r.strip_prefix('/')) else { return false };
    // .sfl2, .sfl3: the number goes up with macOS
    let Some((name, end)) = x.rsplit_once(".sfl") else { return false };
    if end.len() > 1 || !end.bytes().all(|b| b.is_ascii_digit()) { return false; }
    match name.strip_prefix(&EACH.to_lowercase()) {
        Some(app) => app.strip_prefix('/').is_some_and(|a| !a.is_empty() && !a.starts_with('.') && !a.contains('/')),
        None => name.strip_prefix("com.apple.lssharedfilelist.recent").is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase())),
    }
}

/// The program that keeps these lists remembers them. macOS starts it again when something asks for them.
pub fn reread() { let _ = std::process::Command::new("/usr/bin/killall").arg("sharedfilelistd").stderr(std::process::Stdio::null()).status(); }

pub(super) fn rules() -> Vec<Rule> {
    let l = home().join("Library");
    let sup = l.join("Application Support");
    let new = |id: String, name: String, desc: &str, regen, sens| rule(&id, &name, desc, Privacy, User, regen, sens).manual();
    let mut r = vec![];
    for (id, name, dir, procs) in CHROMIUM {
        let base = sup.join(dir);
        let mut at = profiles(base.clone());
        if *id == "opera" { at.push(base); }
        r.push(new(format!("h-{id}"), format!("{name} history"), "Pages you visited, searches and the list of downloads. Downloaded files, bookmarks and passwords stay.", 0.05, 0.8).roots(at.clone()).filter(Filter::Names(HISTORY)).procs(procs));
        let jars = at.iter().flat_map(|p| [p.clone(), p.join("Network")]).filter(|p| p.is_dir()).collect();
        r.push(new(format!("c-{id}"), format!("{name} cookies"), "Websites sign you out and forget your settings.", 0.1, 0.7).roots(jars).filter(Filter::Names(COOKIES)).procs(procs));
        r.push(new(format!("t-{id}"), format!("{name} open tabs"), "The tabs of the last session, so the browser starts without them.", 0.05, 0.6).roots(at).filter(Filter::Names(TABS)).procs(procs));
    }
    let fox: &[&str] = &["org.mozilla.firefox", "firefox"];
    let at = subdirs(sup.join("Firefox/Profiles"), "");
    r.push(new("h-firefox".into(), "Firefox form entries".into(), "What you typed into forms and the search field. Clear the history in Firefox itself, because it shares a file with your bookmarks.", 0.05, 0.7)
        .roots(at.clone()).filter(Filter::Names(&["formhistory.sqlite", "formhistory.sqlite-wal", "formhistory.sqlite-shm", "formhistory.sqlite-journal"])).procs(fox));
    r.push(new("c-firefox".into(), "Firefox cookies".into(), "Websites sign you out and forget your settings.", 0.1, 0.7)
        .roots(at.clone()).filter(Filter::Names(&["cookies.sqlite", "cookies.sqlite-wal", "cookies.sqlite-shm", "cookies.sqlite-journal"])).procs(fox));
    r.push(new("t-firefox".into(), "Firefox open tabs".into(), "The tabs of the last session, so the browser starts without them.", 0.05, 0.6)
        .roots(at).filter(Filter::Names(&["sessionstore.jsonlz4", "sessionstore-backups"])).procs(fox));
    // iCloud brings back what is deleted from outside of Safari
    r.push(new("h-safari".into(), "Safari history".into(), "DocMac only shows this. Clear it in Safari: History, then Clear History.", 0.0, 1.0)
        .roots(vec![l.join("Safari")]).filter(Filter::Names(&["History.db", "History.db-wal", "History.db-shm"])).view().locked());
    let lists = home().join(LISTS);
    r.push(new(RECENT.into(), "Recent items".into(), "The lists of apps, documents and servers you opened last. The files themselves stay, and so do your favourites in Finder.", 0.1, 0.5)
        .special(Source::Found { roots: vec![lists.clone(), lists.join(EACH)], find: recent_items, guard: GuardMode::Child }).locked());
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_lists_of_what_was_opened() {
        let at = |s: &str| recent(&format!("{LISTS}/{s}").to_lowercase());
        for yes in ["com.apple.LSSharedFileList.RecentApplications.sfl3", "com.apple.LSSharedFileList.RecentDocuments.sfl2", "com.apple.LSSharedFileList.RecentServers.sfl4", "com.apple.LSSharedFileList.ApplicationRecentDocuments/com.apple.textedit.sfl3"] { assert!(at(yes), "{yes}"); }
        for no in ["com.apple.LSSharedFileList.FavoriteItems.sfl3", "com.apple.LSSharedFileList.FavoriteVolumes.sfl3", "com.apple.LSSharedFileList.ProjectsItems.sfl3", "com.apple.LSSharedFileList.TopSidebarSection.sfl3", "",
            "com.apple.LSSharedFileList.ApplicationRecentDocuments", "com.apple.LSSharedFileList.ApplicationRecentDocuments/", "com.apple.LSSharedFileList.ApplicationRecentDocuments/a/b.sfl3", "com.apple.LSSharedFileList.ApplicationRecentDocuments/.sfl3",
            "com.apple.LSSharedFileList.Recent.sfl3", "com.apple.LSSharedFileList.RecentDocuments", "com.apple.LSSharedFileList.RecentDocuments.sfl3/x", "com.apple.LSSharedFileList.Recent/../FavoriteItems.sfl3"] { assert!(!at(no), "{no}"); }
        assert!(!recent("library/application support/com.apple.sharedfilelist2/com.apple.lssharedfilelist.recentdocuments.sfl3"));
    }
}
