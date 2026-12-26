# What a Control4 driver needs

Everything here was read in this program's own reader, checker and stand-in, or counted in about 1,150 drivers of the public driver database whose Lua can be read. A name that is not here may exist all the same: look for it with `find_in_drivers` before you use it. Never make a name up.

## The file

A `.c4z` is a zip. In the Workshop it is a folder:

- `driver.xml`: what it is. At the top level, always with this name.
- `driver.lua`: what it does. More files may lie in folders: `require("lib.tools")` finds `lib/tools.lua` inside the driver, and nothing outside it.
- `www/`: documentation (`www/documentation.html`), icons, pictures. On a controller a picture is `controller://driver/<file name without .c4z>/icons/...`, which is `www/icons/...` in the driver.

The version number goes up by itself when the driver is built. Leave `<version>` alone; it is a whole number.

## driver.xml

`create_driver` gives you a file that works. Its order: `copyright, creator, manufacturer, name, model, created, modified, version, small, large, control, driver, combo, config, proxies, capabilities, connections, events`.

- `<control>lua_gen</control>` and `<driver>DriverWorks</driver>` for every Lua driver.
- `<config>` holds `<script file="driver.lua"/>`, `<documentation file="www/documentation.html"/>`, `<properties>`, `<actions>`, `<commands>`, `<conditionals>`.
- `<events>` stands beside `<config>`, not in it.
- Optional at the top level: `<composer_categories><category>Audio/Video</category></composer_categories>`, `<minimum_os_version>`, `<search_types>`.
- Always keep `<auto_update>false</auto_update>` and `<minimum_auto_update_version>1</minimum_auto_update_version>` right after `<version>`: with them a controller takes a new version while everything runs. Without them it asks for a restart. Only a new proxy, connection or fixed capability still needs one.

Properties (what the dealer sets, and sees):

```xml
<property><name>Poll every</name><type>RANGED_INTEGER</type><minimum>5</minimum><maximum>300</maximum><default>30</default><readonly>false</readonly></property>
<property><name>Debug</name><type>LIST</type><items><item>Off</item><item>On</item></items><default>Off</default><readonly>false</readonly></property>
<property><name>Client Secret</name><type>STRING</type><default></default><readonly>false</readonly><password>true</password></property>
```

Types in use: STRING, LIST, RANGED_INTEGER, RANGED_FLOAT, LABEL (a heading), DYNAMIC_LIST (choices come from Lua), DEVICE_SELECTOR, COLOR_SELECTOR, SCROLL, LINK, TRACK.

Actions (buttons for the dealer): `<action><name>Test</name><command>Test</command></action>`.

Commands (for programming). `NAME` in the description becomes the device, `PARAM1` the first value:

```xml
<command><id>2</id><name>Play Playlist</name><description>Play PARAM1 on NAME</description><params><param><name>Playlist</name><type>STRING</type><default></default></param></params></command>
```

Events: `<event><id>1</id><name>Song Changed</name><description>When the song on NAME changes</description></event>`. Names and ids are used once each.

Conditionals: `<conditional><id>0</id><name>BOOL_PLAYING</name><type>BOOL</type><condition_statement>Playing is</condition_statement><description>NAME playing is STRING</description><true_text>True</true_text><false_text>False</false_text></conditional>`; Lua answers in `TestCondition(name, params)` with true or false.

## Connections and proxies

A proxy is the kind of device the house sees (`light_v2`, `media_service`, `tv`, `receiver`, `thermostatV2`, `relaysingle`...). Without one the driver has no part in rooms or on touch screens; it still has settings, commands, events and variables. That is right for a bridge to a web service that is only for programming.

```xml
<proxies><proxy proxybindingid="5001" name="My Player">media_player</proxy></proxies>
<connections>
  <connection><id>5001</id><facing>6</facing><connectionname>My Player</connectionname><type>2</type><consumer>False</consumer><audiosource>False</audiosource><videosource>False</videosource><linelevel>False</linelevel><classes><class><classname>MEDIA_PLAYER</classname></class></classes></connection>
</connections>
```

The numbers of connections say what they are: 1 to 999 control (type 1), 1000 to 3999 video and audio in and out (types 5 and 6), 4000s audio out, 5000s proxies (type 2), 6000s network (type 4), 7000s rooms (type 7). Every `proxybindingid` needs its connection. `consumer` True: it takes something; False: it gives something.

A device on the network: type 4, id 6001, consumer True, class `TCP` with

```xml
<ports><port><number>8080</number><auto_connect>True</auto_connect><monitor_connection>True</monitor_connection><keep_connection>True</keep_connection></port></ports>
```

A web service on the internet needs no network connection in the driver at all: `C4:url()` is enough.

