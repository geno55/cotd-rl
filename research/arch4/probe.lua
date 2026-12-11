-- Archaeologist 4 probe: hardware reads, $07xx reads, sound-RAM crossings, double NMI, soft resets,
-- per-frame RAM hashes. MODE (via --variants): idle | play | late | garbage | sig | reset
--   idle    : no input at all for NFRAMES frames (attract mode / demo / soft-reset cycle)
--   play    : fixed scripted input (Start on frame 300), RAM hash per frame
--   late    : same script but the title Start press is one frame later
--   garbage : like play, but $0700-$07FF filled with junk before the init at $8110 runs
--   sig     : like play, but a valid signature plus $0700=$01 $0707=$05 planted before init
--   reset   : play into the game, plant sentinels in $0700-$07FF, then emu.reset() (console reset)
local MODE_ = MODE or "play"
local NF = tonumber(NFRAMES or "6000")

local ev = io.open(OUT .. "events.tsv", "w")
local function E(fmt, ...) D.wl(ev, "%d" .. D.TAB .. fmt, D.frame, ...) end

local function st() return emu.getState() end
local function pcnow() return st()["cpu.pc"] or -1 end

-- 1. hardware reads ------------------------------------------------------------------------
local hwcount = {}       -- addr -> count
local hwpc = {}          -- "addr pc" -> count (non-$2002 only)
local r2002vals = {}     -- value -> count
local HW_LO = ((LIGHT_ == "1") or (MODE_ == "idle")) and 0x2003 or 0x2000
emu.addMemoryCallback(function(addr, value)
  hwcount[addr] = (hwcount[addr] or 0) + 1
  if addr == 0x2002 then
    r2002vals[value] = (r2002vals[value] or 0) + 1
  else
    local k = string.format("%04X pc=%04X bank9F=%02X", addr, pcnow(), D.r8(0x9F))
    hwpc[k] = (hwpc[k] or 0) + 1
  end
end, emu.callbackType.read, HW_LO, 0x3FFF, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function(addr, value)
  hwcount[addr] = (hwcount[addr] or 0) + 1
  local k = string.format("%04X pc=%04X bank9F=%02X", addr, pcnow(), D.r8(0x9F))
  hwpc[k] = (hwpc[k] or 0) + 1
end, emu.callbackType.read, 0x4000, 0x7FFF, D.CPU, D.MEM_BUS)

-- 2. $0700-$07FF reads ---------------------------------------------------------------------
local r7 = {}
emu.addMemoryCallback(function(addr, value)
  local k = string.format("%04X pc=%04X", addr, pcnow())
  r7[k] = (r7[k] or 0) + 1
end, emu.callbackType.read, 0x0700, 0x07FF, D.CPU, D.MEM_BUS)

-- 3. who touches sound RAM ($0600-$06FF, $F5-$FF): context by bank-0 routine entry -------------
local ctx = "B1"
local function bank0() return (D.r8(0x9F) & 4) == 0 end
local SND = { [0xD620] = "S_init", [0xD67E] = "S_tick", [0xF82C] = "S_sfx" }
local B0 = { [0xF045] = "B0_load", [0xF116] = "B0_F116", [0xF13E] = "B0_F13E", [0xF152] = "B0_F152",
  [0xF166] = "B0_F166", [0xF2A6] = "B0_F2A6", [0xF2C5] = "B0_F2C5" }
for a, name in pairs(SND) do
  emu.addMemoryCallback(function() if bank0() then ctx = name end end, emu.callbackType.exec, a, a, D.CPU, D.MEM_BUS)
end
for a, name in pairs(B0) do
  emu.addMemoryCallback(function() if bank0() then ctx = name end end, emu.callbackType.exec, a, a, D.CPU, D.MEM_BUS)
end
emu.addMemoryCallback(function() ctx = "B1" end, emu.callbackType.exec, 0x807B, 0x807B, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function() ctx = "B1" end, emu.callbackType.exec, 0x80A7, 0x80A7, D.CPU, D.MEM_BUS)

