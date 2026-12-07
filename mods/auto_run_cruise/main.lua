-- Auto-Run / Cruise Control (F7 to toggle, S or Space cancels automatically).
local cruising = false
local sprint = false

local function sync_keys()
  if not cruising then
    paradisevi.release_keys()
  elseif sprint then
    paradisevi.hold_keys({ "W", "Shift" })
  else
    paradisevi.hold_keys({ "W" })
  end
end

local page = paradisevi.menu.page("Auto-Run & Cruise")
local cruise_toggle = page:toggle("Cruise active (F7)", cruising, function(on)
  cruising = on
  sync_keys()
end, "Holds W automatically. Press F7, S or Space to stop.")

page:toggle("Hold Shift (Sprint)", sprint, function(on)
  sprint = on
  if cruising then sync_keys() end
end, "Also hold Shift while auto-running on foot.")

paradisevi.on("key", function(key, down)
  if not down then return end
  if key == "F7" then
    cruising = not cruising
    cruise_toggle:set(cruising)
    sync_keys()
  elseif cruising and (key == "S" or key == "Space") then
    cruising = false
    cruise_toggle:set(false)
    sync_keys()
  end
end)

paradisevi.on("frame", function(_dt)
  if cruising then
    local label = sprint and "AUTO-SPRINT" or "CRUISE"
    paradisevi.rect(20, 1028, 170, 32, { 12, 10, 22, 190 })
    paradisevi.rect(20, 1028, 4, 32, "#FA5776")
    paradisevi.text(34, 1033, label, { size = 17, color = "#FFE08A" })
  end
end)
