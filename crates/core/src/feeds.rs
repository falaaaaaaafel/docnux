//! What the maker of an app says about its newest version, and whether that is newer than the one here. All of it comes
//! from the internet, so nothing in it is trusted: it is only read, compared and shown.
use quick_xml::{events::{BytesStart, Event}, Reader, XmlVersion};
use std::cmp::Ordering;

/// The Mac that would have to run it.
pub struct Host { pub os: String, pub darwin: String, pub arm: bool }

#[derive(Clone, Copy, PartialEq)]
enum Sort { Number, Text, Mark }
fn sort(c: char) -> Sort { if c.is_ascii_digit() { Sort::Number } else if c.is_alphabetic() { Sort::Text } else { Sort::Mark } }

/// "1.10b2" is 1, ., 10, b, 2. What follows a dash does not count.
fn parts(v: &str) -> Vec<(Sort, String)> {
    let mut out: Vec<(Sort, String)> = vec![];
    for c in v.trim().chars().take_while(|c| *c != '-') {
        let s = sort(c);
        match out.last_mut() { Some((l, t)) if *l == s && s != Sort::Mark => t.push(c), _ => out.push((s, c.into())) }
    }
    // 1.0 is the same as 1.0.0, and as 1.0b1 is older than both, only zeros at the end of the numbers may go
    let n = out.iter().take_while(|p| p.0 != Sort::Text).count();
    let mut keep = n;
    while keep >= 2 && out[keep - 1].0 == Sort::Number && out[keep - 1].1.bytes().all(|b| b == b'0') && out[keep - 2].0 == Sort::Mark { keep -= 2; }
    out.drain(keep..n);
    out
}

/// Which of two versions is the newer one, in the way of Sparkle, the updater inside most Mac apps.
pub fn compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (parts(a), parts(b));
    let number = |s: &str| { let s = s.trim_start_matches('0'); (s.len(), s.to_string()) };
    for (x, y) in a.iter().zip(&b) {
        let o = match (x.0, y.0) {
            (Sort::Number, Sort::Number) => number(&x.1).cmp(&number(&y.1)),
            (Sort::Text, Sort::Text) => x.1.cmp(&y.1),
            (Sort::Mark, Sort::Mark) => Ordering::Equal,
            // 1.0b is older than 1.0.1
            (Sort::Text, _) => Ordering::Less,
            (_, Sort::Text) => Ordering::Greater,
            (Sort::Number, Sort::Mark) => Ordering::Greater,
            (Sort::Mark, Sort::Number) => Ordering::Less,
        };
        if o != Ordering::Equal { return o; }
    }
    // the rest of the longer one: 1.0b1 is older than 1.0, and 1.0.1 is newer
    let n = a.len().min(b.len());
    match (a.get(n), b.get(n)) {
        (Some(x), _) => if x.0 == Sort::Text { Ordering::Less } else { Ordering::Greater },
        (_, Some(y)) => if y.0 == Sort::Text { Ordering::Greater } else { Ordering::Less },
        _ => Ordering::Equal,
    }
}
fn newer(a: &str, b: &str) -> bool { compare(a, b) == Ordering::Greater }

/// A version as it may be shown: short, and nothing but the signs of a version.
fn plain(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && s.len() <= 40 && s.contains(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_alphanumeric() || " .,+-_()".contains(c))).then(|| s.to_string())
}

#[derive(Default)]
struct Offer { version: String, show: String, channel: String, min: String, max: String, needs: String, os: String }