local LIGHT = (LIGHT_ == "1") or (MODE_ == "idle")
local sndw = {}   -- addresses written while in a sound routine: "ctx addr" -> count
local sndr_out = {} -- reads of sound RAM from outside sound routines
local function snd_ram(a) return (a >= 0x0600 and a <= 0x06FF) or (a >= 0xF5 and a <= 0xFF) end
if not LIGHT then emu.addMemoryCallback(function(addr, value)
  if ctx:sub(1, 2) == "S_" then
    local k = string.format("%s %04X", ctx, addr)
    sndw[k] = (sndw[k] or 0) + 1
  end
end, emu.callbackType.write, 0x0000, 0x07FF, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function(addr, value)
  if snd_ram(addr) and ctx:sub(1, 2) ~= "S_" then
    local k = string.format("%s %04X pc=%04X", ctx, addr, pcnow())
    sndr_out[k] = (sndr_out[k] or 0) + 1
  end
end, emu.callbackType.read, 0x0000, 0x07FF, D.CPU, D.MEM_BUS)
end
-- reads by sound routines of non-sound RAM
local sndr_in = {}
if not LIGHT then emu.addMemoryCallback(function(addr, value)
  if ctx:sub(1, 2) == "S_" and not snd_ram(addr) then
    local k = string.format("%s %04X", ctx, addr)
    sndr_in[k] = (sndr_in[k] or 0) + 1
  end
end, emu.callbackType.read, 0x0000, 0x07FF, D.CPU, D.MEM_BUS) end

