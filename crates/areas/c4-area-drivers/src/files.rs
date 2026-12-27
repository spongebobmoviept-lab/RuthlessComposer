//! The driver files of the controller that is open. A real controller hands them out and takes them over its own web
//! service. Control4's Director on a computer (a virtual controller) has no such service: its files lie in a folder of
//! this computer, and it takes what is put there at once. Everybody who reads or puts a driver file goes through here.
use crate::driverfile;
use c4_ctx::c4_core::{rest::check_driver_file, rest::DriverFile, ControllerRest, Director};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the driver files of the open controller are.
pub enum Files {
    /// Its web service. With the reason why the folder of a virtual controller was not found, when it is one.
    Wire(ControllerRest, Option<String>),
    /// The folder of a virtual controller on this computer.
    Disk(Ctx, PathBuf),
}

impl Files {
    pub async fn of(ctx: &Ctx) -> AreaResult<Files> {
        // With the certificate and the way of the session that is open: `ctx.config()` is only what the program was started with.
        let rest = ctx.rest().await?.timeout(Duration::from_secs(30));
        if !on_this_computer(ctx) { return Ok(Files::Wire(rest, None)) }
        let Ok(d) = ctx.director().await else { return Ok(Files::Wire(rest, None)) };
        Ok(match folder(ctx, &d).await {
            Ok(Some(at)) => Files::Disk(ctx.clone(), at),
            Ok(None) => Files::Wire(rest, None),
            Err(why) => Files::Wire(rest, Some(why)),
        })
    }
    fn trouble(why: &Option<String>, e: c4_ctx::c4_core::Error) -> AreaError {
        // Look only, and a practice run, say so themselves.
        if matches!(e, c4_ctx::c4_core::Error::ReadOnly { .. } | c4_ctx::c4_core::Error::Practice { .. }) { return e.into() }
        match why {
            Some(w) => AreaError::new(502, "file_service", w.clone()),
            None => crate::project::rest_error(e),
        }
    }
    pub async fn list(&self) -> AreaResult<Vec<DriverFile>> {
        match self {
            Files::Wire(r, why) => r.list_all_drivers().await.map_err(|e| Self::trouble(why, e)),
            Files::Disk(_, at) => { let at = at.clone(); tokio::task::spawn_blocking(move || disk_list(&at)).await.map_err(|e| AreaError::internal(e.to_string())) }
        }
    }
    pub async fn get(&self, file: &str) -> AreaResult<Vec<u8>> {
        match self {
            Files::Wire(r, why) => r.get_driver(file).await.map_err(|e| Self::trouble(why, e)),
            Files::Disk(_, at) => disk_read(at, file, None).map_err(|e| disk_error(file, &e)),
        }
    }
    /// Puts a file there and reads it back byte for byte.
    pub async fn put(&self, file: &str, bytes: &[u8]) -> AreaResult<()> {
        match self {
            Files::Wire(r, why) => r.put_driver_verified(file, bytes).await.map(|_| ()).map_err(|e| Self::trouble(why, e)),
            Files::Disk(ctx, at) => {
                ctx.before_change(&format!("PUT drivers/files/{file}"), &format!("{} bytes", bytes.len()))?;
                disk_write(at, file, bytes).map_err(|e| disk_error(file, &e))?;
                if disk_read(at, file, None).is_ok_and(|b| b == bytes) { Ok(()) } else { Err(disk_error(file, "it did not read back the same")) }
            }
        }
    }
    pub async fn delete(&self, file: &str) -> AreaResult<()> {
        match self {
            Files::Wire(r, why) => r.delete_driver(file).await.map_err(|e| Self::trouble(why, e)),
            Files::Disk(ctx, at) => {
                ctx.before_change(&format!("DELETE drivers/files/{file}"), "")?;
                disk_remove(at, file).map_err(|e| disk_error(file, &e))
            }
        }
    }
}
fn disk_error(file: &str, e: &str) -> AreaError { AreaError::new(502, "file_service", format!("The folder with the driver files of this virtual controller could not be used for {file} ({e}).")) }

// ---------------------------------------------------------------------------- a virtual controller on this computer

fn on_this_computer(ctx: &Ctx) -> bool {
    let Some(t) = ctx.target() else { return false };
    let h = t.host.trim().to_ascii_lowercase();
    let h = h.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(&h);
    h == "localhost" || h == "::1" || h.starts_with("127.")
}

