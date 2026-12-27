//! Area `drivers`: the driver library on this PC, the drivers the project uses, the driver
//! view of one device, adding a device from a driver, and a reader for `.c4i` / `.c4z`
//! driver files.
//!
//! Sources, kept apart:
//! * **this PC**: driver files in the library folders ([`library`]), read with [`driverfile`];
//! * **the project**: what the Director sends with the item list ([`project`]);
//! * **the controller's file service** (HTTPS): which driver files the controller holds and
//!   copying one to it ([`project::controller_files`], [`project::install`]). Proven on a sealed 4.3.0 controller;
//! * **the public driver database** ([`online`]): search, newest versions, download;
//! * **our own drivers** ([`workshop`], [`sim`]): make, edit, check, try, pack, release.
//!
//! What is not here because its wire shape was never captured is listed by the op
//! `pending`, so the UI can show each as a disabled control with its reason.

pub mod ai;
pub mod compare;
pub mod driverfile;
pub mod files;
pub mod library;
pub mod online;
pub mod project;
pub mod shelf;
pub mod sim;
pub mod autoupdate;
pub mod codes;
pub mod workshop;

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};

/// The area key: `POST /api/drivers/<op>`.
pub const KEY: &str = "drivers";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director"),
    OpInfo::read("library", "Every driver known on this PC (files in the library folders plus the built-in catalog), the folders searched and the pinned drivers. Does not touch the Director")
        .args("{ rescan?: boolean }"),
    OpInfo::read("search", "Find drivers on this PC by words (name, model, manufacturer, proxy, command or connection name) and filters")
        .args("{ q?: string, manufacturer?: string, proxy?: string, category?: string, control?: string, agents?: boolean, with_file?: boolean, from?: number, size?: number }"),
    OpInfo::read("file", "Read one driver file on this PC in full: properties, actions, commands, events, connections, documentation, Lua, archive members. Give its path, or its file name to open the library copy")
        .args("{ path?: string, name?: string }"),
    OpInfo::read("inspect_upload", "Read a driver file sent as base64 (for a file picked in the browser)")
        .args("{ name: string, data: string }"),
    OpInfo::read("browse", "Folders and driver files in one folder of this PC, for picking a driver file. all: true lists every file")
        .args("{ path?: string, all?: boolean }"),
    // These four change a setting on this computer: declared as changes, so every screen reads the library again.
    OpInfo::write("folder_add", "Add a folder of this PC to the library folders (a local setting; nothing on the controller changes)")
        .args("{ path: string }").local(),
    OpInfo::write("folder_remove", "Stop searching one folder (a local setting; no file is deleted)")
        .args("{ path: string }").local(),
    OpInfo::read("pins", "The user's short list of drivers, My Drivers. Does not look through the folders and does not touch the Director"),
    OpInfo::write("pin", "Put a driver on the user's short list, My Drivers > Pinned (a local setting)").args("{ file: string }").local(),
    OpInfo::write("unpin", "Take a driver off the short list (a local setting)").args("{ file: string }").local(),
    OpInfo::read("in_project", "Every driver file the project uses with its version on the controller and in the library, the devices that use it, and the rooms"),
    OpInfo::read("rooms", "The rooms a device can be added to"),
    OpInfo::read("device", "The driver view of one device: properties with their values, actions, commands, events, declared connections with what each is bound to, variables, documentation and Lua")
        .args("{ id: number }"),
    OpInfo::read("item_xml", "One device exactly as the controller describes it (the raw GetItem reply)").args("{ id: number }"),
    OpInfo::read("discovered", "Devices that announce themselves on the controller's network (SDDP), the driver file each one names, the project item it already is, and other items with the same driver. here: true also listens on the network of this computer")
        .args("{ here?: boolean }"),
    OpInfo::read("match_driver", "Find the driver file for a discovered device: the one it names, else by its type in the online database")
        .args("{ driver?: string, type?: string, model?: string, manufacturer?: string }"),
    OpInfo::read("online_search", "Search the public online driver database. No login. local_version says what this computer has")
        .args("{ q?: string, manufacturer?: string, model?: string, proxy?: string, agents?: boolean, certified?: boolean, from?: number, size?: number, os?: string }"),
    OpInfo::read("check_online", "The newest online version of each driver file (null: not in the database). Without files: every driver the project uses")
        .args("{ files?: string[], os?: string }"),
    OpInfo::read("compare", "What is different between two driver files or driver folders: settings, commands, events, connections, files, and the changed lines")
        .args("{ a: string, b: string }"),
    OpInfo::read("add_plan", "Where the driver of a new device would come from: controller, library or online. Changes nothing").args("{ file: string }"),
    OpInfo::read("controller_files", "Every driver file the controller holds, from its own file service: name, version, how many items of the project use it, and whether it can be taken off (can_remove, else why_not)").quiet(),
    OpInfo::read("pending", "Driver features of Composer that are not available yet, each with the reason"),
    OpInfo::write("add_device", "Add a device to a room from a driver file (full file name). A driver the controller does not have is fetched by itself: from the library on this computer, else from the online database. install: false leaves that out; dry_run: true only says what would happen. found: the uuid of a device from discovered; the new device is then tied to it, so it has its network address at once. address: the IP address of a device the controller did not hear itself; it is set when the driver has one network connection, else note says what is left to do")
        .args("{ room: number, name: string, file: string, install?: boolean, dry_run?: boolean, found?: string, address?: string }"),
    OpInfo::write("this_is", "A device of the project is this one on the network: it gets its address. found: the uuid of a device from discovered, which the controller then follows to any address; address: an IP address, for one that only a scan or OvrC knows").args("{ id: number, found?: string, address?: string }"),
    OpInfo::write("remove_device", "Remove one device and its proxies from the project. with: more items that came with it (created of add_device), removed too").args("{ id: number, with?: number[] }"),
    OpInfo::write("set_property", "Change one driver property of a device").args("{ id: number, name: string, value: string }"),
    OpInfo::write("run_action", "Run one action of a device's driver (a button of its Actions tab). Actions that take values are refused")
        .args("{ id: number, command: string }"),
    OpInfo::write("install", "Put a driver file on the controller and read it back. newest: true asks the online database for a newer one first; online: true takes exactly the online version, even when this computer has a newer one; on_controller: true takes the file the controller has already, for devices that still run an older one; sha picks one version of this computer. replace: true overwrites the controller's copy for every device that uses it and needs confirm: true; the old copy is kept in the library, and kept_sha puts exactly that one back with install. added: true says that the controller did not have the file; uninstall takes it off again")
        .args("{ file: string, sha?: string, newest?: boolean, online?: boolean, on_controller?: boolean, replace?: boolean, confirm?: boolean }"),
    OpInfo::write("uninstall", "Take a driver file that no device uses off the controller. Refused for a file an item of the project uses and for Control4's own files (see controller_files). A copy is kept in the library first; kept_sha puts exactly that one back with install. Needs confirm: true").args("{ file: string, confirm: true }"),
    OpInfo::write("save_from_controller", "Back up driver files from the controller into the library, every one without files. Call it again with left until that is empty")
        .args("{ files?: string[] }"),
    OpInfo::write("download", "Get the newest version of a driver from the online database into the library. Checked against its checksum").args("{ file: string, os?: string }"),
    OpInfo::read("shelf", "The Driver Library: every driver of the online database as a list on this computer, and which of them were downloaded. state: here, newer (an older version is here) or missing. shas: true adds the hashes of all that fit and are not here, for shelf_get. Asks nobody")
        .args("{ q?: string, show?: 'all' | 'here' | 'missing' | 'newer', kind?: string, maker?: string, from?: number, size?: number, shas?: boolean }"),
    OpInfo::read("shelf_work", "What the Driver Library does now: reading the list or downloading, how far it is, and what could not be downloaded").quiet(),
    OpInfo::write("shelf_folder", "Keep the Driver Library in another folder of this computer; empty for the usual one. A folder that was filled elsewhere is used as it is. Nothing is moved").args("{ path: string }").local(),
    OpInfo::read("shelf_look", "Read the whole list of the online database anew, slowly. It goes on by itself for some minutes: see shelf_work"),
    OpInfo::read("shelf_get", "Download drivers into the Driver Library, one after the other: these shas of shelf, or with go_on what was left the last time. It goes on by itself: see shelf_work").args("{ shas?: string[], go_on?: boolean }"),
    OpInfo::read("shelf_stop", "Stop reading the list or downloading. What is here stays, the rest can go on later"),
    OpInfo::write("shelf_remove", "Delete downloaded drivers of the Driver Library from this computer. They stay on the list. Needs confirm: true").args("{ shas: string[], confirm: boolean }").local(),
    OpInfo::write("import", "Add driver files, or every driver file in folders, to the library. Every version is kept").args("{ paths: string[] }"),
    OpInfo::write("copy_out", "Copy a driver file from the library to a folder of this computer. sha picks a version, else the newest. replace: true overwrites a different file there")
        .args("{ file: string, sha?: string, to: string, replace?: boolean }"),
    OpInfo::write("library_backup", "Copy every version of every driver into a new folder inside to, each one read back and checked. import brings it back").args("{ to: string }"),
    OpInfo::read("workshop_list", "Our own drivers that are being worked on"),
    OpInfo::read("workshop_open", "One of our drivers and the files in it").args("{ folder: string }"),
    OpInfo::read("workshop_read", "One text file of our driver, with a sha for workshop_save").args("{ folder: string, name: string }"),
    OpInfo::read("workshop_check", "Find mistakes in a driver folder or .c4z before a controller does, with file and line").args("{ folder: string }"),
    OpInfo::read("workshop_try", "Run the Lua of a driver folder or .c4z on this computer with a stand-in for the controller: start, timers, every setting, action and command. web: what an address answers there (whatever has url in it), send: commands that come from the device of a connection. Nothing is sent anywhere").args("{ folder: string, web?: [{ url: string, code?: number, body: string, headers?: object }], send?: [{ connection: number, command: string, params?: object }] }"),
    OpInfo::write("workshop_new", "Start a new driver. control network: a small Lua driver that works. control ir or serial: a driver made of codes for one type of device (type: ASwitch, AVSwitch, Cable Box, CD Player, Disc Changer, DVD Player, Plasma, Projector, Receiver, Satellite Receiver, Television, Tuner, VCR); fill in its codes with workshop_codes_save")
        .args("{ name: string, maker: string, address?: boolean, control?: \"network\" | \"ir\" | \"serial\", type?: string, model?: string, creator?: string, folder?: string }"),
    OpInfo::read("workshop_codes", "An infrared or serial driver as a form: device info, codes, inputs and outputs, macros. The usual codes and macros of its type are listed too, also when they are empty").args("{ folder: string }"),
    OpInfo::write("workshop_codes_save", "Write the changed parts of that form: any of info, codes, connections, macros, each complete. was is the sha from workshop_codes; without it the form is matched to the file as it is now. exact puts back a whole text when the file still has its sha. Codes are checked first; nothing is written when one is wrong. What is not in the form stays as it is in the file")
        .args("{ folder: string, was?: string, exact?: { was: string, text: string }, info?: object, codes?: object[], connections?: object[], macros?: object[] }"),
    OpInfo::read("auto_update", "The Driver Update agent: whether it updates drivers by itself"),
    OpInfo::read("auto_update_list", "The drivers and agents the Driver Update agent knows, each with include (it is updated by itself). The controller asks the online database for it, so it needs internet and some seconds"),
    OpInfo::write("auto_update_set", "Switch automatic driver updates on or off (Driver Update agent)").args("{ enabled: boolean }"),
    OpInfo::write("auto_update_run", "Have the Driver Update agent look for newer drivers now and update them (Composer's Execute). It asks the online database, changes every driver that is not left out, and the devices may stop for a moment. The versions they have now are copied to this computer first. changed: what it updated, with both versions. Needs confirm: true").args("{ confirm: boolean }"),
    OpInfo::write("auto_update_choose", "Let the Driver Update agent update these drivers, or leave them alone").args("{ files: string[], include: boolean }"),
    OpInfo::write("export_as", "Copy a driver file to a folder with another manufacturer, model or driver creator written in it (Composer's Export Driver As). The file on this computer and on the controller stay as they are").args("{ file: string, to: string, sha?: string, manufacturer?: string, model?: string, creator?: string, replace?: boolean }"),
    OpInfo::write("workshop_edit", "Open a driver of this computer in the workshop to change that driver itself: it keeps its file name, and the next build gets the next version. already: it was open").args("{ file: string }"),
    OpInfo::write("workshop_copy", "Make an editable copy of any driver file (full path) under a new name").args("{ path: string, name: string, folder?: string }"),
    OpInfo::write("workshop_add", "List a driver folder that is somewhere else on this computer").args("{ folder: string }"),
    OpInfo::write("workshop_forget", "Take a driver folder off the list. No file is removed").args("{ folder: string }"),
    OpInfo::write("workshop_save", "Write one text file of our driver. was is the sha from workshop_read; a file that changed since is refused").args("{ folder: string, name: string, text: string, was?: string }"),
    OpInfo::write("workshop_file_add", "Add a file to our driver, empty or copied from a full path").args("{ folder: string, name: string, from?: string }"),
    OpInfo::write("workshop_file_remove", "Take a file out of our driver. It is kept in the folder .removed").args("{ folder: string, name: string }"),
    OpInfo::write("workshop_part", "Write a setting, action, command or event into driver.xml. For a LIST choices are its values, for a RANGED_INTEGER smallest and largest. Returns the Lua to handle it")
        .args("{ folder: string, kind: 'setting'|'action'|'command'|'event', name: string, type?: 'STRING'|'LIST'|'RANGED_INTEGER'|'PASSWORD'|'LABEL', choices?: string, default?: string, description?: string }"),
    OpInfo::write("workshop_ai_ask", "Have the AI of this computer make or change a driver in the workshop. It asks what it has to know, writes the files, checks them, tries them on the stand-in and mends them. It only looks at the open system and never puts anything on a controller. Answers at once; workshop_ai tells how far it is. more: true goes on with the talk before, folder: the driver it works on (left out: it starts a new one), device: the item that runs this driver, whose log it reads")
        .args("{ text: string, files?: string[], folder?: string, more?: boolean, device?: number }").local().person(),
    OpInfo::read("workshop_ai", "How far the AI of the workshop is: state, steps, said, talk; folder it works in, what it changed, what is still wrong with the driver").quiet(),
    OpInfo::read("workshop_ai_stop", "Stop the AI of the workshop. What it wrote stays"),
    OpInfo::read("workshop_ai_new", "Forget the talk with the AI of the workshop, to begin another driver"),
    OpInfo::write("workshop_ai_back", "Swap a driver with what it was before the AI changed it; once more brings the change back. when: changed.when of workshop_ai").args("{ folder: string, when: string }").local(),
    OpInfo::write("workshop_place", "Try our driver on the open controller: builds it, puts the file there and adds one device from it, in the room given or in a new room Driver test. A device it was tried with before is used again. The project changes; workshop_unplace takes it all back. Needs confirm: true").args("{ folder: string, room?: number, confirm: boolean }"),
    OpInfo::write("workshop_unplace", "Take the tried device out of the project again, and the room Driver test when it was made for it and is empty").args("{ id: number, room?: number }"),
    OpInfo::write("workshop_pack", "Build the driver file. The version goes up by itself when something changed").args("{ folder: string }"),
    OpInfo::write("workshop_release", "Check, pack and keep our driver in the library, ready to add to projects").args("{ folder: string }"),
    OpInfo::write("workshop_test", "Run our driver on an empty virtual controller in a throwaway room, then remove it. Refused when the project has rooms or devices. Needs confirm: true").args("{ folder: string, confirm: boolean }"),
];

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    match op {
        "ping" => Ok(json!({ "area": KEY, "pong": true })),
        "library" => library::library(ctx, a.bool_or("rescan", false)?).await,
        "search" => library::search(ctx, &a).await,
        "file" => library::file(ctx, a.opt_str("path")?, a.opt_str("name")?).await,
        "inspect_upload" => library::inspect_upload(a.str("name")?, a.str("data")?).await,
        "browse" => library::browse(a.opt_str("path")?, a.bool_or("all", false)?).await,
        "folder_add" => library::folder_change(ctx, a.str("path")?, true).await,
        "folder_remove" => library::folder_change(ctx, a.str("path")?, false).await,
        "pins" => library::pins(ctx),
        "pin" => library::pin_change(ctx, a.str("file")?, true).await,
        "unpin" => library::pin_change(ctx, a.str("file")?, false).await,
        "in_project" => project::in_project(ctx).await,
        "rooms" => project::rooms(ctx).await,
        "device" => project::device(ctx, a.i64("id")?).await,
        "item_xml" => project::item_xml(ctx, a.i64("id")?).await,
        "discovered" => project::discovered(ctx, a.bool_or("here", false)?).await,
        "match_driver" => project::match_driver(ctx, a.str_or("driver", "")?, a.str_or("type", "")?, a.str_or("model", "")?, a.str_or("manufacturer", "")?).await,
        "online_search" => online::search(ctx, &a).await,
        "check_online" => {
            let mut files = strings(&a, "files")?;
            if files.is_empty() {
                let p = project::in_project(ctx).await?;
                files = p["drivers"].as_array().into_iter().flatten().filter_map(|d| d["file"].as_str().map(str::to_string)).collect();
            }
            online::check(ctx, files, a.opt_str("os")?.map(str::to_string)).await
        }
        "compare" => compare::compare(a.str("a")?, a.str("b")?).await,
        "add_plan" => project::add_plan(ctx, a.str("file")?).await,
        "controller_files" => project::controller_files(ctx).await,
        "pending" => Ok(pending()),
        "add_device" => project::add_device(ctx, a.i64("room")?, a.str("name")?, a.str("file")?, a.bool_or("install", true)?, a.bool_or("dry_run", false)?, a.opt_str("found")?, a.opt_str("address")?).await,
        "this_is" => project::this_is(ctx, a.i64("id")?, a.opt_str("found")?, a.opt_str("address")?).await,
        "remove_device" => project::remove_device(ctx, a.i64("id")?, if a.has("with") { a.parse_key("with")? } else { Vec::new() }).await,
        "set_property" => project::set_property(ctx, a.i64("id")?, a.str("name")?, a.str("value")?).await,
        "run_action" => project::run_action(ctx, a.i64("id")?, a.str("command")?).await,
        "install" => {
            let replace = a.bool_or("replace", false)?;
            if replace { confirm(&a, "This overwrites the driver on the controller for every device that uses it. The old file is kept on this computer.")? }
            let take = if a.bool_or("on_controller", false)? { project::Take::Controller } else if a.bool_or("online", false)? { project::Take::Online } else if a.bool_or("newest", false)? { project::Take::Newest } else { project::Take::Here };
            project::install(ctx, a.str("file")?, a.opt_str("sha")?, replace, take).await
        }
        "uninstall" => {
            confirm(&a, "This takes the driver file off the controller. A copy is kept on this computer.")?;
            project::uninstall(ctx, a.str("file")?).await
        }
        "save_from_controller" => project::save_from_controller(ctx, strings(&a, "files")?).await,
        "download" => online::download(ctx, a.str("file")?, a.opt_str("os")?).await,
        "import" => library::import(ctx, strings(&a, "paths")?).await,
        "copy_out" => library::copy_out(ctx, a.str("file")?, a.opt_str("sha")?, a.str("to")?, a.bool_or("replace", false)?).await,
        "library_backup" => library::backup(ctx, a.str("to")?).await,
        "shelf_remove" => {
            confirm(&a, "This deletes the downloaded files from this computer.")?;
            shelf::dispatch(op, &a, ctx).await
        }
        o if o.starts_with("shelf") => shelf::dispatch(op, &a, ctx).await,
        "workshop_list" => workshop::list(ctx).await,
        "workshop_open" => workshop::open(ctx, a.str("folder")?).await,
        "workshop_read" => workshop::read(a.str("folder")?, a.str("name")?).await,
        "workshop_check" => workshop::check_op(a.str("folder")?).await,
        "workshop_try" => workshop::try_op(a.str("folder")?, some(&a, "web")?.unwrap_or_default(), some(&a, "send")?.unwrap_or_default()).await,
        "workshop_new" if !matches!(a.str_or("control", "network")?, "network" | "") => workshop::create_codes(ctx, a.str("name")?, a.str("maker")?, a.str_or("model", "")?, a.str_or("creator", "")?, a.str_or("type", "")?, a.str("control")?, a.opt_str("folder")?).await,
        "workshop_codes" => codes::read_op(a.str("folder")?),
        "workshop_codes_save" => {
            let part = codes::Change { info: some(&a, "info")?, codes: some(&a, "codes")?, connections: some(&a, "connections")?, macros: some(&a, "macros")? };
            codes::save_op(a.str("folder")?, a.opt_str("was")?.filter(|w| !w.is_empty()), part, some::<Exact>(&a, "exact")?.map(|e| (e.was, e.text))).await
        }
        "workshop_new" => workshop::create(ctx, a.str("name")?, a.str("maker")?, a.bool_or("address", false)?, a.opt_str("folder")?).await,
        "auto_update" => autoupdate::read(ctx).await,
        "auto_update_list" => autoupdate::drivers(ctx).await,
        "auto_update_set" => autoupdate::set(ctx, a.bool("enabled")?).await,
        "auto_update_run" => {
            confirm(&a, "The controller updates every driver that has a newer version online and is not left out. Its devices may stop for a moment.")?;
            autoupdate::run(ctx).await
        }
        "auto_update_choose" => autoupdate::choose(ctx, &a.parse_key::<Vec<String>>("files")?, a.bool("include")?).await,
        "export_as" => { let (m, o, c) = (a.opt_str("manufacturer")?, a.opt_str("model")?, a.opt_str("creator")?); let head: Vec<(&str, &str)> = [("manufacturer", m), ("model", o), ("creator", c)].into_iter().filter_map(|(k, v)| Some((k, v?))).collect(); workshop::export_as(ctx, a.str("file")?, a.opt_str("sha")?, a.str("to")?, &head, a.bool_or("replace", false)?).await }
        "workshop_edit" => workshop::edit(ctx, a.str("file")?).await,
        "workshop_copy" => workshop::copy(ctx, a.str("path")?, a.str("name")?, a.opt_str("folder")?).await,
        "workshop_add" => workshop::known(ctx, a.str("folder")?, true).await,
        "workshop_forget" => workshop::known(ctx, a.str("folder")?, false).await,
        "workshop_save" => workshop::save(a.str("folder")?, a.str("name")?, a.str("text")?, a.opt_str("was")?).await,
        "workshop_file_add" => workshop::file_add(a.str("folder")?, a.str("name")?, a.opt_str("from")?).await,
        "workshop_file_remove" => workshop::file_remove(a.str("folder")?, a.str("name")?).await,
        "workshop_part" => workshop::part(a.str("folder")?, &a).await,
        "workshop_ai_ask" => ai::ask(ctx, a.str("text")?, strings(&a, "files")?, a.opt_str("folder")?, a.bool_or("more", false)?, a.opt_i64("device")?).await,
        "workshop_ai" => Ok(ai::follow()),
        "workshop_ai_stop" => Ok(json!({ "stopping": c4_ai::stop(ai::PLACE) })),
        "workshop_ai_new" => ai::forget(),
        "workshop_ai_back" => ai::back(a.str("folder")?, a.str("when")?),
        "workshop_place" => {
            confirm(&a, "This puts unproven driver code on the open controller and adds a device for it.")?;
            workshop::place(ctx, a.str("folder")?, a.opt_i64("room")?).await
        }
        "workshop_unplace" => workshop::unplace(ctx, a.i64("id")?, a.opt_i64("room")?).await,
        "workshop_pack" => workshop::pack_op(a.str("folder")?).await,
        "workshop_release" => workshop::release(ctx, a.str("folder")?).await,
        "workshop_test" => {
            confirm(&a, "This runs unproven driver code on the open controller.")?;
            workshop::test(ctx, a.str("folder")?).await
        }
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// The text a driver had before, for an undo.
#[derive(serde::Deserialize)]
struct Exact { was: String, text: String }
fn some<T: serde::de::DeserializeOwned>(a: &Args, key: &str) -> AreaResult<Option<T>> {
    if a.has(key) { a.parse_key(key).map(Some) } else { Ok(None) }
}
fn strings(a: &Args, key: &str) -> AreaResult<Vec<String>> {
    if a.has(key) { a.parse_key(key) } else { Ok(Vec::new()) }
}
fn confirm(a: &Args, what: &str) -> AreaResult<()> {
    if a.bool_or("confirm", false)? { return Ok(()) }
    Err(AreaError::new(409, "needs_confirm", format!("{what} Send it again with confirm: true to run it.")))
}

/// What real Composer does with drivers that this program cannot do yet, and why. The UI
/// shows each as a disabled control with `reason`. Swapping the driver of a device is not here any
/// more: `system/replace_plan` and `system/replace` do it, and the page hands over to them.
fn pending() -> Value {
    json!({ "features": [
        { "key": "lua_execute", "label": "Execute Lua",
          "reason": "How Composer sends a Lua command to a driver, and how the output comes back, has not been captured yet." },
        { "key": "action_params", "label": "Actions with values",
          "reason": "How Composer sends the values of an action has not been captured yet. Actions without values work." },
        { "key": "ir_learn", "label": "Learn a code from a remote",
          "reason": "How a controller hands over a code it learned from a remote has not been captured yet. Paste the code (Pronto hex)." },
    ]})
}
