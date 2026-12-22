import random, math, statistics
T=60; N=90; CAP=6*T; FLOOR=600000; BASE=1e5; D0=int(BASE*T)  # 6e6
FTL=240
def median(v):
    s=sorted(v); n=len(s)
    return s[n//2] if n%2 else (s[n//2-1]+s[n//2])//2
class Chain:
    def __init__(s, rule, tau=3600):
        s.rule=rule; s.tau=tau
        s.clock=1_000_000.0
        s.st=[]; s.d=[]
        for i in range(N+12):
            s.st.append(int(s.clock)-(N+12-i)*T); s.d.append(D0)
        s.h0=len(s.st)-1; s.t0=s.st[-1]; s.anchorD=D0
    def lwma(s):
        st=s.st[-(N+1):]; d=s.d[-(N+1):]
        n=len(st)-1; ave=sum(d[1:])//n
        prev=st[0]; w=0
        for i,x in enumerate(st[1:]):
            this=x if x>prev else prev+1
            w+=min(this-prev,CAP)*(i+1); prev=this
        k=n*(n+1)*T//2
        return max(FLOOR, ave*k//w)
    def asert(s):
        h=len(s.st)-1
        e=(T*(h-s.h0)-(s.st[-1]-s.t0))/s.tau
        return max(FLOOR,int(s.anchorD*2**min(e,60)))
    def diff(s): return s.lwma() if s.rule=='lwma' else s.asert()
    def publish(s,want):
        med=median(s.st[-11:])+1
        ts=min(max(want,med),int(s.clock)+FTL)
        s.st.append(ts)
    def block(s,hr,stampmode='true'):
        D=s.diff(); s.clock+=D/hr
        want=int(s.clock) if stampmode=='true' else (0 if stampmode=='med' else int(s.clock)+FTL)
        s.d.append(D); s.publish(want); return D
def dw1912(rule,seed,tau=3600,drop=100,phase=90):
    r=random.Random(seed); c=Chain(rule,tau)
    pool=BASE*(drop-1); tot=BASE*drop
    for _ in range(phase):
        D=c.diff(); c.clock+=D/tot
        poolwins = r.random()< (pool/tot)
        want=0 if poolwins else int(c.clock)
        c.d.append(D); c.publish(want)
    left=c.clock; D=c.diff()
    return D/(BASE*T*drop), D/BASE/3600  # over equilibrium, hours for next honest block (exact)
def hop(rule,drop,phase,tau=3600):
    c=Chain(rule,tau); hi=BASE*drop; t0=c.clock; h0=len(c.st)
    for _ in range(phase):
        c.block(hi)
    gain_blocks=len(c.st)-h0-(c.clock-t0)/T
    left=c.clock; D=c.diff()
    c.block(BASE); first=(c.clock-left)/3600
    return first, gain_blocks
print("DW-1912 (99x pool, 90 blocks median+1), 5 winner seeds: (difficulty / pool equilibrium, hours of next honest block)")
for rule,tau in [('lwma',0),('asert',1800),('asert',3600),('asert',7200)]:
    print(rule,tau,[ (round(a,2),round(b,2)) for a,b in (dw1912(rule,s,tau) for s in (11,1,2,3,42))])
print("true-stamp hop: (first block hours, blocks over schedule during pool phase)")
for drop,ph in [(1000,90),(1000,180),(10000,90),(10000,180)]:
    for rule,tau in [('lwma',0),('asert',1800),('asert',3600),('asert',7200)]:
        a,b=hop(rule,drop,ph,tau); print(drop,ph,rule,tau,round(a,2),round(b,1))
# liars: share p stamps the limit on every block it finds; exact solve; mean block time
def liars(rule,p,tau=3600,n=60000,seed=5):
    r=random.Random(seed); c=Chain(rule,tau); t0=c.clock; h0=len(c.st)
    for _ in range(n):
        D=c.diff(); c.clock+=D/BASE
        lie=r.random()<p
        c.d.append(D); c.publish(int(c.clock)+FTL if lie else int(c.clock))
    return (c.clock-t0)/n
print("limit-stamp liars, mean block s")
for p in (0.1,0.33,1.0):
    print(p,[ (rule,tau,round(liars(rule,p,tau),2)) for rule,tau in [('lwma',0),('asert',3600)]])
