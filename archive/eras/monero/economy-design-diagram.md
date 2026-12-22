# AggoraCoin — how the economy works

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **Same as `Economics-checks.md`: the shape survives, block-reward figures are void.** §2.1's second table was already flagged pre-Fire on 2026-08-28.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> **What this is.** The economic blueprint: every value flow on one page, the
> gates a city treasury must pass before anything leaves it, and the constants.
>
> Previously this lived only as a private Claude artifact that nobody but the
> author could open. It is reproduced here so the repository is self-contained
> and the figures are versioned with the code they describe.
>
> **Status:** derived from [`architecture.md`](architecture.md),
> [`city-treasury.md`](city-treasury.md), [`Purpose.md`](Purpose.md) and
> [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md). Those documents remain
> authoritative for detail; [`roadmap.md`](roadmap.md) is authoritative for what
> is actually built. Research-grade components remain unaudited and unimplemented.

**Money that decays, and a town that catches what falls.** Every AGC loses 0.5% a
month. That value does not vanish — it lands in the holder's own city treasury,
is spent on local work, and anything a city hoards drains back to the miners
securing the chain. This is the whole circuit.

---

## 1. The circuit

Three things create AGC and everything else only moves it. That distinction is
the single most important thing on this page, so the diagram encodes it in
colour: **gold** arrows add supply, **blue** arrows do not, and **red dashed** is
value that leaves and never returns.

```mermaid
flowchart TB
    EMISSION["<b>EMISSION</b><br/><i>17,592 → 600 AGC / block</i>"]
    MINERS["<b>MINERS</b><br/>secure the chain<br/>location unknowable"]
    HOLDERS["<b>HOLDERS</b><br/>wallets, each tagged<br/>to one city"]
    CITIES["<b>CITY TREASURIES</b><br/>~15,000, keyless<br/>no demurrage of their own"]
    EARTH["<b>EARTH</b><br/><i>a pipe, not a place</i>"]
    LOST["<b>LOST KEYS</b><br/>never pays demurrage again"]

    EMISSION -->|"100% of R + fees"| MINERS
    EMISSION -->|"X, split equally"| CITIES
    HOLDERS -->|"demurrage 5.838%/yr"| CITIES
    CITIES -->|"payouts for local work"| HOLDERS
    CITIES -->|"2%/yr of balance<br/>above the cap"| EARTH
    EARTH -->|"balance ÷ 262,800 per block"| MINERS
    MINERS -->|"miners hold AGC too"| HOLDERS
    HOLDERS -->|"fees"| MINERS
    HOLDERS -.->|"keys lost"| LOST

    linkStyle 0,1 stroke:#9A6A12,stroke-width:2px
    linkStyle 2,3,4,5,6,7 stroke:#245A78,stroke-width:2px
    linkStyle 8 stroke:#8E3527,stroke-width:2px

    style EMISSION fill:#F0E3C6,stroke:#9A6A12,stroke-width:2px,color:#17212B
    style LOST fill:#F0D9D3,stroke:#8E3527,stroke-width:2px,color:#17212B
    style EARTH stroke:#245A78,stroke-width:2px
```

| Legend | |
|---|---|
| Gold | creates new supply |
| Blue | moves existing value |
| Red, dashed | leaves permanently |

**The whole economy in one loop.** Value enters only at the top, circulates
between holders, their cities and the miners, and leaves only through lost keys.
Note that **miners are holders too** — a mining reward is ordinary AGC that pays
demurrage to whatever city that miner's wallet declares.

---

## 2. What actually creates money

> `architecture.md` §10.3 · §10.4

Three flows reach city treasuries and they are deliberately different in kind.
Confusing them is the easiest mistake to make about this design.

