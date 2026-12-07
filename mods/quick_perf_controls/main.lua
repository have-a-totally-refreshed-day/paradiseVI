-- Instant FPS cap & DLSS sharpness controls in F4 -> Mods -> Quick Perf.
local page = paradisevi.menu.page("Quick Perf")

local cur_sharp = paradisevi.get("dlss_sharpness")
if type(cur_sharp) ~= "number" then cur_sharp = 0.5 end

page:number("DLSS Sharpness", cur_sharp, { min = 0.0, max = 1.0, step = 0.05, decimals = 2 }, function(v)
  paradisevi.set("dlss_sharpness", v)
end, "Adjusts DLSS sharpening live without restarting.")

page:action("FPS Cap: Uncapped (0)", function()
  paradisevi.set("fps_cap", 0)
end, "Remove the frame rate cap.")

page:action("FPS Cap: Game Pace", function()
  paradisevi.set("fps_cap", "game")
end, "Match the title's native frame pacing.")

page:action("FPS Cap: 30 FPS", function()
  paradisevi.set("fps_cap", 30)
end, "Lock rendered frame rate to 30 FPS.")

page:action("FPS Cap: 60 FPS", function()
  paradisevi.set("fps_cap", 60)
end, "Lock rendered frame rate to 60 FPS.")

page:action("FPS Cap: 120 FPS", function()
  paradisevi.set("fps_cap", 120)
end, "Lock rendered frame rate to 120 FPS.")
