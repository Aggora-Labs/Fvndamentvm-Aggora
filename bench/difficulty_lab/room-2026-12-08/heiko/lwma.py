import random, sys
T=60; N=90; CAP=6*T; MIN=600000; FTL=240; MED=11
def lwma(win):  # win: list of (stamp, diff), len up to N+1
    if len(win)<=1: return None
    n=len(win)-1
    ave=sum(d for _,d in win[1:])//n
    prev=win[0][0]; w=0
    for i,(ts,d) in enumerate(win[1:]):
        this=ts if ts>prev else prev+1
        st=min(this-prev,CAP); prev=this
        w+=st*(i+1)
    k=n*(n+1)*T//2
    return ave*k//w
def median(st):
    s=sorted(st[-MED:]); n=len(s)
    return s[n//2] if n%2 else (s[n//2-1]+s[n//2])//2
def run(share, phase, seed, pool_stamp='med1'):
    rnd=random.Random(seed)
    base=1e5; clock=1e9
    stamps=[]; win=[]; D=6_000_000
    def pub(st,d):
        stamps.append(st); win.append((st,d))
        if len(win)>N+1: win.pop(0)
    for i in range(130):
        pub(int(clock),D); clock+=60
    def nextD():
        d=lwma(win); 
        return max(MIN, d if d else MIN)
    drop=share
    tot=base*drop
    for b in range(phase):
        D=nextD(); dt=D/tot; clock+=dt
        pool = rnd.random()<(drop-1)/drop
        m=median(stamps)+1
        if pool: st=m
        else: st=max(int(clock),m)
        pub(st,D)
    left=clock; D=nextD()
    return (clock-1e9)/3600, D/(base*drop*T), D/base/3600
if __name__=="__main__":
    for drop,ph in [(10,90),(100,60),(100,90),(100,120)]:
        for seed in [11,1,2,3,42]:
            print(drop,ph,seed,["%.3g"%x for x in run(drop,ph,seed)])
