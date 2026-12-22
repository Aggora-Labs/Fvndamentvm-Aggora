from sim import *
H0=100_000.0
print("orphan-mode (pool wins every block; needs f>0.5 to hold a private chain). first_h = honest wait for next block (h).")
print("hashes spent by pool expressed as hours of the HONEST network's own output (pool_hash/(H0*3600)); 'honest cost' = same blocks at launch difficulty")
print("phase  first_h   recover_to_<2min_h   f=.6:pool_h hashes_in_honest_h | f=.9 pool_h | f=.99 pool_h")
for ph in range(60,97,3):
    out=[]
    base=None
    for f in (0.6,0.9,0.99):
        r=attack(f,ph,1,H0,"exact",True)
        out.append(r)
        if base is None: base=r
    rec,n=recover(out[0]['c'],H0)
    hh=lambda r: r['pool_hash']/(H0*3600)
    print("%3d  %9.2f  %12.1f (%d blk)   %9.2f %9.1f | %8.2f %9.1f | %8.2f %9.1f   [honest 'price' of these blocks at 6e6/blk: %.2f honest-hours]"%(
        ph,base['first_h'],rec,n,out[0]['pool_h'],hh(out[0]),out[1]['pool_h'],hh(out[1]),out[2]['pool_h'],hh(out[2]),ph*6e6/(H0*3600)))
