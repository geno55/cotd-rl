-- Rightward fighter; health floored at 6 by POKE (so +4/+8 pickups are visible). Watches items/sections.
local FR = tonumber(FRAMES or "30000")
local function bot(t)
  local ph = t % 24
  local h
  if ph < 12 then h = { right = true } elseif ph < 15 then h = { b = true }
  elseif ph < 18 then h = {} elseif ph < 21 then h = { a = true } else h = {} end
  if (t // 400) % 5 == 4 and ph < 12 then h = { left = true } end
  D.held = h
end
function main()
  W.boot()
  D.w8(0x56, 8)
  W.watch({ 0x0A, 0x38, 0x5B, 0x6F, 0x5A, 0x60, 0x15, 0x56, 0x6A, 0xC5, 0x8F,
    0x0440, 0x0441, 0x0442, 0x0443, 0x0444, 0x03C4, 0x039E })
  for t = 0, FR - 1 do
    if D.r8(0x56) < 6 then D.w8(0x56, 6); W.note("poke56") end
    bot(t)
    D.wait(1)
    if t % 3000 == 0 then D.shot(string.format("t%05d", t)) end
  end
  D.save(OUT .. "end.mss")
end
