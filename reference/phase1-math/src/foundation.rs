//! Story 8.2 (D-66 §§14-20, D-70, D-74): Mechanism 4's arithmetic, the Foundation.
//!
//! ⛔ NO NEW ARITHMETIC. The Foundation settles EVERY epoch, so the age `n` is always 1, and one integer
//! multiply-and-floor at `STEP_NUM / STEP_DEN` is exactly the one-step factor the frozen `k` table is built from
//! (D-6). The rate here is the very `STEP_NUM` / `STEP_DEN` that `k_stepwise` and `KTable::build` use, never a
//! separately written constant; `k_table.bin` is not read or written. Never "optimise" it.
//!
//! The Foundation is NOT a city (D-66 §18): no zone, no Mechanism 1 deposit, no 10% commitment cap, and it is not
//! in its own permutation. Its balance is COINS, not a counter: coins decay (D-45 stays structural).
//! There is no clock and no calendar: an epoch is a block count.

use crate::permutation::{cities_for_epoch, FOUNDATION_SPILL_CITIES};
use crate::{COIN, STEP_DEN, STEP_NUM};

/// The mint: 3,000,000 AGC, ONE constant, no first-year special case (D-70). Named and defined by
/// `docs/mechanisms.md` §2 (`FOUNDATION_MINT`); this is the code's one copy (NFR4). Changing it is a fork.
pub const FOUNDATION_MINT: u128 = 3_000_000 * COIN;
/// The mint falls on epoch 0 (genesis) and on every epoch where `epoch % EPOCHS_PER_YEAR == 0`. Defined by
/// `docs/mechanisms.md` §2 (`EPOCHS_PER_YEAR`) and §6.2; this is the code's one copy (NFR4).
pub const EPOCHS_PER_YEAR: u64 = 12;

/// Story 8.6 (D-66 §15, D-70): the Foundation's CUMULATIVE ISSUANCE once `epoch` has been settled: `FOUNDATION_MINT` for the
/// genesis (epoch 0) and for every later epoch with `epoch % EPOCHS_PER_YEAR == 0`, i.e. `FOUNDATION_MINT * (epoch / 12 + 1)`.
/// Exact: no pro-rata, no calendar, and ⛔ UNCONDITIONAL (unlike a city's entitlement, which "inflates nothing" until it is
/// paid out). It counts what was MINTED, not what is held: the balance decays outward to cities (D-66 §3), the issuance never
/// shrinks. ⛔ It is a THIRD stream: it never enters `already_generated_coins`, so the block reward is untouched (D-69, R-23).
/// It is a RATE, `FOUNDATION_MINT` a year forever, not a one-off. The code's one copy (NFR4): the node's reporting path calls this and never re-derives it; tests check it against independent literals and the state's own balance movements.
pub fn cumulative_issuance(epoch: u64) -> u128 {
    FOUNDATION_MINT
        .checked_mul(u128::from(epoch / EPOCHS_PER_YEAR) + 1)
        .expect("cumulative Foundation issuance overflows u128: an epoch count no chain reaches")
}

/// The Foundation's public account.
///
/// ⛔ There is deliberately NO remainder field. The remainder of the equal split (0..299 base units) simply
/// STAYS in `balance` and keeps decaying (F10). Do not add one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoundationState {
    pub balance: u128,
}

/// What one settled epoch produced: the decay taken, and the credits to the selected cities.
pub type Settlement = (u128, [(u16, u128); FOUNDATION_SPILL_CITIES]);

impl FoundationState {
    pub fn new() -> Self {
        Self { balance: 0 }
    }

    /// Mints `FOUNDATION_MINT` when `epoch % EPOCHS_PER_YEAR == 0` (including epoch 0), otherwise does nothing at all.
    /// Unconditional (D-66 §15). Returns the amount minted (0 or the mint).
    pub fn mint_if_year_boundary(&mut self, epoch: u64) -> u128 {
        if epoch % EPOCHS_PER_YEAR != 0 {
            return 0;
        }
        self.balance = self.balance.checked_add(FOUNDATION_MINT).expect("foundation balance overflows u128");
        FOUNDATION_MINT
    }

    /// The decay of one epoch: `balance - floor(balance * 995 / 1000)`, integer-only (`docs/mechanisms.md` §6.3).
    ///
    /// ⚠️ This is §6.3's form, NOT `owed(balance, k(1))`: `k(1)` is itself floored at scale 2^64, so the two
    /// differ by one base unit on some balances (3,000,000 AGC: 15,000 AGC here, 15,000 AGC + 1 there). §11's T3
    /// fixes this form.
    pub fn owed_now(&self) -> u128 {
        let kept = self.balance.checked_mul(STEP_NUM).expect("foundation balance * STEP_NUM overflows u128") / STEP_DEN;
        self.balance - kept
    }

    /// Settles `epoch`: mint first (if due), THEN decay, then split `owed` equally across the epoch's 300 cities.
    /// Each gets `floor(owed / 300)`; the remainder stays in `balance`. Returns `(owed, credits)` where `owed` is
    /// the whole decay and the credits sum to `owed - remainder`. `perm` is the frozen permutation (Story 8.1).
    pub fn settle_epoch(&mut self, perm: &[u16], epoch: u64) -> Settlement {
        self.mint_if_year_boundary(epoch);
        let owed = self.owed_now();
        let each = owed / FOUNDATION_SPILL_CITIES as u128;
        let cities = cities_for_epoch(perm, epoch);
        let mut credits = [(0u16, 0u128); FOUNDATION_SPILL_CITIES];
        for (c, slot) in cities.iter().zip(credits.iter_mut()) {
            *slot = (*c, each);
        }
        // Only what was actually credited leaves: the remainder (owed % 300) never does.
        self.balance -= each * FOUNDATION_SPILL_CITIES as u128;
        (owed, credits)
    }
}