-- 4. NMI bookkeeping, double NMI, soft reset -------------------------------------------------
local nmi_n, nmi_this_frame = 0, 0
local dmc_frame = -1000
local gp_frame = -1
local first_c6 = false
local ca8f_frame = -1
local in_reset, logged_ce = false, false
local nmi_cyc, last_ca8f_cyc = 0, -1
local ppu_keys_logged = false
emu.addMemoryCallback(function()
  local s = st()
  local c = s["cpu.cycleCount"] or 0
  nmi_n = nmi_n + 1; nmi_this_frame = nmi_this_frame + 1
  if in_reset then logged_ce = false; E("RESET_WAIT_NMI_PASS" .. D.TAB .. "sl=%s dot=%s", tostring(s["ppu.scanline"]), tostring(s["ppu.cycle"])) end
  if last_ca8f_cyc >= 0 and c - last_ca8f_cyc < 200 then
    E("DOUBLE_NMI" .. D.TAB .. "gap=%d A=%02X B=%02X 32=%02X 96=%02X 0D=%02X", c - last_ca8f_cyc,
      D.r8(0x0A), D.r8(0x0B), D.r8(0x32), D.r8(0x96), D.r8(0x0D))
  end
  if ca8f_frame >= 0 then E("NEXT_NMI_AFTER_LOAD" .. D.TAB .. "frames_after_CA8F=%d", D.frame - ca8f_frame); ca8f_frame = -1 end
  last_ca8f_cyc = -1
  nmi_cyc = c
  if not ppu_keys_logged then
    ppu_keys_logged = true
    local ks = {}
    for k, _ in pairs(s) do if k:find("ppu") and not k:find("palette") and not k:find("Ram") then ks[#ks + 1] = k end end
    table.sort(ks); D.L("ppu keys: " .. table.concat(ks, " "))
  end
end, emu.callbackType.exec, 0xC8A5, 0xC8A5, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  local s = st()
  local c = s["cpu.cycleCount"] or 0
  last_ca8f_cyc = c; ca8f_frame = D.frame
  E("CA8F" .. D.TAB .. "since_nmi=%d sl=%s dot=%s A=%02X B=%02X 32=%02X 98=%02X 00=%02X", c - nmi_cyc,
    tostring(s["ppu.scanline"]), tostring(s["ppu.cycle"]), D.r8(0x0A), D.r8(0x0B), D.r8(0x32), D.r8(0x98), D.r8(0x00))
end, emu.callbackType.exec, 0xCA8F, 0xCA8F, D.CPU, D.MEM_BUS)
-- start of a screen load (bank-0 F045 entry)
emu.addMemoryCallback(function()
  if bank0() then
    local s = st()
    E("LOAD" .. D.TAB .. "since_nmi=%d A=%02X 32=%02X 98=%02X 5B=%02X 6F=%02X 0707=%02X 0E=%02X 14=%02X 11=%02X 13=%02X 21=%02X 2A=%02X D0=%02X dmc_age=%d",
      (s["cpu.cycleCount"] or 0) - nmi_cyc,
      D.r8(0x0A), D.r8(0x32), D.r8(0x98), D.r8(0x5B), D.r8(0x6F), D.r8(0x707), D.r8(0x0E), D.r8(0x14), D.r8(0x11),
      D.r8(0x13), D.r8(0x21), D.r8(0x2A), D.r8(0xD0), D.frame - dmc_frame)
  end
end, emu.callbackType.exec, 0xF045, 0xF045, D.CPU, D.MEM_BUS)
local reset_nmi0 = -1
emu.addMemoryCallback(function()
  reset_nmi0 = nmi_n; first_c6 = false; in_reset = true; logged_ce = false
  E("SOFTRESET_80BF" .. D.TAB .. "71=%02X D0=%02X 0C=%02X A=%02X 0700=%02X 0707=%02X 96=%02X C6=%02X",
    D.r8(0x71), D.r8(0xD0), D.r8(0x0C), D.r8(0x0A), D.r8(0x700), D.r8(0x707), D.r8(0x96), D.r8(0xC6))
end, emu.callbackType.exec, 0x80BF, 0x80BF, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  local s = st()
  E("RESET_WAIT_EXIT_80D3" .. D.TAB .. "sl=%s dot=%s nmis_since_80BF=%d", tostring(s["ppu.scanline"]), tostring(s["ppu.cycle"]), nmi_n - reset_nmi0)
end, emu.callbackType.exec, 0x80D3, 0x80D3, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  if not in_reset or logged_ce then return end
  logged_ce = true
  local s = st()
  E("RESET_WAIT_LOOP_80CE" .. D.TAB .. "sl=%s dot=%s", tostring(s["ppu.scanline"]), tostring(s["ppu.cycle"]))
end, emu.callbackType.exec, 0x80CE, 0x80CE, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  in_reset = false
  E("INIT_8110" .. D.TAB .. "nmis_since_80BF=%d 0700=%02X 0701-5=%02X%02X%02X%02X%02X 0707=%02X", nmi_n - reset_nmi0,
    D.r8(0x700), D.r8(0x701), D.r8(0x702), D.r8(0x703), D.r8(0x704), D.r8(0x705), D.r8(0x707))
end, emu.callbackType.exec, 0x8110, 0x8110, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  E("SIG_OK_814C" .. D.TAB .. "0700=%02X 0707=%02X", D.r8(0x700), D.r8(0x707))
end, emu.callbackType.exec, 0x814C, 0x814C, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  E("SIG_BAD_813B" .. D.TAB .. "")
end, emu.callbackType.exec, 0x813B, 0x813B, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  E("DEMO_START_85F1" .. D.TAB .. "0707(before inc)=%02X", D.r8(0x707))
end, emu.callbackType.exec, 0x85F1, 0x85F1, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  if not first_c6 then first_c6 = true; gp_frame = D.frame; E("FIRST_GAMEPLAY_C9AB" .. D.TAB .. "96=%02X", D.r8(0x96)) end
end, emu.callbackType.exec, 0xC9AB, 0xC9AB, D.CPU, D.MEM_BUS)
for _, a in ipairs({ 0x8590, 0x8F20, 0xCA7C, 0xCAA4 }) do
  emu.addMemoryCallback(function()
    E("SET71_at_%04X" .. D.TAB .. "D0=%02X 0C=%02X", a, D.r8(0xD0), D.r8(0x0C))
  end, emu.callbackType.exec, a, a, D.CPU, D.MEM_BUS)
end
-- DMC sample starts and controller-read integrity (DMC DMA vs $4016 conflict)
emu.addMemoryCallback(function()
  dmc_frame = D.frame
  E("DMC_START_FC04" .. D.TAB .. "C9=%02X", D.r8(0xC9))
end, emu.callbackType.exec, 0xFC04, 0xFC04, D.CPU, D.MEM_BUS)
local BITS = { a = 0x80, b = 0x40, select = 0x20, start = 0x10, up = 0x08, down = 0x04, left = 0x02, right = 0x01 }
local pad_bad, pad_checked, pad_dmc = 0, 0, 0
emu.addMemoryCallback(function()
  local s = st()
  if (s["cpu.x"] or 0) ~= 0 then
    local p2, raw = s["cpu.a"] or 0, D.r8(0x30)
    if p2 ~= 0 or raw ~= 0x40 then
      pad_bad = pad_bad + 1
      if pad_bad <= 40 then E("PAD2_ODD" .. D.TAB .. "p2=%02X raw30=%02X frames_since_dmc=%d", p2, raw, D.frame - dmc_frame) end
    end
    return
  end
  local want = 0
  for k, v in pairs(D.held) do if v and BITS[k] then want = want | BITS[k] end end
  local got = s["cpu.a"] or 0
  pad_checked = pad_checked + 1
  if D.frame - dmc_frame < 60 then pad_dmc = pad_dmc + 1 end
  if got ~= want then
    pad_bad = pad_bad + 1
    if pad_bad <= 40 then E("PAD_MISMATCH" .. D.TAB .. "want=%02X got=%02X frames_since_dmc=%d", want, got, D.frame - dmc_frame) end
  end
end, emu.callbackType.exec, 0x856C, 0x856C, D.CPU, D.MEM_BUS)
-- pause toggles
emu.addMemoryCallback(function()
  E("PAUSE_TOGGLE_85C9" .. D.TAB .. "D8_new=%02X", (D.r8(0xD8) ~ 1))
end, emu.callbackType.exec, 0x85C9, 0x85C9, D.CPU, D.MEM_BUS)

-- fine trace of NMI flow inside [TRACE_FROM, TRACE_TO]
do
  local tf, tt = tonumber(TRACE_FROM or "-1"), tonumber(TRACE_TO or "-1")
  local pts = { [0xC8A5] = "NMI_IN", [0xC8CD] = "CHK_9C", [0xCA25] = "CA25", [0xC89D] = "S0_WAIT_SET", [0xCA28] = "S0_DONE",
    [0xCA37] = "CA37", [0xCA97] = "RTI", [0x80CE] = "x", [0xC8FE] = "LOADCALL", [0xC919] = "LOGIC" }
  for a, name in pairs(pts) do
    if name ~= "x" then
      local last = -1
      emu.addMemoryCallback(function()
        if D.frame < tf or D.frame > tt then return end
        if name == "S0_WAIT_SET" then if last == D.frame then return end; last = D.frame end
        local s = st()
        E("FT_" .. name .. D.TAB .. "sl=%s dot=%s sp=%02X 9C=%02X 0D=%02X 0B=%02X", tostring(s["ppu.scanline"]), tostring(s["ppu.cycle"]),
          s["cpu.sp"] or 0, D.r8(0x9C), D.r8(0x0D), D.r8(0x0B))
      end, emu.callbackType.exec, a, a, D.CPU, D.MEM_BUS)
    end
  end
end

-- 5. per-frame hashes ---------------------------------------------------------------------
local hf = io.open(OUT .. "hash.tsv", "w")
D.wl(hf, "frame%snmis%sgame%ssound%sx07%s96%sC6%s0A%s0B%s32", D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB, D.TAB)
local hrange
function hrange(a0, a1)
  local h = 0
  for a = a0, a1 do h = (h * 31 + emu.read(a, D.MEM_RAM)) & 0xFFFFFFFF end
  return h
end
local hashing = (MODE_ ~= "idle")
emu.addEventCallback(function()
  if hashing then
    local g = (hrange(0x0000, 0x0095) * 7 + hrange(0x0097, 0x00F1) * 3 + hrange(0x0200, 0x05FF)) & 0xFFFFFFFF
    if gp_frame >= 0 then for _, k in ipairs({ 100, 1000, 2000, 3000 }) do if D.frame == gp_frame + k then D.ram_dump("gp" .. k, 0x800) end end end
    D.wl(hf, "%d%s%d%s%08X%s%08X%s%08X%s%02X%s%02X%s%02X%s%02X%s%02X", D.frame, D.TAB, nmi_this_frame, D.TAB, g, D.TAB,
      hrange(0x0600, 0x06FF), D.TAB, hrange(0x0700, 0x07FF), D.TAB, D.r8(0x96), D.TAB, D.r8(0xC6), D.TAB,
      D.r8(0x0A), D.TAB, D.r8(0x0B), D.TAB, D.r8(0x32))
  elseif nmi_this_frame ~= 1 then
    E("NMIS_THIS_FRAME" .. D.TAB .. "%d", nmi_this_frame)
  end
  local tf, tt = tonumber(TRACE_FROM or "-1"), tonumber(TRACE_TO or "-1")
  if D.frame >= tf and D.frame <= tt then
    local s = st()
    E("TRACE" .. D.TAB .. "sl=%s stk=%02X%02X%02X%02X%02X%02X%02X%02X nmis=%d pc=%04X sp=%02X nmiOn=%s 00=%02X 0B=%02X 9C=%02X 0D=%02X 75=%02X 0A=%02X 5B=%02X 6F=%02X 01=%02X",
      tostring(s["ppu.scanline"]), D.r8(0x1F8), D.r8(0x1F9), D.r8(0x1FA), D.r8(0x1FB), D.r8(0x1FC), D.r8(0x1FD), D.r8(0x1FE), D.r8(0x1FF), nmi_this_frame, s["cpu.pc"] or 0, s["cpu.sp"] or 0, tostring(s["ppu.control.nmiOnVerticalBlank"]), D.r8(0x00), D.r8(0x0B), D.r8(0x9C),
      D.r8(0x0D), D.r8(0x75), D.r8(0x0A), D.r8(0x5B), D.r8(0x6F), D.r8(0x01))
  end
  nmi_this_frame = 0
end, emu.eventType.endFrame)

local function dump_tables()
  local function out(name, t)
    local ks = {}
    for k, _ in pairs(t) do ks[#ks + 1] = k end
    table.sort(ks)
    local f = io.open(OUT .. name .. ".txt", "w")
    for _, k in ipairs(ks) do D.wl(f, "%s%s%d", k, D.TAB, t[k]) end
    f:close()
  end
  local hc = {}
  for a, n in pairs(hwcount) do hc[string.format("%04X", a)] = n end
  out("hw_read_count", hc)
  out("hw_read_pc", hwpc)
  local v2 = {}
  for v, n in pairs(r2002vals) do v2[string.format("%02X", v)] = n end
  out("r2002_values", v2)
  out("r07xx_reads", r7)
  out("sound_writes", sndw)
  out("soundram_reads_outside", sndr_out)
  out("sound_reads_gameram", sndr_in)
end

-- input scripts -------------------------------------------------------------------------
local function play_script(delay)
  D.wait(300 + delay - D.frame)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 60)
  for _ = 1, 600 do if gp_frame >= 0 then break end; D.wait(1) end
  D.wait(10)
  E("SCRIPT_START" .. D.TAB .. "gp_frame=%d 96=%02X C6=%02X", gp_frame, D.r8(0x96), D.r8(0xC6))
  for _ = 1, 20 do D.hold("right", 60); D.tap("b", 4, 6); D.tap("a", 4, 6); D.tap({ "a", "b" }, 4, 6) end
  D.held = {}
end

function main()
  if MODE_ == "garbage" then
    math.randomseed(7)
    for a = 0x700, 0x7FF do D.w8(a, math.random(0, 255)) end
    E("PLANT_GARBAGE" .. D.TAB .. "")
  elseif MODE_ == "sig" then
    for a = 0x700, 0x7FF do D.w8(a, 0) end
    D.w8(0x700, 1); for i = 0, 4 do D.w8(0x701 + i, i) end; D.w8(0x707, 5)
    E("PLANT_SIG" .. D.TAB .. "")
  elseif MODE_ == "demo3" then
    for i = 0, 4 do D.w8(0x701 + i, i) end; D.w8(0x700, 0); D.w8(0x707, 2)
    E("PLANT_DEMO2" .. D.TAB .. "")
  elseif MODE_ == "dmc" then
    for i = 0, 4 do D.w8(0x701 + i, i) end; D.w8(0x700, 0); D.w8(0x707, 3)
    E("PLANT_DEMO3" .. D.TAB .. "")
  end
  local late = tonumber(MODE_:match("late(%d+)") or "")
  if MODE_ == "idle" or MODE_ == "demo3" then
    D.wait(NF)
  elseif MODE_ == "demostart" then
    D.wait(1200 - D.frame)
    E("PRESS_START_IN_DEMO" .. D.TAB .. "D0=%02X C6=%02X", D.r8(0xD0), D.r8(0xC6))
    D.tap("start", 8, 600)
    E("AFTER_DEMO_START" .. D.TAB .. "D0=%02X 32=%02X 0707=%02X", D.r8(0xD0), D.r8(0x32), D.r8(0x707))
  elseif MODE_ == "pause" then
    play_script(0)
    D.wait(30)
    local function snap(tag) E(tag .. D.TAB .. "D8=%02X 60=%02X C6=%02X 96=%02X 0D=%02X 0C=%02X 0440-4=%02X%02X%02X%02X%02X", D.r8(0xD8), D.r8(0x60), D.r8(0xC6), D.r8(0x96), D.r8(0x0D), D.r8(0x0C), D.r8(0x440), D.r8(0x441), D.r8(0x442), D.r8(0x443), D.r8(0x444)) end
    snap("BEFORE_PAUSE")
    D.tap("start", 4, 60); snap("PAUSED")
    D.tap("select", 4, 30); snap("SELECT1")
    D.tap("select", 4, 30); snap("SELECT2")
    D.tap({ "a", "b", "right" }, 30, 30); snap("BUTTONS_WHILE_PAUSED")
    D.tap("start", 4, 30); snap("UNPAUSED")
  elseif MODE_ == "dmc" then
    D.held = { a = true, right = true }
    D.wait(NF - D.frame)
    D.held = {}
  elseif MODE_ == "reset" then
    play_script(0)
    D.wait(100)
    for a = 0x708, 0x7FF do D.w8(a, 0xA5) end
    D.w8(0x707, 0x03)
    E("PLANT_SENTINEL_THEN_RESET" .. D.TAB .. "0700=%02X 0707=%02X", D.r8(0x700), D.r8(0x707))
    emu.reset()
    D.wait(400)
    local same = 0
    for a = 0x708, 0x7FF do if D.r8(a) == 0xA5 then same = same + 1 end end
    E("AFTER_RESET" .. D.TAB .. "0700=%02X 0707=%02X sentinel_kept=%d/248 0A=%02X 32=%02X", D.r8(0x700), D.r8(0x707), same, D.r8(0x0A), D.r8(0x32))
  else
    play_script(late or 0)
  end
  if MODE_ ~= "idle" then D.wait(NF - D.frame) end
  D.ram_dump("end", 0x800)
  dump_tables()
  D.L(string.format("mode=%s frames=%d nmis=%d pad_checked=%d pad_bad=%d pad_reads_within60_of_dmc=%d gp_frame=%d", MODE_, D.frame, nmi_n,
    pad_checked, pad_bad, pad_dmc, gp_frame))
  hf:close(); ev:close()
end