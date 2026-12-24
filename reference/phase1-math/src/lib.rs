//! # AGC Phase 1 — the consensus arithmetic, executable
//!
//! `docs/design.md` is the authority. **This crate exists to prove the claims that
//! document makes**, so that a number in the spec is a tested number rather than an
//! asserted one.
//!
//! ⛔ **This is a model, not the implementation.** The implementation is a Leo program.
//! What is proven here is the *arithmetic*; nothing here says anything about circuit
//! soundness, and invariant `I-9` is untouched by a green test suite.
//!
//! Every constant below is `[INHERITED]` from `archive/eras/monero/architecture.md` §3.5.1 unless
//! marked otherwise.

/// Fixed-point scale for the decay factor. **2^64, not 1e18.**
///
/// ⚠️ The Monero-era Rust prototype used `1e18` and is stale; the spec uses `2^64`.
pub const SCALE: u128 = 1u128 << 64;

/// Every epoch decays at 995/1000 — 0.5% per month, **flat, at every age.**
///
/// ⛔ **The 2%/month dormancy surcharge after epoch 6 was REMOVED 2026-09-18 (founder).**
/// A rate that rises with age pays holders to reset the age with a self-send, and a
/// self-send cannot be told apart from a payment — so the surcharge would have
/// generated the upkeep traffic Phase 1 is designed to have none of. **Zero upkeep
/// requires a memoryless decay.** `docs/design.md` §4.2.
pub const STEP_NUM: u128 = 995;
pub const STEP_DEN: u128 = 1000;

/// AGC's base unit: 9 decimal places. `AGENTS.md`, `docs/economy.md` §9.
pub const COIN: u128 = 1_000_000_000;

/// Blocks a year, at AGC's 60-second target (D-805; 120 s and 262,800 before Story 1.25; `docs/economy.md` §2, `docs/design.md` §2.5).
pub const BLOCKS_PER_YEAR: u64 = 525_600;

/// One epoch = 43,200 blocks, about a month at 60 s (D-805, Story 1.25; it was 21,600 at 120 s: Story 1.8, FR11; `docs/design.md` §2.5). A block count,
/// never a clock: the epoch never depends on wall-clock time.
pub const BLOCKS_PER_EPOCH: u64 = 43_200;

/// The length of one DECISION TERM in epochs (D-208, replacing D-104's sunset). Term boundaries are the multiples of it, counted from
/// genesis. At a boundary the Foundation MAY decide the next term's city accrual; with no decision the genesis zone schedule applies.
/// ⛔ The value is DEFINED in `docs/mechanisms.md` §2 and nowhere else; this is its code copy, pinned by `tests/terms.rs`. An epoch
/// COUNT from genesis, identical on every network (only the wall clock differs); this crate never learns what a network is (NFR4).
/// The Foundation's decisions themselves are NOT modelled here yet: the model is the genesis schedule, which is the default of every term.
pub const DECISION_TERM_EPOCHS: u32 = 300;

/// The most all cities together may accrue in any one year, in any term, whatever a Foundation decision says (D-208). ⛔ DEFINED in
/// `docs/mechanisms.md` §2 only; this is its code copy, pinned by `tests/terms.rs` and `tests/roster.rs` against the genesis schedule
/// over the roster. Story 1.26 (D-843): the sum of every roster city's own frozen `agc_per_year`, 236,732,605 AGC (it was
/// 229,836,200 under D-809's flat cap, 289,100,000 under D-806's zones).
pub const CITY_ACCRUAL_CEILING: u128 = 236_732_605 * COIN;

/// The term an epoch belongs to: `epoch / DECISION_TERM_EPOCHS`, floor division. Term 0 is genesis's.
pub fn term_of(epoch: u32) -> u32 {
    epoch / DECISION_TERM_EPOCHS
}

/// Whether `epoch` is the first epoch of a term, the only epochs at which a decision can take effect (D-208).
pub fn is_term_boundary(epoch: u32) -> bool {
    epoch % DECISION_TERM_EPOCHS == 0
}

/// How many epochs before a term boundary a term decision MUST be sealed, and all its chunks landed (D-211, Q-C37). Nothing is final
/// until this cutoff: the last seal before it wins. ⛔ DEFINED in `docs/mechanisms.md` §2 only; this is its code copy, pinned by
/// `tests/term_schedule.rs` against that table.
pub const DECISION_NOTICE_EPOCHS: u32 = 12;

/// How early a decision that REMOVES a city may be sealed: no earlier than this many epochs before the boundary (the last two years of
/// a term), and no later than the `DECISION_NOTICE_EPOCHS` cutoff (D-211). ⛔ DEFINED in `docs/mechanisms.md` §2 only; pinned by test.
pub const REMOVAL_WINDOW_EPOCHS: u32 = 24;

/// The longest reason (reason code and text, in bytes) a removal may carry; it is recorded on chain for everyone (D-211). ⛔ DEFINED in
/// `docs/mechanisms.md` §2 only; pinned by test.
pub const REMOVAL_REASON_MAX_BYTES: usize = 256;

/// The payment circuit's `city < CITY_ID_BOUND` (D-211, Story 10.4a): headroom for added cities, NOT membership. A city id on the wire
/// is a `u16`, so ids run to 65,535. ⛔ DEFINED in `docs/mechanisms.md` §2 only; pinned by test.
pub const CITY_ID_BOUND: u32 = 65_536;

/// `mechanisms.md` §2 `TERM_CHUNKS_PER_BLOCK` (Story 10.2, D-215): at most 2 chunks of a term decision in one block, and at most one seal, all
/// inside `M3_BLOCK_SHARE`. ⛔ DEFINED in `docs/mechanisms.md` §2 only; this is its code copy, pinned by `tests/term_schedule.rs`.
/// ⭐ **KEPT at 2 by Story 17.16 (D-829 A3), a recorded choice: its rate an hour doubled at 60 s (60 to 120); §2 states why.**
pub const TERM_CHUNKS_PER_BLOCK: usize = 2;
/// `mechanisms.md` §2 `TERM_CHUNK_MAX_BYTES` (Story 10.2, D-215): one chunk's wire encoding is at most 4 KB.
pub const TERM_CHUNK_MAX_BYTES: usize = 4096;
/// `mechanisms.md` §2 `TERM_SEAL_MAX_REVISIONS` (Story 10.2, D-215): revisions 1 through 8 of a boundary's seal are the only ones accepted.
pub const TERM_SEAL_MAX_REVISIONS: u32 = 8;
/// Story 17.19 (EA-6, D-829 A5; `mechanisms.md` §3 item 9): a term seal's revision MUST be exactly the boundary's latest revision plus one (`latest` is 0 when the
/// boundary has no seal) and at most `TERM_SEAL_MAX_REVISIONS`. A 0, a repeat, a regress, a skip and a ninth are each refused. The node's `term.rs` and the
/// treasury fuzzer judge a seal with this ONE function.
pub fn seal_revision_accepted(latest: u32, revision: u32) -> bool {
    revision != 0 && revision <= TERM_SEAL_MAX_REVISIONS && latest.checked_add(1) == Some(revision)
}
/// `mechanisms.md` §2 `TERM_MAX_CHUNKS` (Story 10.2): a seal commits to at most this many chunks. The capacity figure that justifies 256 is
/// stated in that row and nowhere else.
pub const TERM_MAX_CHUNKS: u32 = 256;
/// `mechanisms.md` §2 `TERM_SEAL_MAX_BYTES` (Story 10.2): a seal's wire encoding is at most this many bytes (its removals and reasons included).
/// ⭐ **24,576 since Story 23.3 (D-846, was 8,192):** today's 8,124 B of content plus 2 hybrid signatures of 7,924 B = 23,972, and 24,576 + 2 x 4,096 =
/// [`M3_BLOCK_FLOOR_BYTES`]. The seal's own signatures are hybrid since Story 23.4; the limit was set in Story 23.3 so the coupled constants moved once.
pub const TERM_SEAL_MAX_BYTES: usize = 24_576;

/// `mechanisms.md` §2 `REKEY_DELAY_EPOCHS` (Story 16.24, D-812 item 4): a city re-key takes effect this many epochs after the epoch of its seal
/// (D-810 §6 had 6; the founder ruled 3). ⛔ DEFINED in `docs/mechanisms.md` §2 only; this is its code copy, pinned by `tests/rekey.rs`.
pub const REKEY_DELAY_EPOCHS: u32 = 3;
/// `mechanisms.md` §2 `REKEY_BATCH_MAX_ENTRIES` (Story 16.24): one re-key batch names at most this many `(city, new key, revision)` entries.
/// ⭐ **119 entries of 72 bytes since Story 23.3 (D-846; was 384 of 40, the key is 64 B now):** 3 x 7,924 B of hybrid signatures (2 Foundation, 1 founder)
/// + 405 B of overhead + 119 x 72 B = 32,745 B fits [`REKEY_ITEM_MAX_BYTES`]; a 120th entry would not (32,817) **by that derivation**. ⚠️ 119 is the RULED D-846 figure, not the
/// most that fits: the derivation's 405 B overhead already counts the two Ed25519 signatures the hybrid ones replace, so the exact wire is 32,609 B at 119 and the item
/// bound would hold 121 entries (`tests/rekey.rs`). A change to 120 or 121 is a ruling, not a fix.
pub const REKEY_BATCH_MAX_ENTRIES: usize = 119;
/// `mechanisms.md` §2 `REKEY_ITEM_MAX_BYTES` (Story 16.24): the wire size of one re-key batch, equal to [`M3_BLOCK_FLOOR_BYTES`] so a full batch rides alone
/// at the floor (the term seal and chunk precedent, D-146). A coupling test asserts the equality. ⭐ **32,768 since Story 23.3 (D-846; was 16,384).**
pub const REKEY_ITEM_MAX_BYTES: usize = 32_768;
/// `mechanisms.md` §2 `REKEY_ITEMS_PER_BLOCK` (Story 16.24): at most this many re-key batches in one block, counted before any signature is verified.
pub const REKEY_ITEMS_PER_BLOCK: usize = 4;
/// `mechanisms.md` §2 `REKEY_VALID_EPOCHS` (Story 16.24, D-814 §1 (d)): a signed batch is includable only at epochs `not_after - REKEY_VALID_EPOCHS` to `not_after`,
/// so a batch signed and carried between two air-gapped keys cannot be held and used months later.
pub const REKEY_VALID_EPOCHS: u32 = 1;

/// FR11: the epoch a block at `height` belongs to — `height / BLOCKS_PER_EPOCH`, floor division. The single
/// definition Story 2.6's node calls to check a payment's claimed `epoch` (N-2), rather than repeating the
/// division at every call site.
pub fn epoch_at_height(height: u64) -> u32 {
    epoch_at_height_in(height, BLOCKS_PER_EPOCH)
}

/// [`epoch_at_height`] for an epoch of `blocks_per_epoch` blocks (Story 8.7a, D-89 §2): the same floor division, the epoch length
/// given as a plain number. ⛔ This crate never learns what a network is (NFR4: one copy of the arithmetic); the node chooses the
/// number per network and passes it in. `k(n)` is indexed by epoch count, so nothing else here depends on the length.
///
/// # Panics
/// If `blocks_per_epoch` is zero, or the quotient exceeds `u32::MAX` (long before any real chain reaches such a height).
pub fn epoch_at_height_in(height: u64, blocks_per_epoch: u64) -> u32 {
    assert!(blocks_per_epoch > 0, "epoch_at_height_in: blocks_per_epoch must be non-zero (an epoch of 0 blocks)");
    u32::try_from(height / blocks_per_epoch)
        .expect("height / blocks_per_epoch exceeds u32::MAX long before any real chain reaches this height")
}

/// AGC's inherited emission ceiling (D-10, D-13): **`2^64 − 1` atomic units** — `u64::MAX`, not
/// `MicroMinotari` or any node-side type. `docs/economy.md` §2: *"MONEY_SUPPLY = 18,446,744,073 AGC
/// (2⁶⁴−1 units at 9 decimals)"*.
///
/// ⚠️ **This is not the chain's total supply ceiling, and total issuance EXCEEDS it BY DESIGN** (Story 8.6). It bounds the
/// **block-reward curve** only. Mechanism 1 (the zone deposit) mints separately on top of it (`economy.md` §7), the
/// Foundation (Mechanism 4) mints a THIRD stream, 3,000,000 AGC a year, unconditionally and never into `generated`
/// (D-66 §15, D-69; `foundation::cumulative_issuance`), and the block reward's own tail mints *past* it
/// forever once the main curve decays below the 600 AGC floor (§4, §8: *"AGC's counters are `u128`
/// and keep counting"*). That is why `generated` below, and every total this crate computes, is
/// `u128` (NFR5) rather than clamped to this constant.
pub const MONEY_SUPPLY: u128 = u64::MAX as u128;

/// The shift in AGC's inherited reward rule (D-10, D-11; `AGENTS.md`):
/// `reward = max((MONEY_SUPPLY − generated) >> EMISSION_SHIFT, TAIL_REWARD)`.
///
/// `docs/economy.md` §2 calls this **"factor 22"** (`EMISSION_SPEED_FACTOR_PER_MINUTE`, Monero's
/// own naming; the shift is one less than the factor). D-11 raised the factor from 21 to 22, which moved the shift from 20
/// (D-10, `docs/decisions/decision-record.md`) to 21. ⭐ **Story 1.25 (D-805): at 60 s the shift is 22 and the factor is STILL 22** (Monero's rule: shift = factor − (target minutes − 1); D-11's factor is per minute, so a 1-minute target takes the factor itself): each block mints half of
/// what a 120 s block did, twice as often, so each YEAR's emission stays what `docs/economy.md` states (within the bound
/// `tests/emission.rs` asserts).
pub const EMISSION_SHIFT: u32 = 22;

/// The tail floor, forever, once the main curve decays below it (D-10, D-11; `docs/economy.md`
/// §4): a **fixed** 300 AGC/block at 60 s (600 at 120 s before Story 1.25, D-805: the tail per YEAR is kept, 157,680,000 AGC) — never a
/// percentage of supply (D-12). The tail starts at the same remaining supply as before: `300·2^22 = 600·2^21`.
pub const TAIL_REWARD: u128 = 300 * COIN;

/// AGC's block reward (D-10, D-11, D-13; `docs/economy.md` §2–§4; `AGENTS.md`): Monero's own
/// rule, inherited unchanged except for AGC's own speed.
///
/// ```text
/// reward = max((MONEY_SUPPLY − generated) >> 21, 600 AGC)
/// ```
///
/// `generated` is every atomic unit the block reward has minted **before** this block. The curve
/// depends only on how much of `MONEY_SUPPLY` remains unminted — **never on a percentage of
/// current or growing supply, and never a peg (D-12)**: once that remainder has decayed below the
/// floor, the reward is the same flat `TAIL_REWARD` forever, however large `generated` grows past
/// `MONEY_SUPPLY`. `reward_is_monotonically_non_increasing_never_rising_with_supply` in
/// `tests/emission.rs` checks exactly this, over the whole curve and into the tail.
///
/// ⛔ **Saturating subtraction, deliberately** (the story's "past `MONEY_SUPPLY`" edge case).
/// `generated` keeps counting past `MONEY_SUPPLY` forever — the tail never stops — so
/// `MONEY_SUPPLY − generated` must not underflow once `generated ≥ MONEY_SUPPLY`: the curve term
/// is then defined as 0, and the floor alone applies.
///
/// One copy of this arithmetic (NFR4): the node calls it and never re-implements it.
pub fn block_reward(generated: u128) -> u128 {
    let remaining = MONEY_SUPPLY.saturating_sub(generated);
    let curve = remaining >> EMISSION_SHIFT;
    curve.max(TAIL_REWARD)
}

/// Mechanism 1 (D-9, D-809): the LADDER's five amounts, indexed by zone (`Z1 = 0 .. Z5 = 4`). **Transcribed from
/// `docs/mechanisms.md` §2 (`economy.md` §5's amounts, FINAL under D-13, kept by D-809 item 3)**:
///
/// | zone | AGC/city/yr |
/// |---|---|
/// | Z1 | 60,000 |
/// | Z2 | 40,000 |
/// | Z3 | 20,000 |
/// | Z4 |  8,000 |
/// | Z5 |  4,000 |
///
/// ⛔ These five figures are FINAL (D-13). This constant transcribes them from `economy.md`;
/// it does not choose them. They are genesis-frozen: changing any of them after launch is a
/// hard fork, and how accrued entitlements would survive one is open (Q-C9, `docs/design.md` §5.4).
///
/// ⛔ **Story 1.24 (D-809 item 7): a city's rate is NOT `ANNUAL_DEPOSIT[zone]`.** The 9 % country cap scales every city of a capped
/// country by one factor and floors to whole AGC, so the amount is frozen PER CITY in the roster (`agc_per_year`) and every accrual
/// reads the city's own genesis rate. These five amounts are the ladder the roster was computed from (and the roster builder and
/// `tests/roster.rs` recompute it); the consensus path never derives a city's rate from its zone.
pub const ANNUAL_DEPOSIT: [u128; 5] = [
    60_000 * COIN, // Z1
    40_000 * COIN, // Z2
    20_000 * COIN, // Z3
    8_000 * COIN,  // Z4
    4_000 * COIN,  // Z5
];

/// D-809 item 2: the ladder's LOWER bounds on a city's REGION population, in people, Z1 to Z4 (Z5 is everything below
/// `ZONE_MIN_POPULATION[3]`). Documentation and the roster recomputation in `tests/roster.rs`; ⛔ DEFINED in `docs/mechanisms.md` §2.
/// The chain never reads a population: the zone and amount are frozen in the roster.
pub const ZONE_MIN_POPULATION: [u64; 4] = [3_000_000, 1_000_000, 300_000, 100_000];

/// D-843 (Story 1.26): the MAXIMUM of Rule B's country ceiling, `COUNTRY_CAP_NUM / COUNTRY_CAP_DEN` (9 %) of the genesis schedule's
/// yearly total; a country's actual ceiling is `9 % x min(1, 1/2 + 1/2 x land share / population share)` (9 % where land or population
/// is missing). A country above its ceiling is held at it and the excess is NOT minted; each amount is floored to whole AGC.
/// Computed once at genesis by `Resources/build_roster.py` and frozen into each `agc_per_year`; ⛔ the chain never recomputes it.
/// DEFINED in `docs/mechanisms.md` §2 (it was D-809's flat cap).
pub const COUNTRY_CAP_NUM: u128 = 9;
/// See `COUNTRY_CAP_NUM`.
pub const COUNTRY_CAP_DEN: u128 = 100;

/// D-843 `ALLOCATION_WEIGHTS`: the land share's weight in a country's score, `1/3`, as numerator and denominator. ⛔ DEFINED in
/// `docs/mechanisms.md` §2; this is its code copy. Documentation and the roster recomputation in `tests/roster.rs`: the chain never
/// reads it (the amounts are frozen in the roster).
pub const ALLOCATION_WEIGHT_LAND: (u128, u128) = (1, 3);
/// D-843 `ALLOCATION_WEIGHTS`: the GDP share's weight in a country's score, `2/3`. See `ALLOCATION_WEIGHT_LAND`; `docs/mechanisms.md` §2.
pub const ALLOCATION_WEIGHT_GDP: (u128, u128) = (2, 3);
/// D-843 `ALLOCATION_SCORE_MAX`: the score is limited to 2 before the multiplier `1/2 + 1/2 x min(2, score)` is taken. `docs/mechanisms.md` §2.
pub const ALLOCATION_SCORE_MAX: u128 = 2;
/// D-843 `ALLOCATION_ADJUSTMENT`: the multiplier's fixed part and its slope, both `1/2` (numerator, denominator). `docs/mechanisms.md` §2.
pub const ALLOCATION_ADJUSTMENT: (u128, u128) = (1, 2);
/// D-843 `ALLOCATION_CUT_PROTECTION`: a cut (a multiplier below 1) never reaches a country's first 2,000,000 AGC a year, in whole AGC.
/// `docs/mechanisms.md` §2.
pub const ALLOCATION_CUT_PROTECTION: u128 = 2_000_000;

/// **The ladder amount of a zone, in base units** (`ANNUAL_DEPOSIT[zone]`, `Z1 = 0 .. Z5 = 4`), or `None` for an index outside the five.
/// ⛔ Story 1.24: use it only where a ZONE is genuinely meant (an added city's display zone, the roster recomputation); a city's genesis
/// RATE is its own frozen amount from the roster, never this.
pub fn zone_amount(zone: usize) -> Option<u128> {
    ANNUAL_DEPOSIT.get(zone).copied()
}

/// The rate that applies to a coin entering its `i`-th epoch of age (0-indexed).
/// The same at every age — kept as a function so the rule has exactly one definition.
#[inline]
fn step_num(_i: u32) -> u128 {
    STEP_NUM
}

/// `k(n)` **exactly as the consensus rule defines it**: repeated integer
/// multiply-and-floor, one step per epoch.
///
/// ⛔ This is O(n) in the coin's age and is the upkeep problem `docs/design.md` §4.3
/// names. It is kept here as the *definition* against which any faster method is judged.
pub fn k_stepwise(n: u32) -> u128 {
    let mut f = SCALE;
    for i in 0..n {
        if f == 0 { return 0; } // absorbing: once floored to zero it stays zero
        // Cannot overflow: f <= 2^64 and step_num <= 1000, so f*1000 <= 2^74 << u128::MAX.
        f = f * step_num(i) / STEP_DEN;
    }
    f
}

/// The same value, counting the multiply-and-floor steps actually performed.
pub fn k_stepwise_counted(n: u32) -> (u128, u32) {
    let mut f = SCALE;
    let mut steps = 0;
    for i in 0..n {
        if f == 0 { break; }
        f = f * step_num(i) / STEP_DEN;
        steps += 1;
    }
    (f, steps)
}

/// The smallest `n` at which `k(n)` has floored to zero and stays there.
/// Everything at or beyond this is worth nothing, so the table need not exceed it.
pub fn absorbing_epoch() -> u32 {
    let mut f = SCALE;
    let mut n = 0u32;
    while f > 0 {
        f = f * step_num(n) / STEP_DEN;
        n += 1;
    }
    n
}

/// **The recommendation: a genesis-frozen table.** `docs/design.md` §4.3 (D-6, Q-C0).
///
/// Built once from the stepwise rule, so it is the same function by construction —
/// which is exactly what makes it safe where exponentiation-by-squaring is not.
pub struct KTable {
    v: Vec<u128>,
}

impl KTable {
    /// Build entries for `n = 0..=n_max`.
    pub fn build(n_max: u32) -> Self {
        let mut v = Vec::with_capacity(n_max as usize + 1);
        let mut f = SCALE;
        v.push(f);
        for i in 0..n_max {
            f = if f == 0 { 0 } else { f * step_num(i) / STEP_DEN };
            v.push(f);
        }
        Self { v }
    }
    /// O(1). Ages past the table clamp to the last entry — correct only because the
    /// table is built to `absorbing_epoch()`, where the value is zero forever after.
    #[inline]
    pub fn k(&self, n: u32) -> u128 {
        let i = (n as usize).min(self.v.len() - 1);
        self.v[i]
    }
    pub fn len(&self) -> usize { self.v.len() }
    pub fn is_empty(&self) -> bool { self.v.is_empty() }
    /// Serialized size if each entry is a u128.
    pub fn bytes(&self) -> usize { self.v.len() * 16 }

    /// **The genesis table** (D-6, decided 2026-09-18): every entry from `n = 0` to
    /// `absorbing_epoch()`, the first age at which `k` is zero. 7,910 entries.
    pub fn frozen() -> Self {
        Self::build(absorbing_epoch())
    }

    /// The frozen byte format of `k_table.bin`: entry `n` at offset `16·n`, a `u128`
    /// little-endian, no header. `u128` because entry 0 is exactly 2^64.
    /// The published sha256 covers every byte.
    pub fn to_le_bytes(&self) -> Vec<u8> {
        self.v.iter().flat_map(|k| k.to_le_bytes()).collect()
    }

    /// Reads the same format. Rejects an empty input or a length that is not a multiple of 16.
    pub fn from_le_bytes(b: &[u8]) -> Result<Self, &'static str> {
        if b.is_empty() || b.len() % 16 != 0 {
            return Err("k table must be a non-empty whole number of 16-byte entries");
        }
        let v = b
            .chunks_exact(16)
            .map(|c| u128::from_le_bytes(c.try_into().expect("chunk is 16 bytes")))
            .collect();
        Ok(Self { v })
    }
}

/// The demurrage a spend owes, as the consensus rule states it:
/// the **minimum** integer satisfying `owed * 2^64 >= a * (2^64 - k(n))`.
///
/// ⛔ The minimum is load-bearing. `docs/design.md` §4.1: *"slack MUST be deterministic
/// — always the minimum"*, or two honest nodes disagree and the chain forks.
pub fn owed(amount: u128, k: u128) -> u128 {
    let deficit = SCALE - k;            // k <= SCALE always, so this cannot wrap
    let num = amount.checked_mul(deficit).expect("amount * deficit overflows u128");
    num.div_ceil(SCALE)                 // ceiling == the minimum integer satisfying >=
}

/// What remains to the recipient.
pub fn spendable(amount: u128, k: u128) -> u128 {
    amount - owed(amount, k)
}

/// Mechanism 1. A city's deposit entitlement — a pure function, no transaction.
///
/// **D-14, rounding once:** `floor((epoch_now − admission_epoch) × annual_rate / 12)`, where `annual_rate` is the city's OWN frozen
/// genesis amount in base units (Story 1.24, D-809 item 7: the roster's `agc_per_year × COIN`; it was `ANNUAL_DEPOSIT[zone]`).
/// Worked out from the yearly figure and rounded a single time, never accumulated from a
/// pre-rounded monthly rate — four of the five zone amounts do not divide evenly by 12, and
/// a monthly-rounded rate would lose a few nano-AGC per city, every year, forever.
/// `docs/design.md` §5.2, `docs/decisions/decision-record.md` D-14.
///
/// **D-208:** this is the GENESIS schedule, which keeps accruing at every epoch (no sunset: D-104 and D-207 are replaced). A Foundation
/// decision for a term would replace the rate for that term only, and what accrued before a boundary never changes; the decision is
/// not modelled here yet (`docs/mechanisms.md` §3). Still rounded once.
///
/// `Err` where `epochs × annual_rate` would pass 2^128, rather than wrapping or panicking.
pub fn deposit_in(annual_rate: u128, epoch_now: u32, admission_epoch: u32) -> Result<u128, &'static str> {
    // A city cannot accrue before it was admitted.
    let epochs = epoch_now.saturating_sub(admission_epoch) as u128;
    let numerator = epochs.checked_mul(annual_rate).ok_or("deposit_in: epochs * annual_rate overflows u128")?;
    Ok(numerator / u128::from(foundation::EPOCHS_PER_YEAR))
}

/// One city's Foundation decisions across terms (D-208, Story 10.1): **sparse**, so a term with no entry accrues at the city's own
/// genesis rate (Story 1.24). Each entry is `(term, annual_amount)` and applies to THAT TERM ONLY (`mechanisms.md` §3 item 5: a decision lasts one
/// term, then the genesis schedule applies again). Terms are strictly increasing and at least 1 (term 0 is genesis's own). The empty
/// schedule is the genesis schedule, and `entitlement` with it equals `deposit_in` for every input.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermSchedule {
    entries: Vec<(u32, u128)>,
    /// Story 10.4 (D-215 item 2): `true` for an ADDED city, whose rate in a term with no decision is ZERO (it lives only by a decision), not
    /// its genesis rate. `false` (the default) is a roster city, whose undecided term accrues at its own genesis rate (Story 1.24).
    default_zero: bool,
    /// Story 10.5 (D-211, D-215 item 3 (i)): the epoch a Foundation removal took effect, a PERMANENT flag. From it the city accrues NOTHING
    /// more: the entitlement is the one it had when the epoch began (`entitlement` reads `min(epoch_now, removed_at)`), so what was accrued
    /// before the removal is untouched (`mechanisms.md` §3 item 6) and what would have accrued after is abandoned (item 8).
    removed_at: Option<u32>,
}

impl TermSchedule {
    /// The genesis schedule: no decision for any term.
    pub fn empty() -> Self {
        Self { entries: Vec::new(), default_zero: false, removed_at: None }
    }

    /// Build from `(term, annual_amount)` pairs. `Err` unless the terms are strictly increasing and every term is at least 1.
    pub fn new(entries: Vec<(u32, u128)>) -> Result<Self, &'static str> {
        if entries.first().is_some_and(|&(t, _)| t == 0) {
            return Err("TermSchedule: term 0 is the genesis schedule and cannot be decided");
        }
        if entries.windows(2).any(|w| w[0].0 >= w[1].0) {
            return Err("TermSchedule: terms must be strictly increasing (no duplicate term)");
        }
        Ok(Self { entries, default_zero: false, removed_at: None })
    }

    /// **Story 10.4 (D-215 item 2): the schedule of an ADDED city.** Same rules as `new`, but a term with no entry accrues ZERO, not a
    /// genesis rate: an added city is paid only by a decision, so the default term stays within `CITY_ACCRUAL_CEILING`.
    pub fn added(entries: Vec<(u32, u128)>) -> Result<Self, &'static str> {
        let mut s = Self::new(entries)?;
        s.default_zero = true;
        Ok(s)
    }

    /// **Story 10.5: this schedule once the city is REMOVED at `removed_at`** (`None`: not removed). Accrual stops at that epoch for good.
    pub fn with_removed(mut self, removed_at: Option<u32>) -> Self {
        self.removed_at = removed_at;
        self
    }

    /// The epoch a removal took effect, if the city was removed.
    pub fn removed_at(&self) -> Option<u32> {
        self.removed_at
    }

    /// `true` for an added city's schedule (an undecided term accrues zero).
    pub fn is_added(&self) -> bool {
        self.default_zero
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[(u32, u128)] {
        &self.entries
    }
}

