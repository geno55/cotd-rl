"""Analyse a ram.bin (2048 bytes per record) from arch5 recorders.
usage: ana.py RAMBIN [step] [addr,addr,...]   prints one row per `step` records of the named addresses (hex)."""
import sys
path = sys.argv[1]
step = int(sys.argv[2]) if len(sys.argv) > 2 else 10
addrs = [int(a, 16) for a in sys.argv[3].split(',')] if len(sys.argv) > 3 else \
    [0x0A, 0x2D, 0x38, 0x6A, 0x6C, 0x5B, 0x6E, 0x6F, 0x41, 0x4D, 0x4E, 0x0C]
d = open(path, 'rb').read()
n = len(d) // 2048
print('rec  ' + ' '.join('%04X' % a for a in addrs))
for r in range(0, n, step):
    m = d[r * 2048:(r + 1) * 2048]
    print('%4d ' % r + ' '.join('  %02X' % m[a] for a in addrs))