/// Is the open session Control4's Director on a computer? It calls itself "windows"; a real controller says its model.
pub async fn is_virtual(d: &Director) -> bool {
    d.director_info().await.and_then(|r| r.check()).is_ok_and(|r| c4_ctx::c4_core::decode::director_info(&r.root).is_pc())
}

/// The folder in which the virtual controller of the open session keeps its driver files. `None`: it is not one of this
/// computer. `Err`: it is, and the folder was not found; the text says why.
///
/// The files lie under `%APPDATA%\Control4\<version>\etc`, and the Director does not tell its version. The program that
/// runs does, by the folder it was started from, whoever started it. Where that cannot be seen there is the note that
/// `lab/virtual_start` made when this program started it.
pub async fn folder(ctx: &Ctx, d: &Director) -> Result<Option<PathBuf>, String> {
    if !on_this_computer(ctx) || !is_virtual(d).await { return Ok(None) }
    let version = version(ctx).await?;
    let etc = appdata().map(|a| a.join("Control4").join(&version).join("etc"));
    match etc.filter(|e| e.is_dir()) {
        Some(e) => Ok(Some(e)),
        None => Err(format!("This is a virtual controller, version {version}, and the folder with its driver files is not on this computer.")),
    }
}

/// The version of the virtual controller that runs on this computer.
pub async fn version(ctx: &Ctx) -> Result<String, String> {
    let port = ctx.target().map_or(5021, |t| t.port);
    // Dropped when the session ends, so it never speaks of another Director.
    let seen = ctx.cached("drivers:running_version", Duration::from_secs(300), || async move {
        tokio::task::spawn_blocking(move || running(port)).await.map_err(|e| AreaError::internal(e.to_string()))
    }).await.map(|v| (*v).clone()).unwrap_or_default();
    let noted = ctx.data_dir("lab").ok().and_then(|p| std::fs::read(p.join("virtual-director.json")).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v["version"].as_str().map(str::to_string)).filter(|v| !v.is_empty());
    match (&seen[..], noted) {
        ([one], _) => Ok(one.clone()),
        ([], Some(n)) => Ok(n),
        (many, Some(n)) if many.contains(&n) => Ok(n),
        _ => Err("This virtual controller was not started by this program, and its version could not be seen, so it is not known where its driver files are. Close it and start it from this program.".into()),
    }
}

/// `C:\Program Files (x86)\Control4\Shared\4.3.0\Director\Director.exe` is version 4.3.0.
fn version_in(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.trim().trim_matches('"').split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let [.., shared, version, folder, exe] = parts[..] else { return None };
    let good = shared.eq_ignore_ascii_case("Shared") && folder.eq_ignore_ascii_case("Director") && exe.eq_ignore_ascii_case("Director.exe");
    (good && version.starts_with(|c: char| c.is_ascii_digit()) && version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))).then(|| version.to_string())
}
fn versions(paths: impl Iterator<Item = String>) -> Vec<String> {
    let mut v: Vec<String> = paths.filter_map(|p| version_in(&p)).collect();
    v.sort();
    v.dedup();
    v
}
/// The versions of the Directors that run here: the one that listens on this port, else all of them.
#[cfg(windows)]
fn running(port: u16) -> Vec<String> {
    use std::os::windows::process::CommandExt;
    let ask = |what: &str| {
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", what]).creation_flags(0x0800_0000).output();
        versions(out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).collect::<Vec<_>>()).unwrap_or_default().into_iter())
    };
    let one = ask(&format!("Get-NetTCPConnection -State Listen -LocalPort {port} -ErrorAction SilentlyContinue | ForEach-Object {{ (Get-CimInstance Win32_Process -Filter \"ProcessId=$($_.OwningProcess)\").ExecutablePath }}"));
    if one.is_empty() { ask("Get-CimInstance Win32_Process -Filter \"Name='Director.exe'\" | ForEach-Object { $_.ExecutablePath }") } else { one }
}
/// Under Wine the program's own words name its Windows path. One that runs in another Wine folder than the one that is looked
/// in here has its files there.
#[cfg(not(windows))]
fn running(_port: u16) -> Vec<String> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()));
    let words = |p: PathBuf| std::fs::read(p).ok().map(|b| b.split(|c| *c == 0).map(|w| String::from_utf8_lossy(w).into_owned()).collect::<Vec<_>>());
    let ours = wine();
    versions(all.filter_map(|e| words(e.path().join("cmdline")).map(|w| (e, w))).filter(|(e, w)| {
        w.iter().any(|w| version_in(w).is_some()) && words(e.path().join("environ")).is_none_or(|all| {
            let of = |k: &str| all.iter().find_map(|w| w.strip_prefix(k)).filter(|v| !v.is_empty()).map(PathBuf::from);
            of("WINEPREFIX=").or_else(|| of("HOME=").map(|h| h.join(".wine"))).is_none_or(|p| ours.as_ref().is_some_and(|o| *o == p))
        })
    }).flat_map(|(_, w)| w))
}
/// The Wine folder of this person.
#[cfg(not(windows))]
fn wine() -> Option<PathBuf> { std::env::var_os("WINEPREFIX").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".wine"))) }

