-- Arch3 run 3: simple scripted policies from stage start; log scroll lock, HP, lives, stage.
local VARS = { {"x",0x207},{"y",0x204},{"2D",0x2D},{"6A",0x6A},{"46",0x46},{"47",0x47},{"56",0x56},{"15",0x15},
  {"0A",0x0A},{"5B",0x5B},{"4D",0x4D},{"4E",0x4E},{"41",0x41},{"38",0x38},{"6F",0x6F},{"0B",0x0B},{"32",0x32},
  {"C6",0xC6},{"0C",0x0C},{"0D",0x0D},{"5A",0x5A},{"60",0x60},{"13",0x13},{"14",0x14},{"11",0x11},{"0E",0x0E} }
local T
local function row(exp, f)
  local s = exp .. D.TAB .. f
  for _, v in ipairs(VARS) do s = s .. D.TAB .. string.format("%02X", D.r8(v[2])) end
  T:write(s .. D.NL)
end
local BASE
local function run(name, policy, frames, shotevery)
  D.load(BASE)
  for f = 1, frames do
    D.held = policy(f)
    D.wait(1)
    if f % 10 == 0 then row(name, f) end
    if f % shotevery == 0 then D.shot(string.format("%s_%05d", name, f)) end
  end
  D.held = {}
end
-- policy: walk right 8, punch (A one frame), idle 17
local function punchwalk(f)
  local p = f % 26
  if p < 8 then return {right=true} elseif p == 8 then return {a=true} else return {} end
end
local function kickwalk(f)
  local p = f % 40
  if p < 8 then return {right=true} elseif p == 8 then return {b=true,down=true} else return {} end
end
local function jumpwalk(f)
  local p = f % 54
  if p < 8 then return {right=true} elseif p == 8 then return {a=true,b=true,right=true} elseif p < 50 then return {right=true} else return {} end
end
function main()
  T = io.open(OUT .. "trace.tsv", "w")
  local s = "exp" .. D.TAB .. "f"; for _, v in ipairs(VARS) do s = s .. D.TAB .. v[1] end; T:write(s .. D.NL)
  BASE = OUT .. "base.mss"
  D.wait(300); D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 220)
  D.save(BASE)
  run("punch", punchwalk, 5000, 500)
  run("kick", kickwalk, 5000, 500)
  run("jump", jumpwalk, 5000, 500)
  T:close()
end
