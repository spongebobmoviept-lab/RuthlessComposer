# Plugging in Guides

Three new crates, nothing else depends on them yet:

| crate | what |
| --- | --- |
| `crates/areas/c4-area-docs` (area `docs`) | finds, fetches, keeps and searches the guides; all of it as ops |
| `app/crates/reader` | shows a PDF, a help page or Markdown |
| `app/crates/ui-docs` | the page "Guides", and `DeviceGuides` for the Documentation tab |

`app/crates/kit/src/doc.rs` was extended for the reader; `kit::Doc` works as before for the parts that use it. A long page
opens without a stop now: only what is seen is laid out at once.

Checked on Dec 23, 05:10 with a copy of the project: with these lines the program and `c4-mcp` build, and the tests of `composer`,
`kit`, `ui-system`, `ui-shell`, `ui-drivers`, `c4-mcp` and these three pass. The three also compile for both kinds of Mac: checked
with note 20b of `ROUND-2-NOTES.md` in place and the Lua engine of `c4-area-drivers` left out, because LuaJIT does not build for a
Mac from here. Section 5 is in the project already; 1 to 4 are not.

## 1. The page

`app/Cargo.toml`: add `"ui-docs"` to `default`, and

```toml
# [features]
ui-docs = ["dep:ui-docs"]
# [dependencies]
ui-docs = { path = "crates/ui-docs", optional = true }
```

Only for builds while developing (the dark paper is worked out in `reader` itself), beside `[profile.dev.package."*"]`:

```toml
[profile.dev.package.reader]
opt-level = 2
```

`app/src/modules.rs`, after `ui_drivers`:

```rust
        #[cfg(feature = "ui-docs")] ui_docs::module(),
```

`app/tools/env.sh`: `keys="system connections script actions agents media tools drivers docs shell field"`

## 2. Before a controller is connected

`app/src/frame.rs`, `fn main`: the guides need no session.

```rust
        // Without a session there is nothing an area could show. The guides are there all the same.
        let state = self.ops.status();
        if self.area_key() != "docs" && state["state"] != "connected" && (state["configured"] != true || state["wanted"] == false || !state["error"].is_null()) {
```

## 3. The command palette, and an icon of its own

`app/crates/ui-shell/src/windows.rs`, `PAGES`: 10 instead of 9, and after `drivers`: `("docs", "Guides", Icon::Book)`.

`app/crates/kit/src/icon.rs`, at the end of the line of the screens: `Book "book" BOOK_OPEN_TEXT blue;`. Without it the page
shows a sheet of paper; with it `ui_docs` takes the book by itself.

## 4. MCP

`crates/c4-mcp/Cargo.toml`: add `"area-docs"` to `default`, and

```toml
# [features]
area-docs = ["dep:c4-area-docs"]
# [dependencies]
c4-area-docs = { path = "../areas/c4-area-docs", optional = true }
```

`crates/c4-mcp/src/areas.rs`: `"area-docs" => c4_area_docs,`

An AI then has `search`, `for_item`, `for_model`, `open` and `read` (the words of a page) like a person. Only `note_set`,
`save_for_project`, `save_stop` and `forget` change something, and only on this computer.

## 5. The Documentation tab of a device (done, Dec 23)

`app/crates/ui-system/Cargo.toml`: `ui-docs = { path = "../ui-docs" }`

`app/crates/ui-system/src/pages.rs`: in `struct Pages` replace `doc: HashMap<String, kit::Doc>,` by
`guides: ui_docs::DeviceGuides,` (then `use std::collections::HashMap;` can go), and the whole `docs` by

```rust
    pub fn docs(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) { self.guides.show(ui, cx, item.id) }
```

`app/crates/ui-system/src/detail.rs`: every device has the tab now, also one whose driver has no manual:

```rust
        if item.kind == "device" { list.push((Tab::Docs, "Documentation")) }
```

`app/crates/ui-system/src/lib.rs`, in `module()`: `.ops(ui_docs::ops())`, so that the tab also works when that part is built
alone. The page brings the same set; the first one is taken.

## 6. Opening a guide from elsewhere

Any page may send `Msg::Show("docs")` and one of these:

```rust
Msg::OpenItem { area: "docs", id }                                                                    // a device of the project (needs no Show)
Msg::Other { to: "docs", what: "model", data: json!({ "maker": m, "model": x, "name": n, "file": f }) } // a driver that is not in the project
Msg::Other { to: "docs", what: "search", data: json!({ "text": t }) }
Msg::Other { to: "docs", what: "open", data: json!({ "link": l }) }                                     // or "id"; also "find" and "page"
```

Good places: "Guides" in the menu of a device in System Design, and beside a driver on the page Drivers.

## On a Mac and on Windows

The OpenSSL that is built in there knows no certificate authorities, so every https connection would be refused. Guides takes
those of the system (`fn connector` in `c4-area-docs/src/net.rs`, crate `rustls-native-certs`, not used on Linux). The other
places that go to the internet need the same, best as one function in `c4-core`: `c4-area-drivers/src/online.rs`,
`c4-core/src/cloud/account.rs`.

## Good to know

- Kept in the data folder of the program under `docs`: `list.json`, `help.json`, `kept.json`, `files/`, `notes/*.md`.
- The settings are `docs.tab`, `docs.all`, `docs.open`, `docs.dark`, `docs.folder`.
- Events: `docs.save` (how far saving is) and `docs.changed`.
- For tests: `C4_DOCS_OFFLINE=1` lets nothing out; `C4_DOCS_TAPE=<folder>` keeps every answer of the makers' sites and gives it
  again; `C4_DRIVER_LIBRARY=<folder>` is one more place with driver files.
- Look at it alone: `cargo run -p ui-docs --example guides -- --device control4_core5.c4i@Rack --shot a.png` and
  `cargo run -p reader --example look -- FILE.pdf` on a private display.
- `kit::search` says that Esc empties it, but egui takes the cursor out of the field before that is looked at: in
  `kit/src/controls.rs` it should be `resp.lost_focus()` instead of `resp.has_focus()`. Guides does it itself for now.
