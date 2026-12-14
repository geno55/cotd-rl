-- Play MOVIE (one pad byte per frame) from power-on, then hold THEN (pad byte, default Right) for
-- HOLD frames, logging player x/y and mode bytes every 30 frames and taking screenshots.
local BITS = { a = 1, b = 2, select = 4, start = 8, up = 16, down = 32, left = 64, right = 128 }
local function from_byte(v)
  local h = {}
  for k, bit in pairs(BITS) do if v & bit ~= 0 then h[k] = true end end
  return h
end
function main()
  local mf = assert(io.open(MOVIE, "rb")); local movie = mf:read("*a"); mf:close()
  for i = 1, #movie do
    D.held = from_byte(string.byte(movie, i))
    D.wait(1)
  end
  D.shot("end_of_movie")
  local hold = from_byte(tonumber(THEN or "128"))
  for t = 1, tonumber(HOLD or "300") do
    D.held = hold
    D.wait(1)
    if t % 30 == 0 then
      local r = function(a) return emu.read(a, D.MEM_RAM) end
      D.L(string.format("t %d x %02X y %02X stage %d scr %d lock %d hp %d 6D %02X B3 %02X 41 %02X", t, r(0x207), r(0x204), r(0x0A), r(0x38), r(0x6A), r(0x56), r(0x6D), r(0xB3), r(0x41)))
    end
    if t % 150 == 0 then D.shot(string.format("hold%04d", t)) end
  end
end