| Flow | What it is | New supply? |
|---|---|---|
| **Demurrage** | Coins moving from a city's own holders to its own fund. The Wörgl bargain. | no — a transfer |
| ~~**`s`** — bootstrap~~ | ⛔ **REMOVED 2026-08-21.** No share of the block reward is redirected. **Miners keep 100% of what they mine** — see `architecture.md` §10.3 | — | **no** |
| **`X`** — permanent, the [**Earth**](Earth-as-a-mechanism.md) mechanism | `157,680,000`/yr, split **equally** among qualifying cities — a village receives what a megacity receives. | **yes — the only one** ✅ *unconditional — the Foundation was removed from AGC, 2026-08-21* |

From year fifteen the rule is one sentence: *cities collectively receive what miners
receive.* Tail emission pays miners `157,680,000` a year, and `X` mints the same
amount for cities.

> **Why equal and not proportional.** The chain cannot see wealth or population
> and must never learn to. Qualification is a *threshold* — is this city active —
> never a ranking. The consequence is a deliberate gradient: with 1,000
> qualifying cities, a village of 1,000 people receives `157.68` AGC per resident
> per year against a megacity's `0.016`.

---

### 2.1 Long-run supply composition — where every AGC comes from

> ### ⛔ EVERY `X` FIGURE BELOW IS NOW **"AT `N` = 15,000"** — 2026-08-28
>
> **`X` is PER-CITY: a city's income is fixed at 10,512 AGC/yr and `X_total = 10,512 × N`,
> so it GROWS with the roster.** *Canonical:*
> [`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) **§0A.**
>
> ✅ **At `N = 15,000` every number in this section is exactly right and unchanged.**
> ⛔ **They are no longer constants.** At `N = 20,000`, `X` is **210,240,000/yr**, year-1000
> supply is **~393.6B rather than 341.05B**, ⛔ **and miners fall from 50.8% to 44.0% while
> Earth rises from 46.2% to 53.4%.** `[COMPUTED]`
>
> ⛔ **And §10.4's claim that `X` *"declines as a share of supply"* is no longer true under
> a growing roster.**

> Added 2026-08-21, after the Foundation was removed from AGC
> ([`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md)). Supply is now
> **miner emission + `X`**, with no third mint. Own derivation, block-by-block
> from the shipped formula at factor 21.

⚠️ **First, the number that is easy to get wrong.** `MONEY_SUPPLY` =
**18,446,744,074 AGC** is the ceiling the main curve *aims at*. It is **not**
what the curve mints. The flat 600 AGC/block tail floor intercepts the geometric
decay while **629,145,600 AGC (3.41%)** is still un-minted, so:

> **The main curve's actual lifetime output is `17,817,599,005 AGC` — 96.59% of
> the ceiling — and it is frozen there from year 15 forever.** The remaining
> 3.41% is minted later, by the tail. Full derivation:
> [`architecture.md`](architecture.md) §10.0.

> ⚠️ **Re-derived 2026-08-22 to include [`Fire`](Fire-as-a-mechanism-for-Foundation.md)**,
> the Foundation's mint (50,000,000 every five years, from year 1). Every main-curve,
> tail and `X` figure is **unchanged and reproduces exactly**; only the totals move, by
> exactly Fire. **AGC has three supply-creating mechanisms — Earth, Fire and miner
> emission. Water, Air and demurrage move existing coins.**

