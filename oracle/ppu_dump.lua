-- At NMI entry of each frame in FRAMES (comma list), dump PPU memory $0000-$3FFF, OAM, the CPU-side
-- mapper shadow $9F, and every ppu.* state key. Files: ppu_<frame>.bin, oam_<frame>.bin, state_<frame>.txt
local want = {}
for s in string.gmatch(FRAMES or "965", "[^,]+") do want[tonumber(s)] = true end
local last = -1
emu.addMemoryCallback(function()
  local fr = D.frame
  if not want[fr] or fr == last then return end
  last = fr
  local b = {}
  for i = 0, 0x3FFF do b[#b + 1] = string.char(emu.read(i, emu.memType.nesPpuMemory)) end
  local f = io.open(OUT .. "ppu_" .. fr .. ".bin", "wb"); f:write(table.concat(b)); f:close()
  b = {}
  for i = 0, 255 do b[#b + 1] = string.char(emu.read(i, emu.memType.nesSpriteRam)) end
  f = io.open(OUT .. "oam_" .. fr .. ".bin", "wb"); f:write(table.concat(b)); f:close()
  local s = emu.getState()
  local keys = {}
  for k, v in pairs(s) do
    if string.sub(k, 1, 4) == "ppu." or string.find(k, "apper") or string.find(k, "prg") or string.find(k, "chr") then
      keys[#keys + 1] = k .. "=" .. tostring(v)
    end
  end
  table.sort(keys)
  f = io.open(OUT .. "state_" .. fr .. ".txt", "w")
  f:write("ram9F=" .. string.format("%02X", emu.read(0x9F, emu.memType.nesInternalRam)) .. "\n")
  f:write(table.concat(keys, "\n")); f:close()
end, emu.callbackType.exec, 0xC8A5, 0xC8A5, D.CPU, D.MEM_BUS)
function main()
  local mx = 0
  for k in pairs(want) do if k > mx then mx = k end end
  D.wait(mx + 2)
end
