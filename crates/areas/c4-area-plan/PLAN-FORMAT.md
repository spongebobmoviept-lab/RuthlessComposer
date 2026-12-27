# Writing a plan

A plan is one JSON object that says what a house has. The program turns it into a whole Control4 project in one go. Write names the way the people in the house say them.

How to work: write the plan, keep it with `plan/keep` (the person sees it on the page Plan at once, so keep it early and often), send it to `plan/check` with its name, fix what it lists, check again until `problems` is empty. `not_known` names words in the plan that this program does not know, such as a misspelt field: they do nothing. `plan/look` tells it back the way the person reads it, room by room. Then `plan/save` makes a project file, or `plan/load` puts it on the connected controller (it replaces everything there, and saves what was there first). `plan/compare` asks the controller afterwards whether all of it arrived, down to the place, the words and the size of every key. A plan that was not loaded there is compared by name (`by`: `name`). `plan/help` with `example: true` gives a whole made-up house as a plan.

Do not make things up. What a proposal does not say is left out, and told to the person: one line in `notes` for each thing that was left out, assumed or suggested. They read those under To do. A device without a known driver gets no `driver`: it waits, and the project is made without it and without what is joined to it. Find drivers with `drivers/search` (on this computer) and `drivers/online_search`. A `driver` is always the full file name, for example `tv_ir_samsung_tx-p1430.c4i`.

## The house

```json
{ "house": "Example House", "city": "Springfield", "zip": "00000", "country": "US", "timezone": "America/New_York", "latitude": 41.1, "longitude": -81.2, "scale": "FAHRENHEIT",
  "floors": [ { "name": "Main Floor", "rooms": ["Entry", "Kitchen", "Rack"] }, { "name": "Upstairs", "rooms": ["Main Bedroom"] } ] }
```

`zip` is the most useful of these: the town, the state, the time zone and the place on the map are filled in from it when they are left out. `site` is the name of the place above the house ("Home" when left out). `notes` is what you have to tell the person, one line for each thing, the important ones first; nothing of it goes into the project. Sunrise and sunset are counted from the latitude and longitude, so a plan with such a schedule must have both, or a `zip` or town they can be taken from (the town is close enough).

## Devices

```json
"devices": [
  { "name": "Controller", "room": "Rack", "driver": "control4_core5.c4i", "address": "10.0.0.10" },
  { "name": "Dimmer Module 1", "room": "Rack", "driver": "din_rail_8_channel_dimmer_module.c4i" },
  { "name": "Cans", "room": "Kitchen", "driver": "panel_dimmable_light.c4i", "watts": 120 },
  { "name": "Keypad", "room": "Kitchen", "driver": "control4_lux_wired_keypad.c4z" },
  { "name": "TV", "room": "Kitchen", "driver": "some_tv.c4z", "address": "10.0.0.40", "settings": { "Port": "5000" }, "key": "TV-3" } ]
```

- Everywhere else a device is called by its room and name, `"Kitchen/Cans"`, or by the name alone when only one has it. `key` is one more name for it, for example the number on a drawing.
- `address` is its IP address or host name.
- `settings` are the driver's own properties, by the exact name in the driver. They are given after the project is loaded.
- `properties` are what somebody set inside the driver of a house this plan was made from, `"properties": { "Volume Step": "5" }`: only what differs from the driver's own value. A project saved with `plan/save` has them; `plan/load` gives them to the drivers one by one once the project is there, and `properties` in its answer counts them and names the ones a driver did not take (`properties: false` leaves them out). A property that points at something says what: `{ "device": "Kitchen/TV" }` (with `part` for one of its parts), `{ "room": "Kitchen" }`, `{ "variable": "Guests" }`, or a list of them. What may be a password, a key, a code or an account is never in a plan; `notes` names what was left out. For a new plan use `settings`.
- `more parts` are parts a house gave a device beyond those of its driver file, `[{ "name": "Second Screen", "driver": "uidevice.c4i", "joins": [ ... ] }]`. They come out of a house and go into a saved project like `properties`; `plan/load` does not put them on a controller and names them under `not_put_on_the_controller`. Nobody writes them by hand.
- What needs no driver in Control4 (speakers, an access point, a rack, a screen that does not move) has `"driver": "none"`, and `kind` says what it is: `{ "name": "Speakers", "room": "Kitchen", "driver": "none", "kind": "speaker" }`. It gets its place on the blueprints and stands on the papers for the installers, also with its cables, and is left out of the project. `kind` helps as well while a device still waits for its driver: `keypad`, `light`, `tv`, `camera`, `lock`, `touch screen`, `access point`.
- `maker` and `model` say what hangs or stands there when the driver does not: `{ "name": "Amplifier", "room": "Rack", "driver": "none", "kind": "amplifier", "maker": "Episode", "model": "EA-RSP-12D-100" }`. They stand on the papers, find the right guide, and tell how high it is in a rack.
- `part names` is for a device whose driver has several parts (a touch screen with an intercom, a dimmer with two loads): the name of each part in the order of its driver, `"part names": ["Hall Touch Screen", "Hall Intercom"]`. Leave it out, or an entry empty, where the names of the driver will do.
- `watts` is the load of a light on a panel module. The module refuses a light with 0, so 50 is filled in and listed under `guessed`.

