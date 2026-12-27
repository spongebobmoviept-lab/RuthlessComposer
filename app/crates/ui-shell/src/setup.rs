//! Joining an AI program on this computer: which ones are here, the exact change to their settings
//! file, making it, and taking it back. Only our own entry is ever touched; the rest of the file
//! stays as it was, letter for letter.
use area::{Value, json};
use std::path::{Path, PathBuf};

/// The name our entry has in every settings file.
pub const NAME: &str = "composer";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind { /** JSON; the servers stand under this key. */ Json(&'static str), /** Codex. */ Toml }
#[derive(Clone, Debug)]
pub struct App { pub name: &'static str, pub file: PathBuf, kind: Kind, /** Its file or folder exists. */ pub here: bool, pub state: State }
#[derive(Clone, Debug, PartialEq)]
pub enum State { No, /** Our entry is there and right. */ Yes, /** It is there and leads somewhere else. */ Other, /** The file cannot be changed safely: why. */ Stuck(String) }

fn looked_for(home: &Path) -> Vec<(&'static str, PathBuf, Kind)> {
    let config = if cfg!(target_os = "macos") { home.join("Library/Application Support") } else if cfg!(windows) { home.join("AppData/Roaming") } else { home.join(".config") };
    vec![
        ("Claude Code", home.join(".claude.json"), Kind::Json("mcpServers")),
        ("Claude Desktop", config.join("Claude/claude_desktop_config.json"), Kind::Json("mcpServers")),
        ("Cursor", home.join(".cursor/mcp.json"), Kind::Json("mcpServers")),
        ("VS Code", config.join("Code/User/mcp.json"), Kind::Json("servers")),
        ("Windsurf", home.join(".codeium/windsurf/mcp_config.json"), Kind::Json("mcpServers")),
        ("Gemini CLI", home.join(".gemini/settings.json"), Kind::Json("mcpServers")),
        ("Codex", home.join(".codex/config.toml"), Kind::Toml),
    ]
}
/// What makes this program the server of an AI instead of a window.
pub const FLAG: &str = "--mcp";
/// The program an AI starts: this one, with [`FLAG`]. Through its launcher, so that it stays right after an update.
pub fn command() -> PathBuf {
    std::env::var_os("COMPOSER_LAUNCHER").map(PathBuf::from).filter(|p| p.is_file()).or_else(|| std::env::current_exe().ok()).unwrap_or_else(|| "composer".into())
}
pub use c4_core::place::home;
pub fn find(home: &Path, command: &Path) -> Vec<App> {
    looked_for(home).into_iter().map(|(name, file, kind)| {
        let here = file.exists() || file.parent().is_some_and(|d| d != home && d.exists());
        let state = match std::fs::read_to_string(&file) {
            Ok(t) => look(&t, kind, command),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::No,
            Err(e) => State::Stuck(format!("Its settings file cannot be read: {e}")),
        };
        App { name, file, kind, here, state }
    }).collect()
}
fn look(text: &str, kind: Kind, command: &Path) -> State {
    match kind {
        Kind::Json(key) => match serde_json::from_str::<Value>(text) {
            _ if text.trim().is_empty() => State::No,
            Ok(v) if v.is_object() => match v.get(key) { Some(s) if !s.is_object() => State::Stuck(format!("\"{key}\" in its settings file is not what it should be.")), s => match s.and_then(|s| s.get(NAME)) { None => State::No, Some(e) if e["command"].as_str().map(Path::new) == Some(command) && e["args"][0] == FLAG => State::Yes, Some(_) => State::Other } },
            _ => State::Stuck("Its settings file has comments or a mistake in it. Copy the text and add it by hand.".into()),
        },
        Kind::Toml => match block(text) { None => State::No, Some(r) => if text[r.clone()].contains(&toml_text(command)) && text[r].contains(FLAG) { State::Yes } else { State::Other } },
    }
}
fn toml_text(p: &Path) -> String { format!("\"{}\"", p.display().to_string().replace('\\', "\\\\").replace('"', "\\\"")) }
/// Where `[mcp_servers.composer]` stands in a TOML file, up to the next table.
fn block(text: &str) -> Option<std::ops::Range<usize>> {
    let head = format!("[mcp_servers.{NAME}]");
    let mut at = 0;
    let mut from = None;
    for l in text.split_inclusive('\n') {
        match from { None => if l.trim() == head { from = Some(at) }, Some(f) => if l.trim_start().starts_with('[') && !l.trim().starts_with(&format!("[mcp_servers.{NAME}.")) { return Some(f..at) } }
        at += l.len();
    }
    from.map(|f| f..text.len())
}
/// What our entry says, its lines after the first set in by `by`.
fn entry(command: &Path, by: &str) -> String { format!("{{\n{by}  \"command\": {},\n{by}  \"args\": [\"{FLAG}\"]\n{by}}}", json!(command.display().to_string())) }

impl App {
    /// The lines that are added, as they will stand in the file.
    pub fn change(&self, command: &Path) -> String {
        match self.kind { Kind::Json(_) => format!("\"{NAME}\": {}", entry(command, "")), Kind::Toml => format!("[mcp_servers.{NAME}]\ncommand = {}\nargs = [\"{FLAG}\"]\n", toml_text(command)) }
    }
    pub fn place(&self) -> String { match self.kind { Kind::Json(k) => format!("under \"{k}\" in {}", self.file.display()), Kind::Toml => format!("at the end of {}", self.file.display()) } }
    pub fn add(&self, command: &Path) -> Result<(), String> {
        self.edit(|t| match self.kind { Kind::Json(k) => put(t, k, command), Kind::Toml => { let mut t = t.to_string(); if let Some(r) = block(&t) { t.replace_range(r, "") } if !t.is_empty() && !t.ends_with('\n') { t.push('\n') } if !t.is_empty() { t.push('\n') } Ok(t + &self.change(command)) } })?;
        self.read_back(command, State::Yes)
    }
    pub fn remove(&self, command: &Path) -> Result<(), String> {
        self.edit(|t| match self.kind { Kind::Json(k) => cut(t, k), Kind::Toml => { let mut t = t.to_string(); if let Some(r) = block(&t) { t.replace_range(r, "") } Ok(t) } })?;
        self.read_back(command, State::No)
    }
    fn read_back(&self, command: &Path, want: State) -> Result<(), String> {
        let t = std::fs::read_to_string(&self.file).map_err(|e| e.to_string())?;
        if look(&t, self.kind, command) == want { Ok(()) } else { Err(format!("{} was written but does not say what it should. {} may have changed it at the same moment: close it and try again.", self.file.display(), self.name)) }
    }
    /// Beside the old file first, so that nobody ever sees half a file.
    fn edit(&self, f: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
        let say = |e: std::io::Error| format!("{}: {e}", self.file.display());
        let old = match std::fs::read_to_string(&self.file) { Ok(t) => t, Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(), Err(e) => return Err(say(e)) };
        let new = f(&old)?;
        if new == old { return Ok(()) }
        if let Kind::Json(k) = self.kind {
            // Everything but our entry must be the same as before.
            let clean = |t: &str| -> Result<Value, String> { let mut v: Value = if t.trim().is_empty() { json!({}) } else { serde_json::from_str(t).map_err(|e| format!("The changed file would be broken ({e}). Nothing was written."))? }; if let Some(s) = v.get_mut(k).and_then(Value::as_object_mut) { s.remove(NAME); } if v.get(k).and_then(Value::as_object).is_some_and(|o| o.is_empty()) { v.as_object_mut().unwrap().remove(k); } Ok(v) };
            if clean(&old)? != clean(&new)? { return Err("The change would touch something else in the file. Nothing was written.".into()) }
        }
        // A link to a file elsewhere stays a link.
        let real = std::fs::canonicalize(&self.file).unwrap_or(self.file.clone());
        if let Some(d) = real.parent() { std::fs::create_dir_all(d).map_err(say)? }
        let part = real.with_extension(format!("composer-{}", std::process::id()));
        let r = (|| { std::fs::write(&part, "")?; match std::fs::metadata(&real) { Ok(m) => std::fs::set_permissions(&part, m.permissions())?, Err(_) => private(&part)? } std::fs::write(&part, &new)?; std::fs::rename(&part, &real) })();
        if r.is_err() { let _ = std::fs::remove_file(&part); }
        r.map_err(say)
    }
}
#[cfg(unix)]
fn private(p: &Path) -> std::io::Result<()> { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600)) }
#[cfg(not(unix))]
fn private(_: &Path) -> std::io::Result<()> { Ok(()) }

// ---------------------------------------------------------------- JSON files, without rewriting them

/// The entries of the object that starts at `at`: key, start of the key, end of the value.
fn members(t: &str, at: usize) -> Option<(Vec<(String, usize, usize, usize)>, usize)> {
    let b = t.as_bytes();
    let space = |mut i: usize| { while b.get(i).is_some_and(u8::is_ascii_whitespace) { i += 1 } i };
    let string = |mut i: usize| { i += 1; while *b.get(i)? != b'"' { i += if b[i] == b'\\' { 2 } else { 1 } } Some(i + 1) };
    if b.get(at) != Some(&b'{') { return None }
    let (mut i, mut out) = (space(at + 1), vec![]);
    loop {
        if *b.get(i)? == b'}' { return Some((out, i)) }
        let (from, end) = (i, string(i)?);
        let key: String = serde_json::from_str(&t[from..end]).ok()?;
        i = space(end);
        if *b.get(i)? != b':' { return None }
        i = space(i + 1);
        let value = i;
        let mut deep = 0;
        loop { match *b.get(i)? { b'"' => { i = string(i)?; if deep == 0 { break } continue } b'{' | b'[' => deep += 1, b'}' | b']' if deep == 0 => break, b'}' | b']' => { deep -= 1; if deep == 0 { i += 1; break } } b',' if deep == 0 => break, c if deep == 0 && c.is_ascii_whitespace() => break, _ => {} } i += 1 }
        out.push((key, from, value, i));
        i = space(i);
        if *b.get(i)? == b',' { i = space(i + 1) }
    }
}
const DAMAGED: &str = "Its settings file has comments or a mistake in it. Nothing was written.";
/// Our entry with this command: in its place when there is one, else as the first server.
fn put(t: &str, key: &str, command: &Path) -> Result<String, String> {
    let t = if t.trim().is_empty() { "{}\n" } else { t };
    let ours = |by: &str| format!("\"{NAME}\": {}", entry(command, by));
    let start = t.find('{').ok_or(DAMAGED)?;
    let (all, _) = members(t, start).ok_or(DAMAGED)?;
    let (at, text) = match all.iter().find(|m| m.0 == key) {
        Some((_, _, v, _)) => {
            let (inner, _) = members(t, *v).ok_or(DAMAGED)?;
            if let Some(m) = inner.iter().find(|m| m.0 == NAME) { return Ok(format!("{}{}{}", &t[..m.2], entry(command, "    "), &t[m.3..])) }
            (v + 1, format!("\n    {}{}", ours("    "), if inner.is_empty() { "\n  " } else { "," })) }
        None => (start + 1, format!("\n  \"{key}\": {{\n    {}\n  }}{}", ours("    "), if all.is_empty() { "\n" } else { "," })),
    };
    Ok(format!("{}{text}{}", &t[..at], &t[at..]))
}
/// Take our entry out, with its comma.
fn cut(t: &str, key: &str) -> Result<String, String> {
    if t.trim().is_empty() { return Ok(t.into()) }
    let (all, _) = members(t, t.find('{').ok_or(DAMAGED)?).ok_or(DAMAGED)?;
    let Some(m) = all.iter().find(|m| m.0 == key) else { return Ok(t.into()) };
    let (inner, close) = members(t, m.2).ok_or(DAMAGED)?;
    let Some(i) = inner.iter().position(|m| m.0 == NAME) else { return Ok(t.into()) };
    let (from, to) = match (i.checked_sub(1).map(|p| &inner[p]), inner.get(i + 1)) { (last, Some(_)) => {
        // From one comma to the next: what stands around it keeps its spaces.
        let comma = |from: usize| t[from..].find(',').map(|c| from + c + 1).ok_or(DAMAGED);
        (last.map_or(Ok(m.2 + 1), |l| comma(l.3))?, comma(inner[i].3)?)
    }, (Some(last), None) => (last.3, inner[i].3), (None, None) => (m.2 + 1, close) };
    Ok(format!("{}{}", &t[..from], &t[to..]))
}

/// The text to paste into any AI on this computer. It never has a key, a name or an address in it.
pub fn prompt(command: &Path) -> String {
    let c = command.display();
    format!(r#"You can work with my Control4 Composer. It is a program on this computer, and you join it through an MCP server.

1. ADD THE SERVER
Name: {NAME}
Command: {c}
Arguments: {FLAG}. Transport: stdio.
- Claude Code: claude mcp add --scope user {NAME} -- "{c}" {FLAG}
- Others: put this into your MCP settings file:
{{ "mcpServers": {{ "{NAME}": {{ "command": {cj}, "args": ["{FLAG}"] }} }} }}
Start a new chat if the tools do not show up at once.

2. CHECK THAT IT WORKS
Run: "{c}" {FLAG} --check
Then call the tool c4_status. It says which project is open and whether you may only look or also change things. If Composer is not open, ask me to open it.

3. WHAT YOU CAN DO
- c4_areas finds an action by words; c4_call runs it; c4_batch runs many in order.
- Everything I can do on screen is an action: rooms and devices, connections, programming, scenes, schedules, media, drivers, backups, and how the program looks.
- log_read, log_follow and log_errors show what happened, live.
You work in the same window I am looking at: I see your changes as you make them.

4. RULES
- Look before you change. Read the item, the script or the scene first.
- Before the first change of a job, make a backup: tools/backup_start, then tools/backup_status until it is complete.
- Try a change with dry_run: true first, and tell me in plain words what you will do.
- Ask me before anything that removes, overwrites, restores or restarts, and say what would be lost. Only then send confirm: true.
- If you may only look, or a system is read-only, do not look for a way around it. I change that in Help > Connect an AI.
- An answer without an error is not proof. Every change is read back; if it says "not confirmed", look before you try again. Never repeat a change because the answer was late.
- Test programs and drivers on a test controller, never on a customer's house.
- Never ask me for passwords, and never write customer names or addresses into files or messages outside this computer.

5. PROGRAMMING
- A script belongs to an event ("when this happens"). A condition controls only what is nested inside it; what stands at the same level always runs. Two IFs side by side both run. ELSE belongs to the IF above it.
- STOP ends everything left in the event. BREAK leaves the loop. Macros run at once, in order. Other events wait until the script is finished.
- There is no counted loop. A loop without a delay and a way out can hang the controller.
- A delay cannot be cancelled, a timer can: use a timer for anything over a minute.
- Strings only compare equal or not equal. Variables have no arithmetic.
- Read the whole script before you add to it, and read it again afterwards. Look where a device, variable, macro, scene or timer is used before you change or remove it.
- Take names, ids, commands and their values from the lists the actions give you. Never make them up.

6. FIRST THING TO TRY
Call c4_status, then c4_areas with find: "project tree", read the project, and tell me in five lines what is in it. Change nothing.
"#, cj = json!(c.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(dir: &Path, name: &str) -> App { find(dir, Path::new("/opt/c/composer")).into_iter().find(|a| a.name == name).unwrap() }
    const C: &str = "/opt/c/composer";
    #[test]
    fn adding_and_removing_leaves_the_rest_letter_for_letter() {
        for old in ["{\n  \"theme\": \"dark\",\n  \"mcpServers\": {\n    \"other\": { \"command\": \"x}\", \"args\": [\"a,\\\"b\"] }\n  },\n  \"n\": 1.50\n}\n", "{\"mcpServers\":{\"a\":{\"command\":\"b\"}}}", "{ \"z\": [1, {\"q\": null}], \"a\": true }"] {
            let d = tempfile::tempdir().unwrap();
            std::fs::write(d.path().join(".claude.json"), old).unwrap();
            let a = app(d.path(), "Claude Code");
            assert_eq!((a.here, a.state.clone()), (true, State::No));
            a.add(Path::new(C)).unwrap();
            a.add(Path::new(C)).unwrap();
            assert_eq!(app(d.path(), "Claude Code").state, State::Yes);
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&a.file).unwrap()).unwrap();
            assert_eq!((&v["mcpServers"][NAME]["command"], &v["mcpServers"][NAME]["args"]), (&json!(C), &json!([FLAG])));
            a.remove(Path::new(C)).unwrap();
            let now = std::fs::read_to_string(&a.file).unwrap();
            if old.contains("mcpServers") { assert_eq!(now, old) } else { let mut v: Value = serde_json::from_str(&now).unwrap(); assert_eq!(v["mcpServers"], json!({})); v.as_object_mut().unwrap().remove("mcpServers"); assert_eq!(v, serde_json::from_str::<Value>(old).unwrap()) }
        }
    }
    #[test]
    fn an_old_entry_is_changed_in_its_place() {
        let file = |ours: &str| format!("{{\n  \"mcpServers\": {{\n    \"other\": {{ \"args\": [], \"command\": \"x\" }},\n    \"{NAME}\": {ours},\n    \"last\": {{\"command\":\"y\"}}\n  }}\n}}\n");
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(".claude.json"), file("{ \"command\": \"/old/place\", \"args\": [] }")).unwrap();
        let a = app(d.path(), "Claude Code");
        assert_eq!(a.state, State::Other);
        a.add(Path::new(C)).unwrap();
        assert_eq!(std::fs::read_to_string(&a.file).unwrap(), file(&format!("{{\n      \"command\": \"{C}\",\n      \"args\": [\"{FLAG}\"]\n    }}")));
    }
    #[test]
    fn a_new_file_and_an_old_entry() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join(".cursor")).unwrap();
        let a = app(d.path(), "Cursor");
        assert!(a.here && !app(d.path(), "Windsurf").here && !a.file.exists());
        a.add(Path::new("/old/place")).unwrap();
        assert_eq!(app(d.path(), "Cursor").state, State::Other);
        a.add(Path::new(C)).unwrap();
        assert_eq!(app(d.path(), "Cursor").state, State::Yes);
        #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; assert_eq!(std::fs::metadata(&a.file).unwrap().permissions().mode() & 0o777, 0o600) }
    }
    #[test]
    fn files_that_cannot_be_read_are_left_alone() {
        let d = tempfile::tempdir().unwrap();
        for bad in ["{ // mine\n \"mcpServers\": {} }", "{\"mcpServers\": {", "[]", "{\"mcpServers\": 5}"] {
            std::fs::write(d.path().join(".claude.json"), bad).unwrap();
            let a = app(d.path(), "Claude Code");
            assert!(matches!(a.state, State::Stuck(_)), "{bad}");
            assert!(a.add(Path::new(C)).is_err(), "{bad}");
            assert_eq!(std::fs::read_to_string(&a.file).unwrap(), bad);
        }
    }
    #[test]
    fn codex_has_its_own_kind_of_file() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join(".codex")).unwrap();
        let old = "model = \"x\"\n\n[mcp_servers.other]\ncommand = \"y\"\n";
        std::fs::write(d.path().join(".codex/config.toml"), old).unwrap();
        let a = app(d.path(), "Codex");
        a.add(Path::new(C)).unwrap();
        a.add(Path::new(C)).unwrap();
        let t = std::fs::read_to_string(&a.file).unwrap();
        assert!(t.starts_with(old) && t.matches("[mcp_servers.composer]").count() == 1);
        a.remove(Path::new(C)).unwrap();
        assert_eq!(std::fs::read_to_string(&a.file).unwrap().trim_end(), old.trim_end());
    }
    #[test]
    fn the_prompt_has_the_command_and_nothing_private() {
        let p = prompt(Path::new(C));
        assert!(p.contains(&format!("claude mcp add --scope user composer -- \"{C}\" --mcp")) && p.contains("backup") && p.contains("dry_run"));
        assert!(!regex::Regex::new(r"\d+\.\d+\.\d+\.\d+|@").unwrap().is_match(&p));
    }
}
