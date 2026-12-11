-- Log writes to $2001, $4014 and the mapper, and the PPU's OAM sprite 0, between frames F0 and F1 (idle input).
local F0, F1 = tonumber(F0 or "960"), tonumber(F1 or "980")
local f = io.open(OUT .. "ppu.tsv", "w")
D.wl(f, "frame%scycle%saddr%svalue%sscanline%sdot%soam0", D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB)
local function oam0()
  local t = {}
  for i = 0, 3 do t[#t + 1] = string.format("%02X", emu.read(i, emu.memType.nesSpriteRam)) end
  return table.concat(t, " ")
end
local function log(addr, value)
  if D.frame < F0 or D.frame > F1 then return end
  local s = emu.getState()
  D.wl(f, "%d%s%d%s%04X%s%02X%s%s%s%s%s%s", D.frame, D.TAB, s["cpu.cycleCount"], D.TAB, addr, D.TAB, value, D.TAB,
    tostring(s["ppu.scanline"]), D.TAB, tostring(s["ppu.cycle"]), D.TAB, oam0())
end
emu.addMemoryCallback(function(a, v) log(a, v) end, emu.callbackType.write, 0x2001, 0x2001, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function(a, v) log(a, v) end, emu.callbackType.write, 0x4014, 0x4014, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function(a, v) log(a, v) end, emu.callbackType.write, 0x4100, 0x5FFF, D.CPU, D.MEM_BUS)
function main()
  D.wait(F1 + 2)
  f:close()
end
