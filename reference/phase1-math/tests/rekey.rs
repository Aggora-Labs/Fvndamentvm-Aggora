//! Story 16.24 (D-812, D-814): the city re-key's MODEL. `docs/mechanisms.md` §5 item 11 is the rule and §2 the constants; the node's
//! `chain_storage::foundation::rekey` calls this crate and is cross-checked against these outcomes. ⛔ A failure means the code is wrong, not the test.
//!
//! Run: `cargo test --release --test rekey`.

use phase1_math::rekey::{pending_at, revision_at, switch_epoch, voided, CityKeyRecord, KeyVersion, RekeyError};
use phase1_math::*;

const BASE: CityPublicKey = [0xB0; 64];
const K1: CityPublicKey = [0xA1; 64];
const K2: CityPublicKey = [0xA2; 64];
const K3: CityPublicKey = [0xA3; 64];

const MECHANISMS: &str = include_str!("../../../docs/mechanisms.md");

/// The first bold numeric run of the §2 row named `symbol`.
fn defined_value(symbol: &str) -> u128 {
    let row = MECHANISMS.lines().find(|l| l.starts_with(&format!("| `{symbol}` |"))).unwrap_or_else(|| panic!("no section 2 row `{symbol}`"));
    let value_cell = row.split('|').nth(2).unwrap();
    let bold = value_cell.split("**").nth(1).unwrap_or_else(|| panic!("`{symbol}` has no bold value"));
    bold.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap()
}

#[test]
fn the_five_constants_are_the_values_mechanisms_md_section_2_defines() {
    assert_eq!(u128::from(REKEY_DELAY_EPOCHS), defined_value("REKEY_DELAY_EPOCHS"));
    assert_eq!(REKEY_BATCH_MAX_ENTRIES as u128, defined_value("REKEY_BATCH_MAX_ENTRIES"));
    assert_eq!(REKEY_ITEM_MAX_BYTES as u128, defined_value("REKEY_ITEM_MAX_BYTES"));
    assert_eq!(REKEY_ITEMS_PER_BLOCK as u128, defined_value("REKEY_ITEMS_PER_BLOCK"));
    assert_eq!(u128::from(REKEY_VALID_EPOCHS), defined_value("REKEY_VALID_EPOCHS"));
    assert_eq!((REKEY_DELAY_EPOCHS, REKEY_BATCH_MAX_ENTRIES, REKEY_ITEM_MAX_BYTES, REKEY_ITEMS_PER_BLOCK, REKEY_VALID_EPOCHS), (3, 119, 32_768, 4, 1));
}

