-- What a driver finds around it on a controller, as far as it can be played here.
-- say(kind, text): one line for the report. Nothing in here reaches a network, a file or a controller.
-- answer(address): what the web says there, when the one who tries the driver gave an answer: code, body, headers. digest(kind, text): the
-- bytes of a SHA256. as64(text): base64.
local say, config, decode, encode, answer, digest, as64 = ...
local raw_load, raw_loadstring, unpack = load, loadstring, unpack

local function show(v, depth)
  if type(v) == "string" then return '"' .. v .. '"' end
  if type(v) ~= "table" then return tostring(v) end
  if (depth or 0) > 2 then return "{...}" end
  local t, n = {}, 0
  for k, x in pairs(v) do
    n = n + 1
    if n > 12 then t[#t + 1] = "..." break end
    t[#t + 1] = tostring(k) .. " = " .. show(x, (depth or 0) + 1)
  end
  return "{" .. table.concat(t, ", ") .. "}"
end
local function list(...)
  local t = {}
  for i = 1, select("#", ...) do t[i] = show((select(i, ...))) end
  return table.concat(t, ", ")
end

function print(...)
  local t = {}
  for i = 1, select("#", ...) do t[i] = tostring((select(i, ...))) end
  say("print", table.concat(t, "\t"))
end
os = { time = os.time, date = os.date, clock = os.clock, difftime = os.difftime, getenv = function() end }
load = function(x, name) return raw_load(x, name, "t") end
loadstring = function(x, name) return raw_loadstring(x, name, "t") end
dofile, loadfile, io, debug, jit, package, collectgarbage = nil, nil, nil, nil, nil, nil, function() return 0 end

local vars, timers, last = {}, {}, 0
local function timer(ms, call, again)
  last = last + 1
  local t = { id = last, call = call }
  function t:Cancel() timers[self.id] = nil end
  timers[last] = t
  say("timer", (again and "every " or "in ") .. tostring(ms) .. " ms")
  return t
end
__due = function()
  local now = timers
  timers = {}
  local n = 0
  for _, t in pairs(now) do n = n + 1 t.call(t, 0) end
  return n
end

local api = {}
function api.UpdateProperty(_, name, value)
  if Properties[name] == nil then say("problem", 'UpdateProperty: driver.xml has no setting "' .. tostring(name) .. '"') end
  Properties[name] = tostring(value)
  say("setting", tostring(name) .. " = " .. tostring(value))
end
function api.UpdatePropertyList(_, name, items) say("setting", tostring(name) .. " choices: " .. tostring(items)) end
function api.SetPropertyAttribs(_, name, v) say("setting", tostring(name) .. (v == 1 and " hidden" or " shown")) end
function api.FireEvent(_, name) say("event", tostring(name)) end
function api.FireEventByID(_, id) say("event", "number " .. tostring(id)) end
function api.GetDeviceID() return 100 end
function api.GetProxyDevices() return 101 end
function api.GetDeviceDisplayName() return config.name end
function api.GetDriverConfigInfo(_, key) return config[key] or "" end
function api.GetDriverFileName() return config.file end
function api.GetVersionInfo() return { version = "4.3.0" } end
function api.ErrorLog(_, t) say("print", tostring(t)) end
api.DebugLog = api.ErrorLog
function api.AddVariable(_, name, value) Variables[name] = value say("variable", tostring(name) .. " = " .. tostring(value)) return true end
function api.SetVariable(_, name, value) Variables[name] = value say("variable", tostring(name) .. " = " .. tostring(value)) end
function api.DeleteVariable(_, name) Variables[name] = nil end
function api.SetTimer(_, ms, fn, again) return timer(ms, fn, again) end
function api.AddTimer(_, n, unit, again)
  local t
  t = timer(tostring(n) .. " " .. tostring(unit), function() if OnTimerExpired then OnTimerExpired(t.id) end end, again)
  return t.id
end
function api.KillTimer(_, id) timers[type(id) == "table" and id.id or id] = nil return 0 end
function api.JsonDecode(_, s) return decode(s) end
function api.JsonEncode(_, v) return encode(v) end
function api.SendToProxy(_, id, cmd, params) say("sent", "to its device, connection " .. tostring(id) .. ": " .. tostring(cmd) .. " " .. show(params)) end
function api.SendToDevice(_, id, cmd, params) say("sent", "to item " .. tostring(id) .. ": " .. tostring(cmd) .. " " .. show(params)) end
function api.SendToNetwork(_, id, port, data) say("sent", "to the network, connection " .. tostring(id) .. ": " .. show(data)) end
function api.SendToSerial(_, id, data) say("sent", "to the serial port, connection " .. tostring(id) .. ": " .. show(data)) end
function api.PersistSetValue(_, k, v) vars[k] = v end
function api.PersistGetValue(_, k) return vars[k] end
function api.PersistDeleteValue(_, k) vars[k] = nil end
-- The web. What was asked for is answered after the call that asked, as on a controller.
local waiting = {}
local function web(way, address, done)
  local code, body, headers = answer(tostring(address))
  if code == nil then say("sent", "web " .. way .. " " .. show(address) .. " (not sent from here, so no answer comes)") return end
  say("sent", "web " .. way .. " " .. show(address) .. " (answered with what you gave)")
  waiting[#waiting + 1] = function() say("web", "answer " .. tostring(code) .. " from " .. tostring(address)) done(code, body, headers) end
end
__web = function()
  local now = waiting
  waiting = {}
  for _, f in ipairs(now) do f() end
  return #now
end
function api.url()
  local t, on = {}, {}
  local function send(way, address)
    web(way, address, function(code, body, headers)
      local r = { code = code, headers = headers, body = body }
      if on.OnBody then on.OnBody(t, r) end
      if on.OnDone then on.OnDone(t, { r }, 0, nil) end
    end)
  end
  return setmetatable(t, { __index = function(_, k)
    return function(_, a, b)
      if k == "Custom" then send(tostring(b), a)
      elseif k == "Get" or k == "Post" or k == "Put" or k == "Delete" then send(k:upper(), a)
      elseif type(a) == "function" then on[k] = a end
      return t
    end
  end })
end
-- The older way: one call, and a function (or the global ReceivedAsync) that gets the answer.
local ticket = 0
local function old(way, address, done)
  ticket = ticket + 1
  local n = ticket
  web(way, address, function(code, body, headers) local f = done or ReceivedAsync if f then f(n, body, code, headers, nil) end end)
  return n
end
function api.urlGet(_, u, _, _, f) return old("GET", u, f) end
function api.urlPost(_, u, _, _, _, f) return old("POST", u, f) end
function api.urlPut(_, u, _, _, _, f) return old("PUT", u, f) end
function api.urlDelete(_, u, _, _, f) return old("DELETE", u, f) end
function api.urlCustom(_, u, way, _, _, _, f) return old(tostring(way), u, f) end
function api.urlSetTimeout() end
function api.Base64Encode(_, t) return as64(t) end
-- Only the forms whose answer is known for certain are played.
function api.Hash(_, kind, text, o)
  local enc = type(o) == "table" and o.return_encoding
  local b = digest(tostring(kind), tostring(text))
  if b and enc == "HEX" then return (b:gsub(".", function(c) return string.format("%02x", c:byte()) end)) end
  if b and enc == "BASE64" then return as64(b) end
  if b and enc == "NONE" then return b end
  say("unknown", "Hash")
end
C4 = setmetatable({}, { __index = function(_, k)
  if api[k] then return api[k] end
  return function(_, ...) say("unknown", tostring(k)) say("sent", tostring(k) .. "(" .. list(...) .. ")") end
end })
Variables = {}
PersistData = {}
