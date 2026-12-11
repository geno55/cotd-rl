-- Arch3 run 4: depth-aligning bot (crouch kick / jump kick / punch variants) to verify the core loop and scroll lock.
local OFFS = {0x00, 0x24, 0x48, 0x6C}
local T
local MODE = MODE or "kick"
local function enemies()
  local list = {}
  for i = 0, 3 do
    if D.r8(0x39A + i) ~= 0 then
      local o = OFFS[i + 1]
      local ey, ex = D.r8(0x248 + o), D.r8(0x24B + o)
      if ey < 0xF0 then list[#list + 1] = {i = i, x = ex, y = ey} end
    end
  end
  return list
end
local turn = 0
local function policy(f)
  if D.r8(0x4D) ~= 0 then
    if MODE == "jump" and D.r8(0x4E) == 4 then return {right = D.r8(0x3F) == 0, left = D.r8(0x3F) == 1} end
    return {}
  end
  local px, py = D.r8(0x207), D.r8(0x204)
  local best, bd = nil, 999
  for _, e in ipairs(enemies()) do
    local d = math.abs(e.x - px) + math.abs(e.y - py)
    if d < bd then best, bd = e, d end
  end
  if not best then return {right = true} end
  local dy = best.y - py
  local dx = best.x - px
  local want = {}
  if dy > 2 then want.down = true elseif dy < -2 then want.up = true end
  local adx = math.abs(dx)
  local face = D.r8(0x3F) -- 0 right, 1 left
  local needface = (dx >= 0) and 0 or 1
  if adx < 12 then
    if dx >= 0 then want.left = true else want.right = true end
  elseif adx > 20 then
    if dx >= 0 then want.right = true else want.left = true end
  elseif face ~= needface then
    if needface == 0 then want.right = true else want.left = true end
  elseif not want.up and not want.down then
    if f % 2 == 0 then return {} end
    if MODE == "kick" then return {down = true, b = true}
    elseif MODE == "punch" then return {a = true}
    elseif MODE == "cpunch" then return {down = true, a = true}
    else return {a = true, b = true} end
  end
  return want
end
local VARS = { {"x",0x207},{"y",0x204},{"2D",0x2D},{"6A",0x6A},{"56",0x56},{"15",0x15},{"0A",0x0A},{"5B",0x5B},
  {"4D",0x4D},{"4E",0x4E},{"38",0x38},{"39A",0x39A},{"39B",0x39B},{"39C",0x39C},{"39D",0x39D},
  {"3D5",0x3D5},{"3D6",0x3D6},{"3D7",0x3D7},{"3D8",0x3D8},{"395",0x395},{"396",0x396},{"3B7",0x3B7},{"3B8",0x3B8},
  {"13",0x13},{"14",0x14},{"11",0x11},{"0E",0x0E},{"6F",0x6F},{"32",0x32},{"0B",0x0B} }
local function goto_x(tx)
  for _ = 1, 400 do
    local px = D.r8(0x207)
    if px < tx then D.held = {right=true} elseif px > tx then D.held = {left=true} else break end
    D.wait(1)
  end
  D.held = {}
end
function main()
  MODE = "jump"
  T = io.open(OUT .. "door.tsv", "w")
  D.wait(300); D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 220)
  local f = 0
  while f < 9000 and D.r8(0x8C) == 0 do f = f + 1; D.held = policy(f); D.wait(1) end
  D.held = {}
  D.wl(T, "door open at f=%d 38=%02X 8C=%02X x=%02X y=%02X", f, D.r8(0x38), D.r8(0x8C), D.r8(0x207), D.r8(0x204))
  D.wait(30); D.shot("door_open")
  local ST = OUT .. "door.mss"; D.save(ST)
  goto_x(0xB0); D.held = {up=true}; D.wait(90); D.held = {}; D.wait(60)
  local IN = OUT .. "indoor.mss"; D.save(IN); D.shot("indoor0")
  local V = {0x207,0x204,0x4D,0x4E,0x41,0x9D,0x2D,0x6A,0x6F,0x56,0xA1,0x50,0x38,0x0B}
  local function ex(name, steps)
    D.load(IN)
    local f = 0
    for _, st in ipairs(steps) do
      D.held = st[1]
      for _ = 1, st[2] do
        D.wait(1); f = f + 1
        local s2 = name .. D.TAB .. f
        for _, a in ipairs(V) do s2 = s2 .. D.TAB .. string.format("%02X", D.r8(a)) end
        T:write(s2 .. D.NL)
        if f % 30 == 0 then D.shot(string.format("%s_%03d", name, f)) end
      end
    end
    D.held = {}
  end
  T:write("exp	f	x	y	4D	4E	41	9D	2D	6A	6F	56	A1	50	38	0B" .. D.NL)
  ex("idle", { {{},120} })
  ex("right", { {{right=true},240} })
  ex("left", { {{left=true},120} })
  ex("jumpR", { {{a=true,b=true,right=true},60}, {{right=true},60} })
  ex("up", { {{up=true},90} })
  ex("down", { {{down=true},90} })
  T:close()
end
