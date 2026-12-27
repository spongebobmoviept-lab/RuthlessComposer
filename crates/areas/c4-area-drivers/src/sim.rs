//! Try a driver on this computer: its Lua runs in a sealed box with a stand-in for the
//! controller. It finds what breaks at the start and in every button and command, in a
//! second, without a controller. It is not proof that a driver works in a house.
//!
//! The box has no files, no programs, no network and no compiled code; a step that runs too
//! long is stopped.

use crate::{driverfile, workshop};
use c4_ctx::{json, AreaError, AreaResult, Value};
use mlua::{HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, VmState};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const STEP: Duration = Duration::from_secs(3);
const MAX_LOG: usize = 1500;

/// One mistake in Lua text: the line and what is wrong. `None`: it reads well.
pub fn syntax(name: &str, source: &[u8]) -> Option<(u32, String)> {
    let lua = Lua::new_with(StdLib::NONE, LuaOptions::default()).ok()?;
    let r = lua.load(source).set_name(format!("@{name}")).set_mode(mlua::chunk::ChunkMode::Text).into_function();
    r.err().map(|e| place(name, &message(&e)))
}

fn message(e: &mlua::Error) -> String {
    match e {
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::RuntimeError(m) => m.lines().next().unwrap_or("").to_string(),
        mlua::Error::CallbackError { cause, .. } => message(cause),
        e => e.to_string().lines().next().unwrap_or("").to_string(),
    }
}
/// `driver.lua:12: unexpected symbol` as (12, "unexpected symbol").
fn place(name: &str, m: &str) -> (u32, String) {
    let rest = m.strip_prefix(name).and_then(|r| r.strip_prefix(':'));
    match rest.and_then(|r| r.split_once(':')).and_then(|(n, t)| Some((n.trim().parse().ok()?, t.trim().to_string()))) {
        Some(x) => x,
        None => (0, m.to_string()),
    }
}

/// An answer of the web for a try-out: whatever the driver asks for whose address has `url` in it gets it.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct Web { pub url: String, pub code: Option<i64>, pub body: String, pub headers: std::collections::BTreeMap<String, String> }
/// What comes from the device a driver is for (its proxy), for a try-out.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct Said { pub connection: i64, pub command: String, pub params: std::collections::BTreeMap<String, String> }