/// How many epochs of `[admission_epoch, epoch_now)` fall inside `term` (`[term × T, (term + 1) × T)`).
fn epochs_in_term(term: u32, admission_epoch: u32, epoch_now: u32) -> u128 {
    let t = DECISION_TERM_EPOCHS as u64;
    let start = (term as u64 * t).max(admission_epoch as u64);
    let end = ((term as u64 + 1) * t).min(epoch_now as u64);
    end.saturating_sub(start) as u128
}

/// **Story 10.1 (D-208): Mechanism 1's entitlement across terms.** `floor(Σ_terms epochs_in_term(t) × rate_t / 12)`, where `rate_t`
/// is the schedule's amount for term `t` or, with no entry, the city's own genesis rate `genesis_rate` (base units a year; Story 1.24). ⛔ **ONE floor of the summed numerators**
/// (D-14), never a sum of per-term floors, which loses up to 11 base units per term. With the empty schedule it is `deposit_in`,
/// exactly. Nothing accrued before a boundary depends on a later term's entry, and since every rate is at least 0 it never falls as
/// `epoch_now` rises. One copy of this arithmetic (NFR4). `Err` on an overflow; never a panic.
pub fn entitlement(
    genesis_rate: u128,
    schedule: &TermSchedule,
    epoch_now: u32,
    admission_epoch: u32,
) -> Result<u128, &'static str> {
    // Story 10.5: a removed city accrues nothing from its removal epoch (a permanent flag); before it, the schedule is untouched.
    let epoch_now = schedule.removed_at.map_or(epoch_now, |r| epoch_now.min(r));
    // Story 10.4: an added city's default is zero (D-215 item 2); a roster city's is its own genesis rate (Story 1.24).
    let genesis = if schedule.default_zero { 0 } else { genesis_rate };
    let total = epoch_now.saturating_sub(admission_epoch) as u128;
    let mut numerator = total.checked_mul(genesis).ok_or("entitlement: epochs * rate overflows u128")?;
    for &(term, amount) in &schedule.entries {
        let overlap = epochs_in_term(term, admission_epoch, epoch_now);
        if overlap == 0 {
            continue;
        }
        // Distinct terms overlap disjoint epochs, so the overlaps sum to at most `total` and this cannot underflow.
        numerator = overlap
            .checked_mul(amount)
            .and_then(|added| numerator.checked_sub(overlap * genesis)?.checked_add(added))
            .ok_or("entitlement: term numerator overflows u128")?;
    }
    Ok(numerator / u128::from(foundation::EPOCHS_PER_YEAR))
}

/// A city and the annual amount a decision gives it. ⛔ `amount` is `i128` on purpose: this is an untrusted wire value, and a negative
/// must be representable so `validate_decision` can refuse it by name rather than the type making it unsayable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CityAmount {
    pub city: u32,
    pub amount: i128,
}

/// A Foundation term decision's content (D-208, D-211): only what DIFFERS from the genesis schedule is listed (`mechanisms.md` §3
/// item 9). `sets` re-rates roster cities, `additions` names new cities (ids not on the roster), `removals` names roster cities that
/// accrue nothing in the term. Removal's reason, timing and encumbrance are other rules (`removal_window_open`, `removal_applicable`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decision {
    pub term: u32,
    pub sets: Vec<CityAmount>,
    pub additions: Vec<CityAmount>,
    pub removals: Vec<u32>,
}

/// Why `validate_decision` refused a decision. Each is one refusal, so a test can name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionError {
    /// The decision's term is 0 or its boundary is not after `epoch_now`.
    TermNotInFuture,
    /// An amount below zero.
    NegativeAmount { city: u32 },
    /// A city named twice, in `sets`, `additions` and `removals` together.
    DuplicateCity { city: u32 },
    /// A `sets` or `removals` city that is not on the roster.
    CityNotOnRoster { city: u32 },
    /// An `additions` city that is already on the roster.
    AdditionAlreadyOnRoster { city: u32 },
    /// An added city id at or past `CITY_ID_BOUND`.
    CityIdOutOfBound { city: u32 },
    /// The summed yearly accrual of the whole term exceeds `CITY_ACCRUAL_CEILING`.
    CeilingExceeded { total: u128 },
    /// The sum passed 2^128 (so it exceeds the ceiling).
    TotalOverflow,
}

/// **Story 10.1 (D-208): the decision's pure checks.** `roster` maps each live city id to its own genesis rate in base units a year
/// (Story 1.24: the roster's frozen `agc_per_year × COIN`; it was a zone index); `epoch_now` is the epoch the
/// decision is judged at. Checks, in this order: the term is in the future (`term >= 1` and its boundary is after `epoch_now`); no
/// amount is negative; no city is named twice; every `sets` and `removals` city is on the roster and every addition is not and is
/// below `CITY_ID_BOUND`; and the term's total yearly accrual, `Σ` over the roster (a set city at its new amount, every other city, a city
/// this decision removes included, at its own genesis rate: D-215 item 3 (iii)) plus the additions, does not exceed `CITY_ACCRUAL_CEILING`. On success returns that
/// total. The chain enforces arithmetic, never legitimacy (`mechanisms.md` §3 item 3). Timing, notice and removal reasons are not here.
pub fn validate_decision(
    decision: &Decision,
    roster: &std::collections::BTreeMap<u32, u128>,
    epoch_now: u32,
) -> Result<u128, DecisionError> {
    use std::collections::{BTreeMap, BTreeSet};
    if decision.term == 0 || decision.term <= term_of(epoch_now) {
        return Err(DecisionError::TermNotInFuture);
    }
    for ca in decision.sets.iter().chain(&decision.additions) {
        if ca.amount < 0 {
            return Err(DecisionError::NegativeAmount { city: ca.city });
        }
    }
    let mut seen = BTreeSet::new();
    let named = decision.sets.iter().map(|c| c.city).chain(decision.additions.iter().map(|c| c.city)).chain(decision.removals.iter().copied());
    for city in named {
        if !seen.insert(city) {
            return Err(DecisionError::DuplicateCity { city });
        }
    }
    for city in decision.sets.iter().map(|c| c.city).chain(decision.removals.iter().copied()) {
        if !roster.contains_key(&city) {
            return Err(DecisionError::CityNotOnRoster { city });
        }
    }
    for ca in &decision.additions {
        if roster.contains_key(&ca.city) {
            return Err(DecisionError::AdditionAlreadyOnRoster { city: ca.city });
        }
        if ca.city >= CITY_ID_BOUND {
            return Err(DecisionError::CityIdOutOfBound { city: ca.city });
        }
    }
    let sets: BTreeMap<u32, u128> = decision.sets.iter().map(|c| (c.city, c.amount as u128)).collect();
    let mut total: u128 = 0;
    // Story 10.5 (D-215 item 3 (iii)): ⛔ a city this decision REMOVES counts at its DEFAULT rate, not at zero. A removal is applied at the
    // boundary only if the city has no encumbrance, and one that is not applicable is SKIPPED (the city keeps accruing): the ceiling is
    // therefore judged as if every removal were skipped, so the term's real accrual can never pass it (DW-433), and a removal frees room only
    // from the NEXT term's decision (a city already removed is not on the `roster` a later decision is judged against).
    for (&city, &genesis_rate) in roster {
        let amount = sets.get(&city).copied().unwrap_or(genesis_rate);
        total = total.checked_add(amount).ok_or(DecisionError::TotalOverflow)?;
    }
    for ca in &decision.additions {
        total = total.checked_add(ca.amount as u128).ok_or(DecisionError::TotalOverflow)?;
    }
    if total > CITY_ACCRUAL_CEILING {
        return Err(DecisionError::CeilingExceeded { total });
    }
    Ok(total)
}

/// **D-211: the TIMING half of a removal's chain-enforced eligibility.** A removal for the term starting at `boundary_epoch` may be
/// sealed at `seal_epoch` only if `boundary_epoch - REMOVAL_WINDOW_EPOCHS <= seal_epoch <= boundary_epoch - DECISION_NOTICE_EPOCHS`
/// (for the first boundary, 300: epochs 276 through 288 inclusive). A `boundary_epoch` that is not a term boundary, or is 0, has no
/// window. Dormancy is NOT a gate (it is a public reason the Foundation may cite), so nothing about outflow is checked here.
pub fn removal_window_open(boundary_epoch: u32, seal_epoch: u32) -> bool {
    if boundary_epoch == 0 || !is_term_boundary(boundary_epoch) {
        return false;
    }
    let (b, s) = (boundary_epoch as u64, seal_epoch as u64);
    s + REMOVAL_WINDOW_EPOCHS as u64 >= b && s + DECISION_NOTICE_EPOCHS as u64 <= b
}

/// **D-211: the ENCUMBRANCE half.** A removal applies at the boundary only if the city's encumbrance is zero
/// (`encumbered_total - disencumbered_total = 0`), so a worker with claimed, unpaid work is never stranded. One that is not applicable is
/// SKIPPED and the rest of the decision applies (`mechanisms.md` §3 item 8). A broken pair (`disencumbered_total > encumbered_total`)
/// is not applicable either.
pub fn removal_applicable(encumbered_total: u128, disencumbered_total: u128) -> bool {
    encumbered_total == disencumbered_total
}

/// Mechanism 2's one step, `demurrage_in + owed` (§5.2, FR6): the rule the node's per-city counter applies on every
/// accepted payment, and `Treasury::credit_demurrage` here. `None` where the sum would pass 2^128: a wrap would be a
/// silent mint, so a caller refuses rather than wrapping.
pub fn add_demurrage(demurrage_in: u128, owed: u128) -> Option<u128> {
    demurrage_in.checked_add(owed)
}

/// **Mint at payout** (D-13, D-52; Story 5.4): of a release of `due`, how much consensus must MINT. ⛔ **Collected demurrage is
/// drawn FIRST; the zone-deposit entitlement covers the remainder** (D-52). `drawn = outflow - minted` is the part of `outflow`
/// already attributed to demurrage, so `demurrage_in - drawn` is the demurrage not yet spent. The mint is
/// `due - min(due, that)`: exactly covered is zero, never one unit. ⚠️ An ATTRIBUTION rule for supply accounting, not a
/// liquidity rule: a city holds no coins, so every payout creates the coins it pays; the order decides which counter is charged.
///
/// `Err` where the counters contradict each other (`minted > outflow`, or `drawn > demurrage_in`): a state no rule here can reach.
pub fn mint_at_payout(demurrage_in: u128, outflow: u128, minted: u128, due: u128) -> Result<u128, &'static str> {
    let drawn = outflow.checked_sub(minted).ok_or("mint_at_payout: minted exceeds outflow")?;
    let demurrage_left = demurrage_in.checked_sub(drawn).ok_or("mint_at_payout: more drawn than collected")?;
    Ok(due - due.min(demurrage_left))
}

/// A city's public accounts. **Counters that only ever rise.** §5.2.
///
/// ⛔ Deliberately **not** `Default`: a defaulted rate or `admission_epoch` is the silent mint (or silent loss) §5.4 names.
/// Build one with `Treasury::new`, which states the genesis rate and admission epoch explicitly.
#[derive(Debug, Clone)]
pub struct Treasury {
    /// The city's OWN genesis rate, base units a year (Story 1.24, D-809 item 7: the roster's `agc_per_year × COIN`; it was a zone
    /// index into `ANNUAL_DEPOSIT`). Genesis-frozen (D-16); the roster's sha256 is what validates it.
    pub genesis_rate: u128,
    pub admission_epoch: u32,
    /// Story 10.3 (D-208): the Foundation's decisions for THIS city across terms, sparse; empty = the genesis schedule. Read only by
    /// `inflow` and `entitlement_violation`, through `entitlement`, the one resolver. A node resolves it from its decision store and
    /// hands it to `with_schedule`; it is never a stored counter and no rule here writes it.
    pub schedule: TermSchedule,
    pub demurrage_in: u128,
    pub outflow: u128,
    /// Story 10.1 (D-208, D-211): the epoch of the last payout or fee that raised `outflow`; `0` = never (so an outflow AT epoch 0 is
    /// indistinguishable from none; harmless, since dormancy is a public ground and never a gate). Set in `book_outflow`, the one write of
    /// `outflow`. ⛔ Read from this one field, never from a per-boundary sweep. Dormancy (any outflow) is a public ground, not a gate.
    pub last_outflow_epoch: u32,
    /// Story 5.4 (D-13, D-52): the part of `outflow` charged to the zone-deposit entitlement, i.e. the coins this city has
    /// MINTED. Only rises. `outflow - minted` is the part charged to collected demurrage (drawn first). Invariant:
    /// `minted <= entitlement(genesis_rate, schedule, epoch, admission_epoch)` at every epoch (see `mint_within_entitlement`).
    pub minted: u128,
    /// D-44: the Work-In-Progress encumbrance, as a **monotonic pair** (§5.2). This one adds
    /// an award's total on claim.
    pub encumbered_total: u128,
    /// D-44: adds on each release and on settlement of a remainder. Never exceeds `encumbered_total`.
    pub disencumbered_total: u128,
    /// The epoch last passed to `open_epoch`, if any.
    pub cap_epoch: Option<u32>,
    /// §5.2a: the cap snapshotted at that epoch's boundary and frozen for the epoch.
    pub epoch_cap: u128,
    /// How much has been moved treasury -> WIPF so far in `cap_epoch`.
    pub claimed_in_epoch: u128,
}