## Cables

```json
"cables": [ { "from": "Dimmer Module 1:2", "to": "Kitchen/Cans" }, { "from": "Amplifier:Zone 3", "to": "Kitchen/Speakers" }, { "from": "Matrix:HDMI Output 1", "to": "Kitchen/TV:HDMI 1", "kind": "HDMI" } ]
```

Each line joins an output to an input. The program looks up in the drivers what fits together, and takes the first one that is free. When all have a cable already, `problems` says so and nothing is joined twice. To choose one yourself, put it after a colon: its name, a part of its name, or a number (`:2` is the second one that fits). A device may have a colon in its own name (`Kitchen/TV: Big:HDMI 1`): the longest name that the plan has is the device. `kind` limits it to one kind of connection, such as `HDMI`, `STEREO`, `SPEAKER`, `RS_232`, `IR_OUT`, `RELAY`, `CONTACT_SENSOR`.

Music from the controller and from streaming services is joined by itself. `"digital media": "Rack"` says in which room the controller's own music part stands; without it that is the room of the first controller.

## Ports and outlets

An extra for the installers, like the racks: which outlet controls which device, and which port is plugged into which. Nothing of it goes into the project, and a mistake in it never keeps a project from being made.

```json
"devices": [
  { "name": "Router", "room": "Rack", "driver": "none", "kind": "router", "ports": ["WAN", "LAN 1", "LAN 2", "LAN 3", "LAN 4"] },
  { "name": "Switch", "room": "Rack", "driver": "none", "kind": "network switch", "maker": "Araknis", "model": "AN-310-SW-24-POE", "ports": [24, "SFP 1", "SFP 2"], "poe": true, "labels": { "23": "Spare for the gate" } },
  { "name": "Patch Panel", "room": "Rack", "driver": "none", "kind": "patch panel", "ports": 24 },
  { "name": "WattBox", "room": "Rack", "driver": "none", "kind": "power", "maker": "WattBox", "model": "WB-800-IPVM-12", "outlets": 12 },
  { "name": "Access Point", "room": "Office", "driver": "none", "kind": "access point", "ports": 2 } ],
"cables": [
  { "from": "Rack/WattBox:3", "to": "Rack/Router", "kind": "power", "note": "Feeds the network: restart only, never switch off" },
  { "from": "Rack/Switch:1", "to": "Rack/Router:LAN 2", "kind": "network" },
  { "from": "Rack/Switch:5", "to": "Office/Access Point:2", "kind": "network", "label": "Office ceiling" },
  { "from": "Rack/Switch:8", "to": "Rack/Patch Panel:12", "kind": "network" },
  { "from": "Rack/Patch Panel:12", "to": "Kitchen/TV", "kind": "network" } ]
```

