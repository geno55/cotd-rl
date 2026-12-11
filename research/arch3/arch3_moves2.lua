-- Arch3 run 2: base taken after the stage fade-in; screenshot whenever the player pose ($41) or move ($4E) changes.
local VARS = { {"x",0x207},{"y",0x204},{"4D",0x4D},{"4E",0x4E},{"9D",0x9D},{"41",0x41},{"3F",0x3F},
  {"2D",0x2D},{"6A",0x6A},{"D8",0xD8},{"B3",0xB3},{"4F",0x4F},{"51",0x51},{"67",0x67},{"52",0x52},
  {"53",0x53},{"B2",0xB2},{"60",0x60},{"5A",0x5A},{"0A",0x0A},{"5B",0x5B},{"66",0x66},{"65",0x65},{"AE",0xAE},
  {"440",0x440},{"441",0x441},{"442",0x442},{"443",0x443},{"444",0x444},{"36",0x36},{"63",0x63},{"F6",0xF6} }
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
local function exp(name, steps, shots, auto)
  D.load(BASE)
  local f = 0
  local last = -1
  local pend, pk = -1, 0
  for _, st in ipairs(steps) do
    D.held = st[1]
    for _ = 1, st[2] do
      D.wait(1); f = f + 1; row(name, f)
      local key = D.r8(0x41) * 256 + D.r8(0x4E) * 2 + D.r8(0x4D)
      if auto and key ~= last then pend = f + 2; pk = D.r8(0x41) end
      if (shots and shots[f]) or (pend == f) then D.shot(string.format("%s_%03d_p%02X", name, f, pk or 0)) end
      last = key
    end
  end
  D.held = {}
end
local function S(...) local t = {}; for _, v in ipairs({...}) do t[v] = true end; return t end
local N = {}
local A, B = {a=true}, {b=true}

function main()
  T = io.open(OUT .. "trace.tsv", "w"); hdr()
  BASE = OUT .. "base.mss"
  D.wait(300); D.tap("start", 4, 90); D.tap("start", 8, 60); D.tap("start", 8, 220)
  D.save(BASE); D.shot("base")
  exp("tapA", { {A,1}, {N,60} }, nil, true)
  exp("holdA", { {A,70} }, nil, true)
  exp("tapAx2", { {A,1},{N,10},{A,1},{N,60} }, nil, true)
  exp("tapAx2late", { {A,1},{N,18},{A,1},{N,60} }, nil, true)
  exp("tapB", { {B,1}, {N,30} }, nil, true)
  exp("holdB", { {B,40}, {N,20} }, nil, true)
  exp("downB", { {{b=true,down=true},40}, {N,20} }, nil, true)
  exp("downBtap", { {{b=true,down=true},1}, {N,40} }, nil, true)
  exp("downA", { {{a=true,down=true},60}, {N,10} }, nil, true)
  exp("downAtap", { {{a=true,down=true},1}, {N,60} }, nil, true)
  exp("tapAB", { {{a=true,b=true},1}, {N,60} }, nil, true)
  exp("holdAB", { {{a=true,b=true},70} }, S(20,30,40,50,60,70), true)
  exp("rightAB", { {{a=true,b=true,right=true},50}, {N,20} }, S(10,20,30,40), true)
  exp("leftAB", { {{a=true,b=true,left=true},50}, {N,20} }, S(10,20,30,40), true)
  exp("AthenB", { {A,4}, {{a=true,b=true},40}, {N,20} }, nil, true)
  exp("BthenA", { {B,8}, {{a=true,b=true},40}, {N,20} }, nil, true)
  exp("BthenDownA", { {B,8}, {{b=true,down=true},40}, {N,30} }, nil, true)
  exp("leftThenA", { {{left=true},5}, {A,1}, {N,40} }, nil, true)
  exp("walkL", { {{left=true},200} }, S(50,100,150,200))
  exp("walkU", { {{up=true},120} }, S(120))
  exp("walkD", { {{down=true},120} }, S(120))
  exp("pause", { {{start=true},2}, {N,30}, {{right=true},20}, {A,2}, {N,10}, {{select=true},2}, {N,10},
     {{select=true},2}, {N,10}, {A,2}, {N,10}, {{start=true},2}, {N,30} }, S(10,40,60,80,95,110,125))
  exp("select", { {{select=true},2}, {N,30}, {A,2}, {N,40} }, S(10,40,70))
  exp("startAB", { {{start=true,a=true,b=true,select=true},10}, {N,30} }, S(5,20,40))
  T:close()
end
