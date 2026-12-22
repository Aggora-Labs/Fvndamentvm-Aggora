#!/usr/bin/env python3
# Story 19.12 (D-834), deliverable A: the one-off that rebuilt the RandomX input (the "hashing blob") of Monero MAINNET block 2375600 for
# node/base_layer/core/tests/data/story_19_12/randomx_vectors.tsv, from the fields node/base_layer/core/src/proof_of_work/monero_rx/merkle_tree.rs's
# own test `check_tree_hash_against_mainnet_block` uses: the header (major 14, minor 14, timestamp 1622783559, prev_id, nonce 16657), the Keccak-256
# tree hash of its 13 transaction hashes, and the count. Pure Python (its own Keccak-256, checked against the empty-string answer); no dependency.
# It prints the blob as hex; the expected RandomX hash is the test's (53f98764...). Kept as it was run on 2026-12-09.
#   python3 testnet/tools/story_19_12_rebuild_mainnet_blob.py
import struct
M=(1<<64)-1
RC=[0x1,0x8082,0x800000000000808a,0x8000000080008000,0x808b,0x80000001,0x8000000080008081,0x8000000000008009,0x8a,0x88,0x80008009,0x8000000a,0x8000808b,0x800000000000008b,0x8000000000008089,0x8000000000008003,0x8000000000008002,0x8000000000000080,0x800a,0x800000008000000a,0x8000000080008081,0x8000000000008080,0x80000001,0x8000000080008008]
R=[[0,36,3,41,18],[1,44,10,45,2],[62,6,43,15,61],[28,55,25,21,56],[27,20,39,8,14]]
def rol(x,n): n%=64; return ((x<<n)|(x>>(64-n)))&M if n else x
def f(A):
    for rc in RC:
        C=[A[x][0]^A[x][1]^A[x][2]^A[x][3]^A[x][4] for x in range(5)]
        D=[C[(x-1)%5]^rol(C[(x+1)%5],1) for x in range(5)]
        A=[[A[x][y]^D[x] for y in range(5)] for x in range(5)]
        B=[[0]*5 for _ in range(5)]
        for x in range(5):
            for y in range(5): B[y][(2*x+3*y)%5]=rol(A[x][y],R[x][y])
        A=[[B[x][y]^((~B[(x+1)%5][y])&B[(x+2)%5][y]) for y in range(5)] for x in range(5)]
        A[0][0]^=rc
    return A
def keccak256(d):
    rate=136; d=bytearray(d); d.append(1)
    while len(d)%rate: d.append(0)
    d[-1]|=0x80
    A=[[0]*5 for _ in range(5)]
    for o in range(0,len(d),rate):
        for i in range(rate//8):
            A[i%5][i//5]^=struct.unpack('<Q',d[o+8*i:o+8*i+8])[0]
        A=f(A)
    out=b''.join(struct.pack('<Q',A[i%5][i//5]) for i in range(4))
    return out
assert keccak256(b'').hex()=='c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470'
def tree_hash(h):
    n=len(h)
    if n==1: return h[0]
    if n==2: return keccak256(h[0]+h[1])
    cnt=1
    while cnt*2<n: cnt*=2
    ints=h[:2*cnt-n]
    i=2*cnt-n
    while len(ints)<cnt:
        ints.append(keccak256(h[i]+h[i+1])); i+=2
    while cnt>2:
        cnt//=2
        ints=[keccak256(ints[2*k]+ints[2*k+1]) for k in range(cnt)]
    return keccak256(ints[0]+ints[1])
def vi(n):
    o=b''
    while n>=0x80: o+=bytes([n&0x7f|0x80]); n>>=7
    return o+bytes([n])
txs="""d96756959949db23764592fea0bfe88c790e1fd131dabb676948b343aa9ecc24
77d1a87df131c36da4832a7ec382db9b8fe947576a60ec82cc1c66a220f6ee42
c723329b1036e4e05313c6ec3bdda3a2e1ab4db17661cad1a6a33512d9b86bcd
5d863b3d275bacd46dbe8a5f3edce86f88cbc01232bd2788b6f44684076ef8a8
16d945de6c96ea7f986b6c70ad373a9203a1ddd1c5d12effc3c69b8648826deb
ccec8f06c5bab1b87bb9af1a3cba94304f87dc037e03b5d2a00406d399316ff7
c8d52ed0712f0725531f8f72da029201b71e9e215884015f7050dde5f33269e7
4360ba7fe3872fa8bbc9655486a02738ee000d0c48bda84a15d4730fea178519
3c8c6b54dcffc75abff89d604ebf1e216bfcb2844b9720ab6040e8e49ae9743c
6dc19de81e509fba200b652fbdde8fe2aeb99bb9b17e0af79d0c682dff194e08
3ef031981bc4e2375eebd034ffda4e9e89936962ad2c94cfcc3e6d4cfa8a2e8c
9e4b865ebe51dcc9cfb09a9b81e354b8f423c59c902d5a866919f053bfbc374e
fa58575f7d1d377709f1621fac98c758860ca6dc5f2262be9ce5fd131c370d1a""".split()
th=[bytes.fromhex(x) for x in txs]
blob=vi(14)+vi(14)+vi(1622783559)+bytes.fromhex("fd3ce7d80ec86167f74e52cacc0eb8bd8c9e674786fc2cbbaee5879eab906986")+struct.pack('<I',16657)+tree_hash(th)+vi(13)
print(blob.hex())
