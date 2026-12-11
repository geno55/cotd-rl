-- Arch1 progression probe: invulnerable bot (HP poke) that walks right and attacks, with enemy HP capped
-- at 1 (poke) so waves clear fast. Optional DOORPOKE=1 sets $6E when a door is open ($8C) to enter it.
-- Logs mode/progress variables on change; screenshot on $38/$6F/$5B/$0A change.
local VARS = { 0x0A, 0x0B, 0x15, 0x5B, 0x6F, 0x71, 0x98, 0x38, 0x8F, 0xC5, 0x6A, 0x6E, 0x9A, 0xC4, 0x8C, 0x9E,
  0x8A, 0x6C, 0x70, 0x4C, 0x5A, 0x60 }
local prev = {}
local f = io.open(OUT .. "changes.tsv", "w")
local nshots = 0
local last2d = -1
local lastst = -1
local function poll()
  local parts = {}
  local key = false
  for _, a in ipairs(VARS) do
    local v = D.r8(a)
    if prev[a] ~= v then
      parts[#parts + 1] = string.format("%02X=%02X", a, v)
      if a == 0x0A or a == 0x38 or a == 0x6F or a == 0x5B or a == 0x8C then key = true end
      prev[a] = v
    end
  end
  if #parts > 0 then D.wl(f, "%d%s2D=%02X 6D=%02X px=%02X %s", D.frame, D.TAB, D.r8(0x2D), D.r8(0x6D), D.r8(0x0207), table.concat(parts, " ")) end
  if key and nshots < 80 then nshots = nshots + 1; D.shot(string.format("k%05d", D.frame)) end
  if SHOTEVERY and D.frame % tonumber(SHOTEVERY) == 0 then D.shot(string.format("f%05d", D.frame)) end
end
local function cheats()
  poll()
  D.w8(0x56, 0x10)
  if WEAK then
    for x = 0, 4 do if D.r8(0x039A + x) > 1 then D.w8(0x039A + x, 1) end end
  end
  if C4POKE and (D.r8(0x38) == 1 or D.r8(0x38) == 4) then D.w8(0xC4, 1) end
  if BOSSPOKE then
    local st = D.r8(0x0A)
    if st ~= lastst and D.r8(0x0B) == 0 and D.r8(0x5B) == 0 and st >= 1 and st <= 5 then
      lastst = st; D.w8(0x9A, 1); D.L(string.format("frame %d poke 9A=1 at stage %d", D.frame, st))
    end
  end
  if DOORPOKE and D.r8(0x8C) ~= 0 and D.r8(0x6F) == 0 then D.w8(0x6E, 1) end
end
D.on_wait = poll
local LIMIT = tonumber(FRAMES or "20000")
function main()
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  D.on_wait = cheats
  local t = 0
  while D.frame < LIMIT do
    t = t + 1
    if D.r8(0x6F) ~= 0 and D.r8(0x2D) == 0xFF then
      D.hold("right", 10); D.tap("down", 6, 4)
    else
      D.hold("right", 12)
      D.tap("b", 3, 5); D.tap("a", 3, 5); D.tap("b", 3, 5)
      D.hold("left", 3); D.tap("b", 3, 5); D.tap("a", 3, 5); D.tap("b", 3, 5)
    end
  end
  D.shot("end")
  D.L(string.format("end 0A=%02X 38=%02X 6F=%02X 5B=%02X", D.r8(0x0A), D.r8(0x38), D.r8(0x6F), D.r8(0x5B)))
  f:close()
end
