-- POKES: jump to stage-1 section 5 with all regular enemies cleared ($38=5, slots 0-3 marked spawned-twice/dead),
-- floor player health at 6, so the boss ($5B mode) starts. Fighter bot vs boss; watch boss HP, drop, stage advance.
local FR = tonumber(FRAMES or "3000")
local function fight(t)
  local ph = t % 40
  local h = {}
  local px, bx = D.r8(0x0207), D.r8(0x024B)
  if ph < 10 then
    if px + 20 < bx then h.right = true elseif px > bx + 20 then h.left = true
    elseif ph < 2 then if px < bx then h.right = true else h.left = true end end
  elseif ph < 13 then h.b = true
  elseif ph >= 20 and ph < 23 then h.a = true
  elseif ph >= 30 and ph < 33 then h.a = true; h.b = true end
  return h
end
function main()
  W.boot()
  W.watch({ 0x0A, 0x38, 0x5B, 0x5A, 0x60, 0x15, 0x56, 0xC5, 0x8F, 0x039A, 0x03D5, 0x039E, 0x03C4,
    0x8E, 0x03B7, 0x0C, 0x0440, 0x0441, 0x0442, 0x0443, 0x0444, 0x0390 })
  D.w8(0x38, 5)
  for x = 0, 3 do D.w8(0x039A + x, 0); D.w8(0x0390 + x, 2); D.w8(0x03B7 + x, 0) end
  W.note("poked $38=5 and cleared slots")
  local boss_seen = false
  for t = 0, FR - 1 do
    if D.r8(0x56) < 6 then D.w8(0x56, 6) end
    D.held = fight(t)
    if t == 400 then D.w8(0x8E, 1); W.note("poked boss bar HP $8E=1") end
    D.wait(1)
    if t % 200 == 0 then W.note(string.format("px=%02X py=%02X bx=%02X by=%02X face=%d st41=%02X 4E=%02X", D.r8(0x207), D.r8(0x204), D.r8(0x24B), D.r8(0x248), D.r8(0x3F), D.r8(0x41), D.r8(0x4E))) end
    if t % 1000 == 0 then D.shot(string.format("t%05d", t)) end
  end
  D.save(OUT .. "end.mss")
end
