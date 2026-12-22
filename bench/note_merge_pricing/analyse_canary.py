#!/usr/bin/env python3
"""Which words of AGC's real proof carry nothing? Reads the committed canary (12 public words, then the D-33 wire proof at log n 13)
and the committed vk. Layout: proof-codec/src/lib.rs `layout`. Prints the all-zero scalar words and the vk's identity commitments."""
import pathlib
root = pathlib.Path(__file__).resolve().parents[2] / "circuits/payment/vk"
c = (root / "agc_payment.canary").read_bytes()[12 * 32:]
vk = (root / "agc_payment.vk").read_bytes()
evals_at = (10 + 1 + 9 * 13) * 32  # 10 compressed points, libra sum, 9 x log n sumcheck words
evals = [c[evals_at + i * 32 : evals_at + (i + 1) * 32] for i in range(42)]
zero = [i for i, w in enumerate(evals) if w == bytes(32)]
pts = [vk[96 + i * 64 : 96 + (i + 1) * 64] for i in range((len(vk) - 96) // 64)]
ident = [i for i, p in enumerate(pts) if p == bytes(64)]
print(f"proof {len(c)} B; zero sumcheck evaluations {zero} = {len(zero) * 32} B")
print(f"vk identity commitments {ident}; evaluation index = commitment index + 1: {[i + 1 for i in ident] == zero}")
