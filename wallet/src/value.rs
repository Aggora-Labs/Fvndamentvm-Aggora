//! What the holder really owns (Story 3.4, FR16, D-7). Demurrage settles only on spend, so a note's face amount overstates
//! what it is worth; every figure here is `a - owed(a, K[age])` from `reference/phase1-math` (NFR4). ⛔ Nothing in this
//! module does demurrage arithmetic of its own: it calls `phase1_math::owed` / `spendable` and sums the results.
use crate::note::Note;
use crate::hash::Field;
use crate::send::{select_note_with, SelectPolicy, SendError, SpendSettings, ROSTER_SIZE};
use crate::view::k_table;
use phase1_math::{owed, spendable, KTable};

/// One note, valued at an epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteValue {
    /// Whole epochs held at `now_epoch` (a note stamped after today counts as 0, as `view::listing` does).
    pub age: u32,
    /// `a - owed`: what the note is worth today, and what the chain would leave the recipient. Never above `a`.
    pub true_value: u128,
    /// `owed(a, K[age])`: what spending it today contributes to the holder's city.
    pub owed: u128,
}

/// `true_value(note, epoch_now) = a - owed(a, K[age])`, through the supplied (already integrity-checked) table.
pub fn note_value(table: &KTable, note: &Note, now_epoch: u32) -> NoteValue {
    let age = now_epoch.saturating_sub(note.stamp);
    let (a, k) = (u128::from(note.amount), table.k(age));
    NoteValue { age, true_value: spendable(a, k), owed: owed(a, k) }
}

/// The true value of one note. Refuses (`Err`) if `k_table.bin` does not match its frozen sha256.
pub fn true_value(note: &Note, now_epoch: u32) -> Result<u128, String> {
    Ok(note_value(&k_table()?, note, now_epoch).true_value)
}

/// The wallet total: the SUM of the per-note true values. ⚠️ Never `owed` on the aggregate, which rounds differently.
pub fn wallet_total(notes: &[Note], now_epoch: u32) -> Result<u128, String> {
    let table = k_table()?;
    Ok(notes.iter().map(|n| note_value(&table, n, now_epoch).true_value).sum())
}

/// "You own X; this routes Y to city C", before sending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    /// X: the wallet total, the sum of per-note true values at `now_epoch`.
    pub you_own: u128,
    /// Y: the `owed` the chain will charge for this spend, from the note `select_note` would spend, at this epoch.
    pub routes: u64,
    /// C: the city that receives Y.
    pub city: u32,
    /// Index of the note that would be spent.
    pub note_index: usize,
    /// `select_note`'s age-0 warning, if any.
    pub warning: Option<String>,
    /// ⭐ Story 22.8: the spend owes nothing (`routes` is 0), so it credits no city and a city is DRAWN at random for it, not the chosen one (unless `--publish-my-city`).
    pub drawn: bool,
}

/// The pre-send preview. Y is exactly `select_note_excluding(..).owed`, the integer the payment builder publishes: **ONE selection rule (Story 3.7, DW-391,
/// DW-393)**, the same function [`crate::send::build_payment`] and [`crate::send::build_payment_excluding`] call, over the same notes with the same `exclude`
/// (the wallet's award keys, `Store::award_pks`: a release note is never picked by an ordinary payment). X and Y share one table. The caller passes the
/// notes the builder will be handed (the route drops the ones whose payment is in the outbox before either call).
pub fn preview(notes: &[Note], now_epoch: u32, amount: u64, fee: u64, city: u32, exclude: &[Field]) -> Result<Preview, SendError> {
    preview_with(notes, now_epoch, amount, fee, city, exclude, &SpendSettings::default())
}

/// [`preview`] under the user's [`SpendSettings`] (Story 22.8): the same selection policy the builder will use, and whether the spend publishes a drawn city.
pub fn preview_with(notes: &[Note], now_epoch: u32, amount: u64, fee: u64, city: u32, exclude: &[Field], settings: &SpendSettings) -> Result<Preview, SendError> {
    if city >= ROSTER_SIZE {
        return Err(SendError::CityNotOnRoster(city));
    }
    let you_own = wallet_total(notes, now_epoch).map_err(SendError::Io)?;
    let policy: SelectPolicy = settings.policy();
    let sel = select_note_with(notes, now_epoch, amount, fee, exclude, policy)?;
    let drawn = sel.owed == 0 && !settings.publish_own_city;
    Ok(Preview { you_own, routes: sel.owed, city, note_index: sel.index, warning: sel.warning, drawn })
}

impl Preview {
    /// `You own 965.520646809 AGC; this routes 34.479353191 AGC to city 17.`
    ///
    /// ⭐ Story 22.8: a spend that owes nothing routes nothing to any city, so it does not say it routes anything to the chosen one: it says a city is drawn (or, with
    /// `--publish-my-city`, that the chosen city is published anyway).
    pub fn render(&self) -> String {
        let you_own = crate::view::agc(self.you_own);
        let mut s = if self.routes > 0 {
            format!("You own {you_own}; this routes {} to city {}.", crate::view::agc(u128::from(self.routes)), self.city)
        } else if self.drawn {
            format!("You own {you_own}; this payment owes nothing, so it routes nothing to any city, and a city drawn at random is published with it.")
        } else {
            format!("You own {you_own}; this payment owes nothing, so it routes nothing to any city, and the city you chose, {}, is published with it (--publish-my-city).", self.city)
        };
        if let Some(w) = &self.warning {
            s.push('\n');
            s.push_str(w);
        }
        s
    }
}
