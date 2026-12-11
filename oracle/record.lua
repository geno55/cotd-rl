-- Oracle recording for parity checks. At every NMI handler entry ($C8A5) writes one record:
--   u32 index, u32 frame, u64 cpu cycle, u8 pad (P1 buttons held: bit0 A,1 B,2 Select,3 Start,4 Up,
--   5 Down,6 Left,7 Right), u8 pad2, u64 cpu cycle at the previous NMI's RTI, 2048 bytes RAM.  (2074 bytes)
-- to OUT/rec.bin. Inputs come from BOT (random | fighter | right | idle | movie) with SEED; BOT=movie
-- reads MOVIE (a file with one pad byte per frame, binary) and plays it from power-on.
-- NMIS caps the number of records (default 6000, about 12 MB).
local NMIS = tonumber(NMIS or "6000")
local f = io.open(OUT .. "rec.bin", "wb")
local count = 0
local last_rti = 0
emu.addMemoryCallback(function() last_rti = emu.getState()["cpu.cycleCount"] end, emu.callbackType.exec, 0xCA97, 0xCA97, D.CPU, D.MEM_BUS)
local BITS = { a = 1, b = 2, select = 4, start = 8, up = 16, down = 32, left = 64, right = 128 }
local function pad_byte()
  local v = 0
  for k, bit in pairs(BITS) do if D.held[k] then v = v | bit end end
  return v
end
local function u32(n) return string.pack("<I4", n) end

emu.addMemoryCallback(function()
  if count >= NMIS then return end
  local s = emu.getState()
  local t = {}
  for a = 0, 0x7FF do t[a + 1] = string.char(emu.read(a, D.MEM_RAM)) end
  f:write(u32(count), u32(D.frame), string.pack("<I8", s["cpu.cycleCount"]), string.char(pad_byte()), string.char(0), string.pack("<I8", last_rti), table.concat(t))
  count = count + 1
end, emu.callbackType.exec, 0xC8A5, 0xC8A5, D.CPU, D.MEM_BUS)

local function rnd(p)
  local h = {}
  for _, n in ipairs({ "a", "b", "up", "down", "left", "right" }) do if math.random() < p then h[n] = true end end
  return h
end

local function from_byte(v)
  local h = {}
  for k, bit in pairs(BITS) do if v & bit ~= 0 then h[k] = true end end
  return h
end

function main()
  math.randomseed(tonumber(SEED or "1"))
  local movie = nil
  if BOT == "movie" then
    local mf = assert(io.open(MOVIE, "rb")); movie = mf:read("*a"); mf:close()
  end
  local t = 0
  while count < NMIS do
    if movie then
      local i = t + 1
      if i > #movie then break end
      D.held = from_byte(string.byte(movie, i))
    elseif t < 300 then
      D.held = {}
    elseif (t - 300) % 600 < 10 and BOT ~= "idle" then
      D.held = { start = true }          -- passes title, menu, continue screens
    elseif BOT == "random" then
      if t % 4 == 0 then D.held = rnd(0.3) end
    elseif BOT == "fighter" then
      local ph = t % 30
      if ph < 10 then D.held = { right = true } elseif ph < 13 then D.held = { b = true }
      elseif ph < 16 then D.held = {} elseif ph < 19 then D.held = { a = true, right = true }
      elseif ph < 22 then D.held = { down = true, b = true } elseif ph < 25 then D.held = { up = true, a = true }
      else D.held = {} end
    elseif BOT == "right" then
      D.held = (t % 40 < 24) and { right = true } or ((t % 40 < 28) and { b = true } or {})
    else
      D.held = {}
    end
    D.wait(1); t = t + 1
  end
  f:close()
  D.L("records " .. count .. " frames " .. t)
end
