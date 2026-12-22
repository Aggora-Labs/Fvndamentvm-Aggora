exec(open(__import__('os').path.join(__import__('os').path.dirname(__import__('os').path.abspath(__file__)), 'sim.py')).read().split('print("DW-1912')[0])
def ph(rule,drop,phase,tau=3600):
    c=Chain(rule,tau); hi=BASE*drop; s=0
    for _ in range(phase): s+=c.block(hi)
    return phase/s  # blocks per hash up to the factor hi
for drop,phase in [(1000,90),(10000,180),(100,30)]:
    r0=ph('lwma',drop,phase)
    print(drop,phase,[(tau,round(ph('asert',drop,phase,tau)/r0,2)) for tau in (1800,3600,7200)])
