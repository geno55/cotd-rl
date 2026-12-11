-- Reach gameplay, savestate, then idle (take hits) and log RAM every 10 frames.
local function hex(a, b)
  local t = {}
  for x = a, b do t[#t + 1] = string.format("%02X", D.r8(x)) end
  return table.concat(t)
end
function main()
  D.wait(300)
  D.tap("start", 4, 90)
  D.tap("start", 8, 60); D.tap("start", 8, 0)
  D.wait(200)
  D.shot("start"); D.ram_dump("start", 0x800)
  D.save(OUT .. "play.mss")
  local f = io.open(OUT .. "ram.txt", "w")
  for i = 0, 179 do
    D.wl(f, "%05d %s %s", D.frame, hex(0, 0xFF), hex(0x300, 0x4FF))
    if i % 30 == 0 then D.shot(string.format("f%03d", i)) end
    D.wait(10)
  end
  f:close()
end
