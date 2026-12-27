//! Installed versions: put a new one next to the old one, switch, go back.
//!
//! ```text
//! <data>/c4composer/app/choice            use=0.2.0  back=0.1.0  trial=yes  builtin=0.1.0
//! <data>/c4composer/app/versions/0.2.0/app/composer-app
//! ```
//! The small launcher (`package/launcher`) reads `choice` and starts that version. A new version is
//! on trial until it has run for a while: if it stops with an error before that, the launcher goes
//! back to the old one by itself. The version that came with the package is never touched.
use crate::github::{Asset, Release};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const BUILT_IN: &str = "built-in";
/// Digits and dots only: it becomes the name of a folder.
pub fn number(v: &str) -> Option<[u32; 3]> { let mut p = v.split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit()))); let n = [p.next()??, p.next()??, p.next()??]; p.next().is_none().then_some(n) }
pub fn platform() -> String { format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH) }
pub fn file_name(version: &str) -> String { format!("composer-{version}-{}.tar.gz", platform()) }
pub const SUMS: &str = "SHA256SUMS";
/// Releases newer than this one that have a file for this computer, newest first.
pub fn newer(all: &[Release], than: &str) -> Vec<Release> {
    let Some(me) = number(than) else { return vec![] };
    let mut v: Vec<Release> = all.iter().filter(|r| number(&r.version).is_some_and(|n| n > me)).cloned().collect();
    v.sort_by_key(|r| std::cmp::Reverse(number(&r.version)));
    v
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice { pub using: String, pub back: String, pub trial: bool, pub failed: String, pub builtin: String, /** The launcher of the installed package, which the choice is made for. Read by package/launcher. */ pub home: String, /** What the launcher knows of the launcher that came with a version: "<version> began <sum>", "ok" or "bad". */ pub launcher: String }
/// The launcher that started this program. A path that does not fit in one line of the choice is not kept.
fn me() -> Option<String> { std::env::var("COMPOSER_LAUNCHER").ok().filter(|p| !p.is_empty() && !p.contains(['\n', '\r'])) }
#[derive(Clone)]
pub struct Versions(pub PathBuf);
impl Versions {
    pub fn choice(&self) -> Choice {
        let mut c = Choice::default();
        for l in std::fs::read_to_string(self.0.join("choice")).unwrap_or_default().lines() {
            let Some((k, v)) = l.split_once('=') else { continue };
            match k { "use" => c.using = v.into(), "back" => c.back = v.into(), "trial" => c.trial = v == "yes", "failed" => c.failed = v.into(), "builtin" => c.builtin = v.into(), "home" => c.home = v.into(), "launcher" => c.launcher = v.into(), _ => {} }
        }
        c
    }
    fn write(&self, c: &Choice) -> std::io::Result<()> { crate::disk::write_private(&self.0.join("choice"), format!("use={}\nback={}\ntrial={}\nfailed={}\nbuiltin={}\n{}{}", c.using, c.back, if c.trial { "yes" } else { "no" }, c.failed, c.builtin, if c.home.is_empty() { String::new() } else { format!("home={}\n", c.home) }, if c.launcher.is_empty() { String::new() } else { format!("launcher={}\n", c.launcher) }).as_bytes()) }
    fn folder(&self, v: &str) -> PathBuf { self.0.join("versions").join(v) }
    fn program(dir: &Path) -> PathBuf { dir.join("app").join(if cfg!(windows) { "composer-app.exe" } else { "composer-app" }) }
    pub fn has(&self, v: &str) -> bool { v == BUILT_IN || number(v).is_some() && Self::program(&self.folder(v)).is_file() }

    /// Unpack a checked file next to the other versions. It is not used yet.
    pub fn unpack(&self, file: &Path, version: &str) -> Result<(), String> {
        if number(version).is_none() { return Err("The version number of the update cannot be read.".into()) }
        let bad = |e: std::io::Error| format!("The update could not be unpacked: {e}");
        let part = self.0.join("versions").join(format!(".new-{version}"));
        let _ = std::fs::remove_dir_all(&part);
        std::fs::create_dir_all(&part).map_err(bad)?;
        let r = (|| {
            let mut a = tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(file).map_err(bad)?));
            for e in a.entries().map_err(bad)? {
                let mut e = e.map_err(bad)?;
                let path = e.path().map_err(bad)?.into_owned();
                // The first folder is the name of the package. Nothing may point outside.
                if path.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) { return Err("The update holds a file with a wrong place. It was not installed.".to_string()) }
                let rest: PathBuf = path.components().filter(|c| matches!(c, Component::Normal(_))).skip(1).collect();
                if rest.as_os_str().is_empty() { continue }
                let to = part.join(&rest);
                match e.header().entry_type() {
                    tar::EntryType::Directory => std::fs::create_dir_all(&to).map_err(bad)?,
                    tar::EntryType::Regular => { if let Some(d) = to.parent() { std::fs::create_dir_all(d).map_err(bad)? } e.unpack(&to).map_err(bad)?; }
                    _ => return Err("The update holds something else than files. It was not installed.".into()),
                }
            }
            if !Self::program(&part).is_file() { return Err("The program is missing in the update. It was not installed.".into()) }
            if std::fs::read_to_string(part.join("app").join("VERSION")).unwrap_or_default().trim() != version { return Err("The update is another version than it says. It was not installed.".into()) }
            let to = self.folder(version);
            let _ = std::fs::remove_dir_all(&to);
            std::fs::rename(&part, &to).map_err(bad)
        })();
        if r.is_err() { let _ = std::fs::remove_dir_all(&part); }
        r
    }
    /// Use this version from the next start on, and keep `now` to go back to.
    pub fn switch(&self, to: &str, now: &str, builtin: &str, trial: bool) -> Result<(), String> {
        if !self.has(to) { return Err(format!("Version {to} is not on this computer.")) }
        // Whoever installs or picks a version does it for the package that runs: from now on that is the installed one.
        let home = me().unwrap_or_else(|| self.choice().home);
        let c = Choice { using: to.into(), back: now.into(), trial, failed: String::new(), builtin: builtin.into(), home, launcher: String::new() };
        self.write(&c).map_err(|e| format!("The choice of version could not be saved: {e}"))?;
        if self.choice() != c { return Err("The choice of version was not saved.".into()) }
        self.tidy(&c);
        Ok(())
    }
    /// This is another package than the installed one, started by hand beside it: the launcher says so. The choice of version is
    /// not about this one, until a person installs or picks a version here.
    pub fn visiting(&self) -> bool { std::env::var_os("COMPOSER_VISITOR").is_some() && me().is_none_or(|m| self.choice().home != m) }
    /// The version that runs is fine, and so is the launcher that came with it when that one started it.
    pub fn confirm(&self, version: &str) {
        if self.visiting() {
            // Unpacked by hand, newer than all there was, and no installed one is known any more: it is that one now. Without this
            // it would never get a new version by itself, and nothing would say so.
            if self.takes_over(version) { let _ = self.settle(version); }
            return
        }
        let was = self.choice();
        if was.using != version { return }
        let mut c = was.clone();
        c.trial = false;
        if std::env::var("COMPOSER_LAUNCHER_VIA").is_ok_and(|v| v == version) { c.launcher = c.launcher.replacen(&format!("{version} began "), &format!("{version} ok "), 1) }
        if c != was { let _ = self.write(&c); }
    }
    /// The package that runs is the installed one from now on, with the version it brought.
    pub fn settle(&self, version: &str) -> Result<(), String> {
        let home = me().ok_or("This program was not started by its starter, so it cannot be the installed one.")?;
        let c = Choice { using: BUILT_IN.into(), builtin: version.into(), home, ..Choice::default() };
        self.write(&c).map_err(|e| format!("The choice of version could not be saved: {e}"))?;
        if self.choice() == c { Ok(()) } else { Err("The choice of version was not saved.".into()) }
    }
    /// Only what a package brought itself, and only when no other installed one is there: one that is just tried beside it takes
    /// nothing from it (#14).
    fn takes_over(&self, version: &str) -> bool {
        let c = self.choice();
        let above = |v: &str| number(v).is_none_or(|v| number(version).is_some_and(|n| n > v));
        std::env::var("COMPOSER_RUNS").is_ok_and(|r| r == BUILT_IN) && !Path::new(&c.home).is_file() && above(&c.using) && above(&c.builtin)
    }
    /// Only the one in use and the one before stay.
    fn tidy(&self, c: &Choice) {
        for e in std::fs::read_dir(self.0.join("versions")).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n != c.using && n != c.back { let _ = std::fs::remove_dir_all(e.path()); }
        }
    }
}
/// The sum of a file in the list that came with the release.
/// The versions that lie in a folder for this computer, newest first. Only whole ones: the list of checksums is put there last
/// and names the file. What changed is in `composer-<version>.txt`.
pub fn in_folder(dir: &Path) -> Vec<Release> {
    let sums = std::fs::read_to_string(dir.join(SUMS)).unwrap_or_default();
    let mut all: Vec<Release> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let version = name.strip_prefix("composer-")?.strip_suffix(&format!("-{}.tar.gz", platform()))?.to_string();
        number(&version)?;
        let digest = sum_of(&sums, &name)?;
        let at = e.metadata().ok()?;
        let notes = std::fs::read_to_string(dir.join(format!("composer-{version}.txt"))).unwrap_or_default().trim().to_string();
        let date = at.modified().map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d").to_string()).unwrap_or_default();
        Some(Release { tag: String::new(), title: format!("Version {version}"), notes, date, files: vec![Asset { url: e.path().to_string_lossy().into_owned(), size: at.len(), digest, name }], version })
    }).collect();
    all.sort_by_key(|r| std::cmp::Reverse(number(&r.version)));
    all
}
pub fn sum_of(list: &str, name: &str) -> Option<String> { list.lines().find_map(|l| { let (s, n) = l.split_once(char::is_whitespace)?; (n.trim().trim_start_matches('*') == name && s.len() == 64).then(|| s.to_lowercase()) }) }
pub fn sha256(p: &Path) -> std::io::Result<String> {
    let (mut f, mut h, mut b) = (std::fs::File::open(p)?, Sha256::new(), vec![0; 1 << 16]);
    loop { let n = f.read(&mut b)?; if n == 0 { break } h.update(&b[..n]) }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
