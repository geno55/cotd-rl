-- POKES: enemy HP ($039A..$039D) clamped to 1, player health floored at 6.
-- Bot fights; when an item container exists (slot 4: $03C4 type, $039E hits left) it walks to it,
-- breaks it and walks into it. Watches pickups.
local FR = tonumber(FRAMES or "9000")
local function fight(t)
  local ph = t % 24
  local h
  if ph < 12 then h = { right = true } elseif ph < 15 then h = { b = true }
  elseif ph < 18 then h = {} elseif ph < 21 then h = { a = true } else h = {} end
  if (t // 400) % 5 == 4 and ph < 12 then h = { left = true } end
  return h
end
local function seek(t)
  local px, py = D.r8(0x0207), D.r8(0x0204)
  local ix, iy = D.r8(0x024B), D.r8(0x0248)
  local h = {}
  local tx = ix - 18
  if D.r8(0x039E) == 0 then tx = ix end
  local d = px - tx
  if d < -14 or d > 14 then ATK = false end
  if d >= -10 and d <= 10 then ATK = true end
  if py > 0x74 and not ATK and t % 8 < 4 then h.up = true
  elseif not ATK and d < 0 then h.right = true elseif not ATK then h.left = true
  elseif D.r8(0x039E) == 0 then if t % 64 < 4 then h.a = true; h.b = true end
  elseif D.r8(0x3F) ~= 0 then h.right = (t % 16 < 2) or nil
  else
    local k = t % 64
    if k < 4 then h.a = true; h.b = true elseif k >= 10 and k < 14 then
      if (t // 64) % 2 == 0 then h.b = true else h.a = true end
    end
  end
  return h
end
function main()
  W.boot()
  W.watch({ 0x0A, 0x38, 0x5B, 0x5A, 0x60, 0x15, 0x56, 0x6A, 0xC5, 0x7E,
    0x0440, 0x0441, 0x0442, 0x0443, 0x0444, 0x03C4, 0x039E })
  local lastlog = 0
  for t = 0, FR - 1 do
    if D.r8(0x56) < 6 then D.w8(0x56, 6) end
    for x = 0, 3 do if D.r8(0x039A + x) > 1 then D.w8(0x039A + x, 1) end end
    if D.r8(0x03C4) ~= 0 and D.r8(0x0390 + 4) ~= 0 and D.r8(0x7E) == 0 then
      D.held = seek(t)
      for x = 0, 3 do D.w8(0x039A + x, 0); D.w8(0x0390 + x, 2); D.w8(0x03B7 + x, 0) end
      if t - lastlog > 30 then
        lastlog = t
        W.note(string.format("seek p=%02X,%02X item=%02X,%02X hp=%d face=%d st=%02X y214=%02X y250=%02X", D.r8(0x0207), D.r8(0x0204), D.r8(0x024B), D.r8(0x0248), D.r8(0x039E), D.r8(0x3F), D.r8(0x41), D.r8(0x214), D.r8(0x250)))
      end
    else
      D.held = fight(t)
    end
    D.wait(1)
    if t % 2000 == 0 then D.shot(string.format("t%05d", t)) end
  end
  D.save(OUT .. "end.mss")
end
