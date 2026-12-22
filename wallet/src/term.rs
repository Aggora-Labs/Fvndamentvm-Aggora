//! Story 10.6 (D-208, D-211): **the wallet tells its user, with notice, that their node says the city they chose is about to be removed, or already is.**
//!
//! The Foundation MAY remove a city at a term boundary, with a PUBLIC reason, only in the last two years of a term. A removal is sealed
//! at least `DECISION_NOTICE_EPOCHS` (12) epochs ahead, so a holder can see it coming (`GetAgcTerm`). This module is the wallet's whole
//! rule about that, and it touches no network:
//!
//! * a city the latest seal for the next boundary NAMES is a **warning** with the epochs of notice left, the public reason as the Foundation
//!   wrote it, and the offer to choose again. The spend still goes through: nothing is final until the boundary, and a replacement seal can
//!   lift the notice (the wallet says so);
//! * a city the Foundation has REMOVED is a **refusal**: the chain refuses a spend that names it from its removal epoch (D-211), so the wallet
//!   does not build one by default. Nothing is spent. ⭐ **Story 21.5 (D-835): that a city is removed is the NODE's claim**, so the user may set it
//!   aside for one `send` or `sweep` (`--despite-node-claim`); the wallet then says whose claim it set aside, and never changes the city itself.
//!
//! ⭐ **Story 21.5 (the AGC-17 report's L13): the question names no city.** The wallet asks for the whole answer and finds its own city in the
//! answer's own two lists (`named_for_removal`, `removed`), so the request tells the node nothing about which city the user holds.
//!
//! Every figure comes from the node's `GetAgcTerm`. The wallet reads, it never computes a decision, an eligibility or a notice period of its
//! own (NFR4), and it never asks which cities COULD be removed: no such list exists. Every sentence is worded in [`crate::words`].
use crate::city::CityError;

/// One city a sealed decision names for removal, with the Foundation's public reason (the chain records it and never judges it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedRemoval {
    pub city: u32,
    pub reason_code: u16,
    /// The reason as written, decoded lossily: it is the Foundation's text, shown, never parsed.
    pub reason: String,
}

/// One city's standing in the term the node's tip is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityTerm {
    pub city: u32,
    /// What the city accrues a year in this term, in base units (0 once removed).
    pub annual_rate: u128,
    /// The epoch the Foundation removed the city, if it did. It can be one epoch AHEAD of the tip for the length of one block (the flag is
    /// written by the last block of the epoch before the boundary).
    pub removed_epoch: Option<u32>,
    pub named_for_removal: bool,
}

/// What a node says about the term decision, checked (see `GrpcTransport::term`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermView {
    pub tip_height: u64,
    pub tip_epoch: u32,
    pub term: u32,
    /// The first epoch of the next term: the boundary a seal (if any) is for.
    pub next_boundary: u64,
    pub epochs_to_boundary: u64,
    /// Whether a seal for the next boundary is recorded, and whether all its chunks have landed.
    pub sealed: bool,
    pub complete: bool,
    pub named_for_removal: Vec<NamedRemoval>,
    pub removed: Vec<(u32, u32)>,
    pub city: Option<CityTerm>,
}

/// What the wallet says about the city a spend would publish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CityNotice {
    /// Nothing to say.
    Fine,
    /// The latest seal names the city: it will be removed at `boundary` unless a replacement seal lifts it, `epochs_of_notice` epochs from now.
    NamedForRemoval { city: u32, boundary: u64, epochs_of_notice: u64, reason_code: u16, reason: String },
    /// The Foundation has removed the city, effective `removed_epoch`.
    /// `in_force`: the node's tip epoch has reached `removed_epoch`. Otherwise the flag is written and the removal takes effect from that epoch
    /// (for one block's length the flag is one epoch ahead of the tip).
    Removed { city: u32, removed_epoch: u32, in_force: bool },
}

impl CityNotice {
    /// The text shown to the user, with the way out, beginning with whose word it is (`node` is the node asked). `None` for [`CityNotice::Fine`].
    pub fn message(&self, node: &str) -> Option<String> {
        match self {
            CityNotice::Fine => None,
            CityNotice::NamedForRemoval { city, boundary, epochs_of_notice, reason_code, reason } => Some(crate::words::city_announced(
                node,
                *city,
                *boundary,
                *epochs_of_notice,
                *reason_code,
                reason,
                crate::words::ANNOUNCED_CHOOSE_AGAIN,
            )),
            CityNotice::Removed { city, removed_epoch, in_force } => {
                Some(format!("{} {}", crate::words::city_removed(node, *city, *removed_epoch, *in_force), crate::words::CHOOSE_ANOTHER_CITY))
            },
        }
    }
}

