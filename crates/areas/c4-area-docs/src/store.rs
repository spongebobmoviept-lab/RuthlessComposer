//! What is kept on this computer: the list, the help's contents, every guide somebody opened with
//! its words, and the person's own notes. All of it in the data folder of the program.

use crate::help::Help;
use crate::list::List;
use c4_ctx::{AreaResult, Ctx};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One guide on this computer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub title: String,
    pub kind: String,
    /// `pdf`, `html`, `markdown` or `text`.
    pub format: String,
    pub revision: String,
    /// The name of its file in `files`.
    pub file: String,
    pub pages: usize,
    pub bytes: u64,
    /// When it was fetched, in seconds.
    pub on: i64,
    /// The address that gave it.
    pub from: String,
}

/// A guide the maker's site has although its list does not name it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Unlisted {
    pub kind: String,
    pub format: String,
    pub revision: String,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Looked {
    pub on: i64,
    pub found: Vec<Unlisted>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub saved: BTreeMap<String, Saved>,
    /// A short address and the guide it leads to.
    pub same: BTreeMap<String, String>,
    /// Products whose unlisted guides were looked for.
    pub looked: BTreeMap<String, Looked>,
    /// The name of the device a note is about. The note itself is a file of its own.
    pub notes: BTreeMap<String, String>,
}
/// The person's own note on a model.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Note {
    pub key: String,
    pub about: String,
    pub text: String,
}
impl Kept {
    /// The guide behind a name: short addresses lead to the real one.
    pub fn real<'a>(&'a self, id: &'a str) -> &'a str {
        self.same.get(id).map(String::as_str).unwrap_or(id)
    }
}

/// Changes of the index come one after the other.
static TURN: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
}

fn load<T: DeserializeOwned>(at: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(at).ok()?).ok()
}
/// Written beside it first, so that a power cut never leaves half a file.
fn write(at: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = at.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut new = at.as_os_str().to_owned();
    new.push(".new");
    std::fs::write(&new, bytes)?;
    std::fs::rename(&new, at)
}

/// A name as part of a file name: small letters, digits and dashes.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 80 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

impl Store {
    pub fn of(ctx: &Ctx) -> AreaResult<Store> {
        Ok(Store { dir: ctx.data_dir(crate::KEY)? })
    }
    pub fn list(&self) -> Option<List> {
        load(&self.dir.join("list.json"))
    }
    pub fn has_list(&self) -> bool {
        self.dir.join("list.json").is_file()
    }
    pub fn put_list(&self, l: &List) -> AreaResult<()> {
        Ok(write(&self.dir.join("list.json"), &serde_json::to_vec(l)?)?)
    }
    pub fn help(&self) -> Option<Help> {
        load(&self.dir.join("help.json"))
    }
    pub fn put_help(&self, h: &Help) -> AreaResult<()> {
        Ok(write(&self.dir.join("help.json"), &serde_json::to_vec(h)?)?)
    }
    pub fn kept(&self) -> Kept {
        load(&self.dir.join("kept.json")).unwrap_or_default()
    }
    pub fn change<T>(&self, f: impl FnOnce(&mut Kept) -> T) -> AreaResult<T> {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut k = self.kept();
        let out = f(&mut k);
        write(&self.dir.join("kept.json"), &serde_json::to_vec(&k)?)?;
        Ok(out)
    }

    pub fn path(&self, s: &Saved) -> PathBuf {
        self.dir.join("files").join(&s.file)
    }
    fn words_path(&self, s: &Saved) -> PathBuf {
        self.dir.join("files").join(format!("{}.words", s.file))
    }
    /// Keep a guide and its words, page by page.
    pub fn keep(&self, id: &str, mut s: Saved, bytes: &[u8], words: &[String]) -> AreaResult<Saved> {
        use sha2::Digest;
        let end = match s.format.as_str() {
            "markdown" => "md",
            "text" => "txt",
            f => f,
        };
        let name = slug(&s.title);
        s.file = format!("{}-{}.{end}", if name.is_empty() { "guide" } else { &name }, hex::encode(&sha2::Sha256::digest(id)[..4]));
        s.bytes = bytes.len() as u64;
        s.pages = words.len().max(1);
        write(&self.path(&s), bytes)?;
        write(&self.words_path(&s), words.join("\u{c}").as_bytes())?;
        let old = self.change(|k| k.saved.insert(id.to_string(), s.clone()))?;
        // A guide that got another name leaves its old file behind.
        if let Some(o) = old.filter(|o| o.file != s.file && !o.file.is_empty()) {
            let _ = std::fs::remove_file(self.path(&o));
            let _ = std::fs::remove_file(self.words_path(&o));
        }
        Ok(s)
    }
    /// The words of a kept guide, page by page.
    pub fn words(&self, s: &Saved) -> Vec<String> {
        std::fs::read_to_string(self.words_path(s)).map(|t| t.split('\u{c}').map(str::to_string).collect()).unwrap_or_default()
    }
    /// The guide itself is still where it was put.
    pub fn there(&self, s: &Saved) -> bool {
        self.path(s).is_file()
    }
    pub fn forget(&self, id: &str) -> AreaResult<bool> {
        let gone = self.change(|k| k.saved.remove(id))?;
        if let Some(s) = &gone {
            let _ = std::fs::remove_file(self.path(s));
            let _ = std::fs::remove_file(self.words_path(s));
        }
        Ok(gone.is_some())
    }

