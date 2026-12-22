//! What `list` shows. Every figure is `reference/phase1-math`'s (NFR4); nothing here does demurrage arithmetic.
//!
//! wallet-ux 4.1/4.2: a note is shown by what it is worth today (`spendable`) and what it has contributed (`owed`),
//! its face value is not the headline, and an epoch number is diagnostic only (D-52).
use crate::note::Note;
use agc_constants::{agc_blocks_per_epoch, Network};
use phase1_math::{epoch_at_height_in, KTable, COIN};
use sha2::{Digest, Sha256};

/// Story 21.35 (D-835): the recent-root window, in blocks, from the one definition the node reads too (`agc_constants::ROOT_WINDOW_LEN`). ⛔ Compiled in,
/// never from a node (a node that chose it could choose when a refused payment looks dead: D-803), and never a second literal here. Story 21.10 uses it.
pub use agc_constants::ROOT_WINDOW_LEN;

/// D-6's genesis table, embedded verbatim from the file `k_table.bin.sha256` checks. Never `KTable`'s in-process build:
/// that is a second method of arriving at `k`, which D-6 forbids (the node does the same, `validation/payment/mod.rs`
/// `load_k_table`).
const K_TABLE_BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../reference/phase1-math/k_table.bin"));
/// `reference/phase1-math/k_table.bin.sha256` (D-6).
const K_TABLE_SHA256: &str = "dd653c0e9a1dfe213070ed16276689193de7ef042650f9520188f61779249561";
/// 7,910 entries of 16 bytes.
const K_TABLE_LEN_BYTES: usize = 126_560;

/// The length and sha256 check, apart from the embedded bytes so a test can drive it with a corrupted copy.
pub fn check_k_table_bytes(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() != K_TABLE_LEN_BYTES {
        return Err(format!("k_table.bin is {} bytes, expected {K_TABLE_LEN_BYTES} (D-6)", bytes.len()));
    }
    let got: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if got != K_TABLE_SHA256 {
        return Err(format!("k_table.bin does not match its frozen sha256 (D-6): got {got}"));
    }
    Ok(())
}

/// The frozen table from the bytes this binary was built with; refuses on any mismatch rather than mis-state a value.
pub fn k_table() -> Result<KTable, String> {
    check_k_table_bytes(K_TABLE_BYTES)?;
    KTable::from_le_bytes(K_TABLE_BYTES).map_err(|e| format!("k_table.bin: {e}"))
}

pub struct Row {
    pub face: u64,
    pub spendable: u128,
    pub owed: u128,
    /// The epoch the note was created in.
    pub stamp: u32,
    /// Whole epochs held at `now_epoch`.
    pub age: u32,
    /// ⭐ Story 21.21: the block this wallet's own scan found the note in, where the listing was given it. `None` (or 0, a note from before the wallet recorded it): never called arriving.
    pub received: Option<u64>,
    /// ⭐ Story 21.21: the note is the change of a payment this wallet's own file records building: the user's own money coming back.
    pub own_change: bool,
}

/// ⭐ Story 21.21 (T5): what the wallet's own file knows of one listed note besides its value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub received: Option<u64>,
    pub own_change: bool,
}

/// ⭐ Story 21.21 (T5): what a listing's total rests on: the last block this wallet scanned, and the node that scan read from (`None`: the file records none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rests {
    pub tip: u64,
    pub node: Option<String>,
}

pub struct Listing {
    pub now_epoch: u32,
    pub rows: Vec<Row>,
    /// `Some`: `render` names what the total rests on and shows settled and arriving notes apart. `None` ([`listing`]): the plain list, as before.
    pub rests: Option<Rests>,
}

/// ⭐ Story 21.21: whether a note found in the block `received` is ARRIVING at the scanned tip `tip`: received fewer than [`crate::words::RECEIVE_DEPTH`] blocks ago
/// (1,440, the node's rewind cap: `docs/mechanisms.md` section 2 defines it, this QUOTES it through `grpc::SAFE_DEPTH_FLOOR`). A note whose block was not
/// recorded (0, a file from before Story 3.2) is never called arriving. An arriving note is still spendable.
pub fn is_arriving(received: u64, tip: u64) -> bool {
    received > 0 && tip.saturating_sub(received) < crate::words::RECEIVE_DEPTH
}