impl Treasury {
    pub fn new(genesis_rate: u128, admission_epoch: u32) -> Self {
        Self {
            genesis_rate,
            admission_epoch,
            schedule: TermSchedule::empty(),
            demurrage_in: 0,
            outflow: 0,
            last_outflow_epoch: 0,
            minted: 0,
            encumbered_total: 0,
            disencumbered_total: 0,
            cap_epoch: None,
            epoch_cap: 0,
            claimed_in_epoch: 0,
        }
    }
    /// This treasury under `schedule` (Story 10.3): the same city, its entitlement resolved across terms. `available`, the
    /// cap (`cap_for`, a plain 10 % of a term-aware `available`) and R-14 all follow, because they all read `inflow`.
    pub fn with_schedule(mut self, schedule: TermSchedule) -> Self {
        self.schedule = schedule;
        self
    }
    /// Entitlement accrued at `epoch_now` plus the demurrage collected. Story 10.3: the entitlement is `entitlement(...)` under this
    /// city's schedule, not `deposit_in`; with the empty schedule they are equal for every input (Story 10.1's test).
    pub fn inflow(&self, epoch_now: u32) -> u128 {
        entitlement(self.genesis_rate, &self.schedule, epoch_now, self.admission_epoch)
            .expect("entitlement overflows u128: no roster rate reaches that (D-16)")
            + self.demurrage_in
    }
    /// §5.2: derived, never stored. The pair's invariant makes this subtraction safe.
    pub fn encumbered_live(&self) -> u128 {
        self.encumbered_total
            .checked_sub(self.disencumbered_total)
            .expect("disencumbered_total exceeds encumbered_total: the pair invariant is broken")
    }
    /// §5.2: `inflow − outflow − encumbered_live`.
    ///
    /// Panics if R-14 is already broken at `epoch_now` (e.g. asked at an epoch earlier than one
    /// already paid out at). The state-changing paths use `try_available` and return `Err`.
    pub fn available(&self, epoch_now: u32) -> u128 {
        self.try_available(epoch_now)
            .expect("available underflow: outflow + encumbered_live exceeds inflow (R-14 broken)")
    }
    /// `available`, as a `Result`: `Err` rather than a panic when `outflow + encumbered_live`
    /// exceeds `inflow(epoch_now)`. A stale `epoch_now` is caught only when it underflows; one
    /// that does not returns a smaller `Ok`, so epoch order is enforced by `open_epoch`, not here.
    pub fn try_available(&self, epoch_now: u32) -> Result<u128, &'static str> {
        self.inflow(epoch_now)
            .checked_sub(self.outflow)
            .and_then(|x| x.checked_sub(self.encumbered_live()))
            .ok_or("available: outflow + encumbered_live exceeds inflow at this epoch (R-14 / non-monotonic epoch)")
    }
    /// Mechanism 2 credits the city a holder chose.
    pub fn credit_demurrage(&mut self, amount: u128) {
        self.demurrage_in = add_demurrage(self.demurrage_in, amount).expect("demurrage_in would pass 2^128");
    }
    /// §5.2a: the cap for a given `available`: `available × 10 / 100`, and nothing else.
    ///
    /// **D-209 (founder): the 10 % cap is the final rule, with no floor.** D-45's floor (a twelfth of the zone deposit) and every later
    /// version of it (D-204, D-205, D-208) are withdrawn. `epoch` is the epoch being opened; the cap does not depend on it.
    pub fn cap_for(&self, available: u128, epoch: u32) -> u128 {
        let _ = epoch;
        available * 10 / 100
    }

    /// §5.2a: take the epoch-boundary snapshot. Call once per epoch, strictly increasing, **at
    /// the boundary: before any credit, claim, release, expiry or cancellation of that epoch is
    /// applied**, and whether or not the city claims that epoch. The snapshot is **stored**
    /// (recomputing it mid-epoch is impossible: demurrage credits, releases, expiries and
    /// cancellations all move `available` after the boundary), so a node that opens late takes a
    /// different base, and that is a fork.
    pub fn open_epoch(&mut self, epoch: u32) -> Result<(), &'static str> {
        if let Some(last) = self.cap_epoch {
            if epoch <= last {
                return Err("open_epoch: epochs must strictly increase");
            }
        }
        let cap = self.cap_for(self.try_available(epoch)?, epoch);
        self.epoch_cap = cap;
        self.claimed_in_epoch = 0;
        self.cap_epoch = Some(epoch);
        Ok(())
    }

    /// §5.2a: move `amount` from treasury to WIPF. **Rejects, never clamps**; on error no
    /// field changes. The cap is cumulative per epoch (two claims share one base).
    pub fn encumber(&mut self, amount: u128, epoch: u32) -> Result<(), &'static str> {
        if self.cap_epoch != Some(epoch) {
            return Err("encumber: this epoch was not opened");
        }
        let claimed = self
            .claimed_in_epoch
            .checked_add(amount)
            .ok_or("encumber: amount overflows")?;
        if claimed > self.epoch_cap {
            return Err("§5.2a: claim exceeds the epoch's commitment cap");
        }
        if amount > self.try_available(epoch)? {
            return Err("encumber: amount exceeds available");
        }
        self.claimed_in_epoch = claimed;
        self.encumbered_total += amount;
        Ok(())
    }

    /// §5.2: add to `disencumbered_total`; never beyond `encumbered_total`.
    pub fn disencumber(&mut self, amount: u128) -> Result<(), &'static str> {
        if amount > self.encumbered_live() {
            return Err("disencumber: would exceed encumbered_total");
        }
        self.disencumbered_total += amount;
        Ok(())
    }

    /// A worker claims an award: its **total** is encumbered, once, under the cap.
    pub fn claim(&mut self, award: &mut Award, epoch: u32) -> Result<(), &'static str> {
        if award.total == 0 {
            // `encumbered != 0` is the claimed flag below; a zero award could never set it.
            return Err("claim: zero-total award");
        }
        if award.settled {
            return Err("claim: award is settled");
        }
        if award.encumbered != 0 {
            return Err("claim: award already claimed");
        }
        if epoch > award.expiry_epoch {
            return Err("claim: award has expired");
        }
        self.encumber(award.total, epoch)?;
        award.encumbered = award.total;
        Ok(())
    }

    /// **The only way money leaves a treasury** (D-45, D-51): every payout is an award that was
    /// claimed under §5.2a's cap. R-14 holds here as `due <= encumbered - released` (§6.5).
    /// A checkpoint: pays the tranche out of the WIPF. `outflow` and `disencumbered_total` both
    /// rise by `due`, so `available` is unchanged. **Not capped** (D-45 item 6). Atomic.
    pub fn release_tranche(&mut self, award: &mut Award, bps: u16, epoch: u32) -> Result<u128, &'static str> {
        self.release_tranche_minting(award, bps, epoch).map(|(due, _)| due)
    }

    /// `release_tranche`, also returning the part consensus MINTS (Story 5.4, `mint_at_payout`): `(due, mint)`. Atomic: on
    /// `Err` no field changes. `minted` rises by `mint`; `outflow` by `due`, in the one place `outflow` is written.
    pub fn release_tranche_minting(
        &mut self,
        award: &mut Award,
        bps: u16,
        epoch: u32,
    ) -> Result<(u128, u128), &'static str> {
        // DW-142 (Story 9.1): the epoch is the OPEN BLOCK's, never a caller's. `claim` is bound to it by `encumber`; a release
        // is too, so a wiring that passes a future epoch cannot pay (or skip an expiry) early.
        if self.cap_epoch != Some(epoch) {
            return Err("release: the epoch is not the open block's (this epoch was not opened)");
        }
        if award.encumbered == 0 {
            return Err("release: award was never claimed");
        }
        let mut next = award.clone();
        let due = next.advance(bps, epoch)?;
        let (mint, outflow, minted) = self.outflow_after(due)?;
        self.disencumber(due)?;
        self.book_outflow(outflow, minted, epoch);
        if next.released == next.total {
            next.settled = true;
        }
        *award = next;
        Ok((due, mint))
    }

    /// The global invariant, per city: the coins this city has minted never exceed what it has accrued, `minted <=
    /// entitlement(genesis_rate, schedule, epoch_now, admission_epoch)` (`deposit_in` when no decision is stored). Holds by construction (R-14 bounds `outflow` by `deposit + demurrage`,
    /// and a mint only occurs once demurrage is spent), and is asserted so a broken counter cannot pass quietly.
    pub fn mint_within_entitlement(&self, epoch_now: u32) -> bool {
        self.entitlement_violation(epoch_now).is_none()
    }

    /// The ONE statement of the mint invariant (NFR4: the node's audit calls this, never re-states it). `None` when it holds;
    /// otherwise the clause that broke: `minted <= entitlement(..)`, `minted <= outflow`, and `outflow - minted <=
    /// demurrage_in` (no more charged to demurrage than was collected). Checked arithmetic only: it never panics.
    pub fn entitlement_violation(&self, epoch_now: u32) -> Option<&'static str> {
        let Ok(accrued) = entitlement(self.genesis_rate, &self.schedule, epoch_now, self.admission_epoch) else {
            return Some("mint: entitlement overflows");
        };
        if self.minted > accrued {
            return Some("mint: minted exceeds the accrued entitlement");
        }
        match self.outflow.checked_sub(self.minted) {
            None => Some("mint: minted exceeds outflow"),
            Some(drawn) if drawn > self.demurrage_in => Some("mint: more charged to demurrage than collected"),
            Some(_) => None,
        }
    }

    fn settle_remainder(&mut self, award: &mut Award) -> Result<u128, &'static str> {
        if award.encumbered == 0 {
            return Err("award was never claimed");
        }
        if award.settled {
            return Err("award is already settled");
        }
        let remainder = award.encumbered - award.released;
        self.disencumber(remainder)?;
        award.settled = true;
        Ok(remainder)
    }

    /// **Story 2.18, D-128 (`mechanisms.md` §5 item 9): the city's treasury pays the fee of a Mechanism 3 item.** `fee` is
    /// `FEE_PRICE_PER_BYTE x the item's wire size` (the caller derives it; the price is one constant). It is a PAYMENT, so
    /// unlike a release it is not paid out of the work-in-progress fund: `outflow` rises by `fee` and nothing disencumbers, so
    /// `available` falls by `fee`.
    ///
    /// * **R-14, before any write:** `fee <= available(epoch)` (`outflow + encumbered_live + fee <= inflow`).
    /// * **Counted against `MONTHLY_COMMITMENT_CAP`:** `claimed_in_epoch + fee <= epoch_cap`, in the same cumulative counter an
    ///   award's claim uses, so a stolen key cannot drain past the cap through fees. The epoch must have been opened.
    /// * **Attribution is a release's:** collected demurrage is drawn FIRST and the zone entitlement covers the rest
    ///   (`mint_at_payout`); `outflow` and `minted` rise in the one place. Returns the part consensus MINTS (`minted` rose by it).
    /// * **Treasuries still never decay (D-45):** a fee is the cost of acting, not a charge for holding. Atomic: on `Err` no
    ///   field changes. A zero fee changes nothing.
    pub fn charge_fee(&mut self, fee: u128, epoch: u32) -> Result<u128, &'static str> {
        self.charge_fee_inner(fee, epoch, true)
    }

    /// **D-205 (Story 9.11, DW-525): the fee of a stage SYNC or a stage RELEASE.** As `charge_fee` but it does NOT count against
    /// `MONTHLY_COMMITMENT_CAP` (and does not move `claimed_in_epoch`): it spends a worker's already-set-aside money (§5.2a), so a
    /// city that has used its whole cap on awards can still sync and release. R-14 still bounds it (`fee <= available`). An
    /// award's fee keeps `charge_fee` and the cap; a cancellation's fee is uncapped since D-829, Story 17.14. Atomic; a zero fee changes nothing.
    pub fn charge_fee_uncapped(&mut self, fee: u128, epoch: u32) -> Result<u128, &'static str> {
        self.charge_fee_inner(fee, epoch, false)
    }

    fn charge_fee_inner(&mut self, fee: u128, epoch: u32, capped: bool) -> Result<u128, &'static str> {
        if fee == 0 {
            return Ok(0);
        }
        if self.cap_epoch != Some(epoch) {
            return Err("fee: this epoch was not opened");
        }
        let claimed = if capped {
            let claimed = self.claimed_in_epoch.checked_add(fee).ok_or("fee: amount overflows")?;
            if claimed > self.epoch_cap {
                return Err("fee: §5.2a, the fee exceeds the epoch's commitment cap");
            }
            claimed
        } else {
            self.claimed_in_epoch
        };
        if fee > self.try_available(epoch)? {
            return Err("fee: R-14, the city cannot pay the fee (it exceeds available)");
        }
        let (mint, outflow, minted) = self.outflow_after(fee)?;
        self.claimed_in_epoch = claimed;
        self.book_outflow(outflow, minted, epoch);
        Ok(mint)
    }

    /// What `outflow` and `minted` become when `amount` leaves the treasury (checked, nothing written): `(mint, outflow, minted)`,
    /// with the mint attributed by `mint_at_payout` (collected demurrage first). Shared by a release and a fee.
    fn outflow_after(&self, amount: u128) -> Result<(u128, u128, u128), &'static str> {
        let mint = mint_at_payout(self.demurrage_in, self.outflow, self.minted, amount)?;
        let outflow = self.outflow.checked_add(amount).ok_or("payout: outflow passes 2^128")?;
        let minted = self.minted.checked_add(mint).ok_or("payout: minted passes 2^128")?;
        Ok((mint, outflow, minted))
    }

    /// **The one write of `outflow` and `minted`** (a release's and a fee's): both counters rise together, in one place.
    /// `last_outflow_epoch` becomes `epoch` (never lower than it was) exactly when `outflow` rises (Story 10.1).
    fn book_outflow(&mut self, outflow: u128, minted: u128, epoch: u32) {
        if outflow > self.outflow {
            self.last_outflow_epoch = self.last_outflow_epoch.max(epoch);
        }
        self.outflow = outflow;
        self.minted = minted;
    }

    /// Expiry: the remainder disencumbers; tranches already paid stay paid.
    pub fn expire(&mut self, award: &mut Award, epoch: u32) -> Result<u128, &'static str> {
        // DW-142 (Story 9.1): the open block's epoch, as for a release.
        if self.cap_epoch != Some(epoch) {
            return Err("expire: the epoch is not the open block's (this epoch was not opened)");
        }
        if epoch <= award.expiry_epoch {
            return Err("expire: award has not expired");
        }
        self.settle_remainder(award)
    }

    /// **Story 16.24 (D-812 item 6): a VOID.** An award the old city key signed, still open when a re-key takes effect, is voided: the unreleased
    /// remainder (`encumbered - released`) disencumbers exactly as an expiry's does (so it stops counting against `MONTHLY_COMMITMENT_CAP` and
    /// returns to `available`), stages already released stand, `progress_bps` is untouched, **no coin is burned** (a city holds no coin, D-13) and the
    /// award is settled once (a void then an expiry, or a second void, is refused). The open-epoch precondition is `expire`'s (DW-142): the epoch
    /// must be the open block's. The WHETHER is [`rekey::voided`]'s; this is only the arithmetic, which is `settle_remainder`'s.
    pub fn void(&mut self, award: &mut Award, epoch: u32) -> Result<u128, &'static str> {
        if self.cap_epoch != Some(epoch) {
            return Err("void: the epoch is not the open block's (this epoch was not opened)");
        }
        self.settle_remainder(award)
    }

    /// §6.5a: the city's key cancels. `encumbered − released` disencumbers; `progress_bps`
    /// is untouched (the ratchet stands, no clawback). The signature is not modelled.
    pub fn cancel(&mut self, award: &mut Award) -> Result<u128, &'static str> {
        self.settle_remainder(award)
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 1.7 / Story 2.6: the fee schedule and the block-width consensus rule (D-25, D-30, D-31),
// and Story 2.6's own D-34 (the width penalty burned from fees, never from the block reward).
// `bench/fee_model/median_sim.py` and `bench/fee_model/penalty_in_fees.py` are the design's own
// reproductions of this arithmetic; `tests/fee_model.rs` checks this Rust against their figures.
// This is new consensus code (Tari inherited a fixed per-network weight cap; AGC's cap follows a
// median of recent blocks instead), so — same as `k_table.bin` — a faster or "equivalent" way of
// computing a median or a penalty that gives a different integer is a fork, not an optimisation.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// The fee floor, in atomic units per byte (D-25): `bytes * FEE_PRICE_PER_BYTE`, a fixed constant,
/// never a division. `docs/design.md` §3.2, `docs/economy.md` §6.
///
/// ⭐ **Story 14.8 (D-234 section 5, `docs/fees.md` section 9): 894 atomic units a byte** (derived on the 778 B payment; unchanged by the 751 B payment of Story 24.7a, D-909, which prices at 671,394), with `MEDIAN_FLOOR_BYTES`, `BLOCK_CEILING_BYTES`
/// and `WIDTH_PENALTY_C1` below, which moved with it in one change (they were 112, 300,000, 2^29 and 112 on the 6,920 B payment). A consensus constant:
/// never moved alone (`bench/fee_model/basis_778.py` fails on any set that is neither this one nor the old one).
pub const FEE_PRICE_PER_BYTE: u128 = 894;

