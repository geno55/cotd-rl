-- arch5 door (RELIES ON POKES): poke-clear outdoor screens (slots 0-3 only, never while indoors $6F=1),
-- walk right to the screen-1 door, sweep left pressing Up until the indoor section starts ($6F=1), then play
-- a right-biased fighter bot indoors with lives topped up. Logs vars every frame and screenshots.
local FR = tonumber(FRAMES or "5000")
local A = { 0x0A, 0x2D, 0x38, 0x6A, 0x6C, 0x8C, 0x9E, 0x6D, 0x4C, 0x0207, 0x0204, 0x6E, 0x6F, 0x5B, 0xC4, 0x0B, 0x56, 0x15, 0x0390, 0x0394 }
local lg
local T = 0
local function step(btn, n, kill)
  for _ = 1, n do
    if kill and D.r8(0x6F) == 0 and D.r8(0x5B) == 0 then
      for x = 0, 3 do D.w8(0x0390 + x, 2); D.w8(0x039A + x, 0); D.w8(0x03B7 + x, 0) end
    end
    if D.r8(0x15) < 2 then D.w8(0x15, 3) end
    D.held = btn; D.wait(1); T = T + 1
    local s = tostring(T)
    for _, a in ipairs(A) do s = s .. D.TAB .. string.format("%02X", D.r8(a)) end
    D.wl(lg, "%s", s)
    if T % 50 == 0 and D.r8(0x6F) == 1 then D.shot(string.format("in%05d", T)) end
    if T % 250 == 0 then D.shot(string.format("t%05d", T)) end
  end
end

function main()
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  lg = io.open(OUT .. "vars.tsv", "w")
  local hdr = "t"
  for _, a in ipairs(A) do hdr = hdr .. D.TAB .. string.format("%04X", a) end
  D.wl(lg, "%s", hdr)
  while D.r8(0x8C) == 0 and T < 2500 do step({ right = true }, 1, true) end
  D.L("door drawn at T=" .. T .. " x=" .. D.r8(0x0207) .. " y=" .. D.r8(0x0204))
  step({ up = true }, 40, true)
  step({ right = true }, 40, true)
  local tries = 0
  while D.r8(0x6F) == 0 and tries < 80 do
    step({ left = true }, 3, true); step({ up = true }, 4, true); tries = tries + 1
  end
  D.L("6F=" .. D.r8(0x6F) .. " at T=" .. T .. " x=" .. D.r8(0x0207) .. " y=" .. D.r8(0x0204) .. " 6D=" .. D.r8(0x6D))
  local ph = { { right = true }, { right = true }, { b = true }, {}, { a = true }, { right = true, up = true }, { right = true, down = true }, { b = true, down = true } }
  while T < FR do
    step(ph[(math.floor(T / 6) % #ph) + 1], 1, KILL == "1")
  end
  lg:close()
end
