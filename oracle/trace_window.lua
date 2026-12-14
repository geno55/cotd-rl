-- Routine-entry trace of a short window, to compare with the sim's call trace (parity --trace).
-- Loads LOAD (a chain_record.ps1 end.mss; OFF and c from LOAD .. ".meta"), plays MOVIE with the
-- record.lua on_wait scheme up to movie index FROM, then for N frames writes OUT/trace.txt lines
-- "<cpu cycle> <addr>" for every executed address that starts a routine of the generated port
-- (GEN, default .game_data/gen/game.rs, `pub fn f_<bank>_<addr>`), plus "NMI"/"RTI" markers.
local FROM = tonumber(FROM)
local N = tonumber(N or "4")
local movie, OFF
local BITS = { a = 1, b = 2, select = 4, start = 8, up = 16, down = 32, left = 64, right = 128 }
local function from_byte(v)
  local h = {}
  for k, bit in pairs(BITS) do if v & bit ~= 0 then h[k] = true end end
  return h
end
local function fc() return emu.getState()["ppu.frameCount"] end
local function movie_pad(c)
  local i = c + OFF + 1
  return (i >= 1 and i <= #movie) and string.byte(movie, i) or 0
end

local entries = {}
local gf = assert(io.open(GEN or (ROOT .. "/.game_data/gen/game.rs"), "r"))
for line in gf:lines() do
  local b, a = line:match("^pub fn f_(%d)_(%x+)%(")
  if a then entries[tonumber(a, 16)] = true end
end
gf:close()

function main()
  local mf = assert(io.open(MOVIE, "rb")); movie = mf:read("*a"); mf:close()
  local mt = assert(io.open(LOAD .. ".meta", "r")); OFF = tonumber(mt:read("*l")); local c = tonumber(mt:read("*l")); mt:close()
  D.held = from_byte(movie_pad(c))
  D.on_wait = function() D.held = from_byte(movie_pad(fc())) end
  assert(D.load(LOAD), "savestate load failed")
  while fc() + OFF < FROM do D.wait(1) end
  local out = assert(io.open(OUT .. "trace.txt", "w"))
  local function cyc() return emu.getState()["cpu.cycleCount"] end
  local id = emu.addMemoryCallback(function(addr)
    if entries[addr] then out:write(string.format("%d %04X\n", cyc(), addr)) end
  end, emu.callbackType.exec, 0x8000, 0xFFFF, D.CPU, D.MEM_BUS)
  local i1 = emu.addMemoryCallback(function() out:write(string.format("%d NMI frame %d\n", cyc(), fc() + OFF - 1)) end,
    emu.callbackType.exec, 0xC8A5, 0xC8A5, D.CPU, D.MEM_BUS)
  local i2 = emu.addMemoryCallback(function() out:write(string.format("%d RTI\n", cyc())) end,
    emu.callbackType.exec, 0xCA97, 0xCA97, D.CPU, D.MEM_BUS)
  D.wait(N)
  out:close()
  D.L("traced " .. N .. " frames from movie index " .. FROM)
end
