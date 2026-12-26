# os3-versus-os4
Read this when a driver must run on more than one OS version, or broke after an upgrade.

## Main points
- Lua stays 5.1 on OS 4. Most drivers for 3.4 run unchanged. One driver for both is right; no two versions.
- Ask for the call, not for the version: `if C4.MQTT then ... else ... end`. Where the version is needed: `C4:GetVersionInfo().version`, read with `"(%d+)%.(%d+)%.(%d+)"`.
- `<minimum_os_version>` is only a lower limit. Set it to what the driver really needs.
- A notification that an older proxy does not know is ignored, so new ones can be sent to all.

## What broke on upgrades
| Thing | Since | Instead |
|---|---|---|
| `io.popen` | gone in 3.3 (one source says 4.0) | nothing; do it over the network |
| `io.open` and file calls outside allowed folders ("Restricted Path Specified") | 3.3 | `C4:FileSetDir`, `C4:FileOpen` and the rest, in the driver's own folders |
| Package with driver.xml not first | 4.x refuses | build it in the right order |
| LuaSocket | going away in 4.x | `C4:CreateTCPClient`, `C4:CreateServer` |
| Low-level ciphers in `C4:Encrypt`, `C4:GetText` | marked old in 4.0 | `C4:Hash`, `C4:HMAC`, openssl parts (3.4.1 and later) |
| FFI | gone in 4.3 (reported) | plain Lua |
| UDP answers from a server | changed in 4.0: `C4:ServerSend` takes an address | test both |
| `XMLHttpRequest` with a body on pages | OS 4 apps | `fetch()` |
| `SELECT` from the app | OS 4 sends `Select` | compare in capitals |
- A crash while drivers were unloaded was cured in 4.2.1, and a hang with very frequent commands in 4.3: keep `OnDriverDestroyed` short, and do not flood.

## What is there from when
| From | New |
|---|---|
| 3.2.0 | reason in `OnDriverInit` and the others, `C4:AddDevice`, `C4:AddLocation` |
| 3.2.3 | `<transports>` for media, hide or show the EQ page |
| 3.3.0 | `C4:CreateTLSServer`, SSH client, `C4:FileMove`, `C4:UUID`, `GetConditionals()` |
| 3.3.1 | `C4:CreatePingClient`, `:DownloadFile` on a `C4:url()` transfer |
| 3.3.2 | `DYNAMIC_ON`/`DYNAMIC_OFF` for lights, changing camera streams |
| 3.4.0 | `allow_audio_pathing`; thermostats need their steps declared |
| 3.4.1 | openssl for Lua |
| 3.4.2 | `always_send_level` for shades, speed links for fans |
| 4.0.0 | MQTT documented (seen on many 3.x), `C4:SetVariableName`, source port for broadcast |
| 4.1 | `GetCommands()` |
| 4.3.0 | preset ids and hold-until for thermostats |

## Lua limits on the controller
- No `goto`, `//`, `&`, `|`, `\x41` or `table.unpack` of newer Lua. LuaJIT is only used with `jit="1"`; the plain 5.1 knows none of these: leave them out.
- `bit` works with signed 32 bits: a result can be negative. Numbers are exact up to 2^53.
- `string.format("%d", n)` on 32-bit controllers fails for large numbers: `"%.0f"`.
- At most 200 local variables in one function, and the main part of a file is one: put them in tables. Not more than 60 outside variables per function.
- `string.pack` is the older lpack with other letters than in Lua 5.3: `b` is an unsigned byte, `l` has 4 bytes on 32-bit controllers (use `i`/`I`).
- Old Lua 5.0 names (`math.mod`, `string.gfind`, `arg`) fail under LuaJIT.
- `jit="1"` on `<script>` can make heavy sums faster, but not always. Changing it makes the driver start as new.

## When the house moves from 3 to 4
- Before: list the drivers with `io.popen`, LuaSocket, old ciphers, and packages with a wrong order. Update these first.
- After: look at each driver's status, sign-ins, web pages, and that icons show.
