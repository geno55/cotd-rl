"""Match 32K CPU-bus dumps (from oracle/bus_probe.lua) against the ROM's PRG banks.

usage: python -I tools/which_bank.py DUMP.bus [...]
Prints, per dump, how many bytes match each 32K bank and each 16K block at either window.
"""
import sys
import os

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from dis6502 import load_prg, DEFAULT_ROM  # noqa: E402

banks = load_prg(DEFAULT_ROM)
prg = b''.join(banks)
blocks = [prg[i:i + 0x4000] for i in range(0, len(prg), 0x4000)]
for p in sys.argv[1:]:
    d = open(p, 'rb').read()
    lo, hi = d[:0x4000], d[0x4000:]
    res = []
    for i, blk in enumerate(blocks):
        res.append('blk%d lo=%5d hi=%5d' % (i, sum(a == b for a, b in zip(lo, blk)), sum(a == b for a, b in zip(hi, blk))))
    print(os.path.basename(p), '|', ' | '.join(res))