#[cfg(windows)]
fn appdata() -> Option<PathBuf> { std::env::var_os("APPDATA").map(PathBuf::from) }
/// Off Windows the virtual Director runs under Wine, so its `%APPDATA%` is inside the Wine prefix: that of the one real user there.
#[cfg(not(windows))]
fn appdata() -> Option<PathBuf> {
    let prefix = wine()?;
    let skip = ["Public", "Default", "Default User", "All Users"];
    std::fs::read_dir(prefix.join("drive_c").join("users"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir() && !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| skip.contains(&n)))
        .map(|u| u.join("AppData").join("Roaming"))
}

// ---------------------------------------------------------------------------- its folder

pub fn md5_of(d: &DriverFile) -> Option<&str> { d.raw["md5sum"].as_str() }
fn md5_hex(b: &[u8]) -> String { openssl::hash::hash(openssl::hash::MessageDigest::md5(), b).map(hex::encode).unwrap_or_default() }
/// A driver file name never has a path in it.
fn plain_file(f: &str) -> bool { !(f.is_empty() || f.contains(['/', '\\', ':', '\0']) || f.starts_with('.')) }
/// Which subfolder of `etc` a driver file lives in: a `.c4z` in `c4z`, everything else in `c4i`.
fn sub_for(f: &str) -> &'static str { if f.to_lowercase().ends_with(".c4z") { "c4z" } else { "c4i" } }

/// A driver file out of the folder. One that is missing reports like a 404, as over the wire: a missing `.c4i` is built into the software.
pub fn disk_read(etc: &Path, f: &str, known: Option<&DriverFile>) -> Result<Vec<u8>, String> {
    if !plain_file(f) { return Err("unsafe file name".into()) }
    let b = match std::fs::read(etc.join(sub_for(f)).join(f)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err("404 not on disk".into()),
        Err(e) => return Err(e.to_string()),
    };
    if f.to_lowercase().ends_with(".c4z") && !b.starts_with(b"PK") { return Err("not a driver file".into()) }
    if known.and_then(md5_of).is_some_and(|m| !md5_hex(&b).eq_ignore_ascii_case(m)) { return Err("checksum does not match".into()) }
    Ok(b)
}

/// The driver files in the folder, as a list like the web service of a controller gives: each with its md5 and, where the
/// driver can be read, what it says of itself.
pub fn disk_list(etc: &Path) -> Vec<DriverFile> {
    let mut out = vec![];
    for sub in ["c4i", "c4z"] {
        for e in std::fs::read_dir(etc.join(sub)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !plain_file(&name) || !name.to_lowercase().ends_with(&format!(".{sub}")) { continue }
            let Ok(bytes) = std::fs::read(e.path()) else { continue };
            let mut raw = json!({ "filename": name, "md5sum": md5_hex(&bytes) });
            if let Ok(v) = driverfile::load_bytes(&name, &bytes).and_then(|l| driverfile::parse(&l.xml)) {
                for k in ["version", "name", "manufacturer", "model", "creator", "modified"] { raw[k] = v[k].clone() }
                raw["isAgent"] = v["agent"].clone();
                // A building block names itself as its own part.
                let own = name[..name.len() - 4].to_lowercase();
                raw["isProxy"] = json!(v["proxies"].as_array().into_iter().flatten().any(|p| p["type"].as_str().is_some_and(|t| t.eq_ignore_ascii_case(&own))));
            }
            out.push(DriverFile { filename: name, raw });
        }
    }
    out.sort_by_key(|d| d.filename.to_lowercase());
    out
}

