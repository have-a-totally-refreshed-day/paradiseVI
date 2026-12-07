-- Automatic clean PNG timelapse capture at a configurable interval (F4 -> Mods).
local running = false
local interval_s = 15
local last_shot = 0.0
local count = 0

local page = paradisevi.menu.page("Timelapse")
local run_toggle = page:toggle("Capture timelapse", running, function(on)
  running = on
  last_shot = paradisevi.time()
end, "Automatically saves clean PNG frames every N seconds.")

page:number("Interval", interval_s, { min = 5, max = 120, step = 5, suffix = " s" }, function(v)
  interval_s = v
end)

page:action("Reset shot counter", function()
  count = 0
end)

paradisevi.on("frame", function(_dt)
  if not running then return end
  local now = paradisevi.time()
  if now - last_shot >= interval_s then
    last_shot = now
    local path, why = paradisevi.screenshot()
    if path then
      count = count + 1
    else
      paradisevi.log("timelapse_capture:", tostring(why))
    end
  end
  paradisevi.rect(1700, 58, 200, 28, { 12, 10, 22, 180 })
  paradisevi.rect(1700, 58, 4, 28, "#FA5776")
  paradisevi.text(1712, 62, string.format("REC  #%d  (%ds)", count, interval_s), { size = 15, color = "#FA5776" })
end)
