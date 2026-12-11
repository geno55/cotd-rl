-- Code/data log while a bot plays. BOT (variant): random | right | fighter | idle. SEED: RNG seed.
-- Writes OUT/prg.cdl (one Mesen CDL flag byte per PRG ROM byte) and screenshots every 5000 frames.
local FRAMES = tonumber(FRAMES or "60000")

local function rnd(p)
  local h = {}
  for _, n in ipairs({ "a", "b", "up", "down", "left", "right" }) do if math.random() < p then h[n] = true end end
  return h
end

local function bot_step(t)
  if BOT == "random" then
    if t % 4 == 0 then D.held = rnd(0.3) end
  elseif BOT == "right" then
    local ph = t % 40
    if ph < 24 then D.held = { right = true } elseif ph < 28 then D.held = { b = true }
    elseif ph < 32 then D.held = {} elseif ph < 36 then D.held = { a = true } else D.held = {} end
  elseif BOT == "fighter" then
    local ph = t % 30
    if ph < 10 then D.held = { right = true } elseif ph < 13 then D.held = { b = true }
    elseif ph < 16 then D.held = {} elseif ph < 19 then D.held = { a = true, right = true }
    elseif ph < 22 then D.held = { down = true, b = true } elseif ph < 25 then D.held = { up = true, a = true }
    else D.held = {} end
  else
    D.held = {}
  end
end

function main()
  math.randomseed(tonumber(SEED or "1"))
  D.wait(300)
  local t = 0
  while t < FRAMES do
    -- every 600 frames, press Start (held) a few times so title, menu, continue and game-over screens pass
    if t % 600 == 0 and BOT ~= "idle" then
      D.held = { start = true }; D.wait(8); D.held = {}; D.wait(30); t = t + 38
    end
    bot_step(t); D.wait(1); t = t + 1
    if t % 5000 == 0 then D.shot(string.format("t%06d", t)) end
  end
  local cdl = emu.getCdlData(emu.memType.nesPrgRom)
  local parts = {}
  for i = 0, #cdl do parts[#parts + 1] = string.char(cdl[i] or 0) end
  local f = io.open(OUT .. "prg.cdl", "wb"); f:write(table.concat(parts)); f:close()
  D.L("cdl bytes " .. #parts)
end
