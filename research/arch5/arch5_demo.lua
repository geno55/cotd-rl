-- arch5 demo: no input at all. Log the attract-mode demo flag $D0, synthesized input $B3, timer $0C/$0D,
-- stage $0A, player HP $56 and lives $15 every frame, and count executions of the demo-input routine $CA98.
local n_ca98, n_cab0 = 0, 0
emu.addMemoryCallback(function() n_ca98 = n_ca98 + 1 end, emu.callbackType.exec, 0xCAB0, 0xCAB0, D.CPU, D.MEM_BUS)
function main()
  local lg = io.open(OUT .. "demo.tsv", "w")
  D.wl(lg, "f%sD0%sB3%s0C%s0A%s56%s15%s38%s2D%s4D", D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB)
  for i = 1, tonumber(FRAMES or "9000") do
    D.wait(1)
    local r = D.r8
    D.wl(lg, "%d%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X", D.frame, D.TAB, r(0xD0), D.TAB, r(0xB3), D.TAB, r(0x0C),
      D.TAB, r(0x0A), D.TAB, r(0x56), D.TAB, r(0x15), D.TAB, r(0x38), D.TAB, r(0x2D), D.TAB, r(0x4D))
    if i % 1000 == 0 then D.shot(string.format("d%05d", i)) end
  end
  lg:close()
  D.L("CAB0 (demo AI past the D0 gate) executions: " .. n_ca98)
end