    fn note_path(&self, key: &str) -> PathBuf {
        self.dir.join("notes").join(format!("{key}.md"))
    }
    pub fn note(&self, key: &str) -> Option<(String, i64)> {
        let at = self.note_path(key);
        let on = std::fs::metadata(&at).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
        Some((std::fs::read_to_string(at).ok()?, on))
    }
    /// No text: no note. `about`: the name of the device, empty when it is not known.
    pub fn put_note(&self, key: &str, about: &str, text: &str) -> AreaResult<()> {
        let at = self.note_path(key);
        let named = self.kept().notes.get(key).cloned();
        if !text.trim().is_empty() {
            write(&at, text.as_bytes())?;
            if !about.is_empty() && named.as_deref() != Some(about) {
                self.change(|k| k.notes.insert(key.to_string(), about.to_string()))?;
            }
            return Ok(());
        }
        if named.is_some() {
            self.change(|k| k.notes.remove(key))?;
        }
        match std::fs::remove_file(at) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
    /// Every note, also one that somebody put into the folder by hand.
    pub fn notes(&self) -> Vec<Note> {
        let names = self.kept().notes;
        let mut out: Vec<Note> = std::fs::read_dir(self.dir.join("notes"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let key = e.file_name().to_string_lossy().strip_suffix(".md")?.to_string();
                let about = names.get(&key).cloned().unwrap_or_else(|| key.replace('-', " "));
                Some(Note { text: std::fs::read_to_string(e.path()).ok()?, key, about })
            })
            .collect();
        out.sort_by_key(|n| n.about.to_lowercase());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_and_forgotten() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store { dir: tmp.path().to_path_buf() };
        let g = Saved { title: "Example 5 / Installation Guide".into(), format: "pdf".into(), ..Default::default() };
        let a = s.keep("guide/example-5/installation-guide", g.clone(), b"%PDF", &["one".into(), "two".into()]).unwrap();
        assert!(a.file.starts_with("example-5-installation-guide-") && a.file.ends_with(".pdf"), "{}", a.file);
        assert_eq!((a.pages, a.bytes, s.words(&a)), (2, 4, vec!["one".to_string(), "two".to_string()]));
        // A better title moves the file and leaves nothing behind.
        let b = s.keep("guide/example-5/installation-guide", Saved { title: "Example 5 Guide".into(), ..g }, b"%PDF", &["one".into()]).unwrap();
        assert!(s.there(&b) && !s.there(&a));
        assert_eq!(std::fs::read_dir(tmp.path().join("files")).unwrap().count(), 2);
        assert!(s.forget("guide/example-5/installation-guide").unwrap());
        assert!(!s.forget("guide/example-5/installation-guide").unwrap());
        assert_eq!((std::fs::read_dir(tmp.path().join("files")).unwrap().count(), s.kept().saved.len()), (0, 0));
    }

    #[test]
    fn notes_are_plain_files() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store { dir: tmp.path().to_path_buf() };
        assert!(s.note("example-5").is_none() && s.notes().is_empty());
        s.put_note("example-5", "", "Hold **ID**").unwrap();
        assert_eq!(s.notes()[0].about, "example 5");
        s.put_note("example-5", "Example 5", "Hold **ID** for 10 seconds").unwrap();
        assert_eq!(std::fs::read_to_string(tmp.path().join("notes/example-5.md")).unwrap(), "Hold **ID** for 10 seconds");
        assert_eq!(s.notes(), [Note { key: "example-5".into(), about: "Example 5".into(), text: "Hold **ID** for 10 seconds".into() }]);
        s.put_note("example-5", "Example 5", " \n").unwrap();
        s.put_note("example-5", "", "").unwrap();
        assert!(s.kept().notes.is_empty());
        assert!(s.note("example-5").is_none());
        assert_eq!((slug("Control4 C4-L-KCB / Ü"), slug("../../x")), ("control4-c4-l-kcb".to_string(), "x".to_string()));
    }
}