/// The floor every effective median is clamped above, and the genesis value both windows are
/// implicitly prefilled with (D-30 item 1): without the prefill, a majority miner reaches the
/// block-size ceiling on day 1 (`docs/design.md` I-10, `bench/fee_model/median_sim.py`
/// `--no-prefill`).
/// ⛔ **Kept at 27,230 B a block at 60 s: a NAMED EXCEPTION to D-805 §3 (D-815 §1, Story 1.25).** The reason when it was ruled: `M3_BLOCK_FLOOR_BYTES`, then half
/// its present size, could not exceed a halved floor (13,615). Since D-846 `M3_BLOCK_FLOOR_BYTES` is 32,768, above this floor; the floor is unchanged all the same
/// (D-846, D-849 item 4). Its cost, stated: a hobbyist's penalty-free day doubles (twice the blocks), to about 37.6 MB of kept state and about 35 AGC at full floor blocks.
pub const MEDIAN_FLOOR_BYTES: u128 = 27_230;

/// The short window's length in blocks (D-30; Monero's own figure was 100 at 120 s). ⭐ **200 at 60 s (D-815 §1, Story 1.25)**: the window keeps
/// its wall-clock length (`docs/fees.md`'s growth schedule is wall-clock).
pub const SHORT_WINDOW_BLOCKS: u64 = 200;

/// The long-term window's length in blocks: one year (D-31; raised from Monero's figure of 100,000). ⭐ **525,600 at 60 s (D-815 §1, Story 1.25)**;
/// it was 262,800 at 120 s. Equal to `BLOCKS_PER_YEAR` by test.
pub const LONG_WINDOW_BLOCKS: u64 = 525_600;

/// How many multiples of the long-term median the effective median may reach before the surge cap
/// binds (D-30). ⭐ **D-919 item 1 (B3 (b), Story 17.28): 3, was 10 (D-30)**; 3 times the long-term median is the most the short window may lift
/// the effective median. With `Ml` at the floor the surge cap is 81,690 B and a block weighs at most 163,380 B (272,300 B and 544,600 B at 10;
/// `docs/fees.md` section 4.4).
pub const SURGE_FACTOR: u128 = 3;

/// The absolute block-size ceiling, whatever the median says (D-25). ⭐ **2^25 at 60 s (D-815 §1, Story 1.25; 2^26 at 120 s)**: the 1B-wallet block at 60 s
/// (23,148 × 778 B = 18.0 MB, the sizing of Story 14.8; 23,148 × 751 B = 17.4 MB since Story 24.7a) fills 53.7 % (51.8 %), as before, and `FEE_PRICE_PER_BYTE` = `round(0.1 × TAIL_REWARD ÷ BLOCK_CEILING_BYTES)` stays 894.
pub const BLOCK_CEILING_BYTES: u128 = 1 << 25;

/// D-34's width-penalty constant. Numerically the same as `FEE_PRICE_PER_BYTE` (`bench/fee_model/
/// penalty_in_fees.py`: "C1 = 894 on the 778 B payment (D-234)", derived there; the price is unchanged on the 751 B payment) — named separately because it plays a different role
/// (a penalty rate, not a fee floor), even though D-34 chose the same number so that claim 1 below
/// holds with no slack.
pub const WIDTH_PENALTY_C1: u128 = FEE_PRICE_PER_BYTE;

/// Monero's median convention (`epee misc_language.h:51-69`, read via `bench/fee_model/
/// median_sim.py`): for an even-length window, the **floor of the mean** of the two middle values;
/// for an odd length, the middle value. `xs` need not be sorted — this sorts a copy — and must be
/// non-empty (every window this crate builds always has at least `MEDIAN_FLOOR_BYTES`-worth of
/// genesis-prefilled entries, so an empty window is a caller bug, not a chain state).
pub fn monero_median(xs: &[u128]) -> u128 {
    assert!(!xs.is_empty(), "median of an empty window");
    let mut v = xs.to_vec();
    v.sort_unstable();
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2
    }
}

/// The long-term median **Ml**, already floored at `MEDIAN_FLOOR_BYTES` (D-30): the plain
/// `monero_median` of the long-term window, never lower than the floor.
pub fn long_term_median(long_term_window: &[u128]) -> u128 {
    MEDIAN_FLOOR_BYTES.max(monero_median(long_term_window))
}

/// The effective median **M** (D-25/D-30): `max(FLOOR, min(max(Ml, Ms), SURGE_FACTOR * Ml))`.
///
/// `ml` must already be floored (`long_term_median`'s return value); `ms` is the plain
/// `monero_median` of the short window, not floored on its own — only `M` as a whole is.
pub fn effective_median(ml: u128, ms: u128) -> u128 {
    MEDIAN_FLOOR_BYTES.max(ml.max(ms).min(SURGE_FACTOR * ml))
}

/// The maximum a block may weigh (D-25): `min(2M, BLOCK_CEILING_BYTES)`. "Weigh" is the FEE WEIGHT (Story 17.18, `mechanisms.md` §2);
/// the node also holds the WHOLE encoding, header included, to `BLOCK_CEILING_BYTES`.
pub fn max_block_bytes(m: u128) -> u128 {
    (2 * m).min(BLOCK_CEILING_BYTES)
}

/// Clamps a block's weight before it enters the long-term window (D-31, Monero's own long-term
/// weight clamp): `[Ml * 10 // 17, Ml + Ml * 7 // 10]` (≈ `[Ml / 1.7, Ml * 1.7]` in exact integer
/// form). This is what keeps the long-term median from being moved far by any single block.
/// `ml` must already be floored (`long_term_median`).
pub fn clamp_long_term_weight(w: u128, ml: u128) -> u128 {
    let lower = ml * 10 / 17;
    let upper = ml + ml * 7 / 10;
    w.clamp(lower, upper)
}

/// D-34's width penalty, burned from fees and never from the block reward: `0` for `w <= m`,
/// otherwise `C1 * (w - m)^2 / m`, `u128`, floor division.
///
/// ⛔ **The per-step floor does not commute here either** (the same warning as `k_stepwise`): this
/// exact integer formula, computed in this exact order, is the consensus rule. A rescaled or
/// reordered computation that happens to be "the same real number" is a fork if it rounds
/// differently on even one `(w, m)`.
pub fn width_penalty(w: u128, m: u128) -> u128 {
    assert!(m > 0, "width_penalty: the effective median is always >= MEDIAN_FLOOR_BYTES; m == 0 means the caller bypassed effective_median's floor");
    if w <= m {
        return 0;
    }
    let d = w - m;
    // d <= m (max_block_bytes caps w at 2m), so d*d <= m^2 <= (2^26)^2 = 2^52, and
    // WIDTH_PENALTY_C1 (894, < 2^10) * d * d < 2^62: far under u128::MAX (Story 14.8; it was 112 and 2^29, < 2^65).
    WIDTH_PENALTY_C1 * d * d / m
}

/// D-34's invariant: the penalty never exceeds the fees collected on the bytes above the median,
/// so it can only burn fees, never the block reward (`bench/fee_model/penalty_in_fees.py` claim 1).
/// Holds for every `w` in `[m, 2m]`, which is every `w` `max_block_bytes` ever allows.
///
/// ⭐ **The proof, for the FEE WEIGHT (Story 17.18, D-829 A4, DR-3).** `w` is a block's fee weight: its encoded length minus its
/// header's (`pow_data` included), never the whole block.
/// 1. For `m <= w <= 2m`: `P = C1 * (w - m)^2 / m <= C1 * (w - m)`, since `w - m <= m`. That is all this function checks.
/// 2. `w` is `u + f`: `u`, the bytes that pay no fee (the coinbase and the counts, 92 B at list-set version 0), and `f`, the payments
///    and items, each of which pays at least `FEE_PRICE_PER_BYTE` a byte. So `fees >= FEE_PRICE_PER_BYTE * (w - u)`.
/// 3. `u <= MEDIAN_FLOOR_BYTES <= m` and `C1 == FEE_PRICE_PER_BYTE`, so `fees >= C1 * (w - u) >= C1 * (w - m) >= P`.
///
/// Step 3 is why the header is outside the weight: inside it, `u` holds the header, which a merge-mined block's miner is asked to
/// carry and which can pass the floor (46,544 B at most against 27,230), and then `u <= m` fails and an honest block, even an
/// empty one, can owe a penalty its fees cannot pay.
pub fn width_penalty_within_fees_above_median(w: u128, m: u128) -> bool {
    width_penalty(w, m) <= WIDTH_PENALTY_C1.saturating_mul(w.saturating_sub(m))
}

/// D-34: the coinbase a block of weight `w` may claim, given base reward `r`, total fees `fees`,
/// and the effective median `m` — **`R + fees − P`**, so the block reward `r` is never reduced;
/// only the fees above the median are ever burned. `docs/design.md` §8 K-3, `AGENTS.md`.
///
/// `None` if the D-34 invariant does not hold (a bug in the caller's `w`/`m`, since
/// `max_block_bytes` already limits `w <= 2m`, where `width_penalty` sits exactly at its ceiling
/// `C1 * (w - m)`) or if `fees` do not cover `P` (cannot happen when every included transaction
/// separately met the `FEE_PRICE_PER_BYTE` floor, since then `fees >= FEE_PRICE_PER_BYTE * w >=
/// C1 * (w - m) >= P`; checked here anyway rather than trusted).
pub fn coinbase_with_width_penalty(r: u128, fees: u128, w: u128, m: u128) -> Option<u128> {
    if !width_penalty_within_fees_above_median(w, m) {
        return None;
    }
    let p = width_penalty(w, m);
    let paid_fees = fees.checked_sub(p)?;
    r.checked_add(paid_fees)
}

/// One award, drawn down in tranches. `docs/design.md` §6.5.
#[derive(Debug, Clone)]
pub struct Award {
    pub total: u128,
    pub progress_bps: u16,
    pub released: u128,
    pub expiry_epoch: u32,
    /// What the claim encumbered (`total` once claimed, else 0). §5.2.
    pub encumbered: u128,
    /// Expired, cancelled or fully paid: `advance` refuses a settled award.
    pub settled: bool,
}

