# testing-and-debugging
Read this before you call a driver finished, and when one does not load, does nothing, or gets stuck.

## Tests without a controller
- Run the Lua in a stand-in with a made-up `C4` object, under Lua 5.1 and LuaJIT. Load the built package, not the source folder.
- Build the pretend device from the maker's description or from captured answers, not from the driver's own code: otherwise both share the same mistake.
- Tests worth having for each driver:
  - every property, event, command and condition named in the Lua stands in driver.xml, and the other way round;
  - driver.xml is the first entry, every `require` and every icon is in the package;
  - proxies, connection ids and capabilities are the same as in the last release;
  - half a message, two in one, junk, a refused password, a dead device;
  - no search within two hours while all devices answer;
  - 1,000 requests, and the memory does not keep growing;
  - two starts in a row do not double timers, events or children;
  - nothing fires on the first reading.
- The virtual Director has no real network, and header names look different there. The last test is on a real controller, best a spare one.
- First run on real gear read-only. Then one command that does no harm, then the rest.

## Loading faults
| What you see | Look at |
|---|---|
| "Unable to add to Rack", "Unable to load driver" | driver.xml not the first entry (OS 4), broken XML, folder inside the zip |
| "Bad signature" | not a real zip |
| Loads, but no connections | broken or misplaced XML: parts after the fault vanish |
| Not in the list to add | no `<proxies>` |
| Added, no Lua runs | `<control>lua_gen</control>`, name in `<script file>`, a syntax error |
| New properties missing | Composer's cache: File > Refresh |
| Old behaviour | the old code still runs: updating-and-versions |
- To find which part a controller refuses, make two packages and halve the difference: same XML with empty Lua first. Change one thing at a time.

## Seeing what happens
- The Lua tab shows prints only while it is open. Open it before an update to see faults in the start.
- On some versions the command line of the Lua tab prints nothing (seen on 4.3). Give the driver actions "Print Diagnostics" and "Print Log" with the last 200 lines from a small ring in memory.
- Put the last error into a read-only property. Errors in timers and callbacks are otherwise easy to miss: wrap them in `pcall` or `xpcall(f, debug.traceback)`.
- Debug as a list Off/On, switched off by itself after some hours. Behind it: what was sent, what came, without secrets.
- Files on the controller: `director.log` (faults, `LONG FUNCTION`), `driver_log.log` (what `C4:DebugLog` writes), `broker.log` (requests of the apps).
- Which code runs? Print a build number, or `debug.getinfo(ExecuteCommand).linedefined`.
- For a hang, when no log gets written any more: small UDP packets to a computer show the last step.
- To see the device's own talk: mirror the port of the switch, or read with a small script on a computer.
- Take a snapshot of the logs before a restart: a part of them is only in memory and is lost.

## Reading the signs
- State 0 of a network connection does not mean broken for a device that sleeps, such as a TV or a remote.
- "It worked once": look for something that waits for ever: a flag `busy` that is not reset after a fault, a queue without a time limit.
- "Works after a restart": a lost line that is not noticed, a token not refreshed, or memory.
- "Everything is slow": one driver blocks the common thread: timers-and-memory.
- "Programming runs by itself after a restart": first readings fire events: programming-events-variables.
- "Device shows on, but is off": the state was guessed from what was sent.
- Commands acknowledged but nothing moves, or no answer to UDP: the network may filter multicast. IGMP snooping is the switch to look at: turning it on cured one shade bridge, turning it off was the advice for one media player.

## Honest report
- Say what was tried on a real device, on which OS, and what was only run in the stand-in.
- After installing watch for some hours: memory, log, number of timers. A driver that is fine for ten minutes can fill a controller in two weeks.
