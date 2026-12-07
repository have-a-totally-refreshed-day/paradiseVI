-- Slow Motion / Bullet Time toggle (F6) + F4 menu controls.
local active = false
local slow_scale = 0.35
local show_badge = true

local function apply_speed()
  local target = active and slow_scale or 1.0
  local ok, why = paradisevi.set("game_speed", target)
  if not ok then
    paradisevi.log("slow_motion_hotkey: set game_speed failed:", tostring(why))
    active = false
  end
end

local page = paradisevi.menu.page("Slow Motion")
local toggle_item = page:toggle("Slow motion active (F6)", active, function(on)
  active = on
  apply_speed()
end, "Toggle bullet-time game speed (press F6 anytime).")

page:number("Slow speed", slow_scale, { min = 0.1, max = 0.9, step = 0.05, decimals = 2, suffix = "x" }, function(v)
  slow_scale = v
  if active then apply_speed() end
end, "Target speed while slow motion is active.")

page:toggle("Show HUD badge", show_badge, function(on)
  show_badge = on
end, "Shows a small SLOW-MO pill at the top center while active.")

paradisevi.on("key", function(key, down)
  if key == "F6" and down then
    active = not active
    toggle_item:set(active)
    apply_speed()
  end
end)

paradisevi.on("frame", function(_dt)
  if active and show_badge then
    paradisevi.rect(840, 18, 240, 32, { 12, 12, 22, 195 })
    paradisevi.rect(840, 18, 4, 32, "#5AD8FF")
    paradisevi.text(856, 23, string.format("SLOW-MO  %.2fx", slow_scale), { size = 18, color = "#5AD8FF" })
  end
end)