- `ports` is how many network ports a thing has, `outlets` how many things can be plugged into it for power. A number means they are numbered from 1. A list names them, and a number in a list stands for so many numbered ones. `WAN` is where the internet comes in, `SFP` ports are used last. Leave both out when nobody said it: the program knows some models, and makes a guess for others that a person looks at.
- An outlet controls a device: `"Rack/WattBox:3"` to `"Rack/Router"`, with the outlet after the colon. The device needs nothing for it. One outlet has one device; for more of them put a power strip in between, which has outlets of its own.
- A port goes to a device, `"Rack/Switch:8"` to `"Kitchen/TV"`, or to another port: `"Rack/Switch:1"` to `"Rack/Router:LAN 2"`. Name the port at every end that has more than one. It does not matter which end is written first.
- A patch panel is a device of the kind `patch panel`. Each of its ports joins two cables: one that comes from the switch, and one that goes on to the room. Write both, with the same port. Everywhere it is then said what is at the far end: "Kitchen TV, through Patch Panel 12". One that stands in a rack is named there as a `device`.
- `kind` is `network` or `power`. It may be left out when `from` is a switch, router, modem or patch panel (network) or a WattBox, power strip or battery (power). Without a port the first free one is taken. Other words are understood too: `ethernet`, `lan` or `cat6` is network, `ac` or `outlet` is power. One that nobody knows is told in `in_the_ports`, and that cable is then on no port.
- Every device can be at the other end of a network cable and of a power cable without saying so.
- `poe`: on a switch, that its ports give power over the network cable (`true`, or a number for the first so many). On anything else, that it gets its power that way. Access points do unless it says `false`.
- `label` is what is written on the port or outlet. Leave it out: the program makes one from the numbers on the papers ("AP1 Office" on the port, "SW1-5" at the access point). `["Office ceiling", "Switch 5"]` says both ends, the port first; an empty one is made by the program.
- `labels` on a device is for ports and outlets with no device of the plan on them: a spare one, a fan, the provider's box.
- `note` on a cable is a line for the installers.
- `ports_fill` plugs in what is not plugged in yet, and says what it did. A cable to a port that is not there any more, because the switch has fewer now, gets another port and stays the same cable; until then `ports.waiting` in `look` has its device, with `was`: "port 9 of Switch". `check` lists what is wrong under `in_the_ports`. In `look`, `ports` has every port and outlet with what is on it under `says`.

## What a room uses

```json
"rooms": { "Kitchen": { "watch": "Kitchen/TV", "listen": "Amplifier:Zone 3" }, "Main Bedroom": { "watch": "TV", "watch sound": "Receiver", "temperature": "Thermostat", "security": "Alarm", "screen": "Controller" } }
```