What a proxy wants to hear and what it sends differs for each kind. Look at a driver of that kind on this computer (`find_in_drivers`, `read_other_driver`) and do it the same way: names of commands, their parameters, the `<capabilities>` it lists. Do not guess them. Do not copy the code of another maker: learn the names, and write your own.

## Lua

The controller runs Lua 5.1 (LuaJIT with `<script ... jit="1">`): no `goto`, no `//`, no `table.unpack`, no `\x` in texts. `Properties["Name"]` holds the settings as text, `Variables`, `PersistData` (a table that is kept). Files only through `C4:FileOpen` or `io.open` in the driver's own folders, no `io.popen`, no `os.execute`, no packages from outside.

What the controller calls, when the driver has it:

- `OnDriverInit(reason)`, `OnDriverLateInit(reason)` (the rest of the project is there now), `OnDriverDestroyed(reason)`: stop timers here.
- `OnPropertyChanged(name)`
- `ExecuteCommand(command, params)`: commands of programming. A button of the Actions tab arrives as `command == "LUA_ACTION"` with its command in `params.ACTION`.
- `TestCondition(name, params)`
- `ReceivedFromProxy(connection, command, params)`: from the device the house sees.
- `ReceivedFromNetwork(connection, port, data)`, `OnConnectionStatusChanged(connection, port, status)` with `"ONLINE"` or `"OFFLINE"`; `ReceivedFromSerial(connection, data)`.
- `OnBindingChanged(connection, class, is_bound)`, `OnNetworkBindingChanged(connection, is_bound)`.
- `OnTimerExpired(id)` for the old kind of timer, `OnWatchedVariableChanged(device, variable, value)`, `OnServerDataIn(handle, data)`.

What it can call:

- Settings: `C4:UpdateProperty(name, text)`, `C4:UpdatePropertyList(name, "a,b,c")` (for DYNAMIC_LIST), `C4:SetPropertyAttribs(name, 0)` shows it, `1` hides it.
- Programming: `C4:FireEvent(name)`, `C4:FireEventByID(id)`, `C4:AddEvent(id, name, description)`, `C4:DeleteEvent(id)`.
- Variables: `C4:AddVariable(name, value, "STRING"|"NUMBER"|"BOOL", read_only, hidden)`, `C4:SetVariable(name, value)`, `C4:DeleteVariable(name)`.
- Timers: `local t = C4:SetTimer(milliseconds, function(timer, skips) ... end, again)`; `t:Cancel()`. Older: `C4:AddTimer(n, "SECONDS", again)` with `OnTimerExpired`, `C4:KillTimer(id)`.
- Keeping things: `C4:PersistSetValue(key, value, encrypted)`, `C4:PersistGetValue(key, encrypted)`, `C4:PersistDeleteValue(key)`. Always `true` for a token or a password.
- Proxy and devices: `C4:SendToProxy(connection, command, params)`, with a fourth word `"NOTIFY"` for a state it reports or `"COMMAND"`; `C4:SendToDevice(id, command, params)`.
- Network: `C4:NetConnect(connection, port)`, `C4:NetDisconnect(connection, port)`, `C4:SendToNetwork(connection, port, data)`, `C4:CreateNetworkConnection(connection, address)`; `C4:SendToSerial(connection, data)`; `C4:CreateServer(port)`, `C4:ServerSend(handle, data, #data)`, `C4:DestroyServer(port)` (without the port it stops all servers of the driver).
- Text: `C4:JsonEncode(table)`, `C4:JsonDecode(text)`, `C4:ParseXml(text)`, `C4:XmlEscapeString(text)`, `C4:Base64Encode(text)`, `C4:Base64Decode(text)`, `C4:Hash("SHA256", text, { return_encoding = "HEX", data_encoding = "NONE" })` (also `"BASE64"`).
- About itself: `C4:GetDeviceID()`, `C4:GetProxyDevices()`, `C4:GetDriverConfigInfo("version")`, `C4:GetDeviceDisplayName(id)`, `C4:GetVersionInfo().version`, `C4:GetBindingAddress(connection)`.
- Logs: `print(...)` stands on the Lua page and in the log of this driver; `C4:ErrorLog(text)` in the controller's log. Print only when the setting Debug is on, and never a token.

## Web calls

```lua
C4:url()
  :SetOptions({ fail_on_error = false, timeout = 20, connect_timeout = 10 })
  :OnDone(function(transfer, responses, err, message)
    if err ~= 0 then return failed(message) end          -- no line, no answer
    local r = responses[#responses]                        -- the last one, after redirects
    if r.code == 401 then return refresh_token() end
    local v = C4:JsonDecode(r.body) or {}                  -- r.headers holds the headers
  end)
  :Get("https://api.example.com/v1/me", { Authorization = "Bearer " .. token })
```

