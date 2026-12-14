-- Oracle recording for parity checks. At every NMI handler entry ($C8A5) writes one record:
--   u32 index, u32 frame, u64 cpu cycle, u8 pad (P1 buttons held: bit0 A,1 B,2 Select,3 Start,4 Up,
--   5 Down,6 Left,7 Right), u8 pad2, u64 cpu cycle at the previous NMI's RTI, 2048 bytes RAM.  (2074 bytes)
-- to OUT/rec.bin. Inputs come from BOT (random | fighter | right | idle | movie) with SEED; BOT=movie
-- reads MOVIE (a file with one pad byte per frame, binary) and plays it from power-on.
-- NMIS caps the number of records (default 6000, about 12 MB).
--
-- Movie runs are keyed on Mesen's PPU frame counter (ppu.frameCount, restored by savestates): the pad
-- for a frame is MOVIE[frameCount + OFF], OFF fixed at power-on. That makes chunked runs exact:
--   LOAD=path  start from a savestate written by an earlier run (its OFF comes from path .. ".meta")
--   SAVE=1     at the end, save OUT/end.mss and OUT/end.mss.meta (OFF) to continue from
--   START=n    (fresh runs) count n NMIs before writing records; the u32 index is START + count
-- In movie runs the record's frame field is movie index = frameCount + OFF at the NMI.
local NMIS = tonumber(NMIS or "6000")
local START = tonumber(START or "0")
local seen = 0
local f = io.open(OUT .. "rec.bin", "wb")
local count = 0
local last_rti = 0
local movie = nil
local OFF = nil
local function fc() return emu.getState()["ppu.frameCount"] end
emu.addMemoryCallback(function()
  if seen >= START then last_rti = emu.getState()["cpu.cycleCount"] end
end, emu.callbackType.exec, 0xCA97, 0xCA97, D.CPU, D.MEM_BUS)
local BITS = { a = 1, b = 2, select = 4, start = 8, up = 16, down = 32, left = 64, right = 128 }
local function pad_byte()
  local v = 0
  for k, bit in pairs(BITS) do if D.held[k] then v = v | bit end end
  return v
end
local function u32(n) return string.pack("<I4", n) end
local function from_byte(v)
  local h = {}
  for k, bit in pairs(BITS) do if v & bit ~= 0 then h[k] = true end end
  return h
end

-- movie input: before each frame (D.on_wait, main context) D.held = MOVIE[frameCount + OFF], 0-based.
-- This is the old t-counted loop (t = frameCount + OFF), verified over 60k frames, but it also holds
-- across savestate loads because frameCount is part of the state.
local function movie_pad(c)
  local i = c + OFF + 1
  return (i >= 1 and i <= #movie) and string.byte(movie, i) or 0
end
local function movie_on_wait() D.held = from_byte(movie_pad(fc())) end

-- DMC-DMA controller glitch repair (movie runs). A DPCM fetch during the pad read (1:855E, no re-read)
-- clocks the controller an extra time and drops a bit (first seen at movie frame 117811: Up read as
-- Start+Right, pausing the game). The sim models a console without it, so at 1:856F (where the game
-- copies $02 to $B3) $02 is compared with the latched pad in the game's bit order (A=$80 ... Right=$01,
-- the reverse of ours) and repaired if it differs. Every repair is logged; REPAIR=0 disables it.
local repairs = 0
local function rev8(v)
  local r = 0
  for b = 0, 7 do if v & (1 << b) ~= 0 then r = r | (1 << (7 - b)) end end
  return r
end
if (REPAIR or "1") ~= "0" then
  emu.addMemoryCallback(function()
    if not (movie and OFF) or emu.read(0x0700, D.MEM_RAM) ~= 0 then return end
    local want = rev8(pad_byte())
    local got = emu.read(0x02, D.MEM_RAM)
    if got ~= want then
      repairs = repairs + 1
      D.L(string.format("pad repair %d at movie frame %d: read %02X, latched %02X", repairs, fc() + OFF - 1, got, want))
      emu.write(0x02, want, D.MEM_RAM)
    end
  end, emu.callbackType.exec, 0x856F, 0x856F, D.CPU, D.MEM_BUS)
end

emu.addMemoryCallback(function()
  seen = seen + 1
  if seen - 1 < START or count >= NMIS then return end
  local s = emu.getState()
  local t = {}
  for a = 0, 0x7FF do t[a + 1] = string.char(emu.read(a, D.MEM_RAM)) end
  local frame = D.frame
  if movie and OFF then frame = s["ppu.frameCount"] + OFF end
  f:write(u32(START + count), u32(frame), string.pack("<I8", s["cpu.cycleCount"]), string.char(pad_byte()), string.char(0), string.pack("<I8", last_rti), table.concat(t))
  count = count + 1
end, emu.callbackType.exec, 0xC8A5, 0xC8A5, D.CPU, D.MEM_BUS)

local function rnd(p)
  local h = {}
  for _, n in ipairs({ "a", "b", "up", "down", "left", "right" }) do if math.random() < p then h[n] = true end end
  return h
end

function main()
  math.randomseed(tonumber(SEED or "1"))
  if BOT == "movie" then
    local mf = assert(io.open(MOVIE, "rb")); movie = mf:read("*a"); mf:close()
    if LOAD then
      -- meta: OFF, and the main-context frameCount c before the save; the saved frame latched
      -- MOVIE[c + OFF], so this run latches the same pad for the frame in which the load happens
      local mt = assert(io.open(LOAD .. ".meta", "r")); OFF = tonumber(mt:read("*l")); local c = tonumber(mt:read("*l")); mt:close()
      D.held = from_byte(movie_pad(c))
      D.on_wait = movie_on_wait
      assert(D.load(LOAD), "savestate load failed")
    else
      -- frame t of the old t-counted loop (t = 0 at main start) is MOVIE[t + 1]
      OFF = -fc()
      D.on_wait = movie_on_wait
    end
    D.L(string.format("movie start: frameCount %d OFF %d D.frame %d", fc(), OFF, D.frame))
  end
  local t = 0
  while count < NMIS do
    if movie then
      if fc() + OFF >= #movie then break end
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
  if SAVE and movie then
    local c = fc()
    movie_on_wait()                  -- the frame in which the save happens gets its movie pad
    assert(D.save(OUT .. "end.mss"), "savestate save failed")
    local mt = io.open(OUT .. "end.mss.meta", "w"); mt:write(tostring(OFF) .. "\n" .. tostring(c) .. "\n"); mt:close()
    D.L(string.format("saved at frameCount %d (movie index %d)", fc(), fc() + OFF))
  end
  -- code/data log of this run, merged by tools/disasm.py (out/*/prg.cdl)
  local cdl = emu.getCdlData(emu.memType.nesPrgRom)
  local parts = {}
  for i = 0, #cdl do parts[#parts + 1] = string.char(cdl[i] or 0) end
  local cf = io.open(OUT .. "prg.cdl", "wb"); cf:write(table.concat(parts)); cf:close()
  D.L("records " .. count .. " frames " .. t .. " pad repairs " .. repairs)
end
