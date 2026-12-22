# What a hybrid authority signature costs to check (Story 23.2, D-844), measured 2026-12-05

`[MEASURED]` unless marked. `[CANDIDATE]`; nothing clears I-9. The rule is `docs/mechanisms.md` §1.5. Nothing on the chain
uses the scheme yet.

## How to run it

The program is `node/base_layer/core/examples/hybrid_verify_bench.rs`. It times the node's own `HybridStrict`, one thread.

```bash
cd node
cargo build --release --locked -p tari_core --example hybrid_verify_bench
taskset -c 2 ./target/release/examples/hybrid_verify_bench

# The same without the CPU's SHA instructions: sha2 0.11's software SHA-256 (the hash SLH-DSA-SHA2-128s runs on).
RUSTFLAGS='--cfg sha2_256_backend="soft"' CARGO_TARGET_DIR=/some/other/target \
  cargo build --release --locked -p tari_core --example hybrid_verify_bench
taskset -c 2 /some/other/target/release/examples/hybrid_verify_bench
```

(`LIBRARY_PATH` is the main machine's sqlite; the server uses the system one.)

## The machine

11th Gen Intel Core i5-1135G7 @ 2.40 GHz (`lscpu`), which has SHA-NI. A laptop on mains power, `powersave` governor,
load average between 1.7 and 6 during the runs (other processes were running). rustc 1.95.0, release profile.
64 signed messages, 2,000 samples a row, each check timed alone. `slh-dsa` 0.2.0, `ed25519-dalek` 2.2.0.

## Results (microseconds; two runs each, `run 1 / run 2`)

With SHA-NI:

| check | median | p99 |
|---|---|---|
| Ed25519 `verify_strict`, valid | 107 / 111 | 134 / 124 |
| Ed25519 refusal (decode the key, `verify_strict`) | 124 / 126 | 139 / 206 |
| **hybrid, VALID** | **572 / 613** | **690 / 782** |
| **SLH-DSA half alone, VALID** | **438 / 476** | **509 / 580** |
| **hybrid refusal, COPIED valid Ed25519 half + junk SLH-DSA half** (DW-1571) | **574 / 587** | **658 / 820** |
| hybrid refusal, wrong Ed25519 half | 120 / 118 | 139 / 148 |

Software SHA-256 (the same CPU; a stand-in for a CPU without SHA instructions):

| check | median | p99 |
|---|---|---|
| Ed25519 `verify_strict`, valid | 104 / 103 | 120 / 119 |
| Ed25519 refusal (decode the key, `verify_strict`) | 117 / 118 | 143 / 134 |
| **hybrid, VALID** | **1,912 / 1,914** | **2,199 / 2,741** |
| **SLH-DSA half alone, VALID** | **1,781 / 1,774** | **2,093 / 2,244** |
| **hybrid refusal, COPIED valid Ed25519 half + junk SLH-DSA half** | **1,900 / 1,905** | **2,151 / 2,308** |
| hybrid refusal, wrong Ed25519 half | 117 / 117 | 137 / 139 |

## What follows

- A junk signature with a wrong Ed25519 half costs what an Ed25519 refusal costs: SLH-DSA is not run.
- ⚠️ **A copied valid Ed25519 half with junk after it costs a whole SLH-DSA verify**, about 5 times an Ed25519 refusal with
  SHA-NI and about 16 times without. The Ed25519-first order does not bound this case (§1.5 "Order", DW-1571). The lane's
  budget and the identity checks must; both are Story 23.3's.
- What `ITEM_CHECK_COST_US` and `ITEM_GLOBAL_REFILL_PER_SEC` must become is written in their doc comment
  (`node/base_layer/core/src/agc_service/item_lane.rs`). Their values did not change in this story.

## What this does not show

- No machine without SHA instructions was measured: the software backend on a SHA-NI laptop core is a stand-in
  `[ESTIMATE]`. An older or smaller core (an ARM board, say) is slower and was not measured. Story 23.3 should measure on
  the server's i7-8700 before it freezes the price.
- One core, warm caches, no node around it.

## Story 23.3: ground junk, and the signature memory (measured 2026-12-06)

`[MEASURED]` on the same machine (i5-1135G7, SHA-NI, load 3 to 4, `taskset -c 2`), `GROUND_TRIES` as stated, 2,000 samples a row. The program now also
carries `mod ground`, a minimal FIPS 205 SLH-DSA-SHA2-128s verifier written for this bench (it must end at `PK.root` for a real signature, and the bench
asserts that before it grinds, so its walk agrees with the `slh-dsa` crate's).

### Ground junk (DW-1583)

SLH-DSA verification walks each WOTS+ chain from the signature's digit up to 15, so a layer whose message has small digits costs more hashes. The message of
hypertree layer j+1 is the root of layer j, and one free 16-byte node (the top authentication node of layer j; of FORS tree 0 for layer 0) is mapped to it by
ONE hash, so a forger searches each of the seven layers independently: `GROUND_TRIES` candidates a layer, keep the one with the most chain steps. The forger
needs only the public key and the digest, and copies the Ed25519 half from a published signature.

| | WOTS+ chain steps over the 7 layers (mean of 16 junk signatures) |
|---|---|
| random junk | 1,892 |
| ground, 2^16 tries a layer | 2,662 (**1.41x**) |
| ground, 2^20 tries a layer | 2,754 (**1.46x**) |
| a real signature | 1,875 to 1,980 |

The grinding saturates: 16 times the tries bought 3 % more steps. Story 23.2's attacker estimate (1.35x, 1.5x with more grinding) is confirmed by an
actual search and an actual timing.

Time to refuse a COPIED valid Ed25519 half over junk (median / p99, microseconds):

| | i5-1135G7, SHA-NI | i5-1135G7, software SHA-256 forced (a stand-in) | **i7-8700 (the server `server`, 3.2 GHz, NO SHA instructions), 2^18 tries** |
|---|---|---|---|
| random junk | 564 / 632 | 1,898 / 2,267 | 590 / 686 |
| **ground junk** | **719 / 795** (2^16 tries) | **2,526 / 3,381** (2^16 tries) | **801 / 919** |
| ground / random | 1.28x | 1.33x | 1.36x |
| a valid hybrid check | 569 / 651 | 1,909 / 2,126 | 597 / 691 |
| (2^20 tries, a separate earlier run) | 772 / 899, against 604 / 792 for random in the same run | not run | not run |

⚠️ **The forced-software build overstated a CPU without SHA instructions by 3x.** `sha2` 0.11's `sha2_256_backend="soft"` is its plainest software
implementation; a real CPU without SHA-NI runs the crate's own faster fallback. The same binary on the server's i7-8700 (copied there, no flag; `lscpu` shows no
`sha_ni`) verifies a valid hybrid signature in 0.60 ms, not 1.9 ms: its SLH-DSA half alone is 0.56 ms. Story 23.2's "about 16 times an Ed25519 refusal
without SHA instructions" was the stand-in's figure.
### What the lane's price must be

`ITEM_CHECK_COST_US` stays **3,000** `[ESTIMATE]`. On the real CPU without SHA instructions it is 3.7 times the worst median (0.80 ms, the server's i7-8700); it
covers the MEDIAN of the pessimistic stand-in (2.5 ms, software SHA-256 forced on the laptop) with 18 % to spare. ⚠️ It does NOT cover that stand-in's p99
(3.4 ms), and a 2^20-try grind on it only to about 2.6 ms: the budget is a rate (33 a second
is 99 ms of a core a second), an average, so a single slow check is paid back by the others, and a forger who grinds spends the grinding (about 7 s of a core
for one junk signature here, in this unoptimised bench) to cost the node 1.3 times what random junk costs. No machine slower than this laptop core was
measured; an ARM board needs the figure measured again before it carries a lane. `docs/mechanisms.md` §1.5 "Order" is unchanged.

### The signature memory (DW-1577)

`authority_sig::verify_remembered` (a bounded, process-memory table of 4,096 `(key, digest, signature)` triples that PASSED, `circuits/plonk/REGISTRY.md`
§2's `agc-verified-signature-v1`; a refusal is never remembered). Per check, 64 distinct valid signatures:

| | a full verification (a miss) | a remembered one (a hit) |
|---|---|---|
| i5-1135G7, SHA-NI | 603 us | 29 us |
| i5-1135G7, software SHA-256 forced | 1,951 us | 23 us |
| i7-8700, no SHA instructions | 666 us | 8 us |

DW-1577's premise was a lane of 512 items re-judged after every block, "about 1 s of a core without SHA instructions". Measured, that arithmetic holds (999 ms
without the memory, 12 ms with it, software SHA-256; 309 ms and 15 ms with SHA-NI), **but the lane cannot hold 512 hybrid items**: an award is 8,041 bytes and the
lane's byte cap (`LANE_MAX_BYTES`, four floor blocks, 131,072 B) stops it near 16. A lane full of hybrid items re-judged WITHOUT the memory is **9.7 ms
(SHA-NI; 10.7 ms on the i7-8700) to 31 ms (software SHA-256 forced)** a block; with the memory **0.1 to 0.5 ms** (the 8 to 29 us is the Blake2b over the 8 KB
signature, not the lookup). The memory therefore removes about 10 to 30 ms of a core after every block; `story_23_3_revalidation_after_a_block_verifies_no_signature_twice` shows the
SLH-DSA verification count stays at zero through a re-judge.

## What this still does not show

- No machine slower than the i5-1135G7 and the i7-8700 was measured (an ARM board, say). The i7-8700 run used the laptop's binary copied over (`scp`): the same
  code on a CPU with no SHA instructions, not a rebuild there.
- One core, warm caches, no node around it.