| Year | Main curve *(of 18.45B ceiling)* | Tail emission | `X` — [Earth](Earth-as-a-mechanism.md) | [Fire](Fire-as-a-mechanism-for-Foundation.md) | **Total minted** | **Tail %** |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 4,089,391,979 *(22.2%)* | 0 | 157,680,000 | 50,000,000 | 4,297,071,979 | 0.00% |
| 5 | 13,178,172,735 *(71.4%)* | 0 | 788,400,000 | 50,000,000 | 14,016,572,735 | 0.00% |
| 10 | 16,941,988,338 *(91.8%)* | 0 | 1,576,800,000 | 100,000,000 | 18,618,788,338 | 0.00% |
| 14 | 17,817,599,005 *(96.6%)* | 82,090,200 | 2,207,520,000 | 150,000,000 | 20,257,209,205 | 0.41% |
| **15** | **17,817,599,005 — FINAL** | 239,770,200 | 2,365,200,000 | 150,000,000 | 20,572,569,205 | 1.17% |
| 20 | 17,817,599,005 | 1,028,170,200 | 3,153,600,000 | 200,000,000 | 22,199,369,205 | 4.63% |
| 25 | 17,817,599,005 | 1,816,570,200 | 3,942,000,000 | 250,000,000 | 23,826,169,205 | 7.62% |
| 50 | 17,817,599,005 | 5,758,570,200 | 7,884,000,000 | 500,000,000 | 31,960,169,205 | 18.02% |
| 100 | 17,817,599,005 | 13,642,570,200 | 15,768,000,000 | 1,000,000,000 | 48,228,169,205 | 28.29% |
| 200 | 17,817,599,005 | 29,410,570,200 | 31,536,000,000 | 2,000,000,000 | 80,764,169,205 | 36.42% |
| 300 | 17,817,599,005 | 45,178,570,200 | 47,304,000,000 | 3,000,000,000 | 113,300,169,205 | 39.88% |
| 500 | 17,817,599,005 | 76,714,570,200 | 78,840,000,000 | 5,000,000,000 | 178,372,169,205 | 43.01% |
| 750 | 17,817,599,005 | 116,134,570,200 | 118,260,000,000 | 7,500,000,000 | 259,712,169,205 | 44.72% |
| **1000** | **17,817,599,005** | **155,554,570,200** | **157,680,000,000** | **10,000,000,000** | **341,052,169,205** | **45.61%** |

**Three things this table says that nothing else does:**

1. **The main curve is a one-time event.** It stops at year 15 and never moves
   again. Every AGC minted after that is tail or `X`.
2. ⚠️ **Tail overtakes the main curve in year 127** — *(corrected 2026-08-22; this
   read "around year 200", which was wrong by 73 years and predates Fire)*. The main
   curve's final 17,817,599,005 divided by a flat 157,680,000/yr is 113 years of tail,
   starting mid-year-14.
   **The asymptote is no longer exactly half.** Tail and `X` are both flat at
   `157,680,000`/yr and **Fire adds 10,000,000/yr on average**, so the three flat
   streams converge to **48.46% tail, 48.46% `X`, 3.07% Fire** — not 50/50.
3. ⚠️ **Miners keep the long-run majority, but by less than it looks and for a
   different reason.** *(Re-derived 2026-08-22 with Fire.)*
   **Minted directly to miners at year 1000: 50.83%** — main 5.22% + tail 45.61% —
   against `X`'s 46.23% and Fire's 2.93%. *(It read 52.37% before Fire was counted.)*
   📐 **But Fire's balance decays to miners too:** ~98.6% of everything Fire ever mints
   has reached them by year 1000 ([`Fire`](Fire-as-a-mechanism-for-Foundation.md) §1),
   so **where the money ends up, miners hold ≈53.7%.** The majority now rests on the
   one-time 17.82B **and** on Fire's residue, not on the main curve alone.

> ⛔ **CORRECTED 2026-08-28 — this table was PRE-FIRE and contradicted the prose above
> it.** Its columns summed to 100% over a **331.05B** total while the paragraph directly
> above totals **341.05B** with Fire counted. *The prose was re-derived on 2026-08-22;
> the table beneath it was not.* **Re-derived block-by-block and checked to sum to
> 100.00% in every column.** `[COMPUTED]`