/// The notice for `city` under `view`, read from the WHOLE answer: its `removed` and `named_for_removal` lists. A city the Foundation has FLAGGED
/// removed is `Removed` whatever its effective epoch: the flag is written by the last block of the epoch before the boundary, so a payment built now
/// is mined at the earliest in the removed epoch, where the node refuses it. One named by the seal is a warning with the notice left. A city in
/// neither list is `Fine`.
///
/// The wallet's own question names no city (Story 21.5), so in the wallet `view.city` is always `None`. Where an answer does carry this city's own
/// standing (a per-city question, which only the node's own wire tests ask), a removal flag there counts too: it can add a removal, never hide one.
pub fn notice_for(city: u32, view: &TermView) -> CityNotice {
    let own = view.city.filter(|c| c.city == city).and_then(|c| c.removed_epoch);
    if let Some(removed_epoch) = own.or_else(|| view.removed.iter().find(|(c, _)| *c == city).map(|(_, e)| *e)) {
        return CityNotice::Removed { city, removed_epoch, in_force: removed_epoch <= view.tip_epoch };
    }
    match view.named_for_removal.iter().find(|r| r.city == city) {
        Some(r) => CityNotice::NamedForRemoval {
            city,
            boundary: view.next_boundary,
            epochs_of_notice: view.epochs_to_boundary,
            reason_code: r.reason_code,
            reason: r.reason.clone(),
        },
        None => CityNotice::Fine,
    }
}

/// ⭐ Story 22.8 (D-836): every city the node's answer says is removed, for the draw of a city that a spend which owes nothing publishes: the ids of the answer's `removed`
/// list, and `view.city` when it carries a removal (which the wallet's own question never does, Story 21.5). Sorted, no repeats. The wallet never draws one of them; a node that
/// claims a city removed is believed in that direction only (never drawing a city is safe: a refusal would cost the user a retry, never money).
pub fn removed_cities(view: &TermView) -> Vec<u32> {
    let mut out: Vec<u32> = view.removed.iter().map(|(c, _)| *c).collect();
    out.extend(view.city.filter(|c| c.removed_epoch.is_some()).map(|c| c.city));
    out.sort_unstable();
    out.dedup();
    out
}

/// What is about to be built, for [`spend_verdict`]'s words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Building {
    Payment,
    Sweep,
}

/// ⭐ **The ONE decision of `send` and `sweep` on what `node` answered of the city the spend would publish** (Story 10.6; Story 21.5, DW-953), each
/// sentence beginning with whose word it is. `Ok(Some(words))`: say them and go on. `Ok(None)`: nothing to say. `Err(words)`: stop with them: the
/// node says the city is removed and the user did not pass `--despite-node-claim` (`despite`). With it the claim is set aside, said as that node's,
/// and the city stays as it was. An announced removal is a warning, which never stops either spend.
pub fn spend_verdict(node: &str, checked: Result<CityNotice, CityError>, despite: bool, building: Building) -> Result<Option<String>, String> {
    use crate::words;
    // `check_city` never returns a removal as a notice; one that arrived that way is still the refusal.
    let checked = match checked {
        Ok(CityNotice::Removed { city, removed_epoch, in_force }) => Err(CityError::Removed { city, removed_epoch, in_force }),
        other => other,
    };
    match checked {
        Ok(CityNotice::NamedForRemoval { city, boundary, epochs_of_notice, reason_code, reason }) => {
            let way_out = match building {
                Building::Payment => words::ANNOUNCED_CHOOSE_AGAIN,
                Building::Sweep => words::ANNOUNCED_SWEEP,
            };
            Ok(Some(words::city_announced(node, city, boundary, epochs_of_notice, reason_code, &reason, way_out)))
        },
        Ok(CityNotice::Fine | CityNotice::Removed { .. }) => Ok(None),
        Err(CityError::Removed { city, removed_epoch, in_force }) if despite => {
            let what = match building {
                Building::Payment => "payment",
                Building::Sweep => "sweep",
            };
            Ok(Some(words::city_claim_set_aside(node, city, removed_epoch, in_force, what)))
        },
        Err(CityError::Removed { city, removed_epoch, in_force }) => Err(match building {
            Building::Payment => words::send_city_refused(node, city, removed_epoch, in_force),
            Building::Sweep => words::sweep_city_refused(node, city, removed_epoch, in_force),
        }),
        Err(e) => Err(e.to_string()),
    }
}

/// ⛔ The refusal: `Err` if the answer claims the Foundation removed the city a spend would name, so the wallet builds no such spend unless the user
/// sets the claim aside (Story 21.5). A warning is not an error: it is [`notice_for`]'s `NamedForRemoval`.
pub fn check_city(city: u32, view: &TermView) -> Result<CityNotice, CityError> {
    match notice_for(city, view) {
        CityNotice::Removed { city, removed_epoch, in_force } => Err(CityError::Removed { city, removed_epoch, in_force }),
        other => Ok(other),
    }
}
