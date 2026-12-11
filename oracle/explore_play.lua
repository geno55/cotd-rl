-- Reach gameplay: through title and menu, then walk/attack, screenshots + RAM dumps along the way.
local function snap(tag) D.shot(tag); D.ram_dump(tag, 0x800) end
function main()
  D.wait(300)
  D.tap("start", 4, 90); snap("menu")
  D.tap("start", 4, 180); snap("after_menu_start")
  D.wait(180); snap("t1")
  for i = 1, 6 do
    D.hold("right", 40); D.tap("b", 4, 8); D.tap("a", 4, 20)
    snap(string.format("walk%02d", i))
  end
  D.hold("left", 60); snap("left")
  D.hold("up", 30); snap("up")
  D.hold("down", 30); snap("down")
  D.tap({"a","b"}, 4, 30); snap("ab")
  D.wait(600); snap("idle600")
end