| | Year 100 | Year 250 | Year 500 | Year 1000 |
|---|---:|---:|---:|---:|
| **Main curve** (miners, one-time) | 36.94% | 18.36% | 9.99% | **5.22%** |
| **Tail** (miners, flat forever) | 28.29% | 38.44% | 43.01% | **45.61%** |
| **`X`** (cities, flat forever) | 32.69% | 40.63% | 44.20% | **46.23%** |
| **[Fire](Fire-as-a-mechanism-for-Foundation.md)** (Foundation) | 2.07% | 2.58% | 2.80% | **2.93%** |
| *Total minted* | *48.23B* | *97.03B* | *178.37B* | *341.05B* |

⚠️ **Superseded figures, kept so the correction is auditable:** the pre-Fire row read
`37.73 / 28.89 / 33.39` at year 100 and `5.38 / 46.99 / 47.63` at year 1000, over a
331.05B total. 📐 **Same failure mode this corpus keeps producing: content updated, the
artifact beneath it left stale.**

> ⚠️ **For `G9`'s disclosure.** These are the numbers that sentence has to be
> written against. Before the Foundation was removed, year-1000 supply was
> **499.05B** with mining at **34.74%** — a minority. Removing it did not only
> delete a third of the supply; **it moved mining back into the majority.**

---

## 3. The core loop: demurrage

> `architecture.md` §3

Every output carries the epoch it was minted in. Each elapsed month multiplies
its value by `0.995`, and the difference is owed to the city named in that
output's tag. The debt settles when the coin is next spent or refreshed.

Since §3.5, the answer depends on whether the wallet refreshed. Refreshing at least
every **6** months keeps the `0.5%` step; going longer switches to `2%`/month from
month **7** onward.

> ⚠️ **RE-DERIVED 2026-08-28** — the surcharge window was widened **3 → 6** by the founder
> (`architecture.md` §3.5). **Every figure in the right-hand columns changed.** `[COMPUTED]`

| 100 AGC held for | Refreshed ≤ every 6 months | | Never refreshed | |
|---|---|---|---|---|
| | Spendable | To the city | Spendable | To the city |
| 1 month | `99.50` | `0.50` | `99.50` | `0.50` |
| 6 months | `97.04` | `2.96` | `97.04` | `2.96` |
| 1 year | `94.16` | `5.84` | **`85.96`** | **`14.04`** |
| 2 years | `88.67` | `11.33` | **`67.45`** | **`32.55`** |

The two columns are identical through month **6** and diverge after. At two years the
dormant holder has paid **2.9×** what the active one paid — ⚠️ **down from 3.1× at the
old 3-month boundary. The surcharge is deliberately weaker.**

**A coin is never destroyed**: there is no forfeiture and no losing everything.

> ⚠️ **Path-independence ended on 2026-08-15.** This section previously read *"it
> is path-independent — spending daily and holding for a year cost exactly the
> same."* That is no longer true. `architecture.md` §3.5's **dormancy surcharge**
> charges `2%`/month once an output has gone **6** months unrefreshed *(widened from 3 on
> 2026-08-28)*, so the total
> owed now depends on how often the holder acted, not only on elapsed time. Two
> holders with identical balances held for identical durations can owe different
> amounts.
>
> There is therefore also a **deadline**, in the sense that mattered to the old
> sentence: refresh within **6** months or the rate quadruples. Decided as a final
> order with the costs accepted — see §3.5.5 and §3.5.6. ⚠️ **Window widened 3 → 6 on
> 2026-08-28 to answer [J-16](deanonymization-review.md): a congested chain must not fine
> users for its own congestion.**

> ⚠️ **The one thing that escapes.** Demurrage is only ever collected *when a coin
> moves*. A coin whose key is lost can never move, so it never pays again — and no
> rule can reach it, because moving value out of an output requires the key. Lost
> coins are not a leak in the mechanism; they are permanently outside it.

> **Implementation note.** The `0.995` above is exposition. The consensus path is
> integer-only — the exact ratio 995/1000 at 1e18 fixed point, `spendable`
> floored. See `reference/demurrage-core/src/demurrage.rs`, and `AGENTS.md`.

---

## 4. The treasury has exactly two exits

