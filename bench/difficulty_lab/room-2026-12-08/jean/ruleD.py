# Back-of-envelope with my sim: does a stamp-gap discount (candidate r3, D = W*G/g when g>G, G=6T=360s; lab's stamp_discount) bound DW-1912's first wait?
from sim import *
import math
H0=100_000.0; G=360
print("99% pool (orphan/private), median+1 stamps, then leaves. honest first block under today's rule vs r3_g6 (honest stamps true time):")
for ph in (90,120,150,200):
    r=attack(0.99,ph,1,H0,"exact",True); c=r['c']; W=r['Dn']
    if W>=MAX: print(ph,"today's rule: difficulty saturated at u64::MAX -> honest wait %.3g h (%.1f years at 100 kH/s)"%(MAX/H0/3600,MAX/H0/3.15e7))
    lag=c.clock-c.e[-1][0]
    # solve t = D(g)/H0 with g = lag + t, D = max(MIN, W*G/g)
    lo,hi=0.0,1e12
    for _ in range(200):
        t=(lo+hi)/2; g=lag+t; D=max(MIN,W*G/g)
        if D/H0>t: lo=t
        else: hi=t
    print("ph %3d: today %.4g h | stamp lag %.3g h | r3_g6 first wait %.2f h  (pool multiple 99x of honest)"%(ph,W/H0/3600,lag/3600,lo/3600))
