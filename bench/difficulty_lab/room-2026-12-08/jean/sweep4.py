from sim import *
H0=100_000.0
print("No orphaning (pool mines on the public chain, honest blocks interleave). random solves, 60 seeds. cell: %seeds with honest wait >=24h | median first_h | median pool hours")
phases=(90,150,300,600)
print("f      "+"".join("%-30d"%p for p in phases))
for f in (0.80,0.83,0.85,0.87,0.90,0.92,0.94,0.96,0.98,0.99):
    cells=[]
    for ph in phases:
        rs=[attack(f,ph,s,H0,"random",False) for s in range(1,61)]
        big=sum(1 for r in rs if r['first_h']>=24)/len(rs)
        fh=sorted(r['first_h'] for r in rs)[len(rs)//2]; pm=sorted(r['pool_h'] for r in rs)[len(rs)//2]
        cells.append("%4.0f%% %10.3g %10.3g   "%(big*100,fh,pm))
    print("%.2f   "%f+"".join(cells), flush=True)