/// The epoch "today" is: the epoch of the last block this wallet has scanned, on `network`'s epoch length. The length is
/// `agc_constants::agc_blocks_per_epoch`, the very function the node reads (Story 3.4, D-91 section 3, DW-205), so a short-epoch
/// network shows the epoch, age and value the node computes.
pub fn epoch_of_height(network: Network, height: u64) -> u32 {
    epoch_at_height_in(height, agc_blocks_per_epoch(network))
}

pub fn listing(notes: &[Note], now_epoch: u32) -> Result<Listing, String> {
    listing_marked(notes, now_epoch, &[], None)
}

/// ⭐ Story 21.21 (T5): [`listing`] with what the wallet's file knows of each note (`marks[i]` is `notes[i]`'s; a shorter list leaves the rest unmarked) and what the
/// total rests on.
pub fn listing_marked(notes: &[Note], now_epoch: u32, marks: &[Mark], rests: Option<Rests>) -> Result<Listing, String> {
    let k = k_table()?;
    let rows = notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let v = crate::value::note_value(&k, n, now_epoch);
            let m = marks.get(i).copied().unwrap_or_default();
            Row { face: n.amount, spendable: v.true_value, owed: v.owed, stamp: n.stamp, age: v.age, received: m.received, own_change: m.own_change }
        })
        .collect();
    Ok(Listing { now_epoch, rows, rests })
}

/// `965.520646809 AGC`, exact: integer division, never a float (wallet-ux, principle 2).
pub fn agc(units: u128) -> String {
    format!("{}.{:09} AGC", units / COIN, units % COIN)
}

/// wallet-ux 4.2: whole epochs rounded down, one epoch a month; under one is "less than a month".
pub fn held(age: u32) -> String {
    match age {
        0 => "held less than a month".into(),
        1 => "held 1 month".into(),
        n => format!("held {n} months"),
    }
}

impl Listing {
    /// Whether row `r` is arriving at this listing's tip. Without a tip (a plain [`listing`]) none is.
    fn arriving(&self, r: &Row) -> bool {
        self.rests.as_ref().zip(r.received).is_some_and(|(rest, at)| is_arriving(at, rest.tip))
    }

    pub fn render(&self, diagnostic: bool) -> String {
        let mut s = String::new();
        if self.rows.is_empty() {
            s.push_str("No coins yet.\n");
        } else {
            let mut total = 0u128;
            let (mut settled, mut arriving) = ((0u128, 0usize), (0u128, 0usize));
            for r in &self.rows {
                total += r.spendable;
                s.push_str(&format!("{} - {}. Contributed {}.", agc(r.spendable), held(r.age), agc(r.owed)));
                if self.arriving(r) {
                    let depth = self.rests.as_ref().map_or(0, |x| x.tip.saturating_sub(r.received.unwrap_or(0)));
                    s.push_str(&crate::words::arriving_row(depth));
                    arriving = (arriving.0 + r.spendable, arriving.1 + 1);
                } else {
                    settled = (settled.0 + r.spendable, settled.1 + 1);
                }
                if r.own_change {
                    s.push_str(crate::words::OWN_CHANGE_ROW);
                }
                if diagnostic {
                    s.push_str(&format!(" [face {}, created epoch {}, age {} epochs, today epoch {}]", agc(u128::from(r.face)), r.stamp, r.age, self.now_epoch));
                }
                s.push('\n');
            }
            if self.rests.is_some() {
                s.push_str(&crate::words::class_totals(&agc(settled.0), settled.1, &agc(arriving.0), arriving.1));
                s.push('\n');
            }
            s.push_str(&format!("Total: {}\n", agc(total)));
        }
        if let Some(rests) = &self.rests {
            s.push_str(&crate::words::list_rests_on(rests.node.as_deref(), rests.tip));
            s.push('\n');
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Story 21.35 (D-835): the wallet's window is the shared crate's, the one the node re-exports, and this file defines no number of its own (an equal
    /// second literal would pass the value check, so the source is read too).
    #[test]
    fn story_21_35_the_wallet_reads_the_shared_root_window_length() {
        assert_eq!(ROOT_WINDOW_LEN, agc_constants::ROOT_WINDOW_LEN);
        let src = include_str!("view.rs");
        assert!(src.lines().any(|l| l == "pub use agc_constants::ROOT_WINDOW_LEN;"), "the wallet re-exports the one definition");
        assert!(
            !src.lines().map(str::trim_start).any(|l| l.starts_with("const ROOT_WINDOW_LEN") || l.starts_with("pub const ROOT_WINDOW_LEN")),
            "the wallet must define no window length of its own"
        );
    }
}
