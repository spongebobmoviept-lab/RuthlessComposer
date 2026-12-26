# timers-and-memory
Read this before you write anything that repeats, waits, keeps data, or runs for a long time; and when a controller gets slow.

## What costs memory (measured, 3.4.2, 1,000 requests each)
| Way | Lost for good per request |
|---|---|
| New TCP client each time, callbacks use the outside variable | 564 bytes |
| New client each time, references set to nil afterwards | 70 bytes |
| One connection that stays open | 5 bytes |
- One request every 10 s with the first way cost a house controller 5.8 MB a day per driver, also while the device was online.
- So: repeat over one lasting connection; callbacks use the client they are given; a table under a number holds address, body and callback, and they are set to nil when done.
- `Close()` on a client that is still connecting leaves the socket open in Director. Close in `OnConnect` or `OnError`.
- Older recipes make a new client for every reconnect. That is all right with growing pauses, not for polling.
- Every list has a limit: queues, receive buffers, logs, caches of pictures. Take an entry for a waiting answer out on answer and on timeout.

## How much is normal
- Healthy: under 1 MB of Lua, the biggest seen about 8 MB, and 70 of 89 drivers grew less than 5 KB a day.
- Up and down is fine (a picture was loaded). Only ever up is a leak.
- `collectgarbage("count")` gives KB: print it every few minutes while testing, with the number of timers and open requests. Call `collectgarbage()` yourself only after dropping something large.
- On the controller: `log/driver_memory.log` in a snapshot has one line per driver and hour. Compare the lowest value of the first two days with that of the last two. Open sockets stand in `system_info/file_descriptors_director.txt`.

## One thread for all
- Director runs all drivers one after the other. While your function works, no other driver and no button does. There is no sleep: a loop that waits 2 s stops the house for 2 s, and broke another driver.
- Use a timer and go on in its callback. Slice long work into pieces of about 40 ms.
- `LONG FUNCTION` or "Request took too long [id]" in director.log names the driver that blocks.
- Direct answers cost too: `C4:SendUIRequest` waits for the other driver. Not to sixty devices in one go; 5 every 400 ms is fine.
- `C4:GetProjectItems()` returns the whole project (hundreds of KB). Rarely, and with filters.
- Never build a driver that asks all others all the time "are you well". One that asked about 60 devices each minute is the main suspect for a freeze (not proven). Listen to variables and events instead.

## Timers
- `local t = C4:SetTimer(ms, function(timer, skips) ... end, repeats)`, `t:Cancel()`. At least 1 ms, at most 2^31-1. Outside that Director refuses, and a refused retry never comes back.
- `C4:AddTimer` and `OnTimerExpired` are the old way.
- The timer library of Control4's public code has its own `SetTimer(name, ms, fn)` and `CancelTimer(name)`: do not mix the two ways.
- Cancel the old before you set a new one with the same job. Forgotten timers are the usual reason why something runs twice.
- Director stops timers when the driver goes, but close connections yourself, and keep that function short. Put the content of every timer in a `pcall` and log the error: an error in a timer is easily lost.
- A repeating timer that starts something slow must look whether the last one is finished.

## Times of day
- The clock can jump at boot, before the controller has its time. Do nothing for a date before a sensible year, and count short waits with timers, not with `os.time()`.
- Daily job: compute the seconds to the next time, set a single timer, compute again when it fires. That survives summer time. Or an entry in the Scheduler agent (programming-events-variables), deleted when the driver goes.

## How often
- Push beats poll. Where the device can push, use that and ask only every few minutes to be sure.
- Poll over an open socket is much cheaper than HTTP. Seconds for what people look at, a minute for temperatures; for a slow device 120 s cured a busy controller.
- Send to proxies, variables and properties only when the value changed: every change can start programming and goes to all screens.
- Only one of several copies does a common job (look for updates, ask the account). The lowest id is the leader:
```lua
local function leader()
  local low
  for id in pairs(C4:GetDevicesByC4iName(C4:GetDriverFileName()) or {}) do
    id = tonumber(id); if id and (not low or id < low) then low = id end
  end
  return low == C4:GetDeviceID()
end
```
- Let copies start one after the other: `C4:SetTimer(1000 + (C4:GetDeviceID() % 20) * 500, start)`.

## Keeping values
- `C4:PersistSetValue(key, value, encrypted)`. Writing happens later in the background: a read right after it gave the old value on 3.4. Keep your own copy in memory and work with that.
- A kept JSON text can come back as a table (3.4.2 and 3.4.3). Put a mark in front and accept both:
```lua
local function save(k, v) C4:PersistSetValue(k, "json:" .. C4:JsonEncode(v)) end
local function load(k)
  local s = C4:PersistGetValue(k)
  if type(s) == "table" then return s end
  if type(s) == "string" and s:sub(1, 5) == "json:" then return C4:JsonDecode(s:sub(6)) end
  return s
end
```
- Only text, numbers, booleans and plain tables. No functions, no sockets, no NaN.
- A change deep in a kept table is not noticed: read the whole, change, write the whole.
- Do not write every second: collect and write after some seconds of quiet, and in `OnDriverDestroyed`.
- The store belongs to one instance and goes with it. For a pairing that is hard to repeat, offer an export.
- Driver variables are no store: read the device again at start.
