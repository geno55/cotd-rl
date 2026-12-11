import sys
rows=[l.split() for l in open(sys.argv[1])]
def addr(i): return i if i<256 else 0x300+i-256
data=[(int(r[0]),bytes.fromhex(r[1]+r[2])) for r in rows]
n=len(data[0][1])
for i in range(n):
    seq=[d[1][i] for d in data]
    ch=sum(1 for a,b in zip(seq,seq[1:]) if a!=b)
    if 0<ch<=25:
        # compress
        out=[];prev=None
        for (f,_),v in zip(data,seq):
            if v!=prev: out.append(f"{f}:{v:02X}");prev=v
        print(f"${addr(i):04X} ch={ch} "+" ".join(out[:14]))
