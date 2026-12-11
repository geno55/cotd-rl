-- arch5 poke1 (RELIES ON POKES): every frame clear enemy slots 0-3 ($0390,x=2 $039A,x=0 $03B7,x=0) so each
-- screen counts as cleared, then hold Right. Logs progression vars every 2 frames, RAM every 4 frames.
local FR = tonumber(FRAMES or "3000")
local A = { 0x0A, 0x2D, 0x38, 0x6A, 0x6C, 0x8C, 0x9E, 0x6D, 0x4C, 0x0207, 0x0204, 0xAE, 0x6F, 0x5B, 0xC4, 0x0B, 0x46, 0x70, 0x4D, 0x4E }

function main()
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  local lg = io.open(OUT .. "vars.tsv", "w")
  local hdr = "t"
  for _, a in ipairs(A) do hdr = hdr .. D.TAB .. string.format("%04X", a) end
  D.wl(lg, "%s", hdr)
  local f = io.open(OUT .. "ram.bin", "wb")
  local mode = MODE or "right"
  for t = 0, FR - 1 do
    if D.r8(0x5B) == 0 and D.r8(0x6F) == 0 then
      for x = 0, 3 do D.w8(0x0390 + x, 2); D.w8(0x039A + x, 0); D.w8(0x03B7 + x, 0) end
    end
    if mode == "right" then
      local ph = t % 64
      if ph < 48 then D.held = { right = true } elseif ph < 56 then D.held = { up = true } else D.held = { right = true, up = true } end
    end
    D.wait(1)
    if t % 2 == 0 then
      local s = tostring(t)
      for _, a in ipairs(A) do s = s .. D.TAB .. string.format("%02X", D.r8(a)) end
      D.wl(lg, "%s", s)
    end
    if t % 4 == 0 then
      local s = {}
      for a = 0, 0x7FF do s[#s + 1] = string.char(D.r8(a)) end
      f:write(table.concat(s))
    end
    if t % 150 == 0 then D.shot(string.format("t%05d", t)) end
  end
  f:close(); lg:close()
end
