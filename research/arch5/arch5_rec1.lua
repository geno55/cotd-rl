-- arch5 rec1: reach gameplay, save a state, then play a fighter bot and dump full RAM every 4 frames.
-- Output: OUT/ram.bin (2048 bytes per record), OUT/start.mss savestate.
local FR = tonumber(FRAMES or "6000")

local function bot(t)
  local ph = t % 30
  if ph < 10 then return { right = true }
  elseif ph < 13 then return { b = true }
  elseif ph < 16 then return {}
  elseif ph < 19 then return { a = true, right = true }
  elseif ph < 22 then return { down = true, b = true }
  elseif ph < 25 then return { up = true, a = true }
  end
  return {}
end

function main()
  math.randomseed(1)
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  D.shot("start")
  D.save(OUT .. "start.mss")
  local f = io.open(OUT .. "ram.bin", "wb")
  for t = 0, FR - 1 do
    D.held = bot(t)
    D.wait(1)
    if t % 4 == 0 then
      local s = {}
      for a = 0, 0x7FF do s[#s + 1] = string.char(D.r8(a)) end
      f:write(table.concat(s))
    end
    if t % 1000 == 0 then D.shot(string.format("t%05d", t)) end
  end
  f:close()
end
