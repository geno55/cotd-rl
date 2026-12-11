-- Arch1 pokes to observe later content. STEP: next (boss-defeated flag in stage S -> next stage),
-- boss (checkpoint $38=5 at stage S -> boss arena), hp (log HP while idle).
-- S = stage to poke into $0A (default 1). All findings from this script rely on pokes.
local VARS = { 0x0A, 0x0B, 0x15, 0x32, 0x34, 0x5B, 0x60, 0x6F, 0x71, 0x95, 0x98, 0xD0, 0xD8, 0x38, 0x8F, 0xC5, 0x6A,
  0x6E, 0x9A, 0x31, 0x13, 0x0390, 0x039A, 0x5A, 0x0440, 0x0441, 0x0442, 0x0443, 0x0444 }
local prev = {}
local f = io.open(OUT .. "changes.tsv", "w")
local function poll()
  local parts = {}
  for _, a in ipairs(VARS) do
    local v = D.r8(a)
    if prev[a] ~= v then parts[#parts + 1] = string.format("%02X=%02X", a, v); prev[a] = v end
  end
  if HPLOG then
    local hp = D.r8(0x56)
    if prev.hp ~= hp then parts[#parts + 1] = string.format("HP=%02X", hp); prev.hp = hp end
  end
  if #parts > 0 then D.wl(f, "%d%s%s", D.frame, D.TAB, table.concat(parts, " ")) end
  if SHOTEVERY and D.frame % tonumber(SHOTEVERY) == 0 then D.shot(string.format("f%05d", D.frame)) end
end
D.on_wait = poll
function main()
  local s = tonumber(S or "1")
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  if INV then D.on_wait = function() poll(); D.w8(0x56, 0x10) end end
  local st = STEP or "next"
  if st == "next" then
    D.w8(0x0A, s); D.w8(0x5B, 1); D.w8(0x8F, 1); D.w8(0xC5, 0); D.w8(0x0C, 0)
    D.wait(tonumber(FRAMES or "2000"))
    if PRESS then
      for _ = 1, 6 do D.tap("start", 8, 300) end
    end
  elseif st == "boss" then
    D.w8(0x0A, s); D.w8(0x38, 5)
    D.wait(tonumber(FRAMES or "2000"))
  else
    D.wait(tonumber(FRAMES or "3000"))
  end
  D.shot("end")
  D.ram_dump("end", 0x800)
  f:close()
end
