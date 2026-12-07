-- Fast-forward / Turbo game speed (PageUp toggles turbo, End resets to 1.0x).
local active = false
local turbo_scale = 1.6

local function apply_speed()
  local target = active and turbo_scale or 1.0
  local ok, why = paradisevi.set("game_speed", target)
  if not ok then
    paradisevi.log("turbo_speed_hotkey: set game_speed failed:", tostring(why))
    active = false
  end
end

local page = paradisevi.menu.page("Turbo Speed")
local toggle_item = page:toggle("Turbo active (PageUp)", active, function(on)
  active = on
  apply_speed()
end, "Speeds up the game (PageUp toggles, End resets to 1.0x).")

page:number("Turbo multiplier", turbo_scale, { min = 1.1, max = 2.0, step = 0.1, decimals = 1, suffix = "x" }, function(v)
  turbo_scale = v
  if active then apply_speed() end
end)

paradisevi.on("key", function(key, down)
  if not down then return end
  if key == "PageUp" then
    active = not active
    toggle_item:set(active)
    apply_speed()
  elseif key == "End" and active then
    active = false
    toggle_item:set(false)
    apply_speed()
  end
end)

paradisevi.on("frame", function(_dt)
  if active then
    paradisevi.rect(855, 58, 210, 30, { 12, 10, 22, 195 })
    paradisevi.rect(855, 58, 4, 30, "#FFE08A")
    paradisevi.text(870, 62, string.format("TURBO  %.1fx", turbo_scale), { size = 17, color = "#FFE08A" })
  end
end)
