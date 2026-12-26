# network-connections
Read this when a driver talks to a device over the network or a serial or IR port, or listens on a port itself.

## Choose the way
| Need | Use |
|---|---|
| Web service, REST device | `C4:url()` (web-calls-and-sign-in) |
| One lasting line to a device | connection 6001 with `C4:NetConnect`, or `C4:CreateTCPClient()` |
| Device pushes over WebSocket | WebSocket module on a connection 61xx, or an own client on 6001 |
| MQTT | `C4:MQTT` when present |
| Something calls the driver | `C4:CreateServer` |
- IP before serial, serial before IR: only the first two tell the state. Two drivers on one device often throw each other out, as many devices take one connection.
- Nothing touches the network in `OnDriverInit`. Start in `OnDriverLateInit`.

## Connection 6001
- No XML address needed: `C4:CreateNetworkConnection(6001, address)`, then `C4:NetPortOptions(6001, port, "TCP", options)`, then `C4:NetConnect(6001, port)`. Works on 3.4.2 without "Identify" in Composer.
- Options: `AUTO_CONNECT`, `MONITOR_CONNECTION`, `KEEP_CONNECTION`, `KEEP_ALIVE`, `DELIMITER` (hex, `"0d0a"`: data then arrives line by line), and for `"SSL"` `VERIFY_MODE` and `CACERTFILE` (a path in the driver). Leave `METHOD` out.
- `MONITOR_CONNECTION` calls the global `OnPoll(connection, port)`. Without that function healthy lines were dropped every 10 to 40 min. Better: switch it off, ping the device yourself when idle, and close after 3 silent pings.
- `KEEP_CONNECTION` to a device that is switched off fills the controller's log and never rests. For such devices dial yourself with growing pauses. `0.0.0.0:0` in the log is such a line without an address.
- Send the first questions when `OnConnectionStatusChanged` says `"ONLINE"`. ONLINE and OFFLINE belong to the connection, not to the attempt: ignore the OFFLINE that follows your own `NetDisconnect`.
- With a host name `C4:GetBindingAddress` stays empty until the name is resolved. "Empty" does not mean "free".

## TCP client
```lua
local gen, buf = 0, ""
local function connect(addr, port)
  gen = gen + 1; local mine = gen; buf = ""
  C4:CreateTCPClient()
    :OnConnect(function(c) if mine ~= gen then c:Close() return end link = c; hello(c); c:ReadUpTo(4096) end)
    :OnRead(function(c, d) if mine ~= gen then return end feed(d); c:ReadUpTo(4096) end)
    :OnDisconnect(function() if mine == gen then link = nil; later() end end)
    :OnError(function() if mine == gen then link = nil; later() end end)
    :Connect(addr, port)
end
```
- Keep this one line open for all requests. A new client per request loses memory for good (timers-and-memory).
- Old clients still call back: the number `gen` keeps them out. Have a time limit for the connect, but do not `Close()` before it is connected: raise `gen` and let the late client close itself.
- One read gives any part of the data: half a message or three. Collect in a buffer, cut out whole messages, and empty the buffer when it grows past a limit.
- One request at a time for devices that choke on more. Report a state from what the device says, not from what was sent.
- Pauses between attempts: about 1, 2, 5, 15, 30, 60 s, up to 5 min. Go back to the short one only after the line held for a while. A button press may try at once.
- On a lost line empty the queue. An old press must never run when the device comes back; a burst of old commands made a TV stop listening.
- After a refused password do not try again until the setting changes: devices lock out.

## Finding devices
- Never sweep the subnet repeatedly. A search of 254 addresses every 30 min froze a controller after about 7.5 h, because the sockets of unfinished connects stay open (about 4,096 is the limit; measured on 3.4.2). A sweep only on first setup or by an action, 24 to 32 at a time, each up to 2.5 s, and never while all devices answer.
- Better are SSDP, mDNS, SDDP or the maker's broadcast. Send a UDP question 3 to 5 times, as packets get lost. None of them crosses VLANs.
- SSDP: `M-SEARCH` to `239.255.255.250:1900`, read `LOCATION`. mDNS: ask `224.0.0.251:5353` from an own port; 5353 itself belongs to the controller. SDDP: `<search_types>` in driver.xml, then `C4:GetDiscoveryInfo` (empty right after boot).
- `C4:GetControllerNetworkAddress()` gives the controller's address. `C4:GetMyNetworkAddress()` gave the address of the bound device when the driver has a network connection.
- Recognise the device by serial, MAC or its own id, not by the IP.

