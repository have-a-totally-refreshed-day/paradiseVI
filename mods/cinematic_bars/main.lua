-- 21:9 Cinematic Letterbox (F10) & Clean Screenshot (F11).
local cinema = false
local bar_height = 112
local hide_panel = true
local saved_panel = nil

local function apply_cinema()
  if not hide_panel then return end
  if cinema then
    saved_panel = paradisevi.get("panel")
    if saved_panel then paradisevi.set("panel", false) end
  elseif saved_panel ~= nil then
    paradisevi.set("panel", saved_panel)
    saved_panel = nil
  end
end

local page = paradisevi.menu.page("Cinematic & Photo")
local cinema_toggle = page:toggle("Cinematic 21:9 bars (F10)", cinema, function(on)
  cinema = on
  apply_cinema()
end, "Draws black letterbox bars and hides the F3 diagnostics panel.")

page:number("Bar height", bar_height, { min = 40, max = 220, step = 8, suffix = " px" }, function(v)
  bar_height = v
end, "Height of top and bottom letterbox bars (1080p scale).")

page:toggle("Auto-hide F3 panel", hide_panel, function(on)
  hide_panel = on
end, "Temporarily hide F3 diagnostics while cinematic mode is on.")

page:action("Take clean screenshot (F11)", function()
  local path, why = paradisevi.screenshot()
  paradisevi.log("cinematic_bars screenshot:", path or tostring(why))
end, "Saves the next rendered frame as a PNG without overlays.")

paradisevi.on("key", function(key, down)
  if not down then return end
  if key == "F10" then
    cinema = not cinema
    cinema_toggle:set(cinema)
    apply_cinema()
  elseif key == "F11" then
    local path, why = paradisevi.screenshot()
    paradisevi.log("cinematic_bars screenshot:", path or tostring(why))
  end
end)

paradisevi.on("frame", function(_dt)
  if cinema then
    paradisevi.rect(0, 0, 1920, bar_height, { 0, 0, 0, 255 })
    paradisevi.rect(0, 1080 - bar_height, 1920, bar_height, { 0, 0, 0, 255 })
  end
end)
