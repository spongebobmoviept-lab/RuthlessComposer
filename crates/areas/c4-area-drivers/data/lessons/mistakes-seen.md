# mistakes-seen
Read this at the end, as a check list over a driver that is finished or that somebody else wrote.

## Names that do not exist
- Made-up calls: `C4:CreateUDPSocket`, `require "c4socket"`, `ON_DRIVER_INIT`, `ON_ACTION.*`. They look right and do nothing. Look every name up in a real driver.
- Even published drivers have names that no proxy knows, such as `LIGHT_COLOR_CURRENT_MODE` (right: `LIGHT_COLOR_CURRENT_COLOR_MODE`), and the documentation has typing faults too. When a notification has no effect, compare with Control4's own drivers.
- `C4.Name(...)` instead of `C4:Name(...)` gives "bad self". Inside `pcall` pass it yourself: `pcall(C4.JsonDecode, C4, s)`.

## driver.xml
- In a folder inside the zip, or missing.
- No `<proxies>`, a misspelled `<proxy>`, another name than the file in a self-contained driver.
- `<control>` of another kind while there is Lua: the Lua never runs. It must be `lua_gen`.
- One broken tag: all connections after it are missing, without a message.
- `<combo>true</combo>` with a real proxy: room connections disappear.
- Two events, commands or variables with one id after copying.
- A placeholder from a template left in a name.

## Lua
- `x and false or default` gives always the default. Write an `if`.
- `tonumber(f())` fails when `f` returns nothing at all: `return nil` in `f`.
- 0 and `""` are true. `C4:GetBoundProviderDevice` gives 0 for "nothing".
- A local function used above its definition is nil, and a `pcall` around it hides that.
- `pairs()` has no order: not for variables, ids or lists that people see.
- `ExecuteCommand(cmd, tParams)` with `tParams` nil.
- Numbers arrive as text: `"10" < "9"` is true.
- An empty `pcall`: the error is gone and the driver silently does half. Log what it returns.
- A flag "busy" that stays true after a fault, so that nothing is ever sent again.
- `C4:SendToProxy` without its fourth word: say `"NOTIFY"` or `"COMMAND"` always.
- Tables in tables as parameters. One JSON text instead.
- `"1"`, `"True"`, `true`: compare after making them one kind. An Off was sent as On that way.

## Behaviour
- The state is set when the command is sent, and is wrong when the device did not do it.
- Commands kept while the device was away, all sent at its return: lights at midnight, a gate that opens.
- A device searched for over the whole network every few minutes: the controller froze.
- A new connection for every poll: memory full after two weeks.
- A loop that waits: the whole house waits.
- Every driver polled each minute by a "health" driver.
- A refused password tried again and again until the device locks.
- A token thrown away because the internet was gone for a minute.
- Events at every start.
- State sent back and forth between two linked drivers without end: only send on, what did not come from there.
- "Reset" or "Remove all" without a question.
- Deleting and adding again to "update": programming gone.

## Setup
- Address, port, id or key typed by a person although the driver could find it.
- A status that says "Connected" although the last command was refused.
- The error text only in the Lua tab, which nobody sees.
- Defaults that need changing before anything works.

## Before release
1. Final file name, version higher than the last, "not auto update" tags there.
2. No password, token, address or name of a house in code, documentation, pictures or test data.
3. Package checked: order, all files, no leftovers from building.
4. Update from the last release tested with programming that hangs on it.
5. Controller restarted once: all comes back, nothing fires.
6. Device unplugged and back: it recovers, and no old command runs.
7. Memory looked at after some hours.