> Figure 2 · `architecture.md` §7.7 · [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md)

Money enters a city treasury freely and unconditionally. Getting out is the
guarded part, and each exit has two conditions that must *both* hold.

```mermaid
flowchart LR
    DEM["demurrage"] --> T
    XS["X + s"] --> T
    T["<b>CITY TREASURY</b><br/>keyless — no one<br/>holds its key"]

    T --> GA{"<b>BOTH MUST HOLD</b><br/>20 members × 3 months' tenure<br/>5 of 8 drawn verifiers approve"}
    GA --> W["<b>WORKERS</b><br/>≤ 7 days"]

    T --> GB{"<b>BOTH MUST HOLD</b><br/>has ever paid someone<br/>holds &gt; 5 years of income"}
    GB --> E["<b>EARTH</b><br/>2%/yr"]

    linkStyle 0 stroke:#245A78,stroke-width:2px
    linkStyle 1 stroke:#9A6A12,stroke-width:2px
    linkStyle 2,3,4,5 stroke:#245A78,stroke-width:2px

    style T stroke:#17212B,stroke-width:2px
    style W fill:#D8E6EE,stroke:#245A78,stroke-width:2px,color:#17212B
    style E stroke:#245A78,stroke-width:2px
```

*If neither gate holds, the money simply sits.*

**Two exits, four conditions.** A city below quorum cannot pay anyone — and is
therefore also exempt from the drain, because its treasury filling up is a
**lock, not hoarding**. Draining a locked city would export its residents' money
rather than return it.

---

## 5. Air

> [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md)

Air stops a treasury becoming the one place value is safe forever. A city that
*can* spend and still sits on more than five years of its own income has the
excess drained at `2%` a year, paid out to miners over the following year.

**Air is not a city.** No members, no vote, no share of `X`, no key, and no
wallet may tag to it. It is a pipe, not a place — as a city it would hand the
largest pot in the system to whoever could assemble twenty accounts.

| Is this city drained? | |
|---|---|
| Spends everything it receives | **never** |
| Spends 20% of its treasury a year | **never** — that is 5 years of income, right at the cap |
| Spends 10% a year | yes — loses `8.3%` of income |
| Spends 5% a year | yes — loses `21.4%` of income |
| Below quorum, has never paid anyone | **never** — the gate is shut |

The pressure is gentle by design. A city that hoards deliberately keeps
everything for five years before a single unit is taken, and after fifteen years
of hoarding is still holding fourteen years of income.

> ⚠️ **What Air does not do.** It does not rescue a treasury captured by a
> faction. Someone who can already spend simply spends faster; someone holding it
> hostage is *helped*, because the hostage decays. It only makes a treasury less
> worth capturing. Stopping capture is a question of who is allowed to verify —
> and that lives on the social layer, not the chain.

---

## 6. The wall

> `architecture.md` §1.2 · §7.3

Nothing above works without a separation that the diagrams cannot show, because
it is an *absence*. The social layer decides who has earned money. The chain
decides where money goes. Neither learns the other's half.

- **Your wallet's city tag says where your demurrage goes, not where you live.**
  Nothing verifies residence, and nothing ever will — checking would rebuild the
  link the whole design exists to prevent.
- **Which means a hometown can be funded by everyone who ever left it.** A
  non-resident can pay into their village's treasury, join its community, and
  count toward its quorum.
- **Entitlement is signed blind.** Approval produces a credential over values the
  platform never sees, so it cannot know which coin on the chain is yours — not by
  policy, but by construction.

---

## 7. Easy to miss

- **Treasuries pay no demurrage themselves.** Demurrage attaches to a holder's
  city, and a treasury has no holder. Air is a separate mechanism with a
  separate justification — *exempt* and *untouched* are not the same thing.
- **Miners get no city allocation.** A mining reward belongs to that miner
  personally. `X` is minted *alongside* the block reward and costs miners nothing.
