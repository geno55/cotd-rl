-- Which PRG bytes are mapped at $8000-$FFFF at a few moments? Dumps the CPU bus to compare with the ROM.
local function dumpbus(name)
  local t = {}
  for a = 0x8000, 0xFFFF do t[#t + 1] = string.char(D.bus8(a)) end
  local f = io.open(OUT .. name .. ".bus", "wb"); f:write(table.concat(t)); f:close()
end
function main()
  D.wait(5); dumpbus("f5")
  D.wait(300); dumpbus("title")
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 60); D.tap("start", 8, 200)
  D.hold("right", 60); D.shot("play"); dumpbus("play")
end
