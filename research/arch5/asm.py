"""Print bank1.s / bank0.s listing lines for an address range: asm.py [bank] START END"""
import re, sys
args = sys.argv[1:]
bank = '1'
if len(args) == 3:
    bank = args.pop(0)
a, b = int(args[0], 16), int(args[1], 16)
path = r'C:/Users/geno5/Documents/Claude/game-autoresearch/cotd/.game_data/asm/bank%s.s' % bank
lines = open(path).read().splitlines()
on = False
pending = []
for ln in lines:
    m = re.search(r';\s*([0-9A-F]{4})\b', ln)
    if m:
        v = int(m.group(1), 16)
        if a <= v < b:
            on = True
            for p in pending:
                print(p)
            pending = []
            print(ln)
            continue
        elif v >= b and on:
            break
        pending = []
    else:
        if on:
            print(ln)
        else:
            pending.append(ln)
            pending = pending[-3:]
