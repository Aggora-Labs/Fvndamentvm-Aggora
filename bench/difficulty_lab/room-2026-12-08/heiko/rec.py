import random
from lwma import *
def full(drop,phase,seed):
    rnd=random.Random(seed); base=1e5; clock=1e9
    stamps=[]; win=[]
    def pub(st,d):
        stamps.append(st); win.append((st,d))
        if len(win)>N+1: win.pop(0)
    for i in range(130): pub(int(clock),6_000_000); clock+=60
    def nextD():
        d=lwma(win); return max(MIN,d if d else MIN)
    tot=base*drop
    for b in range(phase):
        D=nextD(); clock+=D/tot
        m=median(stamps)+1
        st=m if rnd.random()<(drop-1)/drop else max(int(clock),m)
        pub(st,D)
    left=clock; peak=nextD(); n=0; first=None
    while nextD()/base>=2*T and n<3000:
        D=nextD(); clock+=D/base; n+=1
        if first is None: first=(clock-left)/3600
        pub(max(int(clock),median(stamps)+1),D)
    return "peak/eq %.3g first_h %.3g total_days %.3g blocks %d"%(peak/(base*drop*T), first, (clock-left)/86400, n)
for seed in [11,1,2,3,42]:
    print(seed, full(100,90,seed))
