//! Startup manager: the agents in your own Library, and what apps start in the background for the whole Mac. Login items
//! are left to System Settings, because only macOS may change those.
use crate::mac::{admin, service::{self, Service}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Yours, starts when you log in.
    Agent,
    /// For everyone who logs in to this Mac.
    Everyone,
    /// Starts with the Mac, as administrator. Only an administrator can switch it.
    Daemon,
}

#[derive(Clone, Debug)]
pub struct Entry { pub name: String, pub desc: String, pub id: String, pub kind: Kind, pub enabled: bool, pub system: bool }

pub fn list() -> Vec<Entry> {
    let (mine, system) = (service::disabled(&service::mine()), service::disabled("system"));
    let mut v: Vec<Entry> = [(service::own(), Kind::Agent), (service::AGENTS.into(), Kind::Everyone), (service::DAEMONS.into(), Kind::Daemon)].into_iter().flat_map(|(dir, kind)| {
        let off = if kind == Kind::Daemon { &system } else { &mine };
        service::list(&dir).into_iter().map(move |s| entry(s, kind, off)).collect::<Vec<_>>()
    }).collect();
    v.sort_by(|a, b| b.enabled.cmp(&a.enabled).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

fn entry(s: Service, kind: Kind, off: &[String]) -> Entry {
    let program = s.program.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    // the switch that macOS remembers counts for more than the one in the file
    Entry { name: friendly(&s.label, &program), desc: if program.is_empty() { s.label.clone() } else { program }, enabled: !off.contains(&s.label) && !s.off, id: s.label, kind, system: kind != Kind::Agent }
}

/// "Example" from /Applications/Example.app/…, or else the label.
fn friendly(id: &str, program: &str) -> String {
    program.split('/').find_map(|p| p.strip_suffix(".app")).map(String::from).unwrap_or_else(|| id.to_string())
}

/// macOS remembers this switch itself; the file is not changed. It counts from the next time you log in, or the Mac starts.
pub fn set(e: &Entry, on: bool) -> Result<(), String> {
    if !service::valid(&e.id) { return Err("unknown service".into()); }
    if e.kind == Kind::Daemon {
        let why = format!("DocMac wants to switch {} {}.", if on { "on" } else { "off" }, e.name);
        return admin::call(&admin::Request::Service { label: e.id.clone(), on }, &why).map(|_| ());
    }
    service::launchctl(&[if on { "enable" } else { "disable" }, &format!("{}/{}", service::mine(), e.id)])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert_eq!(friendly("com.example.x", "/Applications/Example.app/Contents/MacOS/x"), "Example");
        assert_eq!(friendly("com.example.x", "/usr/local/bin/x"), "com.example.x");
    }
}
