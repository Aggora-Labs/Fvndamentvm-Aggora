import random, statistics
exec(open(__import__('os').path.join(__import__('os').path.dirname(__import__('os').path.abspath(__file__)), 'sim.py')).read().split('print("DW-1912')[0])
def run(share,phase,seed,rule='lwma',tau=3600):
    r=random.Random(seed); c=Chain(rule,tau)
    pool=BASE*share/(1-share); tot=BASE+pool
    for _ in range(phase):
        D=c.diff(); c.clock+=D/tot
        want=0 if r.random()<share else int(c.clock)
        c.d.append(D); c.publish(want)
    return c.diff()/(tot*T)
print("share phase | median, p90, max of difficulty / equilibrium of all hashrate (20 seeds)")
for share in (0.9,0.95,0.97,0.98,0.99,0.995):
    for phase in (60,90,120,180):
        v=sorted(run(share,phase,s) for s in range(20))
        print(share,phase,round(v[10],2),round(v[18],1),round(v[-1],1))
print("ASERT tau=3600, max over equilibrium:")
for share in (0.99,0.995):
    for phase in (90,180,360):
        v=sorted(run(share,phase,s,'asert',3600) for s in range(20)); print(share,phase,round(v[-1],3))