/// Put a driver in the folder: written aside and renamed, so the Director never sees a half file. It picks it up at once
/// and unpacks a `.c4z` itself: no checksum file, no database row, no restart. Name and shape are checked as before
/// sending one over the wire.
pub fn disk_write(etc: &Path, f: &str, bytes: &[u8]) -> Result<(), String> {
    if !plain_file(f) { return Err("unsafe file name".into()) }
    check_driver_file(f, bytes).map_err(|e| e.to_string())?;
    let dir = etc.join(sub_for(f));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{f}.part"));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(f)).map_err(|e| e.to_string())
}

/// Take a driver out of the folder, and for a `.c4z` also the folder the Director unpacked it into. A file already gone is no error.
pub fn disk_remove(etc: &Path, f: &str) -> Result<(), String> {
    if !plain_file(f) || !driverfile::is_driver_name(f) { return Err("unsafe file name".into()) }
    let dir = etc.join(sub_for(f));
    let file = dir.join(f);
    if file.exists() { std::fs::remove_file(&file).map_err(|e| e.to_string())?; }
    if f.to_lowercase().ends_with(".c4z") { let _ = std::fs::remove_dir_all(dir.join(&f[..f.len() - 4])); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_director_says_its_version_by_its_folder() {
        assert_eq!(version_in(r"C:\Program Files (x86)\Control4\Shared\4.3.0\Director\Director.exe").as_deref(), Some("4.3.0"));
        assert_eq!(version_in("\"Z:/opt/Shared/3.4.3/director/director.exe\"").as_deref(), Some("3.4.3"));
        for no in ["", "Director.exe", r"C:\Tools\Director\Director.exe", r"C:\Shared\..\Director\Director.exe", r"C:\Shared\4.3.0\Director\Other.exe"] { assert_eq!(version_in(no), None, "{no}") }
    }

    /// The virtual Director's drivers go in, are listed and read, and come off its own disk folders.
    #[test]
    fn drivers_on_a_virtual_director_go_in_read_and_come_off_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let etc = tmp.path();
        let c4i = b"<devicedata><name>Lamp</name><creator>Control4</creator><proxy>lamp</proxy></devicedata>".to_vec();
        let c4z = b"PK\x03\x04 pretend zip".to_vec();
        // Written into the right subfolder by extension.
        disk_write(etc, "lamp.c4i", &c4i).unwrap();
        disk_write(etc, "light_v2.c4z", &c4z).unwrap();
        assert!(etc.join("c4i/lamp.c4i").is_file() && etc.join("c4z/light_v2.c4z").is_file());
        // A .c4z that is not a zip, and an unsafe name, are refused.
        assert!(disk_write(etc, "bad.c4z", b"not a zip").is_err());
        assert!(disk_write(etc, "../evil.c4i", &c4i).is_err() && disk_read(etc, "../c4i/lamp.c4i", None).is_err() && disk_remove(etc, "../lamp.c4i").is_err());
        // Listed from disk, each with a checksum.
        let list = disk_list(etc);
        assert_eq!(list.len(), 2);
        let find = |n: &str| list.iter().find(|d| d.filename == n).unwrap().clone();
        assert!(md5_of(&find("lamp.c4i")).is_some() && md5_of(&find("light_v2.c4z")).is_some());
        assert_eq!((&find("lamp.c4i").raw["isProxy"], crate::project::control4_own("lamp.c4i", &find("lamp.c4i").raw)), (&json!(true), true));
        // Read back the same bytes; the checksum from the listing verifies.
        assert_eq!(disk_read(etc, "lamp.c4i", Some(&find("lamp.c4i"))).unwrap(), c4i);
        assert_eq!(disk_read(etc, "light_v2.c4z", Some(&find("light_v2.c4z"))).unwrap(), c4z);
        // Removing a .c4z takes the file and the folder the Director unpacked it into.
        std::fs::create_dir_all(etc.join("c4z/light_v2")).unwrap();
        disk_remove(etc, "light_v2.c4z").unwrap();
        assert!(!etc.join("c4z/light_v2.c4z").exists() && !etc.join("c4z/light_v2").exists());
        // A file already gone is no error.
        disk_remove(etc, "light_v2.c4z").unwrap();
    }
}
