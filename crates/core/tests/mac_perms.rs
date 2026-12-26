//! Permissions, on the real lists of a Mac that is thrown away afterwards. Only the runners of GitHub set
//! DOCMAC_ROOT_TEST; do not set it on a Mac that you use.
#![cfg(target_os = "macos")]
use docnux_core::mac::{access, perms::{self, Grant}};
use std::process::Command;

const DB: &str = "Library/Application Support/com.apple.TCC/TCC.db";
/// Two apps that are on every runner.
const A: &str = "com.google.Chrome";
const B: &str = "org.mozilla.firefox";

/// As if the user had said yes. Only this test writes to the lists; DocMac never does.
fn allow(root: bool, service: &str, client: &str, to: &str) {
    let db = if root { format!("/{DB}") } else { format!("{}/{DB}", std::env::var("HOME").unwrap()) };
    let sql = format!("insert or replace into access(service,client,client_type,auth_value,auth_reason,auth_version,indirect_object_identifier_type,indirect_object_identifier,flags) values('kTCCService{service}','{client}',0,2,2,1,0,'{to}',0)");
    let mut c = if root { let mut c = Command::new("sudo"); c.args(["-n", "/usr/bin/sqlite3"]); c } else { Command::new("/usr/bin/sqlite3") };
    assert!(c.arg(db).arg(sql).status().unwrap().success(), "{service} for {client}");
}

#[test]
fn permissions_of_one_app_go_and_the_others_stay() {
    if std::env::var_os("DOCMAC_ROOT_TEST").is_none() { eprintln!("skipped: DOCMAC_ROOT_TEST is not set"); return; }
    assert!(access::refresh(), "this runner has no Full Disk Access");
    for app in [A, B] {
        for s in ["Camera", "Microphone", "SystemPolicyDocumentsFolder", "SystemPolicyDownloadsFolder"] { allow(false, s, app, "UNUSED"); }
        for to in ["com.apple.finder", "com.apple.systemevents"] { allow(false, "AppleEvents", app, to); }
        for s in ["ScreenCapture", "SystemPolicyAllFiles", "Accessibility"] { allow(true, s, app, "UNUSED"); }
    }
    allow(false, "Camera", "org.docmactrial.gone", "UNUSED");
    let of = |v: &[Grant], id: &str| -> Vec<usize> { v.iter().filter(|g| g.client == id).map(|g| g.kind).collect() };
    let v = perms::list().unwrap();
    for g in &v { println!("{:<28} {:<40} free: {} {:?} {:?}", perms::KINDS[g.kind].1, g.name, g.free, g.app, g.targets); }
    assert_eq!(of(&v, A), of(&v, B));
    assert_eq!(of(&v, A).len(), 7);
    assert!(v.iter().filter(|g| g.client == A).all(|g| g.free && g.name == "Google Chrome"));
    assert_eq!(v.iter().find(|g| g.client == A && !g.targets.is_empty()).unwrap().targets.len(), 2);
    // macOS cannot take it back for an app that is gone, or for a program without an identifier
    assert!(v.iter().any(|g| g.client == "org.docmactrial.gone" && !g.free) && v.iter().filter(|g| g.client.starts_with('/')).all(|g| !g.free));
    assert!(!v.iter().any(|g| g.name.contains("sshd-keygen")));

    // one permission, then all of them, and nobody else loses any
    let all = |id: &str| v.iter().filter(|g| g.client == id).cloned().collect::<Vec<_>>();
    assert_eq!(perms::revoke(&all(A)[..1]), [Ok(false)]);
    let now = perms::list().unwrap();
    assert_eq!((of(&now, A), of(&now, B)), (of(&v, A)[1..].to_vec(), of(&v, B)));
    let r = perms::revoke(&all(A));
    assert!(r.iter().all(|x| *x == Ok(false)), "{r:?}");
    let now = perms::list().unwrap();
    assert!(of(&now, A).is_empty());
    assert_eq!(now.iter().filter(|g| g.client != A).collect::<Vec<_>>(), v.iter().filter(|g| g.client != A).collect::<Vec<_>>());

    // whatever a list says, only one app is meant
    let odd = |client: &str| Grant { client: client.into(), ..all(B)[0].clone() };
    for g in [odd(""), odd("/usr/bin/true"), odd("com.a b"), odd(docnux_core::BUNDLE_ID), Grant { free: false, ..odd(B) }] { assert!(perms::revoke(&[g.clone()])[0].is_err(), "{g:?}"); }
    assert_eq!(of(&perms::list().unwrap(), B), of(&v, B));
    let r = perms::revoke(&all(B));
    assert!(r.iter().all(|x| x.is_ok()), "{r:?}");
}
