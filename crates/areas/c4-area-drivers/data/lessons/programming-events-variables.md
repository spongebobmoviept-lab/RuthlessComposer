# programming-events-variables
Read this when a driver offers events, conditions, commands or variables, or reads schedules and macros.

## Ids are for ever
- Programming keeps the numbers of events, commands, conditionals and variables. Never change or reuse one, even for something that was removed.
- What is known beforehand goes into driver.xml. What is found at run time (zones, scenes) is made by Lua and must be made again at every start with the same ids: keep a table `key -> id`. Then programming and links work again (tested on 3.4.2).

## Events
- `C4:AddEvent(id, name, description)` works from `OnDriverLateInit`. Range from 10 on; fixed events keep the small numbers.
- Other drivers cannot watch a run-time event by name. Events meant for them stand in driver.xml.
- Fire on a change only, never on the first reading after a start or a reconnect: otherwise every restart starts the programming.
- "Finished" needs a before: running, then not running. When the state is unknown (line lost), wait until it is known; do not call it finished.
- Name them for people: "Washing Finished", not "state 5".
- `C4:FireEvent(name)` needs the exact name. Test that each one in the Lua stands in the XML.

## Variables
- Add them in `OnDriverInit`: if added later, programming that uses them can break.
- Director numbers them in the order they are added. Always the same order: from a list, never from `pairs()`, which has none. New ones go to the end.
- From 4.0 pin the number: `C4:AddVariable(1001, value, "STRING", true, false)`, then `C4:SetVariableName(1001, "Name")`. Ask `if C4.SetVariableName`.
- `C4:SetVariable` only on a real change: each call can start programming.
- Read-only is fixed when the variable is added. A variable that programming may write arrives in `OnVariableChanged(name)`.
- Booleans arrive as `"1"`/`"0"` or `"True"`/`"False"`: accept all.
- Pictures or long texts do not belong into variables.

## Watching others
- `C4:RegisterVariableListener(deviceId, variableId)`, answer in `OnWatchedVariableChanged(device, id, value)`. It comes once at once with the present value: do not take that for a change.
- `C4:GetDeviceVariables(id)` has text keys. Look the number up by name, once, and keep it. `C4:GetDeviceVariable` takes the number only.
- `C4:RegisterDeviceEvent(deviceId, eventId)` answers in `OnDeviceEvent(device, event)`.
- Take the listeners away in `OnDriverDestroyed`, and when the chosen device changes.

## Commands
- A command from programming arrives in `ExecuteCommand(name, params)`; all values are text, and `params` can be nil.
- Sent to the id of a proxy a command lands in `ReceivedFromProxy`, sent to the id of the driver in `ExecuteCommand`. The wrong id does nothing and says nothing.
- Control another device with `C4:SendToDevice(id, command, params)`, not by writing its variables. To learn name and parameters: make the programming line in Composer, copy it, and paste it into a text editor.
- Parameters are flat. A table inside a table arrives broken: send it as one JSON text.
- For lights use `SET_BRIGHTNESS_TARGET {LIGHT_BRIGHTNESS_TARGET, RATE}`; the level commands did nothing on one type of dimmer.
- An answer at once from another driver: `C4:SendUIRequest(id, request, params)`; the other returns text from `UIRequest`.

## Conditions
- `TestCondition(name, params)` returns true or false, quickly, from what is known. No question to the device.
- At run time (3.3 and later): the global `GetConditionals()` returns a table by id with name, type, condition_statement, description and `sort_order`. Give all of them a sort order. Commands at run time: `GetCommands()`, 4.1 and later.
- An unknown state: decide the safe answer. "Is it running?" is yes when that keeps something from being cut off.

## Scheduler agent
- Found with `C4:GetDevicesByC4iName("control4_agent_scheduler.c4i")`. `C4:SendUIRequest(agent, "GET_ALL_ENTRIES", {})`, `GET_ENTRY {EVENT_ID}`, `ADD_ENTRY {ENTRY_XML}`, `MODIFY_ENTRY {ENTRY_XML}`, `DELETE_ENTRY {EVENT_ID}` (worked on 3.4.2 and 4.x).
- In an entry: start with `offset` 0 clock, 1 sunrise, 2 sunset, and minutes; days as a sum: Sunday 1, Monday 2, Tuesday 4, Wednesday 8, Thursday 16, Friday 32, Saturday 64. Without `<repeat>` it runs once.
- To change an entry read it, change that part, and send all of it back. Hide the system's own update entries in lists.
- Its event has the number of the entry: `C4:RegisterDeviceEvent(agent, entryId)`.
- Delete the entries that the driver made when it is removed.

## Macros, announcements, history
- Macros agent: `GET_MACROS`, `EXECUTE_MACRO {id}`.
- Announcements agent: send back only the one announcement that changes. The whole list in one command crashed Director.
- History: `C4:RegisterEvents(xml)` once, then `C4:RecordHistory(severity, type, category, subcategory)`. With a fifth value nothing was stored on 3.4.3. Unregistered types do not show.

## Not possible
- A driver cannot write programming, send push notifications or make Composer's own variables by an official call. Offer an event, and let the notification hang on that in programming.
