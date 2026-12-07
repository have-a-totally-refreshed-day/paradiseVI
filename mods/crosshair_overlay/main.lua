-- Custom center-screen crosshair overlay (Home to toggle, F4 -> Mods to customize).
local enabled = true
local size = 10
local gap = 4
local thickness = 2
local center_dot = true
local color_idx = 1
local colors = {
  { name = "Vice Cyan", hex = "#5AD8FF" },
  { name = "Vice Pink", hex = "#FA5776" },
  { name = "Lime", hex = "#5CFF8D" },
  { name = "Gold", hex = "#FFE08A" },
  { name = "White", hex = "#FFFFFF" },
}

local page = paradisevi.menu.page("Crosshair")
local on_toggle = page:toggle("Show crosshair (Home)", enabled, function(on)
  enabled = on
end, "Draws a crisp crosshair at the center of the screen.")

page:number("Arm length", size, { min = 2, max = 30, step = 1, suffix = " px" }, function(v)
  size = v
end)

page:number("Center gap", gap, { min = 0, max = 20, step = 1, suffix = " px" }, function(v)
  gap = v
end)

page:number("Thickness", thickness, { min = 1, max = 6, step = 1, suffix = " px" }, function(v)
  thickness = v
end)

page:toggle("Center dot", center_dot, function(on)
  center_dot = on
end)

page:action("Cycle color", function()
  color_idx = (color_idx % #colors) + 1
  paradisevi.log("crosshair color:", colors[color_idx].name)
end, "Cycles between Cyan, Pink, Lime, Gold, and White.")

paradisevi.on("key", function(key, down)
  if key == "Home" and down then
    enabled = not enabled
    on_toggle:set(enabled)
  end
end)

paradisevi.on("frame", function(_dt)
  if not enabled then return end
  local cx, cy = 960, 540
  local col = colors[color_idx].hex
  local half = thickness / 2
  -- Top, bottom, left, right arms
  paradisevi.rect(cx - half, cy - gap - size, thickness, size, col)
  paradisevi.rect(cx - half, cy + gap, thickness, size, col)
  paradisevi.rect(cx - gap - size, cy - half, size, thickness, col)
  paradisevi.rect(cx + gap, cy - half, size, thickness, col)
  if center_dot then
    paradisevi.rect(cx - half, cy - half, thickness, thickness, col)
  end
end)