impl Award {
    pub fn new(total: u128, expiry_epoch: u32) -> Self {
        Self { total, progress_bps: 0, released: 0, expiry_epoch, encumbered: 0, settled: false }
    }
    /// A progress attestation. Returns the tranche due.
    ///
    /// ⛔ Two rules, both of which fail silently if missed (§6.5):
    /// the ratchet is **strict**, and `due` is computed **from the total**, never by
    /// summing slices — which is what makes the final tranche land exactly on `total`.
    pub fn advance(&mut self, bps: u16, epoch_now: u32) -> Result<u128, &'static str> {
        if self.settled { return Err("award is settled"); }
        if epoch_now > self.expiry_epoch { return Err("award has expired"); }
        if bps > FULL_BPS { return Err("bps exceeds 100%"); }
        if bps <= self.progress_bps { return Err("progress must strictly increase"); }
        let cumulative = self.total * bps as u128 / u128::from(FULL_BPS);
        let due = cumulative - self.released;
        self.released += due;
        self.progress_bps = bps;
        Ok(due)
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 5.2: registering an award (D-45 items 1-3, D-47, D-52; `docs/design.md` §6.1a, §6.4, §5.2a).
// The social layer signs one `Award { code, city, total, schedule, C, expiry }` (D-59, D-132, D-134, D-135: `C = H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch)`) with the city's own key;
// the chain verifies ONE signature and records the award, which is also the claim (the total is
// encumbered under §5.2a's cap, by `Treasury::claim`: called here, never restated). The signature
// itself is the node's (`Ed25519Strict`); the model takes its verdict as a bool, so every other rule
// is stated once, here, and the node's outcomes are cross-checked against it.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// D-52: the hard cap on an award's checkpoints. ⛔ **An I-10 bound, not a policy preference** (D-26):
/// D-47 fixes the hash-chain length at award time, so without it one signed award could force every
/// node to store and walk an arbitrarily long chain. The value is this story's proposal, with the
/// state cost shown: a stored award is at most 32 (`code`, D-59) + 4 (city) + 16 (total) + 4 (expiry) + 32 (`C`) + 1 +
/// 2 x 16 (schedule) + the award's 2 + 16 + 16 + 1 of progress = 156 bytes, and a chain walk is at
/// most 16 hashes. Sixteen is a checkpoint a fortnight for the six-month expiry. Changing it is a
/// fork, and the node refuses to start on a different value (a test pins both).
pub const MAX_CHECKPOINTS: usize = 16;

/// D-59 (H-1): the domain tag of the commitment role, `C = H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch, city)`
/// (D-132, D-134, D-135; Story 17.12 added `city`, D-829 A1). ⛔ The one copy (NFR4).
pub const TAG_AWARD_COMMIT: &[u8] = b"AGC/v1/award-commit";
/// Story 9.7 (D-132): the domain tag of the first sync's signature, `Sign(k1, P(TAG_SYNC_SIGNATURE) || C || payee)` (`P`: the chain prefix, D-212). A SIGNATURE
/// tag, not a Poseidon2 role: it prefixes the signed bytes (`sync_message`) and is in no circuit. ⛔ The one copy (NFR4).
/// Distinct from every other tag, so a signature made for another purpose is never read as a sync.
pub const TAG_SYNC_SIGNATURE: &[u8] = b"AGC/v1/award-sync-sig";
/// D-59 (H-1): the domain tag of the link role, `k(i-1) = H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, k(i))` (Story 5.3 checks it;
/// Story 17.12 added `ctx` and `G`, D-829 A1).
/// ⛔ The one copy (NFR4). Distinct from `TAG_AWARD_COMMIT`, so a head is never read as a link nor a link as a head.
pub const TAG_PROGRESS_LINK: &[u8] = b"AGC/v1/progress-link";

/// Story 8.1 (H-1): the domain tag of the Foundation's city permutation. ⛔ The one copy (NFR4). Not a Poseidon2
/// role and in no circuit: it prefixes the SHA-256 inputs that derive the permutation from the frozen roster file
/// (`permutation.rs`). 23 bytes, so it is also a legal `tag_field`; distinct from every other tag.
pub const TAG_CITY_PERMUTATION: &[u8] = b"AGC/v1/city-permutation";

pub mod permutation;
pub mod foundation;
pub mod rekey;
pub mod note_pool;
pub mod k_tree;

/// A tag as the field element the chain hash absorbs first: its ASCII bytes, big-endian, zero-extended to 32 bytes
/// (`circuits/payment/README.md`, "The domain-tag registry"; the node's `poseidon2::tag` does the same).
pub fn tag_field(tag: &[u8]) -> [u8; 32] {
    assert!(tag.len() <= 32, "a tag is at most 32 bytes");
    let mut f = [0u8; 32];
    f[32 - tag.len()..].copy_from_slice(tag);
    f
}

/// Story 9.7 (D-135, `mechanisms.md` §5 item 1): `K1`, a 32-byte compressed Ed25519 key, enters the commitment as TWO field
/// elements, `K1_hi` (bytes 0-15) and `K1_lo` (bytes 16-31), each a big-endian 128-bit integer zero-extended to 32 bytes. Every
/// half is below the field's modulus, so every key hashes, and the split is injective. ⛔ DEFINED here, once (NFR4).
pub fn split_k1(k1: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let mut hi = [0u8; 32];
    let mut lo = [0u8; 32];
    hi[16..].copy_from_slice(&k1[..16]);
    lo[16..].copy_from_slice(&k1[16..]);
    (hi, lo)
}

/// `expiry_epoch` as the field element the commitment absorbs: big-endian, zero-extended to 32 bytes (D-134).
pub fn epoch_field(epoch: u32) -> [u8; 32] {
    let mut f = [0u8; 32];
    f[28..].copy_from_slice(&epoch.to_be_bytes());
    f
}

/// `city` as a field element: big-endian, zero-extended to 32 bytes.
pub fn city_field(city: u32) -> [u8; 32] {
    let mut f = [0u8; 32];
    f[28..].copy_from_slice(&city.to_be_bytes());
    f
}

/// Story 17.12 (D-829 A1): `ctx = (expiry_epoch << 32) | city` as a `u64` in one field element, big-endian, zero-extended.
pub fn link_ctx(expiry_epoch: u32, city: u32) -> [u8; 32] {
    let mut f = [0u8; 32];
    f[24..].copy_from_slice(&((u64::from(expiry_epoch) << 32) | u64::from(city)).to_be_bytes());
    f
}

/// `C = H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch, city)`: the commitment role (D-132, D-134, D-135; the city, Story 17.12).
/// `K1` is the PUBLIC key of `k1`. A 6-input sponge.
pub fn award_commitment<E>(
    mut sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>,
    code: &[u8; 32],
    k1_public: &[u8; 32],
    expiry_epoch: u32,
    city: u32,
) -> Result<[u8; 32], E> {
    let (hi, lo) = split_k1(k1_public);
    sponge(&[tag_field(TAG_AWARD_COMMIT), *code, hi, lo, epoch_field(expiry_epoch), city_field(city)])
}

/// **D-212 (Story 12.1), `mechanisms.md` §1.2: the width of the chain prefix**: one full SHA-256 block.
pub const CHAIN_PREFIX_BYTES: usize = 64;
/// The longest domain tag a chain prefix can carry: `tag ‖ G` must fit the 64 bytes (`G` is 32).
pub const CHAIN_TAG_MAX_BYTES: usize = 32;

/// **The chain prefix `P(tag) = tag ‖ G ‖ 0x00…`, padded with zero bytes to exactly 64 bytes** (D-212, `mechanisms.md` §1.2). `tag`
/// is the signed message's ASCII domain tag (at most [`CHAIN_TAG_MAX_BYTES`], no length prefix) and `genesis` the 32-byte hash of
/// this network's AGC genesis block. ⛔ DEFINED here, once (NFR4); the node calls it and never restates it. `G` is never sent, so
/// the binding adds 0 bytes on the wire. **Panics** on a tag over 32 bytes: that is a defect in a constant, found by the first test
/// that builds the digest, never a runtime input.
pub fn chain_prefix(tag: &[u8], genesis: &[u8; 32]) -> [u8; CHAIN_PREFIX_BYTES] {
    assert!(tag.len() <= CHAIN_TAG_MAX_BYTES, "a chain-prefix tag is at most {CHAIN_TAG_MAX_BYTES} bytes");
    let mut p = [0u8; CHAIN_PREFIX_BYTES];
    p[..tag.len()].copy_from_slice(tag);
    p[tag.len()..tag.len() + 32].copy_from_slice(genesis);
    p
}

/// Story 9.7, chain-bound by D-212: the bytes `k1` signs at the first sync: `P(TAG_SYNC_SIGNATURE) ‖ C ‖ payee` (128 bytes), `P` being
/// [`chain_prefix`] over `genesis`. ⛔ DEFINED here, once (NFR4). Ed25519 hashes it in two SHA-512 blocks, as it did the old 85 bytes.
pub fn sync_message(genesis: &[u8; 32], c: &[u8; 32], payee: &[u8; 32]) -> Vec<u8> {
    let mut m = Vec::with_capacity(CHAIN_PREFIX_BYTES + 64);
    m.extend_from_slice(&chain_prefix(TAG_SYNC_SIGNATURE, genesis));
    m.extend_from_slice(c);
    m.extend_from_slice(payee);
    m
}

/// `k(i-1) = H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, k(i))`: the link role (Story 17.12, D-829 A1). `ctx` is [`link_ctx`]
/// of the award's expiry and city; `G` is the chain's genesis hash, split as `K1` is.
pub fn progress_link<E>(
    mut sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>,
    code: &[u8; 32],
    expiry_epoch: u32,
    city: u32,
    genesis: &[u8; 32],
    k_i: &[u8; 32],
) -> Result<[u8; 32], E> {
    let (g_hi, g_lo) = split_k1(genesis);
    sponge(&[tag_field(TAG_PROGRESS_LINK), *code, link_ctx(expiry_epoch, city), g_hi, g_lo, *k_i])
}

/// The 100% mark: the last entry of every schedule, in basis points.
pub const FULL_BPS: u16 = 10_000;

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 9.1 (D-130): Mechanism 3's limits. ⛔ DEFINED in `docs/mechanisms.md` §2 and nowhere else; these are the model's copies
// (NFR4), each citing it, and the node reads them from here. Every one is frozen at genesis (a change is a hard fork), and
// `tests/stages.rs` pins every value. Worst-case row arithmetic against I-10: `docs/design.md` §2 (the "Worst-case rows against I-10" bullet).
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// `mechanisms.md` §2 `MIN_AWARD_TOTAL`: 1 AGC. An award with a smaller `total` is refused (`validate_shape`): it is what makes
/// every award row cost real cap.
pub const MIN_AWARD_TOTAL: u128 = COIN;
/// `mechanisms.md` §2 `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` (D-206): 1 Foundation payment a block, inside `M3_BLOCK_SHARE`'s 5 %. A RATE,
/// not a quota: there is no monthly or yearly cap on Foundation payments.
/// ⭐ **1 at 60 s (Story 17.16, D-829 A3: a payment mints a note, so the rate an hour is kept at 60; 2 at 120 s).**
pub const FOUNDATION_MAX_PAYMENTS_PER_BLOCK: usize = 1;
/// `mechanisms.md` §2 `MIN_FOUNDATION_PAYMENT` (D-206): 1 AGC. A Foundation payment with a smaller `amount` is refused (`BelowMinimum`).
pub const MIN_FOUNDATION_PAYMENT: u128 = COIN;
/// `mechanisms.md` §2 `FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` (Story 17.19, D-829 A5, DW-566): a Foundation payment's `expiry_height` is at most the carrying
/// block's height plus this (10,080 blocks, 7 days at the 60 s block). One further is refused (`ExpiryTooFar`).
pub const FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS: u64 = 10_080;
/// `mechanisms.md` §2 `M3_BLOCK_SHARE`: Mechanism 3's items (awards, stage actions and cancels together) AND, since Story 8.7d (D-206), the Foundation's
/// payments' bytes use at most this many
/// percent of the effective median width `M`; payments always keep the rest ([`m3_block_budget`]).
pub const M3_BLOCK_SHARE_PERCENT: u128 = 5;
/// `mechanisms.md` §2 `M3_BLOCK_FLOOR_BYTES` (D-146, the founder, 2026-11-12): the Mechanism 3 byte budget is never below this many bytes, whatever the median. 5 % of the
/// 27,230 B median floor is only 1,361 B, which no term chunk (4,096 B) or seal (24,576 B) fits, so the budget is the larger of the share and this flat floor (DW-830).
/// ⭐ **32,768 since Story 23.3 (D-846, was 16,384):** four hybrid awards (8,041 B each), and a floor block still carries one payment of the largest size
/// (32,768 + 1,593 <= `max_block_bytes(MEDIAN_FLOOR_BYTES)` = 54,460; Story 24.7a, it was one 778 B payment).
pub const M3_BLOCK_FLOOR_BYTES: u128 = 32_768;
/// `mechanisms.md` §2 `MAX_AWARDS_PER_BLOCK`: 32 new awards a block (64 at 120 s).
/// ⭐ **32 at 60 s (Story 1.25, D-816: a limit on the RATE of new state rows halves with the block, so D-124's worst case per epoch is kept; 64 at 120 s).**
pub const MAX_AWARDS_PER_BLOCK: usize = 32;
/// `mechanisms.md` §2 `MAX_AWARDS_PER_CITY_PER_BLOCK`: 2 (4 at 120 s).
/// ⭐ **2 at 60 s (Story 1.25, D-816; 4 at 120 s)**: a city's new-award rate per epoch is kept.
pub const MAX_AWARDS_PER_CITY_PER_BLOCK: usize = 2;
/// `mechanisms.md` §2 `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK`: 8 stage actions and cancels together, per city.
/// ⭐ **8 at 60 s (Story 17.16, D-829 A3: a release mints a note, so a city's rate an hour is kept at 480; 16 at 120 s).**
pub const MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK: usize = 8;
/// `mechanisms.md` §2 `MAX_AWARD_EXPIRY_EPOCHS`: `expiry_epoch - registration_epoch <= 6`.
pub const MAX_AWARD_EXPIRY_EPOCHS: u32 = 6;
/// `mechanisms.md` §2 `MAX_PRUNE_PER_BLOCK`: at most 256 award rows are pruned to tombstones in one block.
pub const MAX_PRUNE_PER_BLOCK: usize = 256;

/// The bytes Mechanism 3's items may take in a block whose effective median (as of the parent) is `median`:
/// `M3_BLOCK_SHARE_PERCENT` percent of it, floored (`mechanisms.md` §2 `M3_BLOCK_SHARE`), but never less than [`M3_BLOCK_FLOOR_BYTES`] (D-146): at the 27,230 B
/// median floor the share alone is 1,361 B and the budget is 32,768 B; the share governs from a median of 655,360 B up (Story 23.3, D-846; 16,384 B and 327,680 B before). "The budget grows with the median width" (D-130 §2).
pub fn m3_block_budget(median: u128) -> u128 {
    (median.saturating_mul(M3_BLOCK_SHARE_PERCENT) / 100).max(M3_BLOCK_FLOOR_BYTES)
}

/// The largest [`m3_block_budget`] any block can have: the budget at the block ceiling's median. A bound for a decoder that
/// does not hold the chain state (the relay's pre-decode limit), never the rule itself.
pub fn m3_block_budget_ceiling() -> u128 {
    m3_block_budget(BLOCK_CEILING_BYTES)
}

/// The signed content of an award, in full. ⛔ There is no `recipient` (I-3 / N-1): the payee binds
/// at the first sync, to the wallet that presents `k1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwardTerms {
    /// D-59: a 32-byte label the social layer picks at award pre-generation. Public, signed, stored; it separates, it does
    /// not key, and it carries no secrecy burden. ⛔ It is NOT an identity and has NO uniqueness rule: a shared link implies
    /// a shared head (`C` absorbs `code`), and a shared `C` is already refused.
    pub code: [u8; 32],
    pub city: u32,
    /// The winning bid: a number the social layer chose, validated here only against the §5.2a cap.
    pub total: u128,
    /// Cumulative basis points released at each checkpoint: strictly increasing, ending at 10000,
    /// at most `MAX_CHECKPOINTS` long.
    pub schedule: Vec<u16>,
    /// `C = H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch, city)` (`award_commitment`): the head of the checkpoint hash chain; with `city` it is the award's identity.
    pub commitment: [u8; 32],
    pub expiry_epoch: u32,
}

/// Story 17.12 (DR-21): the refusal of a non-canonical `code` at registration.
pub const ERR_CODE_NOT_CANONICAL: &str = "award: code is not a canonical field element, so no hash absorbs it";

/// Story 9.7 (D-135, `mechanisms.md` §5 item 1b): the hash field's modulus (BN254 scalar field `r`), 32 big-endian bytes. A `C` at
/// or above it is no hash output. The node holds the same bytes for its own checks (`BN254_FR_MODULUS_BE`); a node test pins equality.
pub const HASH_FIELD_MODULUS_BE: [u8; 32] = [
    0x30, 0x64, 0x4e, 0x72, 0xe1, 0x31, 0xa0, 0x29, 0xb8, 0x50, 0x45, 0xb6, 0x81, 0x81, 0x58, 0x5d, 0x28, 0x33, 0xe8, 0x48, 0x79,
    0xb9, 0x70, 0x91, 0x43, 0xe1, 0xf5, 0x93, 0xf0, 0x00, 0x00, 0x01,
];

