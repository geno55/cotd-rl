-- Arch1 state watcher: logs every change of the mode/flag variables, with screenshots at key mode changes.
-- MODE: boot (no input), idle (start 1P game, no input), twop (select 2P, no input), walk (hold right + attack)
local VARS = { 0x0A, 0x0B, 0x0C, 0x0D, 0x15, 0x16, 0x32, 0x34, 0x50, 0x56, 0x57, 0x5A, 0x5B, 0x60,
  0x6F, 0x71, 0x95, 0x98, 0x9C, 0xB4, 0xBD, 0xC0, 0xC4, 0xD0, 0xD8, 0x0700, 0x0707, 0xB5, 0xB6, 0x76, 0x2B, 0x38, 0x8F, 0xC5, 0x6E, 0x9A, 0x6A }
local LOUD = { [0x0C] = true, [0x0D] = true, [0x50] = true, [0x56] = true, [0x57] = true }
local prev = {}
local f = io.open(OUT .. "changes.tsv", "w")
local nshots = 0
local function poll()
  local parts = {}
  local key = false
  for _, a in ipairs(VARS) do
    local v = D.r8(a)
    if prev[a] ~= v then
      if not (LOUD[a] and prev[a] ~= nil and (D.frame % 1) == 0 and not SHOWLOUD) then
        parts[#parts + 1] = string.format("%02X=%02X", a, v)
      end
      if a == 0x0A or a == 0x0B or a == 0x32 or a == 0x98 or a == 0xD0 or a == 0x5B or a == 0x15 or a == 0x16 then key = true end
      prev[a] = v
    end
  end
  if #parts > 0 then D.wl(f, "%d%s%s", D.frame, D.TAB, table.concat(parts, " ")) end
  if key and nshots < 60 then nshots = nshots + 1; D.shot(string.format("s%05d", D.frame)) end
end
D.on_wait = poll
local LIMIT = tonumber(FRAMES or "6000")
function main()
  local m = MODE or "boot"
  if m == "boot" then
    D.wait(LIMIT)
  else
    D.wait(300)
    D.tap("start", 4, 90); D.tap("start", 8, 60)
    if m == "twop" or m == "twopwalk" then D.tap("select", 4, 30) end
    D.tap("start", 8, 200)
    if INV then D.on_wait = function() poll(); D.w8(0x56, 0x10); D.w8(0x15, 3) end end
    if m == "walk" or m == "twopwalk" then
      while D.frame < LIMIT do D.hold("right", 30); D.tap("b", 4, 6); D.tap("a", 4, 6) end
    else
      D.wait(LIMIT - D.frame)
    end
  end
  D.shot("end")
  D.L(string.format("end 0A=%02X 15=%02X 16=%02X", D.r8(0x0A), D.r8(0x15), D.r8(0x16)))
  f:close()
end