`:Post(url, data, headers)`, `:Put(url, data, headers)`, `:Delete(url, headers)`, `:Custom(url, method, data, headers)`. Data is text: JSON, or `a=1&b=2` with `Content-Type: application/x-www-form-urlencoded`. Values in an address must be escaped; write a small function for it with `string.format("%%%02X", c:byte())`.

The answer comes later: nothing after the call may count on it. Do not ask a service more often than it allows; when it answers 429, wait as long as its `Retry-After` says. After a fault wait longer each time.

## Signing in to a service (OAuth)

A controller has no browser and no public address, so:

1. The dealer or the customer registers an app at the service (its developer page) and gets a client id, sometimes a secret. They go into properties; the secret with `<password>true</password>`. Never write either into a file.
2. When the service has the *device code* way (it shows a short code to type on its page), use that: ask for a code, show address and code in read-only properties, ask for the token at the pace the service names.
3. Otherwise the *authorization code* way, with PKCE when the service has it. An action "Sign In" puts the address to open into a read-only property. The person opens it on any computer and agrees; the browser is then sent to the redirect address that was registered (many services allow `http://127.0.0.1/...` for that). That page does not load, and that is fine: the address bar holds `code=...`. The person pastes the whole address into a property such as "Paste the address here". The driver takes the code out of it, swaps it for the tokens, and empties the property. Say this in the documentation, step by step.
4. Keep the refresh token with `C4:PersistSetValue(key, value, true)`. Get a new access token some minutes before the old one ends, with a timer, and once after a 401. When that is refused, say "Sign in again" in Driver Status.

For PKCE: a random text of 43 to 128 letters and digits (the verifier), and the challenge is the SHA256 of it in base64, with `+` as `-`, `/` as `_`, and without `=`. `C4:Hash("SHA256", verifier, { return_encoding = "BASE64", data_encoding = "NONE" })` gives the base64.

Which addresses, scopes and limits a service has: use what you know for certain, and say what the person should check on its developer page. Some services limit what an app may do: say so before the work, not after it.

## A music or media service

The proxy is `media_service`, class `MediaService`, connection 5001; `media_player` when the driver is a player of its own. Its pages on the touch screen are described in `<capabilities>` in a `<UI proxybindingid="5001">` part: `<Tabs>`, `<Screens>` with `<Screen xsi:type="ListScreenType">`, each with a `<DataCommand>` whose `<Name>` arrives in `ReceivedFromProxy`. Answers go back with `C4:SendToProxy(5001, "DATA_RECEIVED", { NAVID = ..., SEQ = ..., DATA = "<List>...</List>" })`, what plays now with `UPDATE_MEDIA_INFO` (TITLE, ARTIST, ALBUM, GENRE, IMAGEURL: names in capitals, small ones are ignored without a word; the picture's address in base64 with `C4:Base64Encode`). Read one that has it (for example TuneIn.c4z, when it is on this computer) before you write this part.

Playing the sound is another matter than controlling: many services let an app only steer players that are signed in already (their own app, a speaker). Then the driver chooses what plays and where, and the sound comes from that player, which is a device of its own in the project. Say which of the two it will be.

## Parts that come and go

- Choices that Lua fills in: a DYNAMIC_LIST property and `C4:UpdatePropertyList`.
- Settings that only sometimes matter: `C4:SetPropertyAttribs(name, 1)` hides them.
- Connections made while it runs: `C4:AddDynamicBinding(id, "CONTROL", is_provider, name, class, hidden, auto_bind)`, `C4:RemoveDynamicBinding(id)`. They are gone after a restart: make them again with the same ids in `OnDriverInit` from what was kept. In `OnDriverLateInit` it is too late: links to them are lost.
- Events and variables for things found at the service: `C4:AddEvent`, `C4:AddVariable`; the same.

## Never lose memory

A controller runs for months. Director never lets go of the callbacks of a TCP client or of a `C4:url()` transfer, so what they hold is lost for good. Two drivers filled a house controller this way in 14 days.

- What repeats (a check every 10 s) uses ONE connection that stays open. Measured per request: 5 bytes lost, against 564 with a new client each time.
- Inside `OnConnect`, `OnRead`, `OnDone` and the others use the client or transfer that is passed in, never the variable outside. Keep a running transfer in a table under a number, and take it out when it is done. Set body, address and callback to `nil` then.
- Never `Close()` a client that is still connecting: its socket stays. Close it in `OnConnect` or `OnError`.
- A device that is gone: one try at a time, 10 s apart, then further apart up to 5 min. A button press tries at once. An old press is never carried out later.
- Never search the network again and again. Once at the start, and with an action.

## What makes it a good driver

- A read-only property Driver Status in plain words: "Ready", "Sign in first", "No answer from Spotify".
- It works again by itself after a restart and after the internet was gone.
- Debug is Off by default.
- The documentation says what it does, how to set it up step by step, every property, command and event, and what it cannot do.
- One small thing that works comes first. More later.
