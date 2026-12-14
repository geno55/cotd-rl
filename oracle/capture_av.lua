-- Video + cycle-exact NES APU capture for Mesen 2 (--testrunner).
-- Two modes:
--   MODE=prep     Single unbroken power-on pass: records ALL $4000..$4017 APU writes
--                 to OUT/apu.bin, logs exact cycle sync to OUT/sync.txt, verifies ending ($0A==6),
--                 and saves savestates OUT/s1.mss, s2.mss, ... every CHUNK frames.
--   MODE=capture  Captures raw concatenated PNG frames to OUT/frames.pngs for movie frames
--                 [FROM_FRAME, TO_FRAME) (starting from LOAD savestate if FROM_FRAME > 0).
-- Rule: no backslash escapes inside quoted Lua strings (mesen_run.py preflight check).

local BITS = { a = 1, b = 2, select = 4, start = 8, up = 16, down = 32, left = 64, right = 128 }
local function from_byte(v)
  local h = {}
  for k, bit in pairs(BITS) do if v & bit ~= 0 then h[k] = true end end
  return h
end
local function pad_byte()
  local v = 0
  for k, bit in pairs(BITS) do if D.held[k] then v = v | bit end end
  return v
end
local function rev8(v)
  local r = 0
  for b = 0, 7 do if v & (1 << b) ~= 0 then r = r | (1 << (7 - b)) end end
  return r
end
local function fc() return emu.getState()["ppu.frameCount"] end
local function cyc() return emu.getState()["cpu.cycleCount"] end

local movie = nil
local OFF = nil
local function movie_pad(c)
  local i = c + OFF + 1
  return (i >= 1 and i <= #movie) and string.byte(movie, i) or 0
end
local function movie_on_wait() D.held = from_byte(movie_pad(fc())) end

-- DMC-DMA controller glitch repair (identical to oracle/record.lua)
local repairs = 0
emu.addMemoryCallback(function()
  if not (movie and OFF) or emu.read(0x0700, D.MEM_RAM) ~= 0 then return end
  local want = rev8(pad_byte())
  local got = emu.read(0x02, D.MEM_RAM)
  if got ~= want then
    repairs = repairs + 1
    emu.write(0x02, want, D.MEM_RAM)
  end
end, emu.callbackType.exec, 0x856F, 0x856F, D.CPU, D.MEM_BUS)

local apu_f = nil
local apu_writes = 0
if (MODE or "prep") == "prep" then
  apu_f = assert(io.open(OUT .. "apu.bin", "wb"))
  emu.addMemoryCallback(function(addr, val)
    if apu_f then
      apu_f:write(string.pack("<I8BB", cyc(), addr - 0x4000, val))
      apu_writes = apu_writes + 1
    end
  end, emu.callbackType.write, 0x4000, 0x4017, D.CPU, D.MEM_BUS)
end

function main()
  local mf = assert(io.open(MOVIE, "rb")); movie = mf:read("*a"); mf:close()
  local nframes = #movie
  local mode = MODE or "prep"

  if mode == "prep" then
    local chunk = tonumber(CHUNK or "20000")
    OFF = -fc()
    D.on_wait = movie_on_wait
    local c_start = cyc()
    local next_save = chunk
    local save_idx = 1
    local frames_done = 0
    local max_stage = 0
    local won_frame = -1

    while true do
      local idx = fc() + OFF
      if idx >= nframes then break end
      local st = D.r8(0x0A)
      if st > max_stage and st <= 6 then max_stage = st end
      if st == 6 and won_frame < 0 then won_frame = idx end

      if idx == next_save then
        local c = fc()
        movie_on_wait()
        local spath = OUT .. "s" .. tostring(save_idx) .. ".mss"
        assert(D.save(spath), "savestate save failed")
        local mt = assert(io.open(spath .. ".meta", "w"))
        D.wl(mt, "%d", OFF)
        D.wl(mt, "%d", c)
        D.wl(mt, "%d", idx)
        mt:close()
        D.L(string.format("saved s%d.mss at movie idx %d (fc=%d, st=%d)", save_idx, idx, c, st))
        save_idx = save_idx + 1
        next_save = next_save + chunk
      end

      D.wait(1)
      frames_done = frames_done + 1
    end

    local c_end = cyc()
    apu_f:close(); apu_f = nil
    local sf = assert(io.open(OUT .. "sync.txt", "w"))
    D.wl(sf, "start_cycle=%d", c_start)
    D.wl(sf, "end_cycle=%d", c_end)
    D.wl(sf, "frames=%d", frames_done)
    D.wl(sf, "nframes=%d", nframes)
    D.wl(sf, "max_stage=%d", max_stage)
    D.wl(sf, "won_frame=%d", won_frame)
    D.wl(sf, "apu_writes=%d", apu_writes)
    D.wl(sf, "repairs=%d", repairs)
    sf:close()
    D.L(string.format("PREP DONE: frames=%d/%d max_stage=%d won_frame=%d apu_writes=%d repairs=%d cycles=%d..%d",
      frames_done, nframes, max_stage, won_frame, apu_writes, repairs, c_start, c_end))
  else
    local from_f = tonumber(FROM_FRAME or "0")
    local to_f = tonumber(TO_FRAME or tostring(nframes))
    if to_f > nframes then to_f = nframes end
    if LOAD and LOAD ~= "" then
      local mt = assert(io.open(LOAD .. ".meta", "r"))
      OFF = tonumber(mt:read("*l"))
      local c = tonumber(mt:read("*l"))
      mt:close()
      D.held = from_byte(movie_pad(c))
      D.on_wait = movie_on_wait
      assert(D.load(LOAD), "savestate load failed")
    else
      OFF = -fc()
      D.on_wait = movie_on_wait
    end
    local vf = assert(io.open(OUT .. "frames.pngs", "wb"))
    local captured = 0
    local t0 = os.clock()
    while true do
      local idx = fc() + OFF
      if idx >= to_f then break end
      if idx >= from_f then
        vf:write(emu.takeScreenshot())
        captured = captured + 1
      end
      D.wait(1)
    end
    vf:close()
    local dt = os.clock() - t0
    D.L(string.format("CAPTURE DONE [%d..%d): captured=%d frames in %.1fs (%.1f fps), repairs=%d",
      from_f, to_f, captured, dt, captured / math.max(0.01, dt), repairs))
  end
end
