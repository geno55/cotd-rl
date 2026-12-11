-- arch5 census (RELIES ON POKES to pick the stage): poke $0A=STAGE and force a death ($56=0) so the stage
-- reloads at screen 0, keep lives topped up, play a random-ish fighter bot. Halfway, poke $38=2 and force
-- another death so screen 2 spawns are also seen. Per frame and per active enemy slot, log kind/action/etc.
local S = tonumber(STAGE or "1")
local FR = tonumber(FRAMES or "6000")
local OFF = { [0] = 0x00, 0x24, 0x48, 0x6C }

local function bot()
  local h = {}
  for _, n in ipairs({ "a", "b", "up", "down", "left", "right" }) do if math.random() < 0.25 then h[n] = true end end
  return h
end

function main()
  math.randomseed(S)
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  D.w8(0x0A, S); D.w8(0x56, 0)
  local lg = io.open(OUT .. "slots.tsv", "w")
  D.wl(lg, "t%sx%skind%sact%sanim%stmr%shp%sspawns%sface%sflags%stough%sex%sey%spx%spy%sphp%splact%s38%s6C%s2D%sE4%sD0%sAE", D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB)
  local cnt = 0
  for t = 0, FR - 1 do
    if D.r8(0x15) < 2 then D.w8(0x15, 3) end
    if t == math.floor(FR / 2) then D.w8(0x38, 2); D.w8(0x56, 0) end
    if t % 6 == 0 then D.held = bot() end
    D.wait(1)
    local r = D.r8
    local n = r(0x6C); if n > 4 then n = 4 end
    for x = 0, n - 1 do
      if r(0x039A + x) ~= 0 or r(0x03B7 + x) ~= 0 then
        local y = OFF[x]
        D.wl(lg, "%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d%s%d", t,
          D.TAB, x, D.TAB, r(0x03BB + x), D.TAB, r(0x03B7 + x), D.TAB, r(0x0395 + x), D.TAB, r(0x03AB + x),
          D.TAB, r(0x039A + x), D.TAB, r(0x0390 + x), D.TAB, r(0x039F + x), D.TAB, r(0x03AF + x), D.TAB, r(0x03B3 + x),
          D.TAB, r(0x024B + y), D.TAB, r(0x0248 + y), D.TAB, r(0x0207), D.TAB, r(0x0204), D.TAB, r(0x56), D.TAB, r(0x41),
          D.TAB, r(0x38), D.TAB, r(0x6C), D.TAB, r(0x2D), D.TAB, r(0x03E4 + x), D.TAB, r(0x03D0 + x), D.TAB, r(0xAE))
      end
    end
    if t % 500 == 0 then D.shot(string.format("c%05d", t)) end
  end
  lg:close()
end
