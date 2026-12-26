# properties-and-setup
Read this when you design the settings of a driver, its Actions tab, or the way it finds its device.

## The rule: people do not type into driver properties
- Everything that can be chosen is a dropdown; everything that can be found is found by the driver. Typed addresses, ids and keys are the main source of setup faults.
- Order of preference: the driver finds it by itself, a dropdown filled by the driver, a fixed list, a number with limits, and only last a text field.
- The driver works on defaults straight after it is added. A setting that must be filled in first is a design fault, except a sign-in.

## A setup that needs no typing
1. The driver looks for devices once when it is added, and again with an action "Find Devices".
2. One device found: take it. More: fill a DYNAMIC_LIST with names from the maker's app, such as `Kitchen Lamp (4F2A)`. A match between a device's name and the driver's name may choose by itself.
3. Keep the chosen device id with `C4:PersistSetValue`, not the IP address: addresses change. When the device is gone, search for that id once.
4. With several devices the first copy can add one copy per device, named as in the app (see adding-devices-and-rooms).
5. Offer an address only behind a list "Find By: Automatically / IP Address", and hide the field until that is chosen.
- Detect the model or protocol generation yourself: try the known ones in order and show the result read-only. One driver for a family is better than one per model.
- For a device that controls something costly (heat, pool, gate) and is not tested yet, start with a list "Send Commands: No - read only / Yes".

## Filling lists from Lua
- `C4:UpdatePropertyList(name, "a,b,c", default)` fails in `OnDriverInit`: call it in `OnDriverLateInit`, and before `C4:UpdateProperty` on that list. The items are not kept: fill them again at every start.
- The items are plain text split at commas. Take commas out of names, and keep your own table from shown text to id.
- Keep the chosen value in the list even when the device is away at the moment, or the setting looks empty.
- DYNAMIC_LIST is not valid as a parameter of an action. For an action use the type `CUSTOM_SELECT:MyFunction`; the Lua function returns `{ {text="Lamp", value="12"}, ... }` at once.
- For a command in programming use DYNAMIC_LIST and define the global `GetCommandParamList(commandName, paramName)`, which returns an array of texts. Put the id into the text, `Lamp (12)`, so that it survives a rename.

## Things about properties that surprise
- `OnPropertyChanged` is not called at start, and not by your own `C4:UpdateProperty`. In `OnDriverLateInit` run it once for every property.
- Setting a property from another driver does call it, even when the value is the same: `C4:SendToDevice(id, "UPDATE_PROPERTY", {Name="Mode", Value="Auto"})`. Do not let two instances copy a setting to each other: it never ends.
- `C4:UpdateProperty` on a name that is not in driver.xml does nothing and says nothing. Test that every name in the Lua stands in the XML.
- Properties cannot be made at run time, nor switched between editable and read-only. Declare all, and show or hide with `C4:SetPropertyAttribs(name, 0)` / `1`, not in `OnDriverInit`. For both kinds declare two: one editable, one read-only.
- There is no call for the default value of a property. Keep defaults in Lua if "Reset" must work.
- Composer shows about 75 characters of a value. Short texts; the long one goes to the log.
- DEVICE_SELECTOR gives ids separated by commas: `for id in value:gmatch("%d+") do ... end`. Its `<items>` are the driver file names that may be chosen (`light_v2.c4i`); it makes no connection. Drop ids that are no longer in the project.
- COLOR_SELECTOR gives `"R,G,B"`.
- RANGED_INTEGER defaults of action parameters were shown as 0 in Composer 3.4.2. Treat 0 as "not set" where that makes sense.
- An address that arrives in a property may hold `&amp;` instead of `&`: put it back.
- `<tooltip>` gives a help text to a property.
- A number typed in another country may be "22,5". Read numbers with `tonumber((s:gsub(",", ".")))`.

## Secrets
- `<password>true</password>` only shows dots. The value stands readable in the project, and other drivers can read it.
- Take the secret once, trade it for a token, keep that with `C4:PersistSetValue(key, value, true)`, and empty the property.

## Status
- One read-only "Driver Status" says in plain words what is the matter and what to do.
- Keep the last refusal visible until something succeeds. A poll that writes "Connected" over "Wrong password" hides the reason.

## Actions tab
- A click arrives as `ExecuteCommand("LUA_ACTION", {ACTION="Name", ...parameters})`.
- Composer drew the buttons in the reverse order of driver.xml (seen on 3.4.2): list step 1 last if the order matters.
- An action that changes much (add devices, remove, reset) has a list parameter "Confirm" with "No - just show me" as default. That run prints what would happen.
- Useful for nearly every driver: Find Devices, Test, Print Diagnostics (version, link state, last error, memory).

## Own page inside Composer
- `<config><tabs><tab name="Setup" file="www/setup.html"/></tabs>` adds an HTML tab. It opens first and is cached hard. Its requests come into `UIRequest`, whose answer must be valid XML; put JSON inside a tag. Send big data in pieces of about 12 KB.
- Use it only when properties cannot do the job.

## Documentation
- `documentation.html` in `www/` works in every version. RTF is only the old way and does not open for agents.

## What the project already knows
- Place: `C4:GetProjectProperty("latitude")` and `"longitude"`. Rooms, devices and names can be read (adding-devices-and-rooms). Do not ask people for them.