- **A city below quorum still collects.** It just cannot spend. Its treasury grows
  and waits — and its residents' holdings migrate into it at `5.838%` a year with
  no way back until quorum arrives. This is the sharpest unresolved problem in the
  design.
- **Only `X` grows the money supply.** Demurrage, the Air drain and fees all
  move existing coins. *(Previously this sentence also had to except `s`, which
  merely changed who received coins already being minted; `s` was removed
  2026-08-21, so `X` is now the sole addition without qualification.)*
- **The supply figure is inherited, not chosen.** `18,446,744,073` is exactly what
  fits in a 64-bit integer. Tail emission runs past it forever, so it is not a cap.

---

## 8. Constants

| Quantity | Value |
|---|---|
| Demurrage step | `0.5% / month → 5.8377% / yr` |
| Dormancy surcharge (§3.5) | `2% / month after 6 unrefreshed months` ⚠️ *widened 3 → 6, 2026-08-28* |
| Epoch | `21,600 blocks ≈ 30 days` |
| Publication window | `3,600 blocks ≈ 5 days` |
| First block reward | `17,592.18 AGC` *(factor 21, §10.5 — was 35,184.37 at Monero-default factor 20)* |
| Tail emission | `600 AGC / block · 157,680,000 / yr` |
| Minted in year one | `4,089,391,979 AGC — 22.2% of all AGC` *(was 7,272,224,111 / 39.4% at factor 20)* |
| Main curve ends | `year 15` *(was year 10 at factor 20 — `architecture.md` §10.5's canonical definition: the first 100%-tail year)*
| **Main curve's lifetime output** | **`17,817,599,005 AGC`** — 96.59% of the `MONEY_SUPPLY` ceiling, frozen from year 15 forever. ⚠️ **Not** 18.45B; the tail floor intercepts the curve with 629,145,600 AGC (3.41%) still un-minted (§2.1, `architecture.md` §10.0) |
| First block at the tail floor | `year 13.5` *(was year 8.1)* — a different, earlier moment; **not** "the curve ends" |
| `X` to cities | `157,680,000 / yr, divided equally` |
| Spending quorum | `20 members × 3 months' tenure` |
| Verifier threshold | `5 of 8 drawn` |
| Approval → paid in full | `≤ 7 days` |
| Air drain | `99,972 / 100,000 per window → 1.9961% / yr` |
| Air cap | `5 × trailing-12-epoch income` |
| Air payout | `balance ÷ 262,800 per block` |
| City roster | `~15,000, fixed (pop ≥ 40,000)` |

---

## 9. Still open

- **Cities that never reach quorum.** Their residents pay into a fund nobody can
  ever use, and the Air drain deliberately does not touch it. No good answer yet.
- ⛔ ~~**Sizing `s`.**~~ **MOOT — `s` was removed 2026-08-21.** Nothing to size. ⛔ **AND SO IS THAT — both constants were REMOVED 2026-08-22; Earth mints to every roster city unconditionally ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2). Nothing left to size.** ~~What survived was sizing `SUBSIDY_MIN_INFLOW` and `SUBSIDY_CAP` against a full equal share of `X`** — they gate `X` too, and their names now mislead. A rename is owed.~~
- **Who may verify.** The defence against both flooding and treasury capture, and
  the only stage at which either can be stopped.
- **The release quorum is a constant; the treasury it guards is not.** 20 members
  costs the same to fake whether a city holds 10 AGC or 10 million, and tenure is
  bought with calendar rather than money — so a patient attacker can capture a
  dormant-but-tagged city. Two mitigations proposed (quorum bracketed by balance,
  release rate capped per epoch); neither is a parameter yet. See
  [`architecture.md`](architecture.md) §7.7 and [`roadmap.md`](roadmap.md) §1.9.
- **Whether a city counts its diaspora.** Deliberately left to each city to
  decide — the chain has no notion of membership and must never acquire one.