/// The list that Sparkle reads. `have` is the build number of the app that is here. Gives what to show.
pub fn sparkle(xml: &str, have: &str, h: &Host) -> Option<String> {
    let mut best: Option<Offer> = None;
    // names of the open elements, without what stands before the colon
    let mut open: Vec<String> = vec![];
    let mut now = Offer::default();
    let mut r = Reader::from_str(xml);
    let start = |e: &BytesStart, open: &[String], now: &mut Offer| {
        let name = e.local_name().as_ref().to_string();
        if open == ["rss", "channel"] && name == "item" { *now = Offer::default(); }
        // not one of the small steps from a certain version, which are deeper
        if open == ["rss", "channel", "item"] && name == "enclosure" {
            for a in e.attributes().with_checks(false).flatten() {
                let Ok(v) = a.normalized_value(XmlVersion::Implicit1_0) else { continue };
                match a.key.as_ref() { "sparkle:version" => now.version = v.into(), "sparkle:shortVersionString" => now.show = v.into(), "sparkle:os" => now.os = v.into(), _ => {} }
            }
        }
        name
    };
    loop {
        match r.read_event().ok()? {
            Event::Start(e) => { let n = start(&e, &open, &mut now); if open.len() >= 64 { return None; } open.push(n); }
            Event::Empty(e) => { start(&e, &open, &mut now); }
            Event::End(_) => {
                open.pop();
                if open != ["rss", "channel"] || now.version.is_empty() { continue; }
                let o = std::mem::take(&mut now);
                // no version is that long, and there can be very many of them
                if [&o.version, &o.min, &o.max].iter().any(|v| v.len() > 100) { continue; }
                let fits = o.channel.trim().is_empty() && (o.os.is_empty() || o.os == "macos") && (o.min.trim().is_empty() || compare(&h.os, &o.min).is_ge())
                    && (o.max.trim().is_empty() || compare(&h.os, &o.max).is_le()) && (h.arm || !o.needs.contains("arm64"));
                if fits && best.as_ref().map_or(true, |b| newer(&o.version, &b.version)) { best = Some(o); }
            }
            Event::Text(e) => text(&open, &mut now, &e.xml_content(XmlVersion::Implicit1_0)),
            Event::CData(e) => text(&open, &mut now, &e.xml_content(XmlVersion::Implicit1_0)),
            Event::Eof => break,
            _ => {}
        }
    }
    let b = best.filter(|b| newer(&b.version, have))?;
    plain(&b.show).or_else(|| plain(&b.version))
}
fn text(open: &[String], now: &mut Offer, t: &str) {
    let [a, b, c, name] = open else { return };
    if a != "rss" || b != "channel" || c != "item" { return; }
    match name.as_str() {
        "version" => now.version += t.trim(), "shortVersionString" => now.show += t.trim(), "channel" => now.channel += t,
        "minimumSystemVersion" => now.min += t.trim(), "maximumSystemVersion" => now.max += t.trim(), "hardwareRequirements" => now.needs += t, _ => {}
    }
}

/// The lines "name: value" of a simple settings file, without those that belong to another line.
fn line<'a>(yml: &'a str, name: &str) -> Option<&'a str> {
    yml.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')).map(|v| v.split(" #").next().unwrap_or("").trim().trim_matches(['"', '\''])).filter(|v| !v.is_empty())
}

/// Where an app made with Electron looks for news, from its file app-update.yml.
pub fn electron_feed(yml: &str) -> Option<String> {
    let word = |n: &str| line(yml, n).filter(|v| v.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)));
    let file = match line(yml, "channel") { None => "latest-mac.yml".to_string(), Some(_) => format!("{}-mac.yml", word("channel")?) };
    let path = || match line(yml, "path") { None => Some(String::new()), Some(p) => p.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c)).then(|| format!("/{}", p.trim_matches('/'))) };
    // something of its own, or for members only
    if ["token", "host", "endpoint", "accelerate"].iter().any(|n| line(yml, n).is_some()) || line(yml, "private") == Some("true") { return None; }
    let at = match line(yml, "provider")? {
        "generic" => line(yml, "url").filter(|u| u.starts_with("https://") && !u.contains(['?', '#', '$', ' ', '"', '\\']))?.trim_end_matches('/').to_string(),
        "github" => format!("https://github.com/{}/{}/releases/latest/download", word("owner")?, word("repo")?),
        "s3" => { let b = word("bucket").filter(|b| !b.contains('.'))?; if line(yml, "region").is_some_and(|r| r.starts_with("cn-")) { return None; } format!("https://{b}.s3.amazonaws.com{}", path()?) }
        "spaces" => format!("https://{}.{}.digitaloceanspaces.com{}", word("name")?, word("region")?, path()?),
        _ => return None,
    };
    Some(format!("{at}/{file}"))
}

/// The answer to that.
pub fn electron(yml: &str, have: &str, h: &Host) -> Option<String> {
    let v = plain(line(yml, "version")?)?;
    // a test version is not for everyone, and neither is one that only some get so far
    if v.contains('-') || line(yml, "stagingPercentage").is_some_and(|p| p.parse::<f32>().map_or(true, |p| p < 100.0)) { return None; }
    if line(yml, "minimumSystemVersion").is_some_and(|m| compare(&h.darwin, m).is_lt()) { return None; }
    newer(&v, have).then_some(v)
}

