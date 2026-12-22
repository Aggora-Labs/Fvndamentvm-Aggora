# Times Poseidon2Hash calls to a `bb msgpack run` child over a pipe, as chain_storage/poseidon2.rs makes them.
import msgpack, struct, subprocess, time, os, sys
env = dict(os.environ, HARDWARE_CONCURRENCY="1")
p = subprocess.Popen(["bb", "msgpack", "run"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env)
def call(inputs):
    req = msgpack.packb([["Poseidon2Hash", {"inputs": inputs}]], use_bin_type=True)
    p.stdin.write(struct.pack("<I", len(req)) + req); p.stdin.flush()
    n = struct.unpack("<I", p.stdout.read(4))[0]
    return msgpack.unpackb(p.stdout.read(n), raw=False)
def f(x): return x.to_bytes(32, "big")
tag = int.from_bytes(b"AGC/v1/node", "big")
r = call([f(tag), f(6), f(7)])
print("known answer:", r)
N = int(sys.argv[1]) if len(sys.argv) > 1 else 20000
cur = f(1)
for rep in range(3):
    t = time.perf_counter()
    for i in range(N):
        resp = call([f(tag), cur, f(i)])
    dt = time.perf_counter() - t
    print(f"run {rep}: {N} hashes in {dt:.3f}s = {dt/N*1e6:.1f} us/hash")
p.stdin.close(); p.wait()
