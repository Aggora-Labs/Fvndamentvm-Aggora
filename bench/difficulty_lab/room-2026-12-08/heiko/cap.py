import random
from lwma import *
def sim(drop,phase,seed,r,attack):
    rnd=random.Random(seed); base=1e5; clock=1e9
    stamps=[]; win=[]
    def pub(st,d):
        stamps.append(st); win.append((st,d))
        if len(win)>N+1: win.pop(0)
    for i in range(130): pub(int(clock),6_000_000); clock+=60
    def nextD():
        d=lwma(win); d=max(MIN,d if d else MIN)
        if r: d=min(d, int(win[-1][1]*r))
        return max(MIN,d)
    tot=base*drop; t0=clock; reach=None
    for b in range(phase):
        D=nextD(); clock+=D/tot
        m=median(stamps)+1
        if attack: st=m if rnd.random()<(drop-1)/drop else max(int(clock),m)
        else: st=max(int(clock),m)
        pub(st,D)
        if reach is None and D>=0.5*tot*T: reach=(b+1,(clock-t0)/3600)
    left=clock; D=nextD()
    return "peak/eq %.3g nextblock_h %.3g reach50%%=%s"%(D/(tot*T), D/base/3600, reach)
for r in [None,1.05,1.02]:
    print("rise cap",r)
    for ph in (90,120,180):
        print(" attack",ph,[sim(100,ph,s,r,True) for s in (11,)] , )
        print("   seeds peak", [sim(100,ph,s,r,True).split()[1] for s in (11,1,2,3,42)])
    print(" legit join 100x, 1000 blocks:", sim(100,1000,1,r,False))
    print(" legit join 1000x, 3000 blocks:", sim(1000,3000,1,r,False))