`watch` is where the picture ends, `listen` where the music comes out (the amplifier's zone, with its volume). Without `watch sound`, the sound of the picture comes out of the TV itself; `"watch sound": ""` says the room has none.

## Lights and scenes

```json
"scenes": [ { "name": "Goodnight", "seconds": 3, "lights": { "Kitchen/Cans": 0, "Entry/Chandelier": 10 }, "then": "Morning" } ]
```

A level is 0 to 100. `seconds` is how long it takes (0.75 when left out). A light that takes another time than the rest has it in `"light seconds": { "Entry/Chandelier": 10 }`. `then` is the scene that a toggle key goes to next.

## Keypads

```json
"keypads": { "Kitchen/Keypad": [
  { "name": "Cans", "size": 2, "toggle": "Cans" },
  { "name": "Goodnight", "engraving": "Good night", "scene": "Goodnight" },
  { "name": "Away", "do": [ { "set": "Away", "to": "yes" } ], "when": "pressed", "on color": "00ff00", "off color": "000000" } ] }
```

The keys stand from the top down. Two keys never get one place, sizes counted: `problems` names both of them and the place. (`"shares place": true` is what a plan made from a house says where the house itself has it so.) `size` is how many places a key takes; a Control4 keypad has 6. Keypads of some other makers bring their own keys, numbered from 1 (Vitrea does): leave those out here, and use the number in scripts, `{ "key": 3, "on": "Kitchen/Keypad" }`. Only when such a keypad needs its keys from the plan, give each one its `number`. A key does one of these: `toggle`, `on` or `off` a light; `scene`, `scene off` or `scene toggle`; or `do` steps (see scripts). `engraving` is what is cut into the key when that is something else than its name: a key of two or more places has an upper and a lower line, `"All lights | Off"`, a key of one place has one line; `[icon 12]` puts in an engraving icon by its number. On a keypad, a light of its own room needs no room name. Not every light needs a key: many are only in a scene. `when` is `pressed`, `released`, `tapped`, `tapped twice` or `tapped three times`.

The home guide for the client says in plain words what every button and every scene does. It finds the words by itself. Where that is not good enough, `"in words"` on a button or a scene goes before it: `{ "name": "Away", "do": [ ... ], "in words": "Press it when you leave the house: everything goes off and the doors lock." }`.

## Variables, schedules, scripts

```json
"variables": [ { "name": "Away", "kind": "yes/no", "value": "no", "note": "Nobody is home" }, { "name": "Guests", "kind": "number", "value": 0 } ],
"schedules": [ { "name": "Outside on", "at": "sunset", "minutes": 10, "do": [ { "scene": "Outside" } ] }, { "name": "Work morning", "at": "06:30", "days": "weekdays" } ],
"scripts": [
  { "note": "Lights when someone comes home", "when": { "device": "Garage/Door", "event": "Opened" }, "do": [
    { "if": { "Away": "yes" }, "then": [ { "scene": "Welcome" }, { "wait": 5 }, { "set": "Away", "to": "no" } ], "else": [ { "note": "Already home" } ] } ] } ]
```

A variable is `text`, `number`, `decimal` or `yes/no`. A schedule is `at` a time like `19:30`, or `sunset` or `sunrise` with `minutes` before (minus) or after; `days` is `every day`, `weekdays`, `weekends` or a list like `["Mon", "Sat"]`.

`when` says what starts a script. One of: `{ "variable": "Away" }` (it changed), `{ "schedule": "Outside on" }`, `{ "timer": "Closet Light Off" }` (it has run out), `{ "key": "Away", "on": "Kitchen/Keypad", "is": "tapped twice" }` (or `released`, `pressed`, `tapped`, `tapped three times`), `{ "device": "Garage/Door", "event": "opens" }`, `{ "scene": "Goodnight", "is": "active" }` (or `inactive`), `{ "room": "Kitchen", "event": "turns off" }`. An event is written the way its driver says it ("When the Door opens" is `opens`), by its name in the driver, or by its number. A wrong one is answered with the list of what the device has, so when in doubt, try.

Steps, one after the other:

| Step | What it does |
|---|---|
| `{ "light": "Kitchen/Cans", "to": 40, "seconds": 2 }` | `to` is `on`, `off`, `toggle` or a level from 0 to 100. Without `seconds` it goes as fast as the light always does. `"warmth": 2700` instead of `to` sets the white of a lamp that can |
| `{ "scene": "Goodnight" }` | with `"to": "off"` or `"toggle"` for the other two |
| `{ "set": "Guests", "to": 3 }` | or `"add": 1`, `"take away": 1`, `"times": 2`, `"divided by": 2`, `"random": [1, 6]`. A yes/no can also go `"to": "toggle"`. `{ "variable": "Other" }` in place of a value takes it from there |
| `{ "wait": 2.5 }` | seconds |
| `{ "timer": "Closet Light Off" }` | starts it from its full time, also when it runs already. With `"to"`: `start`, `stop`, `pause`, `resume`, `reset` |
| `{ "macro": "Everything Off" }`, `{ "send": "Garage Left Open" }`, `{ "announce": "Dinner" }` | runs a macro, sends a message, makes an announcement |
| `{ "media scene": "Downstairs" }` | with `"to": "off"` or `"toggle"` for the other two |
| `{ "wake up": "Main Bedroom", "to": "on" }` | switches the wake-up of a room `on` or `off`; `now` wakes it, `sleep` lets it fall asleep |
| `{ "room": "Kitchen", "watch": "Rack/Apple TV" }` | or `"listen": "Rack/Tuner"`, or `"press": "mute toggle"` (a key of the remote), or `"to": "off"` |
| `{ "device": "Garage/Door", "command": "open" }` | any command, by what the driver calls it or by what it says. `with` holds its values: `{ "device": "Hall/Thermostat", "command": "SET_MODE_HVAC", "with": { "MODE": "Cool" } }`. A command in capital letters that no driver file explains is sent as it stands and listed under `guessed` |
| `{ "if": {...}, "then": [...], "else": [...] }` | `else` can be left out |
| `{ "while": {...}, "do": [...] }` | again and again, as long as it is so. Always with a `wait` in it. One condition only |
| `{ "stop": true }`, `{ "leave loop": true }` | end the script, end the `while` |
| `{ "note": "..." }` | a line for people |

Conditions: `{ "Away": "yes", "Guests": ">= 3" }` means both. A list of them, `[ { "Away": "yes" }, { "Guests": 0 } ]`, means at least one. `=`, `!=`, `>`, `<`, `>=` and `<=` go in front of the value. What can be looked at:

| Condition | It is so when |
|---|---|
| `"Guests": ">= 3"`, `"Guests": { "is": ">", "variable": "Limit" }` | a variable has a value, or compares like that with another one |
| `"Garage/Door": "is open"`, `"Kitchen/Cans": "on"`, `"Kitchen/Cans": "< 20"`, `"Hall/Thermostat": "temperature > 72"` | a device is like that, in the words of its driver |
| `"Kitchen": "on"`, `"Kitchen": "not muted"`, `"Kitchen": "current volume > 40"` | a room is like that |
| `"Closet Light Off": "running"` | a timer is `running`, `stopped`, `paused` or `run out` |
| `"Goodnight": "active"`, `"Downstairs": "on"` | a lighting scene is `active` or `not active`, a media scene `on` or `off` |
| `"time": "night"` | or `day`, `after 18:00`, `before 06:30`, `22:00 to 06:00`, `30 minutes before sunset` |
| `"day": "weekdays"` | or `weekend`, `Monday`, `["Mon", "Wed"]`, `not Sunday` |
| `"month": "December"`, `"date": "2026-12-24 to 2027-01-06"` | it is that time of the year |

## Timers, macros, messages and more

Each of these brings its agent into the project by itself. A `do` beside an entry is what happens when it is its turn: the timer has run out, the macro runs, the button is pressed, the room wakes.

```json
"timers": [ { "name": "Closet Light Off", "minutes": 5, "do": [ { "light": "Closet/Light", "to": "off" } ] } ],
"macros": [ { "name": "Everything Off", "do": [ { "scene": "All Off" }, { "room off": "Kitchen" } ] } ],
"messages": [ { "name": "Garage Left Open", "subject": "Garage", "text": "The garage door is still open." }, { "name": "Leak", "to": "someone@example.com", "subject": "Water", "text": "There is water in the laundry." } ],
"announcements": [ { "name": "Dinner", "says": "Dinner is ready", "seconds": 30 }, { "name": "Doorbell", "sound": "chime.wav", "rooms": { "Kitchen": 40, "Main Bedroom": 25 } } ],
"button screens": [ { "name": "Moods", "buttons": [ { "name": "Movie", "do": [ { "scene": "Movie" } ] }, { "name": "Dinner", "do": [ { "scene": "Dinner" } ] } ] } ],
"wake ups": [ { "room": "Main Bedroom", "at": "06:45", "days": "weekdays", "minutes": 10, "shades": true } ],
"media scenes": [ { "name": "Downstairs", "rooms": ["Kitchen", "Living Room"] } ]
```

- A timer runs `hours`, `minutes` and `seconds` together; `"repeats": true` starts it again each time. For a light that goes off some minutes after the last motion, let the motion start the timer: it begins from its full time every time.
- A macro holds steps that are used in several places.
- A message goes to the phones of the people in the house, or to an email address in `to`. For the phones, `about` is `security`, `lighting`, `music`, `comfort` or `doorbell`, and `level` is `alarm`, `alert` or `info`. `${Guests}` in a text is the value of the variable Guests.
- An announcement shows `says` on `screens` (every screen of the house when left out) for so many `seconds`, plays `sound` in `rooms`, or both. `rooms` is a list, `"all"`, or has a volume for each room. The sound is a file that somebody puts on the controller afterwards, or a web address. `says` is shown, not spoken. An announcement of a house can also have a `picture` (a file on the controller), `speakers` (touch screens that play the sound, with a volume like `rooms`), `"stays": true` (shown until somebody closes it), `"ok button": false`, `shows after`, `sound after` and `sound ends after` in seconds, and `priority`, `target time`, `play after` and `not after`, the numbers of the controller. Leave those out of a new plan.
- A button screen has up to six buttons and shows in the app and on touch screens, in one `room` or in every room. `place` (1 to 6) is for a button that does not stand right after the one before it.
- A wake-up brings the lights of its room up over so many `minutes`, 10 at most (`lights` is one of them by name, or `false`), and opens the shades when it says `shades`. It is off until somebody switches it on at the screen, unless it says `"on": true`.
- A media scene is two or more rooms that play the same together. `rooms` can have a volume to start with for each room.

Another agent, one without entries of its own: `"agents": [ { "name": "Screen Saver", "driver": "control4_agent_screensaver.c4i" } ]`. The agents every project has are always there.

## Racks

An extra for the installers. A plan without one misses nothing, and nothing of it goes into the project.

```json
"racks": [ { "name": "Main Rack", "room": "Rack", "spaces": 27, "gear": [
  { "at": 27, "is": "patch panel" },
  { "at": 26, "device": "Rack/Switch" },
  { "at": 20, "is": "shelf", "holds": ["Rack/Apple TV", "Cable modem"] },
  { "at": 4, "device": "Rack/Amplifier", "size": 2 },
  { "at": 10, "is": "power", "name": "Outlets for service", "back": true } ] } ]
```

- `spaces` is how high it is (1 space = 1 U = 1.75 inches), 42 when it is left out.
- `at` is the lowest space a thing takes, counted from the bottom. `size` is how many it takes: leave it out and the height comes from the data sheet when the model is known, else it is a guess that a person looks at.
- `is` is a part that is no device: `shelf`, `patch panel`, `vent`, `blank`, `brush`, `power`, `battery`, `drawer`, `fan`, `other`. It may have a `name`.
- What has no ears stands on a shelf: `holds` are devices, or free words for what the plan does not have.
- For a patch panel with ports, or a power strip with outlets, write a device (see Ports and outlets) and name it here as `device` instead of `is`.
- `back`: it is at the rear. Front and back may use the same space.
- `rack_fill` puts the gear of the room into a rack by itself: network on top, small boxes on shelves, heavy things at the bottom with air around them.

## Blueprints

```json
"blueprints": [ { "name": "Main Floor", "file": "house-plans-1a2b3c4d.pdf", "page": 3,
  "rooms": { "Kitchen": [0.302, 0.232, 0.508, 0.471] },
  "places": { "Kitchen/Keypad": [0.314, 0.449], "Kitchen/Pendants": [ [0.372, 0.36], [0.398, 0.36], [0.423, 0.36] ] },
  "switches": { "Kitchen/Pendants": [0.314, 0.42] } } ]
```

One for each floor plan of the house: where its rooms are, and where its devices are mounted. It is for the people who install the house, and nothing of it goes into the project.

- `file` is the name of a drawing this program has, `page` the page of it. `plan/blueprint_file` takes a PDF, a scan or a photo in and answers with that name. `turn` turns a sheet that lies on its side to the right: 90, 180 or 270.
- A place is how far across and how far down the page something is, both from 0 to 1, from the upper left corner of the whole page. A group of lights has one place for every lamp that is drawn.
- `switches` is where the dimmer or switch of a light sits in the wall. A light on a module in the rack has none.
- `rooms` are boxes: left, top, right, bottom.
- `plan/blueprint_picture` makes a picture of the page with numbered lines to read places from, and with a dot for every device that has a place, so you can see whether it is right.
- What the drawing does not show gets no place. `guessed` lists the places nobody has looked at yet; the program keeps it.