impl AwardTerms {
    /// **Story 9.7 (D-135, `mechanisms.md` §5 item 1b): `C` must be canonical.** Registration cannot recompute `C`, but it can refuse
    /// one that no hash can output (big-endian value not below the modulus): such an award could hold its amount against the cap
    /// and never sync.
    pub fn check_commitment_canonical(&self) -> Result<(), &'static str> {
        if self.commitment < HASH_FIELD_MODULUS_BE {
            Ok(())
        } else {
            Err("award: C is not a canonical field element, so no hash outputs it")
        }
    }

    /// **Story 17.12 (DR-21): `code` must be canonical** (below the field modulus), as `C` must be: a `code` no field element equals
    /// cannot be hashed into `C` or a link.
    pub fn check_code_canonical(&self) -> Result<(), &'static str> {
        if self.code < HASH_FIELD_MODULUS_BE {
            Ok(())
        } else {
            Err(ERR_CODE_NOT_CANONICAL)
        }
    }

    /// The rules that need no state: the schedule (D-52) and the roster range of the city.
    pub fn validate_shape(&self) -> Result<(), &'static str> {
        // Story 10.4: the shape bound is the circuit's `CITY_ID_BOUND` (an added city has an id past `CITY_COUNT`); whether the id is a LIVE
        // city is the node's check (genesis roster plus the cities a decision admitted), not a constant this crate can know.
        if self.city >= CITY_ID_BOUND {
            return Err("award: the city is not on the roster");
        }
        if self.total < MIN_AWARD_TOTAL {
            return Err("award: the total is below MIN_AWARD_TOTAL (1 AGC)");
        }
        // Story 2.19: a release pays a NOTE, and a note's amount is a u64 (the circuit range-checks it). `due <= total`, so a total
        // that fits a u64 means no release can ever be refused on this bound after its award was accepted: the bound is HERE, at
        // registration, and not at the release that would strand the award. A structural width, not a mechanism constant.
        if self.total > u128::from(u64::MAX) {
            return Err("award: the total does not fit a note's u64 amount");
        }
        if self.schedule.is_empty() {
            return Err("award: the schedule is empty");
        }
        if self.schedule.len() > MAX_CHECKPOINTS {
            return Err("award: the schedule has more than MAX_CHECKPOINTS checkpoints");
        }
        if self.schedule.last() != Some(&FULL_BPS) {
            return Err("award: the schedule must end at 10000");
        }
        let mut prev = 0u16;
        for &bps in &self.schedule {
            if bps <= prev {
                return Err("award: the schedule must be strictly increasing (and its first entry above zero)");
            }
            prev = bps;
        }
        Ok(())
    }

    /// **Story 9.1 (D-130, DW-342): the expiry window at registration.** The award must not already be expired
    /// (`expiry_epoch >= registration_epoch`) and must not outlive `MAX_AWARD_EXPIRY_EPOCHS` epochs
    /// (`expiry_epoch - registration_epoch <= 6`). A function of the terms and the block's epoch alone.
    pub fn check_expiry_window(&self, registration_epoch: u32) -> Result<(), &'static str> {
        if self.expiry_epoch < registration_epoch {
            return Err("award: the expiry epoch is already past");
        }
        if self.expiry_epoch - registration_epoch > MAX_AWARD_EXPIRY_EPOCHS {
            return Err("award: the expiry is more than MAX_AWARD_EXPIRY_EPOCHS after the registration epoch");
        }
        Ok(())
    }
}

/// Story 5.3: the part of an award's state the hash chain adds. `payee` is bound at the first sync, to the payee the
/// holder of `k1` SIGNED (D-132: I-3 / N-1, the social layer never holds a destination key), and every later release pays
/// it and no other. `last_link` is the last VERIFIED link: after the first sync it is `K1`, the PUBLIC key (`linked` false);
/// after the first release it is `k2`, then `k3`, and so on (`linked` true). Before the first sync the state is all zero.
/// The chain never needs an earlier one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChainState {
    pub payee: Option<[u8; 32]>,
    pub last_link: [u8; 32],
    /// Story 9.7: false while `last_link` is still `K1` (the first release links `k2` to it), true once it is a hash-chain link.
    pub linked: bool,
    /// **Story 9.12 (D-204 P-2, D-205):** the height of the block that carried the first sync. Zero before the first sync. The first
    /// release (`linked == false`) is refused until the chain tip is [`check_release`]'s `depth` blocks past it.
    pub sync_height: u64,
}

/// The refusal a hasher error is turned into: a link whose hash cannot be computed (a non-canonical field element, D-61,
/// or a failed hasher) cannot verify, so it pays nothing. ⛔ This is the EXISTING rule ("a random 32 bytes is rejected"),
/// not a new one.
pub const ERR_UNHASHABLE: &str = "link: the chain hash refused its input, so the link cannot verify";

/// **Story 9.12 (D-204 P-2, D-205): the first release waits for a deep sync.** The first release publishes `k1`, the key that signs
/// the first sync; if a reorg orphaned both, anyone could sign a sync for their own payee. So it is refused until the sync is
/// `depth` blocks deep (`depth` is `MAX_REWIND_DEPTH` on mainnet, a per-network function in the node; beyond it no node follows a reorg).
pub const ERR_FIRST_RELEASE_TOO_SHALLOW: &str =
    "release: the first release waits until its sync is the network's first-release depth blocks deep (MAX_REWIND_DEPTH on mainnet)";

/// The checkpoint a release must name next: the first schedule entry strictly above `progress_bps`. ⛔ The chain's length
/// is fixed at award time (D-47), so a stage can never be skipped, added or repeated.
pub fn next_checkpoint(schedule: &[u16], progress_bps: u16) -> Option<u16> {
    schedule.iter().copied().find(|&b| b > progress_bps)
}

/// **The first sync** (D-45 item 3, D-132): `H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch) == C` with the REGISTERED
/// award's expiry, and `k1`'s signature over `sync_message(G, C, payee)` verifies under `K1` (`G`: the chain's genesis, D-212). Pure: it changes nothing, and the
/// caller binds the payee. Order: cheap state checks first, the hash, then the one signature. ⛔ `k1` is never an input.
pub fn check_sync<E, S: SignatureScheme<[u8; 32]>>(
    sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>,
    terms: &AwardTerms,
    award: &Award,
    state: &ChainState,
    k1_public: &[u8; 32],
    payee: &[u8; 32],
    signature: &[u8],
    epoch_now: u32,
    genesis: &[u8; 32],
) -> Result<(), &'static str> {
    if state.payee.is_some() {
        return Err("sync: the award is already synced");
    }
    if award.settled {
        return Err("award is settled");
    }
    if epoch_now > award.expiry_epoch {
        return Err("award has expired");
    }
    let head =
        award_commitment(sponge, &terms.code, k1_public, terms.expiry_epoch, terms.city).map_err(|_| ERR_UNHASHABLE)?;
    if head != terms.commitment {
        return Err("sync: H(TAG_AWARD_COMMIT, code, K1, expiry, city) does not equal C");
    }
    if !S::verify(k1_public, &sync_message(genesis, &terms.commitment, payee), signature) {
        return Err("sync: the signature by k1 over (C, payee) does not verify under K1");
    }
    Ok(())
}

/// **A release**: `bps` is the next checkpoint and `H(TAG_PROGRESS_LINK, code, k_i) == last_link`. Pure. ⛔ No signature,
/// no lookup, no network (N-2): one hash. The strict ratchet and expiry come from `Award::advance`, run on a copy first
/// so a replay is refused for the ratchet's reason, before any hashing.
///
/// **Story 9.7 (D-132): the first release also links `k2` to `K1`.** While `state.linked` is false, `last_link` is `K1` and the
/// hash of `k_i` is `k1`, whose public key (`public_of`, the node's one scalar multiplication) must equal it.
/// **Story 9.12 (D-204 P-2): that first release is also refused until the sync is `first_release_depth` blocks deep** (tip
/// `height_now - 1` minus `state.sync_height`), so a reorg that orphans the release has already been refused by every node.
pub fn check_release<E>(
    sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>,
    public_of: impl FnOnce(&[u8; 32]) -> [u8; 32],
    terms: &AwardTerms,
    award: &Award,
    state: &ChainState,
    k_i: &[u8; 32],
    bps: u16,
    epoch_now: u32,
    height_now: u64,
    first_release_depth: u64,
    genesis: &[u8; 32],
) -> Result<(), &'static str> {
    if state.payee.is_none() {
        return Err("release: the award has not been synced (K1 first)");
    }
    // Story 9.12: `height_now` is the height of the block carrying the release; the chain tip it extends is `height_now - 1`.
    // The sync must be `first_release_depth` blocks behind that tip.
    if !state.linked && height_now.saturating_sub(1).saturating_sub(state.sync_height) < first_release_depth {
        return Err(ERR_FIRST_RELEASE_TOO_SHALLOW);
    }
    award.clone().advance(bps, epoch_now)?;
    if next_checkpoint(&terms.schedule, award.progress_bps) != Some(bps) {
        return Err("release: bps is not the next checkpoint of the schedule");
    }
    let prev = progress_link(sponge, &terms.code, terms.expiry_epoch, terms.city, genesis, k_i).map_err(|_| ERR_UNHASHABLE)?;
    if state.linked {
        if prev != state.last_link {
            return Err("release: H(TAG_PROGRESS_LINK, code, ctx, G, k) does not equal the previous link");
        }
    } else if public_of(&prev) != state.last_link {
        return Err("release: the first release's link does not derive K1");
    }
    Ok(())
}

/// Story 5.7 (§6.5a, D-46 item 4): the signed content of a cancellation, in full. `code` and `city` are what the spec names;
/// `commitment` (`C`) is the store key and the award's only identity (D-59 §4: `code` is not one, so two awards may share it),
/// and it is signed too, so a cancellation names exactly one award and cannot be replayed onto another. ⛔ No money, no payee.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelTerms {
    pub code: [u8; 32],
    pub city: u32,
    pub commitment: [u8; 32],
}

/// The awards registered so far, keyed by `C`.
#[derive(Debug, Default)]
pub struct AwardRegistry {
    awards: std::collections::HashMap<(u32, [u8; 32]), (AwardTerms, Award, ChainState)>,
    /// Story 9.1 (D-129), bounded by Story 9.6 (D-134 (b)): the `C` of every pruned award, with the expiry epoch its award
    /// carried. While the tombstone lives, registering `C` again is a duplicate. It is dropped once `epoch > expiry`
    /// (`drop_tombstones`); `C` binds that expiry (Story 9.7), so a dropped `C` can be registered again only by the window's
    /// leave, which refuses it (`expiry < epoch`), and a re-registration under another expiry is a different `C`:
    /// a `C` pays at most once. Ordered by `(expiry, C)`: the drop order.
    tombstones: std::collections::BTreeSet<(u32, u32, [u8; 32])>,
}

