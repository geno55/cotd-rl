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
function main()
  T = io.open(OUT .. "trace.tsv", "w")
  local s = "f"; for _, v in ipairs(VARS) do s = s .. D.TAB .. v[1] end; T:write(s .. D.NL)
  D.wait(300); D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 220)
  for f = 1, 12000 do
    D.held = policy(f)
    D.wait(1)
    if f % 20 == 0 then
      local s2 = tostring(f)
      for _, v in ipairs(VARS) do s2 = s2 .. D.TAB .. string.format("%02X", D.r8(v[2])) end
      T:write(s2 .. D.NL)
    end
    if f % 600 == 0 then D.shot(string.format("f%05d", f)) end
  end
  T:close()
end
