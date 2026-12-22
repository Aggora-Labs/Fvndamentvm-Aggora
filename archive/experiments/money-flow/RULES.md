# The test chain's rules — one definition, three implementations

> ⚠️ **15,000 below is this test's UNIFORM city count (2026-09-18), not the chain's roster.** AGC's genesis roster is
> **28,414 cities** (D-808, `Resources/city-zone-roster.csv`; 28,536 under D-806); the simulator's `--roster` mode assigns wallets to those
> cities by population, which these uniform rules do not describe.

**What this tests (founder, 2026-09-18):** money flowing from users' wallets to the cities they
belong to, with wallets assigned to cities at random, **from a handful of users up to one
billion**, on **both Noir and Aleo**, before anything else is discussed.

**Three implementations follow these rules exactly:**
- **`sim/`** (Rust): the rules at scale, 1M → 1B wallets, no proofs. Uses
  `reference/phase1-math` for the arithmetic, so it cannot drift from the spec.
- **`noir/`**: a real chain. Wallets prove every payment in Noir; a node verifies each proof,
  keeps the note tree and nullifiers, and credits cities.
- **`aleo/`**: a real Leo program on a local Aleo chain. Real accounts and records; the
  chain's own `finalize` credits cities.

⛔ **The test that matters:** with the same seed and the same wallet count, **all three must
produce identical per-city counters, to the unit.** Any difference means one of them
implements a different rule.

## Constants

| | |
|---|---|
| cities | **15,000** |
| starting balance | **1,000 AGC** per wallet = `1_000_000_000_000` units (9 decimals) |
| demurrage | **flat 995/1000 per epoch, flooring at every step, scale 2^64**; `owed` is the **minimum** integer with `owed·2^64 ≥ a·(2^64 − k(age))` (`docs/design.md` §4.1) |
| seed | `SEED = 20260918` unless stated |

## Randomness — deterministic, identical everywhere

```
mix64(x):                               // splitmix64 finalizer, wrapping u64 arithmetic
    z = x + 0x9E3779B97F4A7C15
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9
    z = (z ^ (z >> 27)) * 0x94D049BB133111EB
    return z ^ (z >> 31)

rnd(tag, x) = mix64(mix64(SEED ^ tag) ^ x)
```

- **A wallet's city:** `city(w) = rnd(1, w) mod 15000`. Assigned at random, and never stored,
  so a billion wallets cost no memory to assign.

## The chain

- **Genesis:** every wallet `w` holds one note: `amount = 1,000 AGC`, `stamp = 0`.
- **Epochs `e = 1, 2, …, E`.** In each epoch, **every wallet in order `w = 0 … N−1`** does:
  1. Take its **oldest** note (first-in, first-out), **if that note's `stamp < e`**. A note
     created during epoch `e` is stamped `e` and is not spendable until `e + 1`. If the wallet
     has no such note, it does nothing this epoch.
  2. `age = e − stamp`, `k = K(age)`, `owed = owed(amount, k)`, `spendable = amount − owed`.
  3. `r = rnd(2, (e << 40) | w)`.
     `pct = 10 + (r mod 81)` → the payment is `v = floor(spendable · pct / 100)`, and
     `change = spendable − v`.
     `recipient = base + (rnd(3, r) mod S)`; if that is `w` itself, then
     `recipient = base + ((w − base + 1) mod S)`.
  4. **`city_in[city(w)] += owed`.**
  5. Create note `(v, stamp e)` for the recipient, then `(change, stamp e)` for `w`, appended
     to the back of each wallet's queue in that order.
- **Shards:** `S = min(N, 10,000,000)` and `base = S · floor(w / S)`. Recipients are drawn
  within the payer's shard, which keeps a billion-wallet run within memory. **Cities are
  global:** every shard pays into the same 15,000 cities. Below 10M wallets there is one
  shard and this rule changes nothing.

## Checks, after every epoch

- **Conservation, exact:** `Σ notes + Σ city_in == N × 1,000 AGC`.
- **Accounting, exact:** `Σ city_in == Σ owed over every spend`.
- **Cross-implementation, exact:** the per-city vector `city_in[0 … 14999]` is identical
  across `sim/`, `noir/` and `aleo/` for the same `N`, `E` and `SEED`. It is compared in full,
  and also as a digest: `digest = fold(0, c = 0 … 14999: mix64(digest ^ mix64(c) ^ city_in[c]))`
  over the low 64 bits of each counter.
