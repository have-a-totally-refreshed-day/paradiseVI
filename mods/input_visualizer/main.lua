-- Live keyboard WASD / Shift / Space + Gamepad trigger visualizer (bottom-right).
local visible = true

local page = paradisevi.menu.page("Input Overlay")
page:toggle("Show input overlay", visible, function(on)
  visible = on
end, "Displays live WASD, Shift, Space, and controller trigger presses.")

local function key_box(x, y, w, h, label, down)
  local bg = down and "#FA5776" or { 14, 14, 24, 185 }
  local fg = down and "#0B0B0D" or "#D8E4F0"
  paradisevi.rect(x, y, w, h, bg)
  paradisevi.text(x + 8, y + 6, label, { size = 16, color = fg })
end

paradisevi.on("frame", function(_dt)
  if not visible then return end
  local bx, by = 1710, 930
  key_box(bx + 44, by, 38, 34, "W", paradisevi.key_down("W"))
  key_box(bx, by + 40, 38, 34, "A", paradisevi.key_down("A"))
  key_box(bx + 44, by + 40, 38, 34, "S", paradisevi.key_down("S"))
  key_box(bx + 88, by + 40, 38, 34, "D", paradisevi.key_down("D"))
  key_box(bx, by + 80, 58, 32, "SHF", paradisevi.key_down("Shift"))
  key_box(bx + 64, by + 80, 62, 32, "SPC", paradisevi.key_down("Space"))
  local p = paradisevi.pad()
  if p and p.connected then
    local lt_h = math.floor(p.lt * 74)
    local rt_h = math.floor(p.rt * 74)
    paradisevi.rect(bx + 136, by, 12, 74, { 14, 14, 24, 185 })
    if lt_h > 0 then paradisevi.rect(bx + 136, by + 74 - lt_h, 12, lt_h, "#5AD8FF") end
    paradisevi.rect(bx + 154, by, 12, 74, { 14, 14, 24, 185 })
    if rt_h > 0 then paradisevi.rect(bx + 154, by + 74 - rt_h, 12, rt_h, "#FA5776") end
  end
end)
