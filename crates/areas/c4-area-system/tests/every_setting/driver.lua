-- One setting of every kind, and actions that say what reached them. For tests/live.rs.
local function hear(text) C4:UpdateProperty("Heard", text) end

function OnDriverLateInit()
  C4:UpdatePropertyList("Found", "None,Den TV,Porch TV")
  C4:SetPropertyAttribs("Tucked Away", 1)
end

function OnPropertyChanged(name)
  local value = tostring(Properties[name])
  if name == "Secret Word" then value = #value .. " letters" end
  if name ~= "Heard" then hear(name .. " = " .. value) end
end

function ExecuteCommand(command, params)
  if command ~= "LUA_ACTION" then return end
  local list = {}
  for k, v in pairs(params or {}) do if k ~= "ACTION" then list[#list + 1] = k .. "=" .. tostring(v) end end
  table.sort(list)
  if params.ACTION == "HIDE" then C4:SetPropertyAttribs("Tucked Away", 1) end
  if params.ACTION == "SHOW" then C4:SetPropertyAttribs("Tucked Away", 0) end
  hear(params.ACTION .. (#list > 0 and ": " .. table.concat(list, "; ") or ""))
end
