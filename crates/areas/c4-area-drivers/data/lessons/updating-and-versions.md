# updating-and-versions
Read this before you change a driver that is already in a project, choose its file name or version, pack it, or let it update itself.

## Update in place, never delete and add again
- Never delete a driver and add it again to force a new version. The new copy gets another device id and an empty store: programming, connections, scene membership, pairing and tokens are gone.
- An update in place keeps device id, rooms, connections, programming, properties and persisted values. It loses all Lua globals, the values of driver variables, and events, bindings and variables made at run time: make those again at start with the same ids.
- What the driver sees: `OnDriverDestroyed("DIT_UPDATING")`, then `OnDriverInit("DIT_UPDATING")`, then `OnDriverLateInit("DIT_UPDATING")`. Stop timers and close connections in the first.

## The file name is the identity
- The same `.c4z` name updates every instance in the project. Another name is another driver, also `mydriver (1).c4z` from a browser and `mydriver.c4z.c4z`.
- In the .c4z file `driver.xml` must be the first entry: OS 4 refuses the driver otherwise. The Workshop packs it so.
- Choose the final name before the first install. A driver that names itself as its proxy, and every `controller://driver/<name>/...` icon path, must carry exactly the file name.
- Never give a new driver the name of a stock driver by accident: it replaces every stock instance. On purpose this is a way to improve a stock driver in place: keep all its connections and ids, and switch off its automatic update.
- An edited copy of a stock driver is overwritten by the next stock update unless it has its own name (then mend the icon paths) or a higher version.
- `<replaces><replace>old.c4z</replace></replaces>` removes the old driver without asking. Leave it out unless that is wanted.
- Moving to a new name: give the old driver an action that writes its properties and persisted values as JSON, and let the new one read them.

## Version numbers
- `<version>` is a whole number that fits 32 bits and only goes up. Good patterns: `YYYYMMDD`, or major*10000 + minor*100 + patch. Three-part text does not sort.
- A property named "Driver Version" shows only what Lua writes. Set it in `OnDriverLateInit` from `C4:GetDriverConfigInfo("version")`; a value typed in the XML stays old for ever. Right after a live reload this call may still give the old number (reported; others saw the right one at once), so a constant in the Lua is the better proof of which code runs.

## Which updates need a restart
- With `<auto_update>false</auto_update>` and `<minimum_auto_update_version>1</minimum_auto_update_version>` Composer takes a new version live. Without them it asks for a Director restart (both proven on 3.4.2). Answering No uploads nothing.
- The question comes from Composer's own check. The controller call underneath, `UpdateProjectC4i`, reloads a driver live either way.
- Live: Lua, new properties, commands, events, conditionals. New control connections were live in one driver on 3.4.2; do not count on it.
- Restart or new instance: another or an extra proxy ("proxy mismatch"; for example `light` to `light_v2`), and usually fixed `<capabilities>`.
- Some proxies remember capabilities from the first add. Send the changed ones again in `OnDriverLateInit`: `DYNAMIC_CAPABILITIES_CHANGED` for a light, `CAPABILITY_CHANGED {NAME=, VALUE=}` for a lock.
- Decide proxies, connections and capabilities in version 1, and keep a test that fails when one of them changes. Then no later update needs a restart.
- Never remove, renumber or change the type of a connection, event, command, variable or conditional that was released. Programming and links hang on the id.
- If a new kind of device is needed later, ship it as a separate child driver instead of a second proxy (see adding-devices-and-rooms).

## Live update without Composer (proven on 3.4.2)
1. `PUT /api/v1/drivers/files/<name>.c4z` on the controller, body = the file, type `application/octet-stream`. This alone reloads nothing.
2. `PUT /api/v1/commands` with `{"command":"UpdateProjectC4i","tParams":{"name":"<name>.c4z"}}`. Do not add an `async` field: it answers 404.
3. A 404 straight after the upload means the file is not registered yet: wait 5 s and try again, up to 6 times. A call that answered 404 may still have run, so look at the version before you repeat.
4. The item list can show the old version for about 30 s. Wait up to 90 s before you call it a failure.
- `/drivers/files/<name>/info` answers 404 for some drivers that are in use (seen with experience buttons). Read the version from the item instead.
- Before sending, compare the proxies in the installed and the new driver.xml. If they differ, stop and say that a restart or a new instance is needed.

## A driver that updates itself or its children
- A driver can send the same command to Director on `127.0.0.1` port 5020, ended with a zero byte. It is undocumented, and it means the driver can load any code: make it an option, off by default, and say so.
```lua
local SOAP = '<c4soap name="UpdateProjectC4i" session="0" operation="RWX" category="composer" async="0">'
  .. '<param name="name" type="string">%s</param></c4soap>\0'
```
- One file at a time: wait for the answer before the next, because Director drops queued requests when the socket closes. The driver's own file goes last, as its reload ends the loop.
- Only one instance looks for updates (the lowest device id). Check that the download starts with `PK`, and never install the same version twice in a row, or it loops.
- A main driver can carry its children's `.c4z` in its own package and copy them to the controller when they are missing or older.
- The Auto Update agent of the system only handles drivers from the online database, and may restart Director. It is no way to ship your own.

## Check that the new code really runs
- Sometimes an update says "succeeded" while the old Lua goes on (seen several times on 3.4.2; on 4.3 the new package was not unpacked until a restart). Check with a version constant shown in a property. If it is old: send `UpdateProjectC4i` again; only then restart Director.
- Composer keeps the old list of properties, actions and commands until File > Refresh or a restart of Composer. Pages and pictures are cached too: see web-pages-and-webview.
- Wait a few minutes between changing properties and updating: the last change may not be saved yet (reported).
- A LIST property whose kept value is no longer among the items keeps the old text. Correct it in `OnDriverLateInit`.
- Files the driver wrote at run time may be gone after an update. Make them again at start.

## Packing
- `driver.xml` stands in the root of the zip, not in a folder, and is the FIRST entry. OS 4.3 refused packages with it last ("Unable to add to Rack"), 3.4.2 took them. Found by trying the same content in both orders. PowerShell `Compress-Archive` puts it last; Finder and Explorer zips are a risk too.
- Forward slashes in the names, a real ZIP (a RAR renamed to `.c4z` gives "Bad signature").
- Every file the XML names is in the package, and every `require` finds its file. Check both when building.
- A failed add can leave a broken instance in the tree. Remove that one before the next try, and add only when Director is idle.
