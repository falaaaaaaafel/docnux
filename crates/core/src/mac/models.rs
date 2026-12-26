//! Models that Ollama downloaded. They share their files with each other, so DocMac only shows what each one takes up.
use crate::paths::home;
use std::path::{Path, PathBuf};

fn dir() -> PathBuf { home().join(".ollama/models/manifests") }

/// One file for each model and tag: `registry.ollama.ai/library/llama3.2/3b`.
pub fn ollama() -> Vec<PathBuf> {
    fn go(d: &Path, depth: u8, v: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(t) = e.file_type() else { continue };
            if e.file_name().to_string_lossy().starts_with('.') { continue; }
            if t.is_dir() && depth > 0 { go(&e.path(), depth - 1, v); } else if t.is_file() { v.push(e.path()); }
        }
    }
    let mut v = vec![];
    go(&dir(), 5, &mut v);
    v
}

/// The name you give to `ollama rm`.
pub fn name(p: &Path) -> Option<String> { name_in(&dir(), p) }
fn name_in(dir: &Path, p: &Path) -> Option<String> {
    let rel = p.strip_prefix(dir).ok()?.to_string_lossy().into_owned();
    let (model, tag) = rel.rsplit_once('/')?;
    let model = model.strip_prefix("registry.ollama.ai/").unwrap_or(model);
    Some(format!("{}:{tag}", model.strip_prefix("library/").unwrap_or(model)))
}

/// The size of everything the model is made of.
pub fn bytes(p: &Path) -> Option<u64> { bytes_of(&std::fs::read_to_string(p).ok()?) }
fn bytes_of(s: &str) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_str(s).ok()?;
    let size = |x: &serde_json::Value| x["size"].as_u64().unwrap_or(0);
    Some(v["layers"].as_array()?.iter().map(size).fold(size(&v["config"]), u64::saturating_add))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_sizes() {
        let d = Path::new("/m");
        assert_eq!(name_in(d, Path::new("/m/registry.ollama.ai/library/llama3.2/3b")).unwrap(), "llama3.2:3b");
        assert_eq!(name_in(d, Path::new("/m/registry.ollama.ai/me/mine/latest")).unwrap(), "me/mine:latest");
        assert_eq!(name_in(d, Path::new("/m/hf.co/x/y-GGUF/Q4")).unwrap(), "hf.co/x/y-GGUF:Q4");
        assert_eq!(bytes_of(r#"{"config":{"size":10},"layers":[{"size":200},{"size":3}]}"#), Some(213));
        assert_eq!(bytes_of("{}"), None);
    }
}