/// `workshop_try`: run a driver folder or a `.c4z`.
pub fn run(src: &Path) -> AreaResult { play(src, &[], &[]) }
/// The same with answers from the web, and with commands that arrive at its connections.
pub fn play(src: &Path, web: &[Web], said: &[Said]) -> AreaResult {
    let fs = workshop::files(src)?;
    let xml = fs.get("driver.xml").ok_or_else(|| AreaError::bad_request("There is no driver.xml at the top level."))?;
    let d = driverfile::parse(&driverfile::decode_text(xml)).map_err(AreaError::bad_request)?;
    if d["loose"] == true {
        return Err(AreaError::bad_request(format!("driver.xml is not valid: {}", d["loose_reason"].as_str().unwrap_or(""))));
    }
    let main = d.pointer("/script/file").and_then(Value::as_str).unwrap_or("").to_string();
    if d.pointer("/script/encrypted") == Some(&json!(true)) {
        return Err(AreaError::unsupported("The Lua of this driver is locked by its author, so it cannot be tried here."));
    }
    let code = fs.get(&main).ok_or_else(|| AreaError::unsupported("This driver has no Lua file to run."))?;

    let inner = |e: mlua::Error| AreaError::internal(format!("The try-out could not start ({e})."));
    let lua = Lua::new_with(StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::OS | StdLib::BIT | StdLib::JIT, LuaOptions::default()).map_err(inner)?;
    // Compiled code would run past the time limit.
    lua.load("jit.off()").exec().map_err(inner)?;
    let deadline = Arc::new(Mutex::new(Instant::now() + STEP));
    let d2 = deadline.clone();
    lua.set_global_hook(HookTriggers::new().every_nth_instruction(5000), move |_, _| {
        if Instant::now() > *d2.lock().unwrap() { Err(mlua::Error::runtime("this ran for more than 3 seconds and was stopped")) } else { Ok(VmState::Continue) }
    }).map_err(inner)?;

    let log: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let l2 = log.clone();
    let say = lua.create_function(move |_, (kind, text): (String, mlua::LuaString)| {
        let mut l = l2.lock().unwrap();
        if l.len() < MAX_LOG { l.push((kind, text.to_string_lossy().chars().take(500).collect())) }
        Ok(())
    }).map_err(inner)?;
    let config = lua.create_table().map_err(inner)?;
    for k in ["name", "manufacturer", "model", "version", "creator"] {
        config.set(k, d[k].as_str().unwrap_or("")).map_err(inner)?;
    }
    config.set("file", format!("{}.c4z", src.file_stem().and_then(|n| n.to_str()).unwrap_or("driver"))).map_err(inner)?;
    let props = lua.create_table().map_err(inner)?;
    let listed = d["properties"].as_array().cloned().unwrap_or_default();
    for p in &listed {
        props.set(p["name"].as_str().unwrap_or(""), p["default"].as_str().unwrap_or("")).map_err(inner)?;
    }
    lua.globals().set("Properties", props.clone()).map_err(inner)?;
    let decode = lua.create_function(|lua, s: String| Ok(serde_json::from_str::<Value>(&s).ok().and_then(|v| lua.to_value(&v).ok()))).map_err(inner)?;
    let encode = lua.create_function(|_, v: mlua::Value| Ok(serde_json::to_string(&v).ok())).map_err(inner)?;
    let web = web.to_vec();
    let answer = lua.create_function(move |lua, at: String| {
        let Some(w) = web.iter().find(|w| !w.url.is_empty() && at.contains(&w.url)) else { return Ok((None, None, None)) };
        let h = lua.create_table()?;
        for (k, v) in &w.headers { h.set(k.as_str(), v.as_str())? }
        Ok((Some(w.code.unwrap_or(200)), Some(lua.create_string(&w.body)?), Some(h)))
    }).map_err(inner)?;
    let digest = lua.create_function(|lua, (kind, text): (String, mlua::LuaString)| {
        use sha2::Digest;
        if !kind.eq_ignore_ascii_case("SHA256") { return Ok(None) }
        lua.create_string(sha2::Sha256::digest(text.as_bytes())).map(Some)
    }).map_err(inner)?;
    let as64 = lua.create_function(|_, t: mlua::LuaString| { use base64::Engine; Ok(base64::engine::general_purpose::STANDARD.encode(t.as_bytes())) }).map_err(inner)?;
    // `require` finds the driver's own files, nothing else.
    let own: std::collections::BTreeMap<String, Vec<u8>> = fs.iter().filter(|(n, _)| n.ends_with(".lua")).map(|(n, b)| (n.clone(), b.clone())).collect();
    let loaded = lua.create_table().map_err(inner)?;
    let require = lua.create_function(move |lua, name: String| {
        if let Ok(v) = loaded.get::<mlua::Value>(name.as_str()) { if !v.is_nil() { return Ok(v) } }
        let path = name.replace('.', "/");
        let hit = [format!("{path}.lua"), format!("{path}/init.lua"), name.clone(), format!("{name}.lua")].into_iter().find_map(|n| own.get(&n).map(|b| (n, b)));
        let Some((n, b)) = hit else { return Err(mlua::Error::runtime(format!("module '{name}' is not in the driver"))) };
        let v: mlua::Value = lua.load(&b[..]).set_name(format!("@{n}")).set_mode(mlua::chunk::ChunkMode::Text).call(())?;
        let v = if v.is_nil() { mlua::Value::Boolean(true) } else { v };
        loaded.set(name, v.clone())?;
        Ok(v)
    }).map_err(inner)?;
    lua.load(include_str!("sim.lua")).set_name("@stand-in").call::<()>((say, config, decode, encode, answer, digest, as64)).map_err(inner)?;
    lua.globals().set("require", require).map_err(inner)?;

    let mut steps: Vec<Value> = Vec::new();
    let mut step = |what: String, f: &dyn Fn() -> mlua::Result<bool>| {
        *deadline.lock().unwrap() = Instant::now() + STEP;
        log.lock().unwrap().clear();
        // What it asked the web for is answered right after, and that may ask again.
        let r = f().and_then(|ran| { let due = lua.globals().get::<mlua::Function>("__web")?; for _ in 0..8 { if due.call::<i64>(())? == 0 { break } } Ok(ran) });
        let said = std::mem::take(&mut *log.lock().unwrap());
        if matches!(r, Ok(false)) && said.is_empty() { return true }
        let unknown: std::collections::BTreeSet<&String> = said.iter().filter(|(k, _)| k == "unknown").map(|(_, t)| t).collect();
        let error = r.as_ref().err().map(|e| { let m = message(e); let file = m.split(':').next().unwrap_or("").to_string(); let (line, text) = place(&file, &m); json!({ "file": if line > 0 { file } else { String::new() }, "line": line, "text": text, "maybe_not_real": !unknown.is_empty() }) });
        steps.push(json!({ "what": what, "error": error, "log": said.iter().filter(|(k, _)| k != "unknown").map(|(k, t)| json!({ "kind": k, "text": t })).collect::<Vec<_>>(), "not_played": unknown }));
        r.is_ok()
    };
    let g = lua.globals();
    let call = |name: &str, a: mlua::Result<mlua::MultiValue>| -> mlua::Result<bool> {
        match g.get::<mlua::Value>(name)? { mlua::Value::Function(f) => { f.call::<()>(a?)?; Ok(true) } _ => Ok(false) }
    };
    let started = step("Load the code".into(), &|| lua.load(&code[..]).set_name(format!("@{main}")).set_mode(mlua::chunk::ChunkMode::Text).exec().map(|_| true));
    if started {
        for f in ["OnDriverInit", "OnDriverLateInit"] { step(format!("Start: {f}"), &|| call(f, lua.pack_multi("DIT_STARTUP"))); }
        step("Timers it set".into(), &|| { g.get::<mlua::Function>("__due")?.call::<i64>(()).map(|n| n > 0) });
        for p in listed.iter().filter(|p| p["readonly"] != true && p["type"] != "LABEL") {
            let n = p["name"].as_str().unwrap_or("");
            step(format!("Setting \"{n}\" changed"), &|| call("OnPropertyChanged", lua.pack_multi(n)));
        }
        for a in d["actions"].as_array().into_iter().flatten().filter(|a| a["params"].as_array().is_none_or(|p| p.is_empty())) {
            step(format!("Action \"{}\"", a["name"].as_str().unwrap_or("")), &|| {
                let t: Table = lua.create_table()?;
                t.set("ACTION", a["command"].as_str().unwrap_or(""))?;
                call("ExecuteCommand", lua.pack_multi(("LUA_ACTION", t)))
            });
        }
        for c in d["commands"].as_array().into_iter().flatten().filter(|c| c["source"].as_str() != Some("proxy")) {
            step(format!("Command \"{}\"", c["name"].as_str().unwrap_or("")), &|| {
                let t: Table = lua.create_table()?;
                for p in c["params"].as_array().into_iter().flatten() {
                    let first = |k: &str| p[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
                    let v = first("default").or_else(|| p["items"][0].as_str().map(str::to_string)).or_else(|| first("minimum")).unwrap_or_default();
                    t.set(p["name"].as_str().unwrap_or(""), v)?;
                }
                call("ExecuteCommand", lua.pack_multi((c["name"].as_str().unwrap_or(""), t)))
            });
        }
        for c in said {
            step(format!("From connection {}: {}", c.connection, c.command), &|| {
                let t: Table = lua.create_table()?;
                for (k, v) in &c.params { t.set(k.as_str(), v.as_str())? }
                call("ReceivedFromProxy", lua.pack_multi((c.connection, c.command.as_str(), t)))
            });
        }
        step("Removed from the project: OnDriverDestroyed".into(), &|| call("OnDriverDestroyed", lua.pack_multi(())));
    }
    let after: Vec<Value> = listed.iter().map(|p| {
        let n = p["name"].as_str().unwrap_or("");
        json!({ "name": n, "before": p["default"], "after": if p["password"] == true { "(hidden)".into() } else { props.get::<Option<String>>(n).ok().flatten().unwrap_or_default() } })
    }).collect();
    let errors = steps.iter().filter(|s| !s["error"].is_null()).count();
    // The stand-in plays only part of what a controller has, so whether such a function is real cannot be told here.
    let strange: std::collections::BTreeSet<&str> = steps.iter().flat_map(|s| s["not_played"].as_array().into_iter().flatten()).filter_map(Value::as_str).filter(|n| *n != "Hash").collect();
    let warning = (!strange.is_empty()).then(|| format!("This try-out does not know {}: {}. It did nothing here. If the name is misspelt, the driver stops there on a controller, so compare it with Control4's list of functions.", if strange.len() == 1 { "this function" } else { "these functions" }, strange.iter().map(|n| format!("C4:{n}")).collect::<Vec<_>>().join(", ")));
    Ok(json!({ "ok": errors == 0, "errors": errors, "not_known": strange, "warning": warning, "steps": steps, "settings": after,
        "note": "Tried on this computer with a stand-in for the controller. Nothing was sent anywhere." }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(lua: &str) -> Value {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("lamp");
        workshop::new_driver(&f, "Lamp", "Example", false).unwrap();
        if !lua.is_empty() { std::fs::write(f.join("driver.lua"), lua).unwrap() }
        run(&f).unwrap()
    }
    #[test]
    fn the_starter_runs_clean() {
        let v = with("");
        assert_eq!(v["ok"], true, "{v:#}");
        assert!(v["settings"].as_array().unwrap().iter().any(|p| p["name"] == "Driver Status" && p["after"] == "Hello"));
        assert!(v["steps"].as_array().unwrap().iter().any(|s| s["what"] == "Command \"Say Hello\"" && s["log"].as_array().unwrap().iter().any(|l| l["kind"] == "event" && l["text"] == "Said Hello")));
    }
    #[test]
    fn the_web_and_the_device_can_be_played() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("lamp");
        workshop::new_driver(&f, "Lamp", "Example", false).unwrap();
        std::fs::write(f.join("driver.lua"), r#"
function ReceivedFromProxy(id, cmd, p)
  C4:url():SetOptions({ fail_on_error = false }):OnDone(function(t, all, err, msg)
    local r = all[#all]
    C4:UpdateProperty("Driver Status", r.code .. " " .. C4:JsonDecode(r.body).title .. " " .. p.LEVEL)
    C4:urlGet("https://example.com/old", {}, false, function(n, data, code, headers, e) print("old", code, data) end)
  end):Get("https://example.com/now?x=1", {})
end
function OnDriverLateInit() print(C4:Hash("SHA256", "abc", { return_encoding = "HEX" })) C4:url():Get("https://example.com/none") end
"#).unwrap();
        let web = [Web { url: "/now".into(), body: r#"{"title":"Song"}"#.into(), ..Default::default() }, Web { url: "/old".into(), code: Some(404), body: "gone".into(), ..Default::default() }];
        let v = play(&f, &web, &[Said { connection: 5001, command: "PLAY".into(), params: [("LEVEL".to_string(), "7".to_string())].into() }]).unwrap();
        assert_eq!(v["ok"], true, "{v:#}");
        let all = v["steps"].to_string();
        assert!(all.contains("Driver Status = 200 Song 7") && all.contains("old\\t404\\tgone") && all.contains("ba7816bf8f01cfea") && all.contains("no answer comes"), "{all}");
    }
    #[test]
    fn mistakes_have_a_line() {
        assert_eq!(syntax("driver.lua", b"local a = 1\nif a then\n").unwrap().0, 3);
        assert!(syntax("driver.lua", b"goto x ::x::").is_none(), "the controller's Lua knows goto");
        let v = with("function ExecuteCommand(c, p)\n  local x = nil\n  return x.y\nend");
        let s = v["steps"].as_array().unwrap().iter().find(|s| !s["error"].is_null()).unwrap().clone();
        assert_eq!((s["error"]["file"].as_str(), s["error"]["line"].as_i64()), (Some("driver.lua"), Some(3)), "{s}");
    }
    #[test]
    fn the_box_is_closed_and_stops() {
        let v = with("print(io, package, debug, jit, os.execute, os.remove, dofile) print(loadstring(\"\\27LJ\")) print(pcall(require, 'ffi'))");
        let t = v["steps"][0]["log"].to_string();
        assert!(t.contains("nil\\tnil\\tnil\\tnil\\tnil\\tnil\\tnil"), "{t}");
        assert!(t.contains("not in the driver"), "{t}");
        let v = with("while true do end");
        assert!(v["steps"][0]["error"]["text"].as_str().unwrap().contains("3 seconds"), "{v:#}");
        let v = with("coroutine.wrap(function() while true do end end)()");
        assert_eq!(v["ok"], false);
    }
}
