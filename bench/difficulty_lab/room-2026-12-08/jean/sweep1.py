from sim import *
import statistics as st
H0=100_000.0
def row(f,ph,orphan,mode="exact",seeds=range(1,21)):
    rs=[attack(f,ph,s,H0,mode,orphan) for s in seeds]
    firsts=sorted(r['first_h'] for r in rs); pools=sorted(r['pool_h'] for r in rs)
    return firsts[len(firsts)//2],firsts[0],firsts[-1],pools[len(pools)//2]
print("orphan attacker (needs f>0.5), exact solve; honest hashrate fixed at 100 kH/s; first_h = hours until honest next block")
print("f     phase  first_h(median)   pool_h(median)  pool spends (x its honest time for the blocks)")
for f in (0.5,0.55,0.6,0.67,0.75,0.8,0.9,0.95,0.99):
    for ph in (45,60,75,90,120,180):
        m,lo,hi,pm=row(f,ph,True,seeds=[1])
        # honest time for same blocks at f's equilibrium: ph*60 s
        print("%.2f %4d  %12.2f %14.2f   x%.0f"%(f,ph,m,pm,pm*3600/(ph*60)))
