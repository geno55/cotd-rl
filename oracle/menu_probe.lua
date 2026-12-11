-- Which button leaves the ONE/TWO PLAYER menu? BTN is set per variant.
function main()
  D.wait(300)
  D.tap("start", 4, 90)
  D.shot("menu")
  D.ram_dump("menu", 0x800)
  for i = 1, 3 do D.tap(BTN, 8, 60) end
  D.wait(200)
  D.shot("after")
  D.ram_dump("after", 0x800)
  D.hold("right", 90)
  D.shot("after_right")
end
