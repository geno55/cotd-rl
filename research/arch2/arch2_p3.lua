-- Fighter bot, kept alive by poking $56=16 every frame (POKE). Watches stage/enemy/item variables.
local FR = tonumber(FRAMES or "24000")
local function hex(a, b)
  local t = {}
  for x = a, b do t[#t + 1] = string.format("%02X", D.r8(x)) end
  return table.concat(t)
end
local function bot(t)
  local ph = t % 30
  local h
  if ph < 10 then h = { right = true } elseif ph < 13 then h = { b = true }
  elseif ph < 16 then h = {} elseif ph < 19 then h = { a = true, right = true }
  elseif ph < 22 then h = { b = true } elseif ph < 25 then h = { a = true }
  else h = {} end
  if (t // 600) % 4 == 3 then h.right = nil; h.left = (ph < 10) or nil end
  D.held = h
end
function main()
  W.boot()
  W.watch({ 0x0A, 0x38, 0x6C, 0x5B, 0x6F, 0x5A, 0x60, 0x15, 0xD8,
    0x0440, 0x0441, 0x0442, 0x0443, 0x0444, 0x03B7, 0x03B8, 0x03B9, 0x03BA, 0x03C0, 0x03C1, 0x03C2, 0x03C3 })
  local f = io.open(OUT .. "ram.txt", "w")
  for t = 0, FR - 1 do
    if D.r8(0x56) < 16 then D.w8(0x56, 16) end
    bot(t)
    D.wait(1)
    if t % 10 == 0 then D.wl(f, "%05d %s %s", D.frame, hex(0, 0xFF), hex(0x380, 0x47F)) end
    if t % 1500 == 0 then D.shot(string.format("t%05d", t)) end
  end
  f:close()
end
