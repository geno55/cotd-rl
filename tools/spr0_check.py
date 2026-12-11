"""Offline sprite-0 hit check from a Mesen PPU dump (oracle/ppu_dump.lua).

usage: python -I tools/spr0_check.py out/ppu_dump FRAME [--scroll-x N] [--scroll-y N] [--nt N]
Prints the sprite-0 pixel/background overlap grid (S sprite only, B bg only, X both) and the first hit.
Also reports which CHR 8K bank(s) match the dumped pattern tables.
"""
import sys
from pathlib import Path

d = Path(sys.argv[1])
fr = sys.argv[2]
args = sys.argv[3:]
def opt(k, dflt):
    return int(args[args.index(k) + 1], 0) if k in args else dflt
ppu = (d / f"ppu_{fr}.bin").read_bytes()
oam = (d / f"oam_{fr}.bin").read_bytes()
state = dict(l.split("=", 1) for l in (d / f"state_{fr}.txt").read_text().splitlines() if "=" in l)
rom = Path(".game_data/rom/cotd.nes").read_bytes()
chr_ = rom[16 + 0x10000:]
for half in (0, 1):
    pt = ppu[half * 0x1000:(half + 1) * 0x1000]
    m = [b for b in range(32) if chr_[b * 0x1000:(b + 1) * 0x1000] == pt]
    print(f"pattern table {half}: matches CHR 4K pages {m}")
spr_tab = int(state.get("ppu.control.spritePatternAddr", "0"))
bg_tab = int(state.get("ppu.control.backgroundPatternAddr", "0"))
sx, sy, nt = opt("--scroll-x", 0), opt("--scroll-y", 0), opt("--nt", 0)
y, tile, attr, x = oam[0], oam[1], oam[2], oam[3]
print(f"sprite0 y={y} tile={tile:02X} attr={attr:02X} x={x}; spr table {spr_tab:04X} bg table {bg_tab:04X}")

def pix(base, t, row, col):
    lo = ppu[base + t * 16 + row]
    hi = ppu[base + t * 16 + 8 + row]
    b = 7 - col
    return ((lo >> b) & 1) | (((hi >> b) & 1) << 1)

def nt_byte(addr):  # vertical mirroring: $2000=$2800, $2400=$2C00
    a = 0x2000 + (addr & 0x07FF)
    return ppu[a]

def bg_pix(px, py):
    X = (px + sx + (nt & 1) * 256) % 512
    Y = (py + sy + (nt >> 1) * 240) % 480
    ntx, nty = X // 256, Y // 240
    lx, ly = X % 256, Y % 240
    base = 0x2000 + (ntx + 2 * nty) * 0x400
    t = nt_byte(base + (ly // 8) * 32 + lx // 8)
    return pix(bg_tab, t, ly % 8, lx % 8)

first = None
for r in range(8):
    line = ""
    for c in range(8):
        rr = 7 - r if attr & 0x80 else r
        cc = 7 - c if attr & 0x40 else c
        s = pix(spr_tab, tile, rr, cc) != 0
        px, py = x + c, y + 1 + r
        b = bg_pix(px, py) != 0
        ch = "X" if s and b else "S" if s else "B" if b else "."
        if s and b and first is None and px < 255:
            first = (py, px)
        line += ch
    print(line)
print("first hit (line, x):", first)
