"""Decode the enemy spawn tables in bank 0 ($F340 stage table, read by bank0 $F2C5).
stage ($0A) -> 6 screen pointers ($38) -> per-slot pointer -> 10-byte spawn record."""
import os
_ASM = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), '.game_data', 'asm')
B0 = open(os.path.join(_ASM, 'bank0.bin'), 'rb').read()
B1 = open(os.path.join(_ASM, 'bank1.bin'), 'rb').read()
def w(a): return B0[a - 0x8000] | (B0[a - 0x8000 + 1] << 8)
def b(a): return B0[a - 0x8000]
NSLOT = list(B1[0xB354 - 0x8000:0xB354 - 0x8000 + 6])   # $B354: slots per screen ($6C)
print('slots per screen ($B354):', NSLOT)
FIELDS = ['trigX', 'x($3A)', 'y($3B)', 'face$039F', 'anim$0395', 'hp$039A', 'flags$03AF', 'b$03B3', 'act$03B7', 'kind$03BB']
print('stage scr slot @rec  ' + ' '.join('%10s' % f for f in FIELDS))
for st in range(6):
    sp = w(0xF340 + 2 * st)
    for sc in range(6):
        scp = w(sp + 2 * sc)
        for sl in range(NSLOT[sc]):
            rp = w(scp + 2 * sl)
            rec = [b(rp + i) for i in range(10)]
            print('%5d %3d %4d %04X ' % (st, sc, sl, rp) + ' '.join('%10s' % ('%02X' % v) for v in rec))
