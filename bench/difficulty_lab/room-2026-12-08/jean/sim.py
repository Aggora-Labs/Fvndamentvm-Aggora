#!/usr/bin/env python3
"""Jean's own re-implementation of the node's difficulty rule (lwma_diff.rs raw_difficulty + target_difficulty_window clamp +
calc_median_timestamp + median/FTL header checks), written from the Rust source, no lab code.
Constants (AGC mainnet, consensus_constants.rs): window 90, target 60, FTL 240, median count 11, min diff 600000, max u64::MAX,
backoff disabled (POW_BACKOFF_DISABLED = 1 => adjusted == target, modifier 1)."""
import random, math, sys
W=90; T=60; FTL=240; MC=11; MIN=600_000; MAX=(1<<64)-1; BO=32; RATIO=6
MAXBT=T*RATIO*BO
def lwma(entries):            # entries: list of (ts, diff), oldest first, at most W+1
    if len(entries)<=1: return None
    n=len(entries)-1
    ave=sum(d for _,d in entries[1:])//n
    prev=entries[0][0]; wt=0
    for i,(ts,d) in enumerate(entries[1:]):
        this=ts if ts>prev else prev+1
        raw=min(this-prev, MAXBT*BO)
        prev=this
        sc=min(raw*BO, MAXBT)         # adjusted==target so raw*32*target/target
        wt+=sc*(i+1)
    k=n*(n+1)*T*BO//2
    t=ave*k//wt
    t=min(t,MAX)
    return t
def next_diff(entries):
    d=lwma(entries[-(W+1):])
    if d is None or d<1: d=MIN
    return max(MIN,min(MAX,d))
def median(stamps):
    v=sorted(stamps[-MC:]); m=len(v)
    return v[m//2] if m%2 else (v[m//2-1]+v[m//2])//2
class Chain:
    def __init__(s,H0,seed):
        s.H0=H0; s.rng=random.Random(seed); s.clock=1_000_000.0
        s.e=[(int(s.clock),MIN)]
        d=max(MIN,int(H0*T))
        for _ in range(W+10):
            s.clock+=T; s.e.append((int(s.clock),d))
    def D(s): return next_diff(s.e)
    def publish(s,d,want):
        st=[x[0] for x in s.e]
        lo=median(st)+1; hi=int(s.clock)+FTL
        ts=max(want,lo)
        if ts>hi: ts=hi      # lab convention (node would refuse until clock moves)
        s.e.append((ts,d)); s.e=s.e[-(W+30):]
        return ts
def attack(f,phase,seed,H0=100_000.0,mode="exact",orphan=False,honest_stamp="true"):
    """pool = fraction f of ALL hashrate (total=H0/(1-f)); stamps median+1 for `phase` blocks; then leaves.
    orphan: pool (needs f>0.5) discards every honest block (private chain) -> pool wins all, time = D/H_pool."""
    c=Chain(H0,seed); tot=H0/(1-f); t0=c.clock; pool_hash=0.0; pool_blocks=0; honest_wins=0
    for _ in range(phase):
        D=c.D()
        if orphan: rate=tot*f; pw=True
        else: rate=tot; pw=c.rng.random()<f
        dt=D/rate*(1.0 if mode=="exact" else c.rng.expovariate(1.0))
        c.clock+=dt
        st=[x[0] for x in c.e]
        if pw:
            c.publish(D,0); pool_blocks+=1
        else:
            c.publish(D,int(c.clock)); honest_wins+=1
        pool_hash+=tot*f*dt   # hashes pool spent
    pool_time=c.clock-t0
    Dn=c.D(); first=Dn/H0     # honest only, expected (exact) wait
    return dict(pool_h=pool_time/3600,Dn=Dn,over=Dn/(H0*T),first_h=first/3600,honest_wins=honest_wins,
                pool_hash=pool_hash, pool_blocks=pool_blocks,c=c)
def recover(c,H0,mode="exact",limit=20000):
    """honest only (true stamps) until next block would take <=120 s; returns hours"""
    t0=c.clock; n=0
    while c.D()/H0>120 and n<limit:
        D=c.D(); c.clock+=D/H0; c.publish(D,int(c.clock)); n+=1
    return (c.clock-t0)/3600,n
if __name__=="__main__":
    H0=100_000.0
    print("sanity: settled chain difficulty ->", Chain(H0,1).D(), "expect", int(H0*T))
    # true-stamp control: same 99% pool stamping the true time
    for seed in (11,1,2,3,42):
        r=attack(0.99,90,seed); print("f=.99 ph=90 median+1 seed",seed,"pool_h %.1f over %.1f first_h %.1f honest_wins %d"%(r['pool_h'],r['over'],r['first_h'],r['honest_wins']))
    r=attack(0.99,90,1,orphan=True); print("orphan mode f=.99 ph=90: pool_h %.1f over %.0f first_h %.0f (=%.0f days)"%(r['pool_h'],r['over'],r['first_h'],r['first_h']/24))
