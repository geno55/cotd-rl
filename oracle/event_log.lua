-- Log selected PC executions (with cycle, SP, scanline) between frames F0 and F1, idle input.
-- ADDRS: comma-separated hex addresses (default NMI entry, sprite-0 wait entry/exits, RTI).
local F0, F1 = tonumber(F0 or "955"), tonumber(F1 or "990")
local list = ADDRS or "C8A5,C896,C89D,C8A4,CA28,CA43,CA97"
local f = io.open(OUT .. "events.tsv", "w")
D.wl(f, "frame%scycle%spc%ssp%sscanline%scycle_in_frame", D.TAB, D.TAB, D.TAB, D.TAB, D.TAB)
for hex in string.gmatch(list, "[^,]+") do
  local a = tonumber(hex, 16)
  emu.addMemoryCallback(function()
    if D.frame < F0 or D.frame > F1 then return end
    local s = emu.getState()
    local ps = emu.getState()
    D.wl(f, "%d%s%d%s%04X%s%02X%s%s%s%s", D.frame, D.TAB, s["cpu.cycleCount"], D.TAB, a, D.TAB, s["cpu.sp"], D.TAB,
      tostring(ps["ppu.scanline"]), D.TAB, tostring(ps["ppu.cycle"]))
  end, emu.callbackType.exec, a, a, D.CPU, D.MEM_BUS)
end
function main()
  D.wait(F1 + 2)
  f:close()
end
