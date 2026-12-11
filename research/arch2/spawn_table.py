# Dump the enemy spawn table: bank0 $F340[stage] -> [section] -> [slot] -> 10-byte record (read by bank0 $F2C5)
import sys
b0=open('.game_data/asm/bank0.bin','rb').read()
b1=open('.game_data/asm/bank1.bin','rb').read()
r0=lambda a:b0[a-0x8000]
w0=lambda a:r0(a)|r0(a+1)<<8
slots=[b1[0xB354-0x8000+i] for i in range(6)]
print("slots per section ($B354):",slots)
tot={}
for st in range(6):
    t2=w0(0xF340+2*st)
    print(f"stage $0A={st} sections@{t2:04X}")
    for sec in range(6):
        t3=w0(t2+2*sec)
        for sl in range(slots[sec]):
            rec=w0(t3+2*sl)
            r=[r0(rec+i) for i in range(10)]
            print(f"  sec{sec} slot{sl} @{rec:04X} trigX={r[0]:02X} x={r[1]:02X} y={r[2]:02X} face={r[3]} gfx(0395)={r[4]} hp(039A)={r[5]} ai(03AF)={r[6]:02X} stagger(03B3)={r[7]} state(03B7)={r[8]:02X} beh(03BB)={r[9]:02X}")
            tot.setdefault(st,0); tot[st]+= r[5]*2+2
