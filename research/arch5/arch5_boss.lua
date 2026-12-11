-- arch5 boss (RELIES ON POKES): at gameplay start poke $0A=STAGE, $38=5 and clear enemy slots until the game
-- enters boss mode ($5B=1); then stop poking (except lives $15 kept >=2) and play a fighter bot.
-- Logs per frame: boss slot 0 fields, player HP/pos, and exec counts of the boss AI table ($A657) entries,
-- the action table ($B400) and the enemy-kind table ($BDAC).
local S = tonumber(STAGE or "1")
local FR = tonumber(FRAMES or "2500")
local BOSS = { 0xA663, 0xA7DA, 0xA8A0, 0xA8EA, 0xA956 }
local hits = {}
local function hook(addr, tag)
  emu.addMemoryCallback(function() hits[tag] = (hits[tag] or 0) + 1 end, emu.callbackType.exec, addr, addr, D.CPU, D.MEM_BUS)
end
for _, a in ipairs(BOSS) do hook(a, string.format("boss_%04X", a)) end
-- B3F3 is the $B400 dispatch, BDAC dispatch is reached through $03BB: hook the dispatchers and read X/$05
emu.addMemoryCallback(function()
  local v = D.r8(0x05); local k = "act_" .. string.format("%02X", v); hits[k] = (hits[k] or 0) + 1
end, emu.callbackType.exec, 0xB3F3, 0xB3F3, D.CPU, D.MEM_BUS)

local function bot(t)
  local ph = t % 30
  if ph < 8 then return { right = true }
  elseif ph < 11 then return { b = true }
  elseif ph < 14 then return {}
  elseif ph < 17 then return { a = true }
  elseif ph < 20 then return { left = true }
  elseif ph < 23 then return { b = true, down = true }
  elseif ph < 26 then return { up = true, a = true }
  end
  return {}
end

function main()
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  D.w8(0x0A, S); D.w8(0x38, 5)
  local t = 0
  while D.r8(0x5B) == 0 and t < 600 do
    for x = 0, 3 do D.w8(0x0390 + x, 2); D.w8(0x039A + x, 0); D.w8(0x03B7 + x, 0) end
    D.held = {}; D.wait(1); t = t + 1
  end
  D.L("boss mode at t=" .. t .. " 0A=" .. D.r8(0x0A) .. " 5B=" .. D.r8(0x5B))
  local lg = io.open(OUT .. "boss.tsv", "w")
  D.wl(lg, "t%s0A%s5B%s56%s15%sp_x%sp_y%sb_hp039A%sb_act03B7%sb_anim0395%sb_face039F%sb_x024B%sb_y0248%s03AB%s8F%sC5%s41", D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB)
  local f = io.open(OUT .. "ram.bin", "wb")
  for i = 0, FR - 1 do
    if D.r8(0x15) < 2 then D.w8(0x15, 2) end
    D.held = bot(i); D.wait(1)
    local r = D.r8
    D.wl(lg, "%d%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X%s%02X", i,
      D.TAB, r(0x0A), D.TAB, r(0x5B), D.TAB, r(0x56), D.TAB, r(0x15), D.TAB, r(0x0207), D.TAB, r(0x0204),
      D.TAB, r(0x039A), D.TAB, r(0x03B7), D.TAB, r(0x0395), D.TAB, r(0x039F), D.TAB, r(0x024B), D.TAB, r(0x0248),
      D.TAB, r(0x03AB), D.TAB, r(0x8F), D.TAB, r(0xC5), D.TAB, r(0x41))
    if i % 2 == 0 then
      local s = {}
      for a = 0, 0x7FF do s[#s + 1] = string.char(r(a)) end
      f:write(table.concat(s))
    end
    if i % 250 == 0 then D.shot(string.format("b%05d", i)) end
  end
  f:close(); lg:close()
  local ks = {}
  for k, v in pairs(hits) do ks[#ks + 1] = k .. "=" .. v end
  table.sort(ks)
  D.L(table.concat(ks, " "))
end