/// DW-830's lesson: constants that depend on each other are tested together. Story 23.3 (D-846) re-derived this: the item bound is 32,768, a key is 64 B, and
/// at most 119 entries (was 384 of 40 B) ride in a batch carrying up to 2 Foundation and 1 founder hybrid signature.
#[test]
fn coupling_a_full_batch_rides_alone_at_the_m3_floor_and_the_roster_is_239_batches() {
    assert_eq!(REKEY_ITEM_MAX_BYTES as u128, M3_BLOCK_FLOOR_BYTES, "RELATION REKEY_ITEM_MAX_BYTES = M3_BLOCK_FLOOR_BYTES: one full batch rides alone at the floor");
    // An entry on the wire: city 4, new_key 64 (hybrid, D-844), revision 4.
    let entry = 4 + HYBRID_KEY_BYTES + 4;
    assert_eq!(entry, 72);
    // TODAY'S 1-of-1 batch: both signatures are hybrid (the Foundation's since Story 23.4, the founder's since Story 23.5; 4 + 7,920 B each). Tag 1,
    // not_after 4, code 2, reason length 2, reason, n 2, n x entry, f 1, 1 x 7,924, k 1, 1 x 7,924.
    let today = 1 + 4 + 2 + 2 + REMOVAL_REASON_MAX_BYTES + 2 + 1 + (4 + HYBRID_SIGNATURE_BYTES) + 1 + (4 + HYBRID_SIGNATURE_BYTES);
    assert_eq!(today, 16_117);
    assert_eq!(today + entry * REKEY_BATCH_MAX_ENTRIES, 24_685);
    // With the two Foundation signatures an item may carry at most (D-846).
    assert_eq!(today + (4 + HYBRID_SIGNATURE_BYTES) + entry * REKEY_BATCH_MAX_ENTRIES, 32_609);
    assert!(today + (4 + HYBRID_SIGNATURE_BYTES) + entry * REKEY_BATCH_MAX_ENTRIES <= REKEY_ITEM_MAX_BYTES, "a full batch fits the item bound");
    // D-846's overhead figure counts two 68 B signatures.
    let overhead = 1 + 4 + 2 + 2 + REMOVAL_REASON_MAX_BYTES + 2 + 1 + 68 + 1 + 68;
    assert_eq!(overhead, 405);
    // D-846's derivation, at the FINAL widths: 3 hybrid signatures of 4 + 7,920 B (2 Foundation, 1 founder), the 405 B overhead (it includes two 68 B
    // signatures, so the sum is 136 B more than the exact wire: conservative), and 119 entries.
    let hybrid_signature_on_wire = 4 + HYBRID_SIGNATURE_BYTES;
    assert_eq!(hybrid_signature_on_wire, 7_924);
    let derived = |entries: usize| 3 * hybrid_signature_on_wire + overhead + entry * entries;
    assert_eq!(derived(REKEY_BATCH_MAX_ENTRIES), 32_745);
    assert!(derived(REKEY_BATCH_MAX_ENTRIES) <= REKEY_ITEM_MAX_BYTES, "RELATION 3 x 7,924 + 405 + 119 x 72 <= REKEY_ITEM_MAX_BYTES");
    assert!(derived(REKEY_BATCH_MAX_ENTRIES + 1) > REKEY_ITEM_MAX_BYTES, "119 is not arbitrary: a 120th entry would not fit D-846's derivation");
    // The exact final wire (no double count of the signatures) is smaller still.
    let exact = 1 + 4 + 2 + 2 + REMOVAL_REASON_MAX_BYTES + 2 + 1 + 2 * hybrid_signature_on_wire + 1 + hybrid_signature_on_wire + entry * REKEY_BATCH_MAX_ENTRIES;
    assert_eq!(exact, 32_609);
    assert!(exact <= REKEY_ITEM_MAX_BYTES);
    assert_eq!(CITY_COUNT.div_ceil(REKEY_BATCH_MAX_ENTRIES), 239, "the whole roster is 239 batches, one a block at the floor");
    assert!(REKEY_ITEM_MAX_BYTES as u128 <= m3_block_budget(MEDIAN_FLOOR_BYTES));
}

#[test]
fn the_switch_is_three_epochs_after_the_seals_epoch() {
    assert_eq!(switch_epoch(10), Some(13));
    assert_eq!(switch_epoch(0), Some(3));
    assert_eq!(switch_epoch(u32::MAX - 2), None);
}

/// T34: seal at e = 10, replacement at 12, a new seal at 15; `key_at`, `revision_at` and `pending_at` per epoch.
#[test]
fn t34_a_key_records_walk() {
    let r1 = CityKeyRecord::apply(None, 10, 1, K1).unwrap();
    assert_eq!(r1.latest, KeyVersion { revision: 1, key: K1, switch_epoch: 13 });
    assert_eq!(r1.previous, None);
    let r2 = CityKeyRecord::apply(Some(&r1), 12, 2, K2).unwrap();
    assert_eq!(r2.latest, KeyVersion { revision: 2, key: K2, switch_epoch: 15 }, "replaced while pending: the clock restarts");
    assert_eq!(r2.previous, None, "r1's key was never in force and is dropped from the record");
    let r3 = CityKeyRecord::apply(Some(&r2), 15, 3, K3).unwrap();
    assert_eq!(r3.latest, KeyVersion { revision: 3, key: K3, switch_epoch: 18 });
    assert_eq!(r3.previous, Some(KeyVersion { revision: 2, key: K2, switch_epoch: 15 }), "a seal AT the switch epoch is a new re-key: r2 was already in force");
    // (epoch, record, key, revision, pending)
    for epoch in [0u32, 9, 10, 12, 13, 14] {
        assert_eq!(r2.key_at(epoch, &BASE), BASE, "r2 at {epoch}");
        assert_eq!(r2.revision_at(epoch), 0);
        assert!(r2.pending_at(epoch));
    }
    for epoch in [15u32, 16, 1_000] {
        assert_eq!((r2.key_at(epoch, &BASE), r2.revision_at(epoch), r2.pending_at(epoch)), (K2, 2, false), "r2 at {epoch}");
    }
    for epoch in [15u32, 16, 17] {
        assert_eq!((r3.key_at(epoch, &BASE), r3.revision_at(epoch), r3.pending_at(epoch)), (K2, 2, true), "r3 at {epoch}: r2 in force, r3 pending");
    }
    for epoch in [18u32, 19, 1_000] {
        assert_eq!((r3.key_at(epoch, &BASE), r3.revision_at(epoch), r3.pending_at(epoch)), (K3, 3, false), "r3 at {epoch}");
    }
    // The first seal alone: base until 13, K1 from 13.
    assert_eq!((r1.key_at(12, &BASE), r1.key_at(13, &BASE)), (BASE, K1));
    assert_eq!((revision_at(None, 50), pending_at(None, 50)), (0, false), "a city never re-keyed");
    assert_eq!((revision_at(Some(&r1), 13), pending_at(Some(&r1), 12)), (1, true));
}

