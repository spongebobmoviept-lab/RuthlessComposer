# web-pages-and-webview
Read this when a driver shows its own page in the Control4 apps or on touch screens.

## Shape
- Proxy `uibutton` on 5001. In `<capabilities>`: `<web_view_url proxybindingid="5001">controller://driver/<c4z name>/index.html</web_view_url>` and `<mobile_web_view_enabled>true</mobile_web_view_enabled>`.
- The path is counted from `www/` in the driver. The same files are served at `http://<controller>/driver/<c4z name>/...`, without any sign-in: no secrets in them.
- Pages open on phones, tablets and touch screens, not on remotes or on the TV menu: give those another way (a plain button with an event).
- An address that is only known later: `C4:SendToProxy(5001, "URL_CHANGED", {url=...}, "NOTIFY")`. Sent too early, it is lost. Send it about 3 s after `OnDriverLateInit` and again after 60 s.

## Page and driver talk
- Page to driver: `C4.sendCommand("MY_COMMAND", JSON.stringify(data), true, true)` arrives in `ExecuteCommand`.
- Driver to page: `C4:SendDataToUI("STATE", {json = C4:JsonEncode(state)})` arrives in the page's global function `onDataToUi`, spelled exactly so (define `onDataToUI` as well), after `C4.subscribeToDataToUi(true)`. One JSON text holds everything: single values change their type on the way (`007`, `false`).
- The parameter of `sendCommand` must be a text.
- Variables: `C4.subscribeToVariable(name)`, answers in `onVariable(name, value)`, two arguments.
- The `C4` object exists only on pages from `controller://`, the controller itself, or Control4's own addresses. On any other page there is none; test `window.C4`, and show example data then, which also makes building the page easy.
- Which room: ask with `getRoomID`, the answer comes into `onSetRoomID`. The command the driver gets on opening (`SELECT`) holds the room too; compare its name without looking at capitals, as OS 4 sends `Select`.

## A link that holds
- The first push after subscribing can get lost. Let the page say hello every 3 s until it gets an answer, then a ping every 15 s.
- A push can reach pages of other copies of the same driver. Give each page a random id, send it along with hello, and put it and the driver's device id into the answer.
- Put a start number (new at each load of the driver) and a counter into every state, so that a page left open notices a reload.
- Push only while a page said something in the last 45 s, and only when the state changed.

## Own server for more
- A server from `C4:CreateServer` on another port can serve live data. The page then calls another address: answer with `Access-Control-Allow-Origin`, and send with type `text/plain` to avoid the extra question browsers ask first.
- A page opened over https cannot load http parts.
- On OS 4 the app's own layer broke `XMLHttpRequest` with a body: use `fetch()`.

## What the app's browser cannot do
- `confirm()` returns false at once: use a second tap ("Tap again to delete") or an own dialog.
- Touch screens have an old browser: no `??`, no `?.`, no `catch {}` without a name. Test on the oldest device.
- They are slow: keep the page simple.
- On iPhone in OS 4 a bar covers about 78 px at the bottom: leave 96 px free.
- No typing if a choice does it.

## Files get stuck in the cache
- Pages, scripts and pictures are cached hard. Give changed files a new name or `?v=<version>`; the first page itself must be changed in the address in driver.xml.
- After a live update page files were new at once in some cases and old in others: look at a version text on the page.
- Lua cannot open files in `www/` by a relative path. What Lua needs belongs in a Lua file.

## Changes with weight
- When a page changes programming or many devices, collect the changes and send them with one "Review and apply".
- The driver checks every value that comes from a page. Anyone in the network can send it.
