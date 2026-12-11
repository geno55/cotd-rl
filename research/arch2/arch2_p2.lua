-- Idle until game over: health, lives, hit counter, knockdown.
function main()
  W.boot()
  W.watch({0x56, 0x15, 0x7A, 0xAF, 0x79, 0x0A, 0x71, 0x0B})
  for i = 0, 11 do
    D.wait(1000)
    D.shot(string.format("t%02d", i))
  end
end