/// The answer of the App Store about the app `id`: the version, and the number of its page.
pub fn store(json: &str, id: &str, have: &str, h: &Host) -> Option<(String, u64)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let r = v["results"].as_array()?.iter().find(|r| r["kind"] == "mac-software" && r["bundleId"].as_str().is_some_and(|b| b.eq_ignore_ascii_case(id)))?;
    if r["minimumOsVersion"].as_str().is_some_and(|m| compare(&h.os, m).is_lt()) { return None; }
    let to = plain(r["version"].as_str()?)?;
    newer(&to, have).then_some((to, r["trackId"].as_u64()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mac() -> Host { Host { os: "15.6.1".into(), darwin: "24.6.0".into(), arm: true } }

    #[test]
    fn versions() {
        for (a, b) in [("1.0", "1.0.1"), ("1.9", "1.10"), ("1.0b1", "1.0"), ("1.0b1", "1.0b2"), ("1.0a3", "1.0b1"), ("1.0", "1.1b1"), ("9", "10"), ("20240101", "20240102"), ("1.0b", "1.0.1"), ("", "1"), ("1.0b1", "1.0.0")] {
            assert_eq!((compare(a, b), compare(b, a)), (Ordering::Less, Ordering::Greater), "{a} {b}");
        }
        for (a, b) in [("1.0", "1.0.0"), ("1", "1.0"), ("1.02", "1.2"), ("1.0-beta", "1.0"), (" 2.1 ", "2.1"), ("", ""), ("0", "0.0"), ("99999999999999999999999", "99999999999999999999999")] {
            assert_eq!((compare(a, b), compare(b, a)), (Ordering::Equal, Ordering::Equal), "{a} {b}");
        }
        assert_eq!(compare("100000000000000000000000", "99999999999999999999999"), Ordering::Greater);
        for bad in ["", "abc", "1\n2", "<b>1</b>", "1/2", &"1".repeat(41)] { assert_eq!(plain(bad), None, "{bad}"); }
    }

    fn feed(items: &str) -> String { format!(r#"<?xml version="1.0" encoding="utf-8"?><rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle"><channel><title>News 9.9</title><sparkle:version>999</sparkle:version>{items}</channel></rss>"#) }
    fn item(s: &str) -> String { format!("<item><title>x</title>{s}<enclosure url=\"https://example.com/a.zip\" length=\"1\"/></item>") }

    #[test]
    fn the_list_of_sparkle() {
        let ask = |x: &str| sparkle(&feed(x), "100", &mac());
        // the version as an element, and as an attribute
        assert_eq!(ask(&item("<sparkle:version>101</sparkle:version><sparkle:shortVersionString> 2.0 </sparkle:shortVersionString>")).as_deref(), Some("2.0"));
        assert_eq!(ask(r#"<item><enclosure url="u" sparkle:version="102" sparkle:shortVersionString="2.1"></enclosure></item>"#).as_deref(), Some("2.1"));
        assert_eq!(ask(&item("<sparkle:version><![CDATA[103]]></sparkle:version>")).as_deref(), Some("103"));
        // the highest, wherever it stands
        assert_eq!(ask(&["101", "120", "119"].map(|v| item(&format!("<sparkle:version>{v}</sparkle:version>"))).concat()).as_deref(), Some("120"));
        // the same or an older one, a test channel, another macOS, another Mac, another system
        for not in ["<sparkle:version>100</sparkle:version>", "<sparkle:version>99</sparkle:version>", "<sparkle:version>200</sparkle:version><sparkle:channel>beta</sparkle:channel>",
            "<sparkle:version>200</sparkle:version><sparkle:minimumSystemVersion>26.0</sparkle:minimumSystemVersion>", "<sparkle:version>200</sparkle:version><sparkle:maximumSystemVersion>14.99</sparkle:maximumSystemVersion>", ""] { assert_eq!(ask(&item(not)), None, "{not}"); }
        assert_eq!(ask(r#"<item><enclosure url="u" sparkle:version="102" sparkle:os="windows"/></item>"#), None);
        let arm = feed(&item("<sparkle:version>200</sparkle:version><sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements>"));
        assert_eq!(sparkle(&arm, "100", &mac()).as_deref(), Some("200"));
        assert_eq!(sparkle(&arm, "100", &Host { arm: false, ..mac() }), None);
        // the steps from one version to the next are no versions of their own
        assert_eq!(ask(&item(r#"<sparkle:version>100</sparkle:version><sparkle:deltas><enclosure url="d" sparkle:version="300" sparkle:deltaFrom="99"/></sparkle:deltas>"#)), None);
        // nothing that a page of an app maker could do harm with
        assert_eq!(ask(&item("<sparkle:version>200</sparkle:version><sparkle:shortVersionString>&lt;b&gt;</sparkle:shortVersionString>")).as_deref(), Some("200"));
        // a list that would take hours to compare
        let long = "9".repeat(4 << 20);
        let many = item("<sparkle:version>1</sparkle:version>").repeat(20_000);
        assert_eq!(ask(&(item(&format!("<sparkle:version>{long}</sparkle:version>")) + &many)), None);
        for bad in ["", "not xml", "<html><body>404</body></html>", "<rss><channel><item>", &"<a>".repeat(5000)] { assert_eq!(sparkle(bad, "1", &mac()), None); }
        assert_eq!(sparkle(r#"<!DOCTYPE x [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;">]><rss><channel><item><version>&b;</version></item></channel></rss>"#, "1", &mac()), None);
    }

    #[test]
    fn apps_made_with_electron() {
        let at = |y: &str| electron_feed(y);
        assert_eq!(at("provider: generic\nurl: https://example.com/dl/\nupdaterCacheDirName: x\n").as_deref(), Some("https://example.com/dl/latest-mac.yml"));
        assert_eq!(at("provider: 'generic'\nurl: \"https://example.com/dl\"\nchannel: stable\n").as_deref(), Some("https://example.com/dl/stable-mac.yml"));
        assert_eq!(at("owner: me\nrepo: my.app\nprovider: github\n").as_deref(), Some("https://github.com/me/my.app/releases/latest/download/latest-mac.yml"));
        assert_eq!(at("provider: s3\nbucket: app-dl\npath: /mac/\n").as_deref(), Some("https://app-dl.s3.amazonaws.com/mac/latest-mac.yml"));
        for not in ["", "provider: generic\nurl: http://example.com\n", "provider: generic\nurl: file:///etc\n", "provider: github\nowner: ../x\nrepo: y\n", "provider: github\nowner: x\nrepo: y\nprivate: true\n", "provider: keygen\n",
            "provider: s3\nbucket: a.b\n", "provider: generic\nurl: https://example.com/${arch}\n", "provider: generic\nurl: https://example.com\nchannel: ../x\n", "provider: github\n  owner: x\n  repo: y\n"] { assert_eq!(at(not), None, "{not}"); }
        let ask = |y: &str| electron(y, "1.4.0", &mac());
        assert_eq!(ask("version: 1.5.0\nfiles:\n  - url: a.zip\n    version: 9\npath: a.zip\nreleaseDate: '2026-01-01'\n").as_deref(), Some("1.5.0"));
        for not in ["version: 1.4.0\n", "version: 1.3.9\n", "version: 2.0.0-beta.1\n", "version: 1.5.0\nstagingPercentage: 10\n", "version: 1.5.0\nminimumSystemVersion: 25.0.0\n", "files:\n  version: 9\n", "<html>"] { assert_eq!(ask(not), None, "{not}"); }
        assert_eq!(ask("version: 1.5.0\nstagingPercentage: 100\nminimumSystemVersion: 22.0.0\n").as_deref(), Some("1.5.0"));
    }

    #[test]
    fn answers_of_the_app_store() {
        let j = |kind: &str, v: &str, min: &str| format!(r#"{{"resultCount":1,"results":[{{"kind":"{kind}","bundleId":"com.Example.App","version":"{v}","minimumOsVersion":"{min}","trackId":123}}]}}"#);
        let ask = |s: &str| store(s, "com.example.app", "3.1", &mac());
        assert_eq!(ask(&j("mac-software", "3.2", "13.0")), Some(("3.2".into(), 123)));
        for not in [j("software", "3.2", "13.0"), j("mac-software", "3.1", "13.0"), j("mac-software", "3.2", "26.0"), r#"{"resultCount":0,"results":[]}"#.into(), "".into(), "[]".into()] { assert_eq!(ask(&not), None, "{not}"); }
        assert_eq!(store(&j("mac-software", "3.2", "13.0"), "com.example.other", "3.1", &mac()), None);
    }
}