impl AwardRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, city: u32, commitment: &[u8; 32]) -> Option<&Award> {
        self.awards.get(&(city, *commitment)).map(|(_, a, _)| a)
    }

    pub fn chain_state(&self, city: u32, commitment: &[u8; 32]) -> Option<&ChainState> {
        self.awards.get(&(city, *commitment)).map(|(_, _, s)| s)
    }

    pub fn len(&self) -> usize {
        self.awards.len()
    }

    pub fn is_empty(&self) -> bool {
        self.awards.is_empty()
    }

    /// Whether `(city, c)` was pruned (its row is a tombstone).
    pub fn is_pruned(&self, city: u32, c: &[u8; 32]) -> bool {
        self.tombstones.iter().any(|(_, k, t)| *k == city && t == c)
    }

    /// How many tombstones are held.
    pub fn tombstone_count(&self) -> usize {
        self.tombstones.len()
    }

    /// **Story 9.6 (D-134 (b), `mechanisms.md` §5 item 10): the ONE drop rule for tombstones.** Drops at most `budget` tombstones whose
    /// expiry has passed (`epoch > expiry`, the same predicate as `check_expiry_window`'s refusal `expiry < epoch`), GLOBALLY
    /// (every city, touched or not), oldest expiry first, ties by `C`. The block's budget is `MAX_PRUNE_PER_BLOCK` less the rows
    /// it pruned (row prunes first: they free cap). Returns how many were dropped.
    pub fn drop_tombstones(&mut self, epoch: u32, budget: usize) -> usize {
        let mut dropped = 0;
        while dropped < budget {
            match self.tombstones.first() {
                Some(&(expiry, city, c)) if epoch > expiry => {
                    self.tombstones.remove(&(expiry, city, c));
                    dropped += 1;
                },
                _ => break,
            }
        }
        dropped
    }

    /// **Story 9.1, lazy expiry (D-129, `mechanisms.md` §5 item 10): prunes the award `c` against `treasury`** (the award's
    /// city's). Only a SETTLED award or one whose expiry epoch has PASSED (`epoch > expiry_epoch`) is prunable. An unsettled
    /// expired award first disencumbers its remainder (`Treasury::expire`, so it stops counting against the cap), a settled one
    /// frees nothing; then its row becomes a tombstone of `C`. Returns the remainder freed. **Atomic**: on any error nothing
    /// changes.
    pub fn prune(&mut self, treasury: &mut Treasury, city: u32, c: &[u8; 32], epoch: u32) -> Result<u128, &'static str> {
        let (terms, award, _) = self.awards.get_mut(&(city, *c)).ok_or("prune: no live award is registered under this C")?;
        let expiry = terms.expiry_epoch;
        let mut freed = 0;
        if !award.settled {
            let mut next_t = treasury.clone();
            let mut next_a = award.clone();
            freed = next_t.expire(&mut next_a, epoch)?;
            *treasury = next_t;
        }
        self.awards.remove(&(city, *c));
        self.tombstones.insert((expiry, city, *c));
        Ok(freed)
    }

    /// Registers `terms` against `treasury` (which must be the treasury of `terms.city`) at `epoch`.
    /// `signature_ok` is the verdict of ONE signature check against that city's own key.
    /// **Atomic**: on any error nothing changes, in the registry or the treasury. Rejects, never clamps.
    pub fn register(
        &mut self,
        treasury: &mut Treasury,
        terms: &AwardTerms,
        signature_ok: bool,
        epoch: u32,
    ) -> Result<(), &'static str> {
        terms.validate_shape()?;
        if !signature_ok {
            return Err("award: the signature does not verify under the city's own key");
        }
        terms.check_commitment_canonical()?;
        terms.check_code_canonical()?;
        let key = (terms.city, terms.commitment);
        if self.awards.contains_key(&key) || self.is_pruned(terms.city, &terms.commitment) {
            return Err("award: duplicate C");
        }
        terms.check_expiry_window(epoch)?;
        let mut award = Award::new(terms.total, terms.expiry_epoch);
        let mut next = treasury.clone();
        next.claim(&mut award, epoch)?;
        *treasury = next;
        self.awards.insert(key, (terms.clone(), award, ChainState::default()));
        Ok(())
    }

    /// Story 5.3: the first sync of the award `c`. Binds `payee` and releases **0%**. Atomic.
    pub fn sync<E, S: SignatureScheme<[u8; 32]>>(
        &mut self,
        sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>,
        city: u32,
        c: &[u8; 32],
        k1_public: &[u8; 32],
        payee: [u8; 32],
        signature: &[u8],
        epoch: u32,
        height: u64,
        genesis: &[u8; 32],
    ) -> Result<(), &'static str> {
        let (terms, award, state) = self.awards.get_mut(&(city, *c)).ok_or("sync: no award is registered under this C")?;
        check_sync::<E, S>(sponge, terms, award, state, k1_public, &payee, signature, epoch, genesis)?;
        *state = ChainState { payee: Some(payee), last_link: *k1_public, linked: false, sync_height: height };
        Ok(())
    }

    /// Story 5.3: one release against `treasury` (the award's city's). Returns the bound payee and the tranche.
    /// **Atomic**: on any error nothing changes, in the registry or the treasury.
    pub fn release<E>(
        &mut self,
        sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>,
        public_of: impl FnOnce(&[u8; 32]) -> [u8; 32],
        treasury: &mut Treasury,
        city: u32,
        c: &[u8; 32],
        k_i: &[u8; 32],
        bps: u16,
        epoch: u32,
        height: u64,
        first_release_depth: u64,
        genesis: &[u8; 32],
    ) -> Result<([u8; 32], u128), &'static str> {
        let (terms, award, state) =
            self.awards.get_mut(&(city, *c)).ok_or("release: no award is registered under this (city, C)")?;
        check_release(sponge, public_of, terms, award, state, k_i, bps, epoch, height, first_release_depth, genesis)?;
        let mut next_t = treasury.clone();
        let mut next_a = award.clone();
        let due = next_t.release_tranche(&mut next_a, bps, epoch)?;
        let payee = state.payee.expect("check_release required a payee");
        *treasury = next_t;
        *award = next_a;
        state.last_link = *k_i;
        state.linked = true;
        Ok((payee, due))
    }

    /// Story 5.7: the city's key cancels the award `cancel.commitment` (`signature_ok` is the verdict of ONE check against
    /// `city_key[cancel.city]`). The remainder `encumbered - released` disencumbers; `progress_bps` and every paid tranche
    /// stand. Terminal: the award is settled, so no later link, release or second cancellation is accepted. Moves no money
    /// (`outflow` is untouched). Order: signature, lookup, identity (`code` and `city` must be the award's own), expiry,
    /// then settlement. **Atomic**: on any error nothing changes, in the registry or the treasury.
    pub fn cancel(
        &mut self,
        treasury: &mut Treasury,
        cancel: &CancelTerms,
        signature_ok: bool,
        epoch: u32,
    ) -> Result<u128, &'static str> {
        if !signature_ok {
            return Err("cancel: the signature does not verify under the city's own key");
        }
        let (terms, award, _) =
            self.awards.get_mut(&(cancel.city, cancel.commitment)).ok_or("cancel: no award is registered under this C")?;
        if terms.code != cancel.code || terms.city != cancel.city {
            return Err("cancel: the code or city is not this award's own");
        }
        if epoch > award.expiry_epoch {
            return Err("cancel: award has expired");
        }
        let mut next_t = treasury.clone();
        let mut next_a = award.clone();
        let rem = next_t.cancel(&mut next_a)?;
        *treasury = next_t;
        *award = next_a;
        Ok(rem)
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 5.1a: `city_key[city]`, the trust root of Mechanism 3 (D-45 items 1 and 4;
// `docs/decisions/payout-design-statement.md` §T; `docs/design.md` §6.1a, §6.5a). One public key per city,
// written at genesis. Every award and every cancellation is authorised by one signature, checked
// against the key stored for *that* city. This is the rule the node's `chain_storage::city_keys`
// stores and calls; it does not re-implement it (NFR4), and a test pins that both agree.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// The number of cities, and so the number of keys: the frozen roster's length (D-808; 28,536 under D-806 and 34,100 under D-9). The node's
/// `city_counters::ROSTER_LEN` is held equal to this by a test there.
pub const CITY_COUNT: usize = 28_414;

/// A city's public key: the 64-byte HYBRID key, `ed25519_pk || slh_pk` (Story 23.3, D-844; it was a 32-byte Ed25519 key). ⛔ A *public* key only: no
/// private key, no secret, ever reaches the chain or this model (`spec-5-1a`, Boundaries). Every place that means the Ed25519 HALF names
/// [`HYBRID_ED25519_KEY_BYTES`] explicitly (DW-1585).
pub type CityPublicKey = HybridPublicKey;

/// The signature scheme, kept abstract so the table's rule is stated once and the scheme is the
/// node's. `verify` must return `false`, never panic, on a key or signature it cannot decode.
///
/// `K` is the scheme's public key. It defaults to [`CityPublicKey`], which since Story 23.3 (D-844) is the 64-byte hybrid key, so `S: SignatureScheme`
/// means the hybrid scheme the city keys use. The per-award key `k1` / `K1` (DW-1562) stays a 32-byte Ed25519 key: its schemes are
/// `SignatureScheme<[u8; 32]>`.
pub trait SignatureScheme<K = CityPublicKey> {
    fn verify(public_key: &K, msg: &[u8], signature: &[u8]) -> bool;
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 23.1 (D-844): the HYBRID authority signature, `docs/mechanisms.md` §1.5: Ed25519 AND
// SLH-DSA-SHA2-128s (FIPS 205) over the same 32-byte digest, both required, Ed25519 first.
// The model holds the RULE and takes the two half-verifiers from its caller, so the crate keeps
// no runtime dependency (D-60). ⚠️ Ruled, not yet carried: no item or key table uses it, and the
// node's `HybridStrict` (Story 23.2) has no live caller (23.3 to 23.5). `[CANDIDATE]`; I-9 stands.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// The Ed25519 half of a hybrid public key, in bytes.
pub const HYBRID_ED25519_KEY_BYTES: usize = 32;
/// The SLH-DSA half of a hybrid public key, `PK.seed ‖ PK.root`, in bytes.
pub const HYBRID_SLH_DSA_KEY_BYTES: usize = 32;
/// A hybrid public key, `ed25519_pk ‖ slh_pk` (`mechanisms.md` §1.5).
pub const HYBRID_KEY_BYTES: usize = HYBRID_ED25519_KEY_BYTES + HYBRID_SLH_DSA_KEY_BYTES;
/// The Ed25519 half of a hybrid signature, in bytes.
pub const HYBRID_ED25519_SIGNATURE_BYTES: usize = 64;
/// The SLH-DSA-SHA2-128s half of a hybrid signature (FIPS 205, Table 2), in bytes.
pub const HYBRID_SLH_DSA_SIGNATURE_BYTES: usize = 7_856;
/// A hybrid signature, `ed25519_sig ‖ slh_sig` (`mechanisms.md` §1.5).
pub const HYBRID_SIGNATURE_BYTES: usize = HYBRID_ED25519_SIGNATURE_BYTES + HYBRID_SLH_DSA_SIGNATURE_BYTES;
/// The message both halves sign: an item's chain-prefixed digest.
pub const HYBRID_MESSAGE_BYTES: usize = 32;
/// The FIPS 205 context string of the SLH-DSA half (16 ASCII bytes). The Ed25519 half has none.
pub const HYBRID_CONTEXT: &[u8] = b"AGC/v1/authority";

const _: () = assert!(HYBRID_KEY_BYTES == 64 && HYBRID_SIGNATURE_BYTES == 7_920 && HYBRID_CONTEXT.len() == 16);

/// A hybrid public key: the Ed25519 key, then the SLH-DSA key. ⛔ A *public* key only.
pub type HybridPublicKey = [u8; HYBRID_KEY_BYTES];

/// **The one statement of the hybrid rule** (`mechanisms.md` §1.5). `true` only if every one of these holds, judged in this order:
///
/// 1. `signature` is exactly [`HYBRID_SIGNATURE_BYTES`] and `msg` exactly [`HYBRID_MESSAGE_BYTES`];
/// 2. the two halves of `public_key` differ;
/// 3. `ed25519(ed_key, msg, ed_signature)` accepts;
/// 4. `slh_dsa(slh_key, context, msg, slh_signature)` accepts, `context` being [`HYBRID_CONTEXT`].
///
/// ⛔ `slh_dsa` is NOT called unless 1 to 3 passed: the SLH-DSA check is the costly one (D-844 item 1).
/// ⚠️ That is NOT a flood defence on its own. The halves are not bound to each other, so anyone who has seen a valid signature over
/// `msg` can join its Ed25519 half to any 7,856 bytes and make `slh_dsa` run with no secret (§1.5, "Order"). A caller that admits
/// items from peers needs its own cheap checks before this call.
/// Both closures must return `false`, never panic, on bytes they cannot decode.
/// The rule owns the context, so a caller's verifier cannot drop it unseen.
pub fn verify_hybrid(
    public_key: &HybridPublicKey,
    msg: &[u8],
    signature: &[u8],
    ed25519: impl FnOnce(&[u8; HYBRID_ED25519_KEY_BYTES], &[u8; HYBRID_MESSAGE_BYTES], &[u8; HYBRID_ED25519_SIGNATURE_BYTES]) -> bool,
    slh_dsa: impl FnOnce(&[u8; HYBRID_SLH_DSA_KEY_BYTES], &[u8], &[u8; HYBRID_MESSAGE_BYTES], &[u8; HYBRID_SLH_DSA_SIGNATURE_BYTES]) -> bool,
) -> bool {
    let Ok(signature) = <&[u8; HYBRID_SIGNATURE_BYTES]>::try_from(signature) else { return false };
    let Ok(msg) = <&[u8; HYBRID_MESSAGE_BYTES]>::try_from(msg) else { return false };
    let (Some(ed_key), Some(slh_key)) =
        (public_key.first_chunk::<HYBRID_ED25519_KEY_BYTES>(), public_key.last_chunk::<HYBRID_SLH_DSA_KEY_BYTES>())
    else {
        return false;
    };
    let (Some(ed_signature), Some(slh_signature)) =
        (signature.first_chunk::<HYBRID_ED25519_SIGNATURE_BYTES>(), signature.last_chunk::<HYBRID_SLH_DSA_SIGNATURE_BYTES>())
    else {
        return false;
    };
    if ed_key == slh_key {
        return false;
    }
    if !ed25519(ed_key, msg, ed_signature) {
        return false;
    }
    slh_dsa(slh_key, HYBRID_CONTEXT, msg, slh_signature)
}

/// The two halves of a hybrid key: the Ed25519 key, then the SLH-DSA key (`mechanisms.md` §1.5).
pub fn key_halves(key: &HybridPublicKey) -> (&[u8; HYBRID_ED25519_KEY_BYTES], &[u8; HYBRID_SLH_DSA_KEY_BYTES]) {
    let (ed, slh) = key.split_at(HYBRID_ED25519_KEY_BYTES);
    (ed.try_into().expect("the Ed25519 half is 32 bytes"), slh.try_into().expect("the SLH-DSA half is 32 bytes"))
}

/// Why a key set cannot be a genesis key set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CityKeyError {
    /// `CITY_COUNT` entries, one per roster row, no more and no fewer.
    WrongCount { found: usize },
    /// D-45 item 4: one shared key means one theft takes every treasury. Names the second city of the first pair found. ⭐ Story 23.3 (D-844): a
    /// key is a duplicate when EITHER of its two halves (Ed25519, SLH-DSA) equals the same half of another key, not only the 64-byte pair.
    DuplicateKey { city: u32 },
    CityNotInRoster { city: u32 },
}

/// `city_key[city]`: indexed by the city's position in the frozen roster (D-19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CityKeyTable {
    keys: Vec<CityPublicKey>,
}

impl CityKeyTable {
    /// A genesis table. ⛔ **28,414 entries and 28,414 DISTINCT keys** (D-45 item 4): a set that repeats a key is
    /// refused here, so it can never become a genesis. Asserted, not assumed. ⭐ **Each half separately** (Story 23.3, D-844 "never re-used"):
    /// no two keys may share an Ed25519 half, and no two may share an SLH-DSA half.
    pub fn new(keys: Vec<CityPublicKey>) -> Result<Self, CityKeyError> {
        if keys.len() != CITY_COUNT {
            return Err(CityKeyError::WrongCount { found: keys.len() });
        }
        let mut seen_ed = std::collections::HashSet::with_capacity(keys.len());
        let mut seen_slh = std::collections::HashSet::with_capacity(keys.len());
        for (i, k) in keys.iter().enumerate() {
            let (ed, slh) = key_halves(k);
            if !seen_ed.insert(*ed) || !seen_slh.insert(*slh) {
                return Err(CityKeyError::DuplicateKey { city: i as u32 });
            }
        }
        Ok(Self { keys })
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn get(&self, city: u32) -> Option<&CityPublicKey> {
        self.keys.get(city as usize)
    }

    pub fn iter(&self) -> impl Iterator<Item = &CityPublicKey> {
        self.keys.iter()
    }

    /// **The one verify entry point** (`spec-5-1a` task 2): is `signature` over `msg` valid under the key stored for
    /// `city`? `false` for a city not on the roster, for a signature by another city's key, and for any change to `msg`.
    ///
    /// The verdict is assembled without an early return: the scheme runs against *some* key whether or not the city is
    /// on the roster (a placeholder is used off it), and the two facts are combined at the end. Every input here is
    /// public, so this is hygiene, not secrecy.
    ///
    /// ⚠️ `msg` is whatever the caller built. **The caller owns domain separation** (an award and a cancellation must not
    /// share a message form, `design.md` §6.4 H-1): this function checks a signature, not what it means.
    pub fn verify_city_sig<S: SignatureScheme>(&self, city: u32, msg: &[u8], signature: &[u8]) -> bool {
        let entry = self.get(city);
        let key = entry.copied().unwrap_or([0u8; HYBRID_KEY_BYTES]);
        let scheme_ok = S::verify(&key, msg, signature);
        scheme_ok & entry.is_some()
    }

    /// **Re-points a city** (`Proposed_ultimate_solution.md` C9: re-pointing a city *is* rotating its authorizing key).
    /// Only that city's entry changes. Who may call this is **open** (B.5); the node has no consensus path for it yet.
    /// Awards already issued stay valid, because they carry their own commitments and a checkpoint is a hash, not a
    /// signature; **a cancellation is signed by the CURRENT key** (Story 5.7).
    ///
    /// ⛔ **The distinctness rule survives a re-point** (D-45 item 4): a key sharing EITHER half (Story 23.3, D-844) with *another* city's current
    /// key is refused with `DuplicateKey { city }` (the city being re-pointed), and nothing changes. Re-pointing a city to the key
    /// it already holds is not a duplicate of another city and is accepted.
    pub fn repoint(&mut self, city: u32, new_key: CityPublicKey) -> Result<CityPublicKey, CityKeyError> {
        if city as usize >= self.keys.len() {
            return Err(CityKeyError::CityNotInRoster { city });
        }
        let (new_ed, new_slh) = key_halves(&new_key);
        if self.keys.iter().enumerate().any(|(i, k)| {
            let (ed, slh) = key_halves(k);
            i != city as usize && (ed == new_ed || slh == new_slh)
        }) {
            return Err(CityKeyError::DuplicateKey { city });
        }
        Ok(std::mem::replace(&mut self.keys[city as usize], new_key))
    }
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("FEE_PRICE_PER_BYTE", FEE_PRICE_PER_BYTE.to_string()),
        ("MEDIAN_FLOOR_BYTES", MEDIAN_FLOOR_BYTES.to_string()),
        ("SHORT_WINDOW_BLOCKS", SHORT_WINDOW_BLOCKS.to_string()),
        ("LONG_WINDOW_BLOCKS", LONG_WINDOW_BLOCKS.to_string()),
        ("SURGE_FACTOR", SURGE_FACTOR.to_string()),
        ("BLOCK_CEILING_BYTES", BLOCK_CEILING_BYTES.to_string()),
        ("TAG_AWARD_COMMIT", TAG_AWARD_COMMIT.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ("TAG_SYNC_SIGNATURE", TAG_SYNC_SIGNATURE.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ("TAG_PROGRESS_LINK", TAG_PROGRESS_LINK.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ("CHAIN_PREFIX_BYTES", CHAIN_PREFIX_BYTES.to_string()),
        ("CHAIN_TAG_MAX_BYTES", CHAIN_TAG_MAX_BYTES.to_string()),
        ("FULL_BPS", FULL_BPS.to_string()),
        ("HYBRID_MESSAGE_BYTES", HYBRID_MESSAGE_BYTES.to_string()),
    ]
}
