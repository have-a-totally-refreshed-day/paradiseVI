-- Minimal neon FPS & frametime pill in the top-right corner (F8 to toggle).
local visible = true
local show_ms = true
local fps = 0.0
local ms = 0.0
local frames = 0
local since = paradisevi.time()

local page = paradisevi.menu.page("Minimal FPS HUD")
local vis_toggle = page:toggle("Show FPS pill (F8)", visible, function(on)
  visible = on
end, "Compact FPS & frametime pill in the top-right corner.")

page:toggle("Show frametime (ms)", show_ms, function(on)
  show_ms = on
end, "Display average frame time in milliseconds next to FPS.")

paradisevi.on("key", function(key, down)
  if key == "F8" and down then
    visible = not visible
    vis_toggle:set(visible)
  end
end)

paradisevi.on("frame", function(_dt)
  frames = frames + 1
  local now = paradisevi.time()
  local span = now - since
  if span >= 0.4 then
    fps = frames / span
    ms = (span / frames) * 1000.0
    frames = 0
    since = now
  end
  if not visible then return end
  local w = show_ms and 220 or 126
  local x = 1920 - w - 20
  local label = show_ms and string.format("%.0f FPS  |  %.1f ms", fps, ms) or string.format("%.0f FPS", fps)
  paradisevi.rect(x, 18, w, 32, { 12, 10, 22, 195 })
  paradisevi.rect(x, 18, 4, 32, "#FA5776")
  paradisevi.text(x + 14, 23, label, { size = 18, color = "#5AD8FF" })
end)
