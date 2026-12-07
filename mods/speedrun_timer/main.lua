-- Live session / speedrun timer with split saving (Num0: Start/Pause, NumDot: Split, NumSub: Reset).
local visible = true
local running = true
local elapsed = 0.0
local last_split = ""

local saved = paradisevi.read_file("last_split.txt")
if saved and #saved > 0 then last_split = saved end

local function fmt_time(sec)
  local h = math.floor(sec / 3600)
  local m = math.floor((sec % 3600) / 60)
  local s = sec % 60
  if h > 0 then
    return string.format("%02d:%02d:%04.1f", h, m, s)
  end
  return string.format("%02d:%04.1f", m, s)
end

local page = paradisevi.menu.page("Speedrun Timer")
page:toggle("Show timer", visible, function(on) visible = on end)
local run_toggle = page:toggle("Running (Num0)", running, function(on) running = on end)
page:action("Record split (NumDot)", function()
  last_split = fmt_time(elapsed)
  paradisevi.write_file("last_split.txt", last_split)
end, "Saves the current split to mods/speedrun_timer/last_split.txt.")
page:action("Reset timer (NumSub)", function()
  elapsed = 0.0
end)

paradisevi.on("key", function(key, down)
  if not down then return end
  if key == "Num0" then
    running = not running
    run_toggle:set(running)
  elseif key == "NumDot" then
    last_split = fmt_time(elapsed)
    paradisevi.write_file("last_split.txt", last_split)
  elseif key == "NumSub" then
    elapsed = 0.0
  end
end)

paradisevi.on("frame", function(dt)
  if running and dt > 0 and dt < 5 then
    elapsed = elapsed + dt
  end
  if not visible then return end
  local h = last_split ~= "" and 56 or 34
  paradisevi.rect(20, 18, 220, h, { 12, 10, 22, 195 })
  paradisevi.rect(20, 18, 4, h, running and "#5AD8FF" or "#FFE08A")
  paradisevi.text(34, 23, fmt_time(elapsed), { size = 20, color = running and "#FFFFFF" or "#FFE08A" })
  if last_split ~= "" then
    paradisevi.text(34, 48, "SPLIT " .. last_split, { size = 14, color = "#FA5776" })
  end
end)