#[test]
fn the_revision_is_exactly_the_next_one_and_anything_else_is_refused_for_ever() {
    // D-825 §2, DW-1054: a re-key's revision is the city's latest + 1, so one batch at u32::MAX can never lock a city.
    let not_next = |latest, got| Err(RekeyError::RevisionNotNext { latest, got });
    assert_eq!(CityKeyRecord::apply(None, 5, 0, K1), not_next(0, 0), "revision 0 is the base key");
    assert_eq!(CityKeyRecord::apply(None, 5, 2, K1), not_next(0, 2), "the first re-key is 1, not later");
    assert_eq!(CityKeyRecord::apply(None, 5, u32::MAX, K1), not_next(0, u32::MAX));
    let r = CityKeyRecord::apply(None, 5, 1, K1).unwrap();
    assert_eq!(CityKeyRecord::apply(Some(&r), 6, 1, K2), not_next(1, 1), "the same revision again");
    assert_eq!(CityKeyRecord::apply(Some(&r), 6, 3, K2), not_next(1, 3), "latest + 2");
    assert_eq!(CityKeyRecord::apply(Some(&r), 6, u32::MAX, K2), not_next(1, u32::MAX));
    // Replacing the pending re-key at latest + 1 restarts the clock.
    let r2 = CityKeyRecord::apply(Some(&r), 6, 2, K2).unwrap();
    assert_eq!((r2.latest.revision, r2.latest.switch_epoch, r2.previous), (2, 6 + REKEY_DELAY_EPOCHS, None));
    assert_eq!(CityKeyRecord::apply(Some(&r2), 600, 1, K3), not_next(2, 1), "an older one, however late");
    assert!(CityKeyRecord::apply(Some(&r2), 600, 3, K3).is_ok());
    // The end of the range: a latest of u32::MAX has no next revision.
    let end = CityKeyRecord { latest: KeyVersion { revision: u32::MAX, key: K1, switch_epoch: 10 }, previous: None };
    assert_eq!(CityKeyRecord::apply(Some(&end), 600, u32::MAX, K2), not_next(u32::MAX, u32::MAX));
    assert_eq!(CityKeyRecord::apply(Some(&end), 600, 0, K2), not_next(u32::MAX, 0));
    assert_eq!(CityKeyRecord::apply(None, u32::MAX, 1, K1), Err(RekeyError::EpochOverflow));
}

#[test]
fn an_award_is_voided_only_by_a_higher_revision_in_force() {
    assert!(!voided(0, 0));
    assert!(voided(0, 1));
    assert!(!voided(1, 1), "an award registered under the new key is not void");
    assert!(voided(1, 2));
    assert!(!voided(2, 1), "never");
}

fn open_treasury(epoch: u32) -> Treasury {
    let mut t = Treasury::new(60_000 * COIN, 0);
    t.credit_demurrage(1_000 * COIN);
    t.open_epoch(epoch).unwrap();
    t
}

