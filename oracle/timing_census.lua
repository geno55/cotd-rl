-- Timing census. Per NMI: entry/exit CPU cycle, the PC it interrupted, nesting depth, and frames with no NMI.
-- MODE (via --variants): idle | random | play. Writes OUT/census.tsv and a summary line to run.log.
local NMI_ENTRY, NMI_RTI = 0xC8A5, 0xCA97
local depth, maxdepth, nested = 0, 0, 0
local entries, exits = 0, 0
local f = io.open(OUT .. "census.tsv", "w")
D.wl(f, "frame%sentry_cyc%sdur%sret_pc%sdepth", D.TAB, D.TAB, D.TAB, D.TAB)
local starts = {}
local ret_off_main = 0
local maxdur = 0
local keys_logged = false

local function cyc()
  local s = emu.getState()
  if not keys_logged then
    keys_logged = true
    local ks = {}
    for k, _ in pairs(s) do if k:find("cpu") then ks[#ks + 1] = k end end
    table.sort(ks); D.L("state keys: " .. table.concat(ks, " "))
  end
  return s["cpu.cycleCount"] or 0, s["cpu.sp"] or 0
end

emu.addMemoryCallback(function()
  local c, sp = cyc()
  -- the CPU has pushed PCH, PCL, P: return PC is at $0100+sp+2/3
  local lo = emu.read(0x100 + ((sp + 2) & 0xFF), D.MEM_BUS)
  local hi = emu.read(0x100 + ((sp + 3) & 0xFF), D.MEM_BUS)
  local ret = hi * 256 + lo
  depth = depth + 1; entries = entries + 1
  if depth > maxdepth then maxdepth = depth end
  if depth > 1 then nested = nested + 1 end
  if ret < 0x8175 or ret > 0x8178 then ret_off_main = ret_off_main + 1 end
  starts[depth] = { c = c, ret = ret }
end, emu.callbackType.exec, NMI_ENTRY, NMI_ENTRY, D.CPU, D.MEM_BUS)

emu.addMemoryCallback(function()
  local c = cyc()
  local s = starts[depth]
  if s then
    local dur = c - s.c
    if dur > maxdur then maxdur = dur end
    D.wl(f, "%d%s%d%s%d%s%04X%s%d", D.frame, D.TAB, s.c, D.TAB, dur, D.TAB, s.ret, D.TAB, depth)
  end
  depth = depth - 1; exits = exits + 1
end, emu.callbackType.exec, NMI_RTI, NMI_RTI, D.CPU, D.MEM_BUS)

local function rnd_buttons()
  local names = { "a", "b", "up", "down", "left", "right" }
  local h = {}
  for _, n in ipairs(names) do if math.random() < 0.3 then h[n] = true end end
  return h
end

function main()
  math.randomseed(tonumber(SEED or "1"))
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  local n0 = entries
  local f0 = D.frame
  if MODE == "idle" then
    D.wait(3000)
  elseif MODE == "random" then
    for _ = 1, 3000 do D.held = rnd_buttons(); D.wait(1) end
  else
    for _ = 1, 25 do D.hold("right", 60); D.tap("b", 4, 6); D.tap("a", 4, 6); D.tap({ "a", "b" }, 4, 6) end
  end
  D.held = {}
  D.shot("end")
  local frames = D.frame - f0
  D.L(string.format("frames=%d nmis=%d exits=%d nested=%d maxdepth=%d ret_off_main=%d max_nmi_cycles=%d lives=%d hp=%d",
    frames, entries - n0, exits, nested, maxdepth, ret_off_main, maxdur, D.r8(0x46), D.r8(0x520)))
  f:close()
end
