# adding-devices-and-rooms
Read this when one driver adds others, links them, renames them, or reads the project.

## Main driver and children
- One account, bridge or panel with many devices: a main driver that has the line, and a small child per device with the real proxy. Children never talk to the network themselves.
- An update cannot add a proxy to a driver. A child can be added any time. That is the way for anything that may grow.
- Link them by a connection with an own class: the main driver provides (id 1), the child consumes (id 999 by habit), `<autobind>True</autobind>` in its `<class>`. An own class needs no registration. Name it so that nobody else has it.
- With autobind alone all children hang on one connection and see all messages: put an id in the message and let each child filter. Or give each child its own connection made at run time.

## Adding
```lua
local queue, busy = {}, false
local function nextOne()
  if busy or #queue == 0 then return end
  busy = true
  local job, done = table.remove(queue, 1), false
  local function finish(id)
    if done then return end
    done = true
    job.cb(id and tonumber(id) or 0)
    C4:SetTimer(3000, function() busy = false; nextOne() end)
  end
  C4:SetTimer(30000, function() finish(nil) end)
  C4:AddDevice(job.file, job.room, job.name, function(id) finish(id) end)
end
```
- `C4:AddDevice` is from 3.2. One at a time: four calls together gave two devices on 3.4.2. Wait for the callback, then about 3 s.
- Id 0 or no callback is a failure: say which one, go on.
- The child's file must be on the controller already: carry it in the main driver's package, or have it uploaded first.
- The id in the callback is the driver's; the proxy has another one: `C4:GetProxyDevicesById(id)`.
- The callback can come before the child has started. Do not send settings straight away: let the child say hello in `OnDriverLateInit` and answer that; send again if no receipt comes.
- Before adding look whether it is there: `C4:GetDevicesByC4iName("child.c4z")`. Take back orphans (children without a link) before adding new ones, or each setup doubles the project.
- Never remove a device by yourself because it was not found today. Programming hangs on it. Show it as missing.
- Ask first and show the list ("would add 6"): see the Confirm parameter in properties-and-setup.

## Names and rooms
- `C4:RenameDevice(proxyId, name)`. Only if the name differs: each rename changes the whole project and refreshes the screens. Do not overwrite a name that a person has given.
- Room of a device: `C4:RoomGetId()` for this one; for others from the project items. New rooms: `C4:AddLocation` (3.2 and later).
- New children go into the room of the main driver unless told otherwise, or hide them in all other rooms (icons-and-navigator).

## Links at run time
- `C4:AddDynamicBinding(id, "CONTROL", isProvider, name, class, false, false)`. Ids 10 to 999 for control, 5012 to 5999 for proxy type. Name must not be nil.
- Make them again in `OnDriverInit`, with the same ids. Director joins the kept links before `OnDriverLateInit`: a consuming side that does not exist then loses its link for good. Providing sides also came back when made later.
- `C4:Bind(providerDevice, providerConnection, consumerDevice, consumerConnection, class)` with ids of drivers, not of proxies. Look first whether the link is there. `C4:Unbind(device, connection)`.
- `C4:GetBoundProviderDevice(device, connection)` gives 0 when nothing is linked, and 0 is true in Lua: compare with 0. Device 0 is this driver.
- Wait for `OnBindingChanged(id, class, true)` before sending over a new link.
- There is no rename for a connection: note the partners, remove, add with the same id, bind again.
- Delete the kept entry when you remove a connection, or it returns at the next start.
- Autobind does not work for agents.

## Reading the project
- `C4:GetDevicesByC4iName(file)` and `C4:GetDevicesByName` are cheap. `C4:GetProjectItems(filter)` with a filter; the whole is large, and a filter word that it does not know gives the whole project without a warning.
- `C4:GetDevices({DeviceIds="12,13"})` takes texts with commas, not tables; it does not list agents. `C4:GetDeviceData(id, "version")` reads parts of another driver's XML.
- Item types: 6 driver, 7 proxy, 8 room, 9 agent.
- The states inside the project items can be old by many minutes. Ask the device or agent itself for the present state.
- Do not print the agents part: it can hold private things.
- Listen to changes with `C4:RegisterSystemEvent(C4SystemEvents["OnItemAdded"], 0)`, also `OnItemRemoved`, `OnItemNameChanged` (`OnItemMoved` is not official); many come together, so read again only after 3 s of quiet.
- Device ids are not the same in another house, nor after delete and add. Never put one into the code.

## Drivers that work together
- `C4:SendToDevice` gives no receipt and does not tell who sent it: put your own id in. To a device that is gone it is silent.
- A command prefix of your own avoids mix-ups. No secrets in the parameters.
- When a child is removed, `OnDriverRemovedFromProject` lets it say goodbye.
