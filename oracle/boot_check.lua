-- Boot check: does Mesen run this mapper-147 ROM? Screenshots at intervals, presses Start a few times.
function main()
  D.L("NMI vector " .. string.format("%04X", D.bus16(0xFFFA)) .. " RESET " .. string.format("%04X", D.bus16(0xFFFC)))
  D.wait(60); D.shot("f0060")
  D.wait(240); D.shot("f0300")
  D.tap("start", 4, 60); D.shot("after_start1")
  D.tap("start", 4, 120); D.shot("after_start2")
  D.wait(120); D.shot("play_a")
  D.hold("right", 120); D.shot("play_right")
  D.tap("a", 4, 10); D.tap("b", 4, 10); D.shot("play_ab")
  D.ram_dump("ram_end", 0x800)
  D.L(string.format("lives $46=%d hp $520=%d", D.r8(0x46), D.r8(0x520)))
end
