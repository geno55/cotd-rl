-- Shared helper: W_watch({addr,...}) logs value changes (frame, addr, old->new, PC) to OUT/watch.txt
W = {}
W.f = io.open(OUT .. "watch.txt", "w")
W.last = {}
W.count = 0
function W.watch(list)
  for _, a in ipairs(list) do
    W.last[a] = emu.read(a, D.MEM_BUS)
    emu.addMemoryCallback(function(addr, value)
      local old = W.last[a]
      if value ~= old and W.count < 20000 then
        local s = emu.getState()
        W.count = W.count + 1
        D.wl(W.f, "%d %04X %02X>%02X pc=%04X", D.frame, a, old or 0, value, s["cpu.pc"] or 0)
      end
      W.last[a] = value
    end, emu.callbackType.write, a, a, D.CPU, D.MEM_BUS)
  end
end
function W.note(s) D.wl(W.f, "%d # %s", D.frame, s) end
function W.boot()
  D.wait(300)
  D.tap("start", 4, 90)
  D.tap("start", 8, 60); D.tap("start", 8, 0)
  D.wait(200)
end
