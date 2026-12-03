-- The gate's driver mod (docs/lua-modding.md, "The gate's driver mod"). Ships disabled: a run enables a copy of it.
-- It needs BOBSVI_GAME_ACTIONS=1 for the player's position. An optional gate.txt beside this file sets
-- `mode = idle` or `mode = roam` and any number of driver.lua's defaults (`give_up = 600`, ...), one a line.

local driver = require("driver")

local config = {}
local text = bobsvi.read_file("gate.txt")
if text then
  for line in text:gmatch("[^\r\n]+") do
    local key, value = line:match("^%s*([%w_]+)%s*=%s*(.-)%s*$")
    if key == "mode" and (value == "idle" or value == "roam") then
      config.mode = value
    elseif key and type(driver.defaults[key]) == "number" and tonumber(value) then
      config[key] = tonumber(value)
    end
  end
end

local d = driver.new({
  time = bobsvi.time,
  frame = bobsvi.frame,
  position = bobsvi.player_position,
  hold = bobsvi.hold_keys,
  release = bobsvi.release_keys,
  shot = bobsvi.screenshot,
  log = bobsvi.log,
}, config)
bobsvi.log("GATE", "loaded", "mode=" .. d.cfg.mode)
bobsvi.on("frame", function() d:step() end)
