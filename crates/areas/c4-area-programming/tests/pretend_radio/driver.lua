-- A radio whose stations stand in folders, to try the lists a driver lets one browse (CUSTOM_SELECT).
-- A value is "kind" for a folder and "kind:number" for a station.
Command[5001] = {}
local C = Command[5001]
keep.on, keep.station, keep.volume = false, "", ""
local KINDS = {
  { "jazz", "Jazz", { "Blue Hour", "Late Set", "Brass Corner" } },
  { "news", "News", { "Morning Report", "World at Noon" } },
  { "rock", "Rock", { "Garage Days", "Loud and Clear", "Blue Hour Rock" } },
}
local MOODS = { "Calm", "Dinner", "Party" }

local function shown()
  C4:UpdateProperty("State", keep.on and "Playing" or "Off")
  C4:UpdateProperty("Station", tostring(keep.station))
  C4:UpdateProperty("Volume", tostring(keep.volume))
end
local function play(station, volume)
  keep.on, keep.station, keep.volume = true, tostring(station or ""), tostring(volume or ""); save()
  tell(5001, "ON", {}); tell(5001, "PLAY", {}); shown()
end
function C.ON() keep.on = true; save(); tell(5001, "ON", {}); shown() end
function C.OFF() keep.on = false; save(); tell(5001, "OFF", {}); shown() end
function C.PLAY() C.ON() end
function C.STOP() C.OFF() end
function C.PAUSE() C.OFF() end
function Action.POWER() if keep.on then C.OFF() else C.ON() end end
Command.device = {
  ["Play a Station"] = function(p) play(p.Station) end,
  ["Play a Station Quietly"] = function(p) play(p.Station, p.Volume) end,
  ["Play a Mood"] = function(p) play("mood:" .. tostring(p.Mood)) end,
}

local function folder(kind) for _, k in ipairs(KINDS) do if k[1] == kind then return k end end end
-- One level of the stations: at "" the kinds of music, at "jazz" its stations, and with words to look for every station that fits.
local function stations(at, search, filter)
  local list, back = {}, nil
  at, search = tostring(at or ""), tostring(search or ""):lower()
  local kind = at:match("^(%a+)")                 -- "jazz:2" is a station: show the folder it is in
  if search ~= "" then
    for _, k in ipairs(KINDS) do
      for n, name in ipairs(k[3]) do
        local hay = (filter == "genre") and k[2] or name
        if hay:lower():find(search, 1, true) then list[#list + 1] = { text = name .. " (" .. k[2] .. ")", value = k[1] .. ":" .. n } end
      end
    end
    back = at
  elseif kind and folder(kind) then
    for n, name in ipairs(folder(kind)[3]) do list[#list + 1] = { text = name, value = kind .. ":" .. n } end
    back = ""
  else
    for _, k in ipairs(KINDS) do list[#list + 1] = { text = k[2], value = k[1], folder = true } end
  end
  return list, back
end
-- The Director calls these when somebody browses: PickStation(value now, done, search words, search filter).
function PickStation(at, done, search, filter)
  say("browse stations at '" .. tostring(at) .. "' search '" .. tostring(search) .. "' filter '" .. tostring(filter) .. "' done is a " .. type(done))
  local list, back = stations(at, search, filter)
  if type(done) == "function" then return done(list, back) end
  return list, back
end
function PickMood(at, done)
  local list = {}
  for n, m in ipairs(MOODS) do list[n] = { text = m, value = m:lower() } end
  if type(done) == "function" then return done(list) end
  return list
end
Start[1] = function() shown() end
