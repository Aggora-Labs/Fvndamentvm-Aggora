from sim import *
H0=100_000.0
import sys
mode=sys.argv[1]
print("mode",mode,"; honest blocks interleave by hashrate share (no orphaning). cell = share of 24 seeds with first honest wait >=24h / median first_h / median pool_h")
phases=(60,90,120,180,300)
print("f     "+"".join("%-26d"%p for p in phases))
for f in (0.2,0.3,0.4,0.45,0.5,0.55,0.6,0.7,0.8,0.9,0.99):
    cells=[]
    for ph in phases:
        rs=[attack(f,ph,s,H0,mode,False) for s in range(1,25)]
        big=sum(1 for r in rs if r['first_h']>=24)/len(rs)
        fh=sorted(r['first_h'] for r in rs)[len(rs)//2]; pm=sorted(r['pool_h'] for r in rs)[len(rs)//2]
        cells.append("%3.0f%% %9.3g %9.3g  "%(big*100,fh,pm))
    print("%.2f  "%f+"".join(cells))
