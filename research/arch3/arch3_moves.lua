-- Arch3: per-move RAM trace + screenshots. Each experiment reloads a savestate taken at gameplay start.
local VARS = { {"x",0x207},{"y",0x204},{"4D",0x4D},{"4E",0x4E},{"9D",0x9D},{"41",0x41},{"3F",0x3F},
  {"2D",0x2D},{"6A",0x6A},{"D8",0xD8},{"B3",0xB3},{"4F",0x4F},{"51",0x51},{"67",0x67},{"52",0x52},
  {"53",0x53},{"46",0x46},{"60",0x60},{"0A",0x0A},{"5B",0x5B},{"09",0x09},{"0C",0x0C},{"0D",0x0D} }
local T
local function hdr()
  local s = "exp" .. D.TAB .. "f"
  for _, v in ipairs(VARS) do s = s .. D.TAB .. v[1] end
  T:write(s .. D.NL)
end
local function row(exp, f)
  local s = exp .. D.TAB .. f
  for _, v in ipairs(VARS) do s = s .. D.TAB .. string.format("%02X", D.r8(v[2])) end
  T:write(s .. D.NL)
end
local BASE
-- steps: list of {buttons(table), frames}; shots: set of frame numbers
local function exp(name, steps, shots)
  D.load(BASE)
  local f = 0
  for _, st in ipairs(steps) do
    D.held = st[1]
    for _ = 1, st[2] do
      D.wait(1); f = f + 1; row(name, f)
      if shots and shots[f] then D.shot(name .. "_" .. f) end
    end
  end
  D.held = {}
end
local function S(...) local t = {}; for _, v in ipairs({...}) do t[v] = true end; return t end
local N = {}

function main()
  T = io.open(OUT .. "trace.tsv", "w"); hdr()
  BASE = OUT .. "base.mss"
  D.wait(300); D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 200)
  D.save(BASE); D.shot("base")
  exp("tapB", { {{b=true},2}, {N,40} }, S(3,6,9,12,16,20,30))
  exp("holdB", { {{b=true},40}, {N,20} }, S(6,12,20,30,40,50))
  exp("tapA", { {{a=true},2}, {N,60} }, S(3,6,9,12,16,20,25,30,40,50))
  exp("holdA", { {{a=true},60}, {N,10} }, S(10,30,50))
  exp("mashA", { {{a=true},2},{N,2},{{a=true},2},{N,2},{{a=true},2},{N,2},{{a=true},2},{N,2},{{a=true},2},{N,40} }, S(5,9,13,17,25,35))
  exp("tapAB", { {{a=true,b=true},2}, {N,60} }, S(3,6,9,12,16,20,25,30,40,50))
  exp("holdAB", { {{a=true,b=true},60}, {N,10} }, S(10,20,30,40,50))
  exp("downB", { {{b=true,down=true},40}, {N,20} }, S(3,6,10,15,20,30))
  exp("downA", { {{a=true,down=true},40}, {N,40} }, S(3,6,10,15,20,30,40,50))
  exp("BthenDown", { {{b=true},12}, {{b=true,down=true},30}, {N,20} }, S(14,18,24,30))
  exp("upA", { {{a=true,up=true},40}, {N,40} }, S(6,15,25))
  exp("upB", { {{b=true,up=true},40}, {N,20} }, S(6,15,25))
  exp("rightB", { {{b=true,right=true},40}, {N,20} }, S(6,15,25))
  exp("rightA", { {{a=true,right=true},40}, {N,40} }, S(6,15,25,40))
  exp("walkR", { {{right=true},400} }, S(100,200,300,400))
  exp("walkL", { {{left=true},200} }, S(100,200))
  exp("walkU", { {{up=true},120} }, S(120))
  exp("walkD", { {{down=true},120} }, S(120))
  exp("walkUR", { {{up=true,right=true},60} }, S(60))
  exp("pause", { {{start=true},3}, {N,30}, {{right=true},20}, {{a=true},3}, {N,10}, {{select=true},3}, {N,10},
     {{select=true},3}, {N,10}, {{a=true},3}, {N,10}, {{start=true},3}, {N,30} }, S(10,40,60,80,95,110,125,160))
  exp("select", { {{select=true},3}, {N,30}, {{a=true},3}, {N,40} }, S(10,40,70))
  T:close()
end
