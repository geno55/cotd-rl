# Item sources: section drops (bank1 $FDA7/$FDAD/$FDCB/$FDE9, read at $FE94), door rooms (bank1 $D3E7, read at $DFEE), boss drop ($FE36).
b=open('.game_data/asm/bank1.bin','rb').read()
r=lambda a:b[a-0x8000]; w=lambda a:r(a)|r(a+1)<<8
NAME={0:'-',1:'weapon1',2:'weapon2',3:'weapon3',4:'weapon4',5:'HP+4',6:'HP+8',7:'token',8:'type8?'}
tok=0
for st in range(1,6):
    base=r(0xFDA7+st)
    sec=[NAME[r(0xFDE9+base+s)] for s in range(6)]
    p=w(0xD3E7+2*st); rooms=[]
    for rm in (w(p),w(p+2)):
        recs=[[r(rm+5*i+j) for j in range(5)] for i in range(5)]
        rooms.append(recs)
    t=sum(1 for s in range(6) if r(0xFDE9+base+s)==7)+sum(1 for rm in rooms for rec in rm if rec[3]==7)
    tok+=t
    print(f"stage {st}: section drops (sec0..5) {sec}; boss drop {'weapon%d'%st if st<5 else 'none'}")
    for k,rm in enumerate(rooms):
        print(f"   room {'A (door after sec1)' if k==0 else 'B (door after sec4)'}: " + ", ".join(f"{NAME[x[3]]}(hits {x[4]})" for x in rm))
    print("   tokens available:",t)
print("total tokens:",tok)
