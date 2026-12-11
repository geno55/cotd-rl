-- Arch1 stage tour (POKES): for each stage, screenshot the start, poke $9A=1 (respawn-in-boss-arena path,
-- bank1 $C5EA -> $C627) and screenshot the boss arena, then poke $8F=1 (boss-defeated flag) and time the
-- transition to the next stage / ending, and the ending until the soft reset ($71).
local function waitfor(cond, maxf)
  for i = 1, maxf do if cond() then return i end; D.wait(1) end
  return -1
end
for _, a in ipairs({ 0x71, 0x15, 0x0A, 0x4E }) do
  emu.addMemoryCallback(function(addr, val)
    local pc = emu.getState()["cpu.pc"] or 0
    if a ~= 0x4E or val == 6 or val == 9 then
      D.L(string.format("frame %d write %02X=%02X pc=%04X 4E=%02X y=%02X", D.frame, a, val or -1, pc, D.r8(0x4E), D.r8(0x0204)))
    end
  end, emu.callbackType.write, a, a, D.CPU, D.MEM_BUS)
end
local ring, ri, ringon = {}, 0, false
emu.addMemoryCallback(function(addr)
  if not ringon then return end
  ri = (ri + 1) % 48; ring[ri] = addr
end, emu.callbackType.exec, 0x0000, 0xFFFF, D.CPU, D.MEM_BUS)
emu.addMemoryCallback(function()
  if ringon then
    local t = {}
    for k = 1, 48 do local v = ring[(ri + k) % 48]; if v then t[#t + 1] = string.format("%04X", v) end end
    D.L("last PCs: " .. table.concat(t, " ")); ringon = false
  end
  local st = emu.getState()
  local sp = st["cpu.sp"] or 0
  local t = {}
  for i = 1, 6 do t[#t + 1] = string.format("%02X", emu.read(0x100 + ((sp + i) & 0xFF), D.MEM_BUS)) end
  D.L(string.format("frame %d EXEC 80BF sp=%02X stack=%s ps=%s 4E=%02X", D.frame, sp, table.concat(t, " "), tostring(st["cpu.ps"]), D.r8(0x4E)))
end, emu.callbackType.exec, 0x80BF, 0x80BF, D.CPU, D.MEM_BUS)
function main()
  D.wait(300)
  D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  for st = 1, 5 do
    D.L(string.format("frame %d stage %d 0A=%02X 13=%02X", D.frame, st, D.r8(0x0A), D.r8(0x13)))
    D.wait(120); D.shot(string.format("st%d_start", st))
    if st == 3 then D.w8(0x5B, 1) else D.w8(0x9A, 1) end
    local n = waitfor(function() return D.r8(0x5B) == 1 and D.r8(0x0B) == 0 end, 300)
    D.wait(120); D.shot(string.format("st%d_boss", st))
    D.L(string.format("frame %d boss arena after %d, 13=%02X 39A=%02X", D.frame, n, D.r8(0x13), D.r8(0x039A)))
    D.w8(0x8F, 1)
    local f0 = D.frame
    local m = waitfor(function() return D.r8(0x0A) ~= st end, 1200)
    D.L(string.format("frame %d 0A=%02X after %d frames (drop item 0390,4 type 03C4=%02X)", D.frame, D.r8(0x0A), m, D.r8(0x03C4)))
    D.w8(0x56, 0x10)
  end
  local f0 = D.frame
  local VARS = { 0x0A, 0x0B, 0x13, 0x31, 0x32, 0x34, 0x50, 0x60, 0x68, 0x71, 0x0C, 0x2D, 0x4E, 0x5B, 0x6F, 0x98, 0xD0, 0xBD, 0xC0, 0xC1, 0xC3, 0xC4, 0x96 }
  local prev = {}
  D.on_wait = function()
    local parts = {}
    for _, a in ipairs(VARS) do local v = D.r8(a); if prev[a] ~= v then parts[#parts + 1] = string.format("%02X=%02X", a, v); prev[a] = v end end
    local sp = emu.getState()["cpu.sp"] or 0
    if prev.sp ~= sp then parts[#parts + 1] = string.format("SP=%02X", sp); prev.sp = sp end
    if #parts > 0 then D.L(string.format("f%d %s", D.frame, table.concat(parts, " "))) end
    if (D.frame - f0) % 60 == 0 then D.shot(string.format("e%05d", D.frame)) end
  end
  ringon = true
  for i = 1, 8 do D.wait(400); D.shot(string.format("end_%d", i)); if D.r8(0x71) ~= 0 or D.r8(0x32) ~= 0 then break end end
  local m = waitfor(function() return D.r8(0x32) ~= 0 end, 3000)
  D.L(string.format("frame %d title again ($32=1), %d frames after ending start", D.frame, D.frame - f0))
end
