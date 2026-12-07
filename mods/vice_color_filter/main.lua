-- Subtle full-screen color tint / night dimmer (configurable in F4 -> Mods).
local preset = 1
local strength = 22
local presets = {
  { name = "Off", r = 0, g = 0, b = 0 },
  { name = "Vice Sunset", r = 250, g = 87, b = 118 },
  { name = "Miami Teal", r = 40, g = 210, b = 235 },
  { name = "Warm Golden", r = 255, g = 185, b = 85 },
  { name = "Night Dimmer", r = 0, g = 0, b = 0 },
}

local page = paradisevi.menu.page("Vice Color Filter")
page:action("Cycle filter preset", function()
  preset = (preset % #presets) + 1
  paradisevi.log("vice_color_filter preset:", presets[preset].name)
end, "Cycles: Off -> Vice Sunset -> Miami Teal -> Warm Golden -> Night Dimmer.")

page:number("Filter strength", strength, { min = 5, max = 120, step = 5 }, function(v)
  strength = v
end, "Alpha intensity of the tint (0-255).")

paradisevi.on("frame", function(_dt)
  if preset == 1 then return end
  local p = presets[preset]
  paradisevi.rect(0, 0, 1920, 1080, { p.r, p.g, p.b, strength })
end)
