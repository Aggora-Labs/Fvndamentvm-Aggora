exec(open(__import__('os').path.join(__import__('os').path.dirname(__import__('os').path.abspath(__file__)), 'sim.py')).read().split('print("DW-1912')[0])
def dr10(rule,drop,tau=3600):
    c=Chain(rule,tau); hi=BASE*drop
    for _ in range(400): c.block(hi)       # settled at pool strength
    left=c.clock; first=None; n=0
    while c.diff()/BASE>=120:
        c.block(BASE); n+=1
        if n==1: first=(c.clock-left)/3600
        if n>200000: break
    return round(first,1), round((c.clock-left)/3600,1), n
for drop in (100,1000):
    print(drop,[(r,tau,dr10(r,drop,tau)) for r,tau in [('lwma',0),('asert',3600),('asert',14400)]])