/// A void returns exactly the remainder, leaves `released` and `progress_bps`, and burns nothing.
#[test]
fn a_void_returns_exactly_the_remainder_and_leaves_the_released_stages_standing() {
    const EPOCH: u32 = 12;
    let mut t = open_treasury(EPOCH);
    let mut a = Award::new(600 * COIN, EPOCH + 6);
    t.claim(&mut a, EPOCH).unwrap();
    let available_claimed = t.available(EPOCH);
    t.release_tranche(&mut a, 3333, EPOCH).unwrap();
    let (released, progress) = (a.released, a.progress_bps);
    assert_eq!(released, 600 * COIN * 3333 / 10_000);
    let (outflow, minted) = (t.outflow, t.minted);
    let remainder = a.encumbered - a.released;
    let avail_before = t.available(EPOCH);
    assert_eq!(avail_before, available_claimed, "a release leaves available as it was");
    assert_eq!(t.void(&mut a, EPOCH), Ok(remainder));
    assert_eq!(t.available(EPOCH), avail_before + remainder, "the remainder returns to available");
    assert_eq!((a.released, a.progress_bps), (released, progress), "stages already released stand; the ratchet stands");
    assert_eq!((t.outflow, t.minted), (outflow, minted), "no coin moves and none is burned (D-13)");
    assert!(a.settled);
}

/// The cap and `available` after a void equal those after an expiry of the same award (the story's acceptance line).
#[test]
fn a_void_and_an_expiry_of_the_same_award_leave_the_same_treasury() {
    const EPOCH: u32 = 12;
    let build = || {
        let mut t = open_treasury(EPOCH);
        let mut a = Award::new(600 * COIN, EPOCH);
        t.claim(&mut a, EPOCH).unwrap();
        t.release_tranche(&mut a, 5000, EPOCH).unwrap();
        (t, a)
    };
    let (mut tv, mut av) = build();
    tv.void(&mut av, EPOCH).unwrap();
    // The same award, expired one epoch later in a block that opens that epoch.
    let (mut te, mut ae) = build();
    te.open_epoch(EPOCH + 1).unwrap();
    te.expire(&mut ae, EPOCH + 1).unwrap();
    assert_eq!((tv.encumbered_total, tv.disencumbered_total), (te.encumbered_total, te.disencumbered_total));
    assert_eq!(tv.available(EPOCH), te.available(EPOCH), "available, at the same epoch");
    assert_eq!((av.released, av.progress_bps, av.encumbered, av.settled), (ae.released, ae.progress_bps, ae.encumbered, ae.settled));
    assert_eq!(tv.outflow, te.outflow);
}

/// Settled once: a void then an expiry, a second void, or a void of a cancelled award is refused, and a failed void changes nothing.
#[test]
fn a_void_settles_once_and_a_refused_void_changes_nothing() {
    const EPOCH: u32 = 12;
    let mut t = open_treasury(EPOCH);
    let mut a = Award::new(600 * COIN, EPOCH);
    t.claim(&mut a, EPOCH).unwrap();
    t.void(&mut a, EPOCH).unwrap();
    let snap = format!("{t:?}{a:?}");
    assert_eq!(t.void(&mut a, EPOCH), Err("award is already settled"));
    t.open_epoch(EPOCH + 1).unwrap();
    let snap_next = format!("{t:?}{a:?}");
    assert_eq!(t.expire(&mut a, EPOCH + 1), Err("award is already settled"), "void then expire: settled once");
    assert_eq!(format!("{t:?}{a:?}"), snap_next);
    assert_ne!(snap, snap_next, "the second epoch was opened");
    // A void is bound to the open block's epoch, as an expiry is.
    let mut t2 = open_treasury(EPOCH);
    let mut b = Award::new(600 * COIN, EPOCH + 6);
    t2.claim(&mut b, EPOCH).unwrap();
    let before = format!("{t2:?}{b:?}");
    assert!(t2.void(&mut b, EPOCH + 1).unwrap_err().contains("not the open block's"));
    assert_eq!(format!("{t2:?}{b:?}"), before);
    // An unclaimed award has nothing to void.
    let mut c = Award::new(600 * COIN, EPOCH + 6);
    assert_eq!(t2.void(&mut c, EPOCH), Err("award was never claimed"));
    // A cancelled award is settled: no void.
    let mut d = Award::new(300 * COIN, EPOCH + 6);
    t2.claim(&mut d, EPOCH).unwrap();
    t2.cancel(&mut d).unwrap();
    assert_eq!(t2.void(&mut d, EPOCH), Err("award is already settled"));
}