## UDP
- Send: `C4:CreateNetworkConnection(6002, "239.255.255.250", "UDP")`, `C4:NetConnect(6002, 1900, "UDP")`, `C4:SendToNetwork(6002, 1900, data)`.
- Receive: `C4:CreateServer(port, "", true)`; `OnServerDataIn(handle, data, address)` tells who sent it (proven on 3.4.2).
- UDP has no receipt: check the state afterwards and send again if needed.
- Broadcast with the wanted sender port (`C4:SendBroadcast` with a source port) is from 4.0.

## Listening
- `C4:CreateServer(port, "", false)` in `OnDriverLateInit`; `OnServerConnectionStatusChanged`, `OnServerDataIn(handle, data)`, `C4:ServerSend(handle, data, #data)`, `C4:ServerCloseClient(handle)`.
- A port already in use gives no error. If `OnServerStatusChanged` does not say ONLINE within 15 s, show "Port in use". One OFFLINE/ONLINE at boot is normal.
- `C4:DestroyServer(port)` always with the port: without it every server of the driver goes.
- Handles are used again: clear what you kept for a handle when a new client connects.
- You may answer later: keep the handle and send in the callback.
- A client that vanished is only noticed when sending. Send something small every 20 s on open streams.
- Everyone in the house network can reach the port. Ask for a key or keep a list of allowed addresses, refuse unknown commands, limit sizes, and never offer "send any command to any device".
- For calls from the internet no port forward: let the driver connect out (WebSocket, MQTT) instead. TLS server: `C4:CreateTLSServer` (3.3.0 and later).

## WebSocket
- Control4's public `websocket.lua` uses connections 6100 to 6199. Every `new()` takes one, so make the new socket in the callback of `ws:delete(callback)`, or the pool runs out.
- After a reload old ones may remain. At start free those that this driver used: `C4:SetBindingAddress(id, "")`.
- Its `Close()` needs its own timer of about 3 s: do not stop all timers right after it.
- Extra headers go in the second argument of `WebSocket:new(url, headers, options)`. Self-signed devices: `{VERIFY_MODE="none"}`.
- Own client: build the 16 bytes of the key without zero bytes, as `C4:Base64Encode` stops at a zero.
- socket.io: `/socket.io/?EIO=4&transport=websocket`; texts start with `40` connect, `42` event, `2`/`3` ping and pong.
- Secure WebSockets with big messages failed on OS 4 (reported, not tried).

## MQTT
- Documented from 4.0, present on many 3.x: ask `if C4.MQTT then`.
- `local m = C4:MQTT("name-" .. C4:GetDeviceID())`: a client id must be unique or two clients throw each other out.
- A wrong host gives no callback: look at what `m:Connect(host, port, 60)` returns. Subscribe again after every connect.
- Set the handlers before `Connect`. If `OnMessage` stays silent, set it inside `OnConnect` (reported).
- Keep the last message of each topic: the broker does not send kept ones again to a late child driver.
- `m:SetTlsCertificates` wants full paths.

## Secure lines
- Checking a certificate works by host name only. Device with a self-signed one, reached by IP: `VERIFY_MODE = "none"`.
- Many 3.x controllers end at TLS 1.2, and the cipher cannot be chosen. A root certificate may be missing (AWS IoT): put it into the driver.

## Serial and IR
- `<serialsettings>9600 8 none 1 none</serialsettings>`; `C4:SendToSerial(1, "PWR ON\r")`. The line end belongs to the device: `\r` or `\r\n`.
- Serial has no ONLINE. Start when `OnBindingChanged` says bound; ask regularly, and report "no answer" only after several misses.
- 100 to 300 ms between commands, through a queue. Collect and split what comes in, throw away more than 4 KB of junk.
- IR: `C4:SendIR(1, codeId)`; hold = `C4:SendIRStart` with a matching `C4:SendIRStop`.
- To be an IR port for others: a connection that provides `IR_OUT`; codes arrive as `PULSE` with the pattern in XML.
- RS-485 needs a converter.

## Not there
- No IPv6, SNMP or Z-Wave calls for drivers. Wake-on-LAN works for wired devices; some TVs only shortly after switching off (reported). `C4:CreatePingClient` is from 3.3.1.
