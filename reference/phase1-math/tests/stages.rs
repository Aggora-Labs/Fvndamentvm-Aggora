//! Story 5.3: releasing payment in stages against a hash chain (D-45, D-47, D-59..D-61; `docs/design.md` §6.5). One test
//! per row of the spec's I/O matrix, against the model. The node's `chain_storage::awards` is cross-checked against these
//! outcomes. The model implements no hash (D-60): a stand-in sponge gives the RULE tests what they need, and the real
//! Poseidon2 chain is exercised in the node.
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use phase1_math::*;

/// The award signature scheme (D-132): Ed25519 under `verify_strict`, the scheme of the city keys.
struct Ed;
impl SignatureScheme<[u8; 32]> for Ed {
    fn verify(public_key: &[u8; 32], msg: &[u8], signature: &[u8]) -> bool {
        let Ok(key) = VerifyingKey::from_bytes(public_key) else { return false };
        let Ok(sig) = Signature::from_slice(signature) else { return false };
        key.verify_strict(msg, &sig).is_ok()
    }
}
/// `K1` for the seed `k1`: the public key.
fn public_of(seed: &[u8; 32]) -> [u8; 32] { SigningKey::from_bytes(seed).verifying_key().to_bytes() }
/// `k1`'s signature over `(C, payee)`.
/// The test chain's genesis hash `G` (D-212): the sync signature is chain-bound.
const G: [u8; 32] = [0x11; 32];
fn sign_sync(seed: &[u8; 32], c: &[u8; 32], payee: &[u8; 32]) -> Vec<u8> {
    SigningKey::from_bytes(seed).sign(&sync_message(&G, c, payee)).to_bytes().to_vec()
}

fn toy(inputs: &[[u8; 32]]) -> Result<[u8; 32], ()> {
    let mut out = [0u8; 32];
    for (lane, o) in out.iter_mut().enumerate() {
        let mut h: u64 = 0xcbf29ce484222325 ^ lane as u64;
        for i in inputs.iter().flatten() {
            h = (h ^ *i as u64).wrapping_mul(0x100000001b3);
        }
        *o = (h >> 40) as u8;
    }
    out[0] &= 0x1f; // below the field modulus (D-135 item 1b), as a real hash output is
    Ok(out)
}

const EPOCH: u32 = 12;
const PAYEE: [u8; 32] = [0xAA; 32];

/// A chain `k[0..=n+1]` for `code`, built backwards: `k[n+1]` (the final link) is random, `k[i-1] = link(k[i])`, `C = commit(k[1])`.
/// Index `i` here is the document's `k_i` (`k[0]` is unused padding so the indices read as the spec's).
fn chain(code: [u8; 32], n: usize, seed: u8) -> (Vec<[u8; 32]>, [u8; 32]) {
    let mut k = vec![[0u8; 32]; n + 2];
    k[n + 1] = [seed; 32];
    for i in (1..=n).rev() {
        k[i] = progress_link(toy, &code, 18, 0, &G, &k[i + 1]).unwrap();
    }
    let c = award_commitment(toy, &code, &public_of(&k[1]), 18, 0).unwrap();
    (k, c)
}

fn terms(total: u128, code: [u8; 32], c: [u8; 32], schedule: Vec<u16>) -> AwardTerms {
    AwardTerms { code, city: 0, total, schedule, commitment: c, expiry_epoch: 18 }
}

struct World {
    t: Treasury,
    r: AwardRegistry,
    k: Vec<[u8; 32]>,
    c: [u8; 32],
}

fn world(total: u128, schedule: Vec<u16>) -> World {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(EPOCH).unwrap();
    let code = [0x0C; 32];
    let (k, c) = chain(code, schedule.len(), 7);
    let mut r = AwardRegistry::new();
    r.register(&mut t, &terms(total, code, c, schedule), true, EPOCH).unwrap();
    World { t, r, k, c }
}

impl World {
    /// The honest sync: `k1` signs `(C, PAYEE)` and the wallet presents `K1`, the payee and the signature.
    fn sync(&mut self, k1: [u8; 32]) -> Result<(), &'static str> {
        self.sync_at(k1, EPOCH)
    }
    fn sync_at(&mut self, k1: [u8; 32], epoch: u32) -> Result<(), &'static str> {
        self.r.sync::<(), Ed>(toy, 0, &self.c, &public_of(&k1), PAYEE, &sign_sync(&k1, &self.c, &PAYEE), epoch, SYNC_H, &G)
    }
    fn release(&mut self, k: [u8; 32], bps: u16, epoch: u32) -> Result<([u8; 32], u128), &'static str> {
        self.r.release(toy, public_of, &mut self.t, 0, &self.c, &k, bps, epoch, RELEASE_H, DEPTH, &G)
    }
}

/// Story 9.12: the height of the first sync, the test depth, and the first height a first release is accepted at (tip `h - 1`
/// is `DEPTH` past the sync).
const SYNC_H: u64 = 100;
const DEPTH: u64 = 5;
const RELEASE_H: u64 = SYNC_H + DEPTH + 1;

const THIRDS: [u16; 3] = [3333, 6666, 10_000];

#[test]
fn the_first_sync_binds_the_payee_and_pays_nothing() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    let before = (w.t.outflow, w.t.available(EPOCH));
    w.sync(w.k[1]).unwrap();
    assert_eq!(w.r.chain_state(0, &w.c).unwrap().payee, Some(PAYEE));
    assert_eq!((w.t.outflow, w.t.available(EPOCH)), before, "0 paid");
    assert_eq!(w.r.get(0, &w.c).unwrap().released, 0);
}

#[test]
fn prems_thirds_pay_1999_8_1999_8_2000_4_and_sum_to_exactly_the_total() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    let avail = w.t.available(EPOCH);
    let paid: Vec<u128> = (0..3).map(|i| w.release(w.k[i + 2], THIRDS[i], EPOCH).unwrap().1).collect();
    assert_eq!(paid, vec![1_999_800_000_000, 1_999_800_000_000, 2_000_400_000_000]);
    assert_eq!(paid.iter().sum::<u128>(), 6000 * COIN);
    assert_eq!(w.t.available(EPOCH), avail, "a release converts encumbered into outflow: available is unchanged");
    assert!(w.r.get(0, &w.c).unwrap().settled);
}

#[test]
fn a_release_pays_the_bound_payee_whoever_submits_it() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    assert_eq!(w.release(w.k[2], 3333, EPOCH).unwrap().0, PAYEE);
}

#[test]
fn a_replayed_link_pays_nothing() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    w.release(w.k[2], 3333, EPOCH).unwrap();
    let snap = (w.t.clone().outflow, w.r.get(0, &w.c).unwrap().released);
    assert_eq!(w.release(w.k[2], 3333, EPOCH), Err("progress must strictly increase"));
    assert!(w.release(w.k[2], 6666, EPOCH).is_err());
    assert_eq!((w.t.outflow, w.r.get(0, &w.c).unwrap().released), snap);
}

#[test]
fn a_link_out_of_order_is_rejected() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    assert!(w.release(w.k[3], 6666, EPOCH).is_err(), "k3 before k2");
    assert!(w.release(w.k[3], 3333, EPOCH).is_err(), "k3 at the 33% mark");
    assert!(w.release(w.k[2], 6666, EPOCH).is_err(), "k2 at the 66% mark");
    assert_eq!(w.t.outflow, 0);
    w.release(w.k[2], 3333, EPOCH).unwrap();
}

#[test]
fn random_bytes_and_a_link_from_another_award_are_rejected() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    assert!(w.release([0x55; 32], 3333, EPOCH).is_err());
    // The same seed under a DIFFERENT code gives a different chain: the link tag absorbs `code`, so it is useless here.
    let (other, _) = chain([0x0D; 32], 3, 7);
    assert_ne!(other[2], w.k[2]);
    assert!(w.release(other[2], 3333, EPOCH).is_err());
    assert_eq!(w.t.outflow, 0);
}

#[test]
fn a_sync_with_the_wrong_k1_or_a_second_sync_is_refused() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    assert!(w.sync([1; 32]).is_err());
    assert!(w.sync(w.k[2]).is_err(), "k2 is not the head's preimage");
    assert!(w.r.chain_state(0, &w.c).unwrap().payee.is_none());
    w.sync(w.k[1]).unwrap();
    assert_eq!(w.sync(w.k[1]), Err("sync: the award is already synced"));
    // The first payee stays the payee.
    assert_eq!(
        w.r.sync::<(), Ed>(toy, 0, &w.c, &public_of(&w.k[1]), [0xBB; 32], &sign_sync(&w.k[1], &w.c, &[0xBB; 32]), EPOCH, SYNC_H, &G),
        Err("sync: the award is already synced")
    );
    assert_eq!(w.r.chain_state(0, &w.c).unwrap().payee, Some(PAYEE));
}

#[test]
fn a_release_before_the_first_sync_is_refused() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    assert!(w.release(w.k[2], 3333, EPOCH).is_err());
}

#[test]
fn nothing_is_payable_after_expiry_and_the_remainder_returns() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    w.release(w.k[2], 3333, EPOCH).unwrap();
    assert_eq!(w.release(w.k[3], 6666, 19), Err("award has expired"));
    let mut a = w.r.get(0, &w.c).unwrap().clone();
    w.t.open_epoch(19).unwrap(); // DW-142: an expiry is at the open block's epoch
    let rem = w.t.expire(&mut a, 19).unwrap();
    assert_eq!(rem, 6000 * COIN - 1_999_800_000_000);
    // And a late FIRST sync is refused too.
    let mut late = world(6000 * COIN, THIRDS.to_vec());
    assert_eq!(late.sync_at(late.k[1], 19), Err("award has expired"));
}

/// The expiry epoch itself is still live, for the first sync and for a release alike (`check_sync` states its own
/// comparison, so it is pinned here against `Award::advance`'s); the epoch after it is not.
#[test]
fn the_expiry_epoch_itself_still_syncs_and_releases() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    assert_eq!(w.sync_at(w.k[1], 18), Ok(()));
    w.t.open_epoch(18).unwrap(); // DW-142: a release is at the open block's epoch
    assert_eq!(w.release(w.k[2], 3333, 18), Ok((PAYEE, 1_999_800_000_000)));
    assert_eq!(w.release(w.k[3], 6666, 19), Err("award has expired"));
}

#[test]
fn a_hasher_error_is_a_rejection_that_changes_nothing() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    let broken = |_: &[[u8; 32]]| -> Result<[u8; 32], ()> { Err(()) };
    assert_eq!(
        w.r.sync::<(), Ed>(broken, 0, &w.c, &public_of(&w.k[1]), PAYEE, &sign_sync(&w.k[1], &w.c, &PAYEE), EPOCH, SYNC_H, &G),
        Err(ERR_UNHASHABLE)
    );
    assert!(w.r.chain_state(0, &w.c).unwrap().payee.is_none());
    w.sync(w.k[1]).unwrap();
    assert_eq!(w.r.release(broken, public_of, &mut w.t, 0, &w.c, &w.k[2], 3333, EPOCH, RELEASE_H, DEPTH, &G), Err(ERR_UNHASHABLE));
    assert_eq!(w.t.outflow, 0);
    w.release(w.k[2], 3333, EPOCH).unwrap();
}

#[test]
fn a_release_that_would_breach_r14_is_rejected() {
    // Make the treasury's disencumbrance impossible: a release larger than what the award encumbered cannot happen
    // through `release_tranche`, so shrink the encumbrance behind its back and the rule refuses.
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    w.t.disencumbered_total = w.t.encumbered_total; // nothing left live in the fund
    assert!(w.release(w.k[2], 3333, EPOCH).is_err());
    assert_eq!(w.t.outflow, 0);
    assert_eq!(w.r.get(0, &w.c).unwrap().released, 0);
}

#[test]
fn the_next_checkpoint_is_the_first_schedule_entry_above_progress() {
    assert_eq!(next_checkpoint(&THIRDS, 0), Some(3333));
    assert_eq!(next_checkpoint(&THIRDS, 3333), Some(6666));
    assert_eq!(next_checkpoint(&THIRDS, 6666), Some(10_000));
    assert_eq!(next_checkpoint(&THIRDS, 10_000), None);
}

/// Deterministic xorshift, so the fuzz run is reproducible without a dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn fuzz_random_schedules_always_sum_to_exactly_the_total_and_no_tranche_pays_twice() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    for round in 0..300 {
        let n = 1 + (rng.next() % MAX_CHECKPOINTS as u64) as usize;
        // n distinct marks in 1..=9999, plus 10000.
        let mut marks = std::collections::BTreeSet::new();
        while marks.len() < n - 1 {
            marks.insert(1 + (rng.next() % 9999) as u16);
        }
        let mut schedule: Vec<u16> = marks.into_iter().collect();
        schedule.push(10_000);
        // Within city 0's epoch cap (6,000 AGC at `EPOCH`), so every round is exercised: a round skipped on the cap
        // would let this test pass having run nothing.
        let total = 1 + (rng.next() as u128 % (6_000 * COIN as u128));
        let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
        t.open_epoch(EPOCH).unwrap();
        let code = [(round % 48) as u8; 32];
        let (k, c) = chain(code, n, round as u8);
        let mut r = AwardRegistry::new();
        let tm = terms(total, code, c, schedule.clone());
        r.register(&mut t, &tm, true, EPOCH).unwrap();
        r.sync::<(), Ed>(toy, 0, &c, &public_of(&k[1]), PAYEE, &sign_sync(&k[1], &c, &PAYEE), EPOCH, SYNC_H, &G).unwrap();
        let mut paid = 0u128;
        for (i, &bps) in schedule.iter().enumerate() {
            let (_, due) = r.release(toy, public_of, &mut t, 0, &c, &k[i + 2], bps, EPOCH, RELEASE_H, DEPTH, &G).unwrap();
            paid += due;
            assert_eq!(paid, total * bps as u128 / 10_000, "cumulative is computed from the total");
            // No stage is payable twice.
            assert!(r.release(toy, public_of, &mut t, 0, &c, &k[i + 2], bps, EPOCH, RELEASE_H, DEPTH, &G).is_err());
        }
        assert_eq!(paid, total, "no dust: schedule {schedule:?}");
        assert_eq!(t.outflow, total);
    }
}

/// Story 8.7d (D-206): the two Foundation-payment constants are the ones `docs/mechanisms.md` §2 defines (its only definition site).
#[test]
fn the_d206_foundation_payment_constants_are_pinned_to_mechanisms_md_section_2() {
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/mechanisms.md")).unwrap();
    let cell = |name: &str| -> String {
        let row = doc
            .lines()
            .find(|l| l.trim_start().starts_with('|') && l.contains(&format!("`{name}`")))
            .unwrap_or_else(|| panic!("§2 defines {name} in a table row"));
        row.split('|').nth(2).expect("the value cell").trim().trim_start_matches('*').replace(' ', "")
    };
    let leading = |s: String| s.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u128>().unwrap();
    assert_eq!(leading(cell("FOUNDATION_MAX_PAYMENTS_PER_BLOCK")), FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u128);
    assert_eq!(leading(cell("MIN_FOUNDATION_PAYMENT")), MIN_FOUNDATION_PAYMENT);
    assert_eq!(MIN_FOUNDATION_PAYMENT, COIN, "1 AGC");
    assert_eq!(leading(cell("FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS")), u128::from(FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS));
    assert_eq!(FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS, 10_080, "7 days at the 60 s block");
    assert_eq!(FOUNDATION_MAX_PAYMENTS_PER_BLOCK, 1, "Story 17.16, D-829 A3: 2 at 120 s");
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 9.1 (D-129, D-130): the limits, the expiry window, DW-142's epoch guard and lazy pruning.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// `docs/mechanisms.md` §2 is the only definition site; these are the model's copies and a change is a fork.
#[test]
fn the_d130_limits_are_pinned_to_mechanisms_md_section_2() {
    assert_eq!(MIN_AWARD_TOTAL, COIN, "1 AGC");
    assert_eq!(M3_BLOCK_SHARE_PERCENT, 5);
    assert_eq!(M3_BLOCK_FLOOR_BYTES, 32_768, "D-146, D-846 (Story 23.3: 16,384 before): the flat floor of the Mechanism 3 budget");
    assert_eq!(MAX_AWARDS_PER_BLOCK, 32, "Story 1.25, D-816: 64 at 120 s");
    assert_eq!(MAX_AWARDS_PER_CITY_PER_BLOCK, 2, "Story 1.25, D-816: 4 at 120 s");
    assert_eq!(MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK, 8, "Story 17.16, D-829 A3: 16 at 120 s");
    assert_eq!(MAX_AWARD_EXPIRY_EPOCHS, 6);
    assert_eq!(MAX_PRUNE_PER_BLOCK, 256);
    assert_eq!(m3_block_budget(MEDIAN_FLOOR_BYTES), 32_768, "5% of the 27,230 B floor is 1,361 B: the flat floor governs (D-146; it was 15,000 B at the 300,000 B floor)");
    assert_eq!(m3_block_budget(0), 32_768);
    // The crossover: 5% of 655,360 B is exactly the floor (327,680 B before Story 23.3, D-846); a little more of median and the share governs.
    assert_eq!(m3_block_budget(655_360), 32_768);
    assert_eq!(m3_block_budget(655_380), 32_769);
    assert_eq!(m3_block_budget(800_000), 40_000, "the budget still grows with the median above the crossover (D-130 §2)");
    // The floor carries the largest things Epic 10 puts in a block: a full chunk and a full seal each fit alone.
    assert!(TERM_CHUNK_MAX_BYTES as u128 <= M3_BLOCK_FLOOR_BYTES && TERM_SEAL_MAX_BYTES as u128 <= M3_BLOCK_FLOOR_BYTES);
    assert!(m3_block_budget_ceiling() > m3_block_budget(MEDIAN_FLOOR_BYTES));
}

/// The worst-case row arithmetic (D-124 §3.2(a)), computed from the constants and not typed in: how many award rows ONE city key
/// can create and KEEP, and what the whole roster can hold. Every figure is `[ESTIMATE]` until measured; the ratio to the
/// pre-limit worst case is the point.
#[test]
fn the_worst_case_row_count_follows_from_the_constants() {
    let blocks_per_epoch = BLOCKS_PER_EPOCH as u128; // mainnet, the largest an epoch holds (43,200 at 60 s; the per-block limits halved with it, D-816, so every figure below is the 120 s one)
    // One city: MAX_AWARDS_PER_CITY_PER_BLOCK per block, for the registration window, before the first expiry frees any.
    let per_city_per_epoch = MAX_AWARDS_PER_CITY_PER_BLOCK as u128 * blocks_per_epoch;
    assert_eq!(per_city_per_epoch, 86_400);
    // The network: MAX_AWARDS_PER_BLOCK per block (the binding limit once more than 16 cities spam).
    let network_per_epoch = MAX_AWARDS_PER_BLOCK as u128 * blocks_per_epoch;
    assert_eq!(network_per_epoch, 1_382_400);
    // Rows live at once: an award lives for at most MAX_AWARD_EXPIRY_EPOCHS epochs after registration and is pruned on a touch,
    // so registrations of (MAX_AWARD_EXPIRY_EPOCHS + 1) epochs can coexist.
    let live_epochs = MAX_AWARD_EXPIRY_EPOCHS as u128 + 1;
    let rows = network_per_epoch * live_epochs;
    assert_eq!(rows, 9_676_800);
    // Cap: each row costs MIN_AWARD_TOTAL of the city's 10% cap, so the money to keep that many rows is `rows` AGC at least.
    assert_eq!(rows * MIN_AWARD_TOTAL / COIN, 9_676_800);
    // ONE figure for a live row: key 33 + record 221 (`MAX_RECORD_BYTES`) + index key 41 + index value 1 = 296 B (the node pins
    // the same sum in `a_live_award_row_is_296_bytes_at_most_from_the_constants`). The room's "~2.5 GB" counted 262 B of record
    // and index key without the 33 B row key and the 1 B value; this is the all-in figure.
    let row_bytes: u128 = 33 + 221 + 41 + 1;
    assert_eq!(row_bytes, 296);
    let bytes = rows * row_bytes;
    assert!(bytes > 2_800_000_000 && bytes < 2_900_000_000, "{bytes}");
    assert!(rows * 262 < 2_600_000_000, "the room's figure, without row key and value");
    // Against the unlimited case D-127 found (~41M rows an epoch at the median floor, ~8 GB an epoch):
    assert!(network_per_epoch * 29 < 41_000_000, "the per-block cap alone is a ~30x cut per epoch");
}

#[test]
fn an_award_below_one_agc_is_refused_at_the_shape() {
    let (_, c) = chain([0x0C; 32], 3, 7);
    let t = terms(MIN_AWARD_TOTAL - 1, [0x0C; 32], c, THIRDS.to_vec());
    assert_eq!(t.validate_shape(), Err("award: the total is below MIN_AWARD_TOTAL (1 AGC)"));
    assert_eq!(terms(MIN_AWARD_TOTAL, [0x0C; 32], c, THIRDS.to_vec()).validate_shape(), Ok(()));
    assert!(terms(0, [0x0C; 32], c, THIRDS.to_vec()).validate_shape().is_err());
}

#[test]
fn the_expiry_window_refuses_both_sides_at_registration() {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(EPOCH).unwrap();
    let code = [0x0C; 32];
    let (_, c) = chain(code, 3, 7);
    let mut r = AwardRegistry::new();
    let at = |expiry: u32| AwardTerms { expiry_epoch: expiry, ..terms(100 * COIN, code, c, THIRDS.to_vec()) };
    let snap = format!("{:?}", t);
    // Already past (DW-342).
    assert_eq!(r.register(&mut t, &at(EPOCH - 1), true, EPOCH), Err("award: the expiry epoch is already past"));
    // One epoch beyond the maximum.
    assert_eq!(
        r.register(&mut t, &at(EPOCH + MAX_AWARD_EXPIRY_EPOCHS + 1), true, EPOCH),
        Err("award: the expiry is more than MAX_AWARD_EXPIRY_EPOCHS after the registration epoch")
    );
    assert_eq!(format!("{:?}", t), snap, "a refusal changes nothing");
    assert!(r.is_empty());
    // Exactly the maximum, and the registration epoch itself, are both fine.
    r.register(&mut t, &at(EPOCH + MAX_AWARD_EXPIRY_EPOCHS), true, EPOCH).unwrap();
    let (_, c2) = chain(code, 3, 8);
    let again = AwardTerms { commitment: c2, expiry_epoch: EPOCH, ..at(EPOCH) };
    r.register(&mut t, &again, true, EPOCH).unwrap();
}

/// DW-142: a release or an expiry names the open block's epoch, never a caller's: a future epoch is refused and changes nothing.
#[test]
fn a_release_and_an_expiry_are_bound_to_the_open_blocks_epoch() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    let snap = format!("{:?}", w.t);
    // The registry's own check passes (the award is live at epoch 14), the treasury's refuses: it was opened at 12.
    let e = w.release(w.k[2], 3333, EPOCH + 2).unwrap_err();
    assert!(e.contains("not the open block's"), "{e}");
    assert_eq!(format!("{:?}", w.t), snap);
    let mut a = w.r.get(0, &w.c).unwrap().clone();
    let e = w.t.expire(&mut a, 19).unwrap_err();
    assert!(e.contains("not the open block's"), "{e}");
    w.release(w.k[2], 3333, EPOCH).expect("the open block's own epoch");
}

#[test]
fn pruning_frees_an_expired_remainder_leaves_a_tombstone_and_refuses_a_replayed_c() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    w.release(w.k[2], 3333, EPOCH).unwrap();
    let live_before = w.t.encumbered_live();
    // Not yet expired and not settled: not prunable.
    assert!(w.r.prune(&mut w.t, 0, &w.c, EPOCH).is_err());
    assert_eq!(w.r.len(), 1);
    // Past expiry (18): the remainder disencumbers, the row is gone, the C is a tombstone.
    w.t.open_epoch(19).unwrap();
    let freed = w.r.prune(&mut w.t, 0, &w.c, 19).unwrap();
    assert_eq!(freed, live_before);
    assert_eq!(w.t.encumbered_live(), 0);
    assert!(w.r.is_pruned(0, &w.c) && w.r.is_empty());
    // C can never be re-used, whatever the epoch.
    let code = [0x0C; 32];
    w.t.open_epoch(20).unwrap();
    let again = AwardTerms { expiry_epoch: 22, ..terms(100 * COIN, code, w.c, THIRDS.to_vec()) };
    assert_eq!(w.r.register(&mut w.t, &again, true, 20), Err("award: duplicate C"));
    // A pruned award cannot be synced or released, and cannot be pruned twice.
    assert!(w.sync_at(w.k[1], 20).is_err());
    assert!(w.r.prune(&mut w.t, 0, &w.c, 20).is_err());
}

#[test]
fn a_settled_award_prunes_at_once_and_frees_nothing() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    for (i, bps) in THIRDS.iter().enumerate() {
        w.release(w.k[i + 2], *bps, EPOCH).unwrap();
    }
    assert!(w.r.get(0, &w.c).unwrap().settled);
    let before = format!("{:?}", w.t);
    assert_eq!(w.r.prune(&mut w.t, 0, &w.c, EPOCH), Ok(0));
    assert_eq!(format!("{:?}", w.t), before, "a settled award frees nothing");
    assert!(w.r.is_pruned(0, &w.c));
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 9.7 (D-132, D-134, D-135): the first sync is signed by k1; k2 links to K1 at the first release.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// ⛔ REVIEW LAW (Jean, D-132 §3.3), at the model: a relay copies a waiting sync, swaps the payee, and is refused.
#[test]
fn a_relay_that_copies_a_waiting_sync_and_swaps_the_payee_is_refused() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    let k1_pub = public_of(&w.k[1]);
    let honest_sig = sign_sync(&w.k[1], &w.c, &PAYEE);
    let thief = [0xEE; 32];
    // The copy keeps K1 and the signature and swaps the payee.
    assert_eq!(
        w.r.sync::<(), Ed>(toy, 0, &w.c, &k1_pub, thief, &honest_sig, EPOCH, SYNC_H, &G),
        Err("sync: the signature by k1 over (C, payee) does not verify under K1")
    );
    assert!(w.r.chain_state(0, &w.c).unwrap().payee.is_none(), "nothing was bound");
    // The relay signing with its own key fails the hash: K1 is not the committed one.
    let own = [0x99; 32];
    assert!(w.r.sync::<(), Ed>(toy, 0, &w.c, &public_of(&own), thief, &sign_sync(&own, &w.c, &thief), EPOCH, SYNC_H, &G).is_err());
    assert!(w.r.chain_state(0, &w.c).unwrap().payee.is_none());
    // The honest sync still goes through, binding the payee k1 signed.
    w.r.sync::<(), Ed>(toy, 0, &w.c, &k1_pub, PAYEE, &honest_sig, EPOCH, SYNC_H, &G).unwrap();
    assert_eq!(w.r.chain_state(0, &w.c).unwrap().payee, Some(PAYEE));
}

#[test]
fn a_wrong_key_signature_and_a_garbled_signature_are_refused() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    let k1_pub = public_of(&w.k[1]);
    let wrong = sign_sync(&[0x42; 32], &w.c, &PAYEE);
    assert!(w.r.sync::<(), Ed>(toy, 0, &w.c, &k1_pub, PAYEE, &wrong, EPOCH, SYNC_H, &G).is_err(), "signed by another key");
    assert!(w.r.sync::<(), Ed>(toy, 0, &w.c, &k1_pub, PAYEE, &[0u8; 64], EPOCH, SYNC_H, &G).is_err());
    assert!(w.r.sync::<(), Ed>(toy, 0, &w.c, &k1_pub, PAYEE, &[], EPOCH, SYNC_H, &G).is_err());
    // A signature over another C (another award's sync, replayed) is refused.
    let other_c = [0x01; 32];
    assert!(w.r.sync::<(), Ed>(toy, 0, &w.c, &k1_pub, PAYEE, &sign_sync(&w.k[1], &other_c, &PAYEE), EPOCH, SYNC_H, &G).is_err());
    assert!(w.r.chain_state(0, &w.c).unwrap().payee.is_none());
}

/// D-134: a sync is checked against the REGISTERED expiry. An award whose `C` was built with expiry 19 but registered with 18
/// can never sync.
#[test]
fn a_sync_against_an_award_registered_with_a_different_expiry_than_c_was_built_with_is_refused() {
    let code = [0x0C; 32];
    let (k, _) = chain(code, 3, 7);
    let c_for_19 = award_commitment(toy, &code, &public_of(&k[1]), 19, 0).unwrap();
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(EPOCH).unwrap();
    let mut r = AwardRegistry::new();
    // terms() registers with expiry 18.
    r.register(&mut t, &terms(6000 * COIN, code, c_for_19, THIRDS.to_vec()), true, EPOCH).unwrap();
    let res = r.sync::<(), Ed>(toy, 0, &c_for_19, &public_of(&k[1]), PAYEE, &sign_sync(&k[1], &c_for_19, &PAYEE), EPOCH, SYNC_H, &G);
    assert_eq!(res, Err("sync: H(TAG_AWARD_COMMIT, code, K1, expiry, city) does not equal C"));
}

/// The first release links `k2` to `K1`; a chain whose head hashes right but whose link does not derive `K1` cannot release.
#[test]
fn the_first_release_links_k2_to_k1_and_later_releases_link_by_hash() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    let s = w.r.chain_state(0, &w.c).unwrap();
    assert_eq!((s.last_link, s.linked), (public_of(&w.k[1]), false));
    w.release(w.k[2], 3333, EPOCH).unwrap();
    let s = w.r.chain_state(0, &w.c).unwrap();
    assert_eq!((s.last_link, s.linked), (w.k[2], true));
    w.release(w.k[3], 6666, EPOCH).unwrap();
    // A link that derives a DIFFERENT key at the first release is refused: build an award whose C commits to a K1 that no
    // hash-chain element derives, sync it honestly, and try to release.
    let code = [0x0C; 32];
    let (k, _) = chain(code, 3, 8);
    let stranger = [0x77; 32]; // k1 is a seed that is NOT progress_link(k2)
    let c = award_commitment(toy, &code, &public_of(&stranger), 18, 0).unwrap();
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(EPOCH).unwrap();
    let mut r = AwardRegistry::new();
    r.register(&mut t, &terms(6000 * COIN, code, c, THIRDS.to_vec()), true, EPOCH).unwrap();
    r.sync::<(), Ed>(toy, 0, &c, &public_of(&stranger), PAYEE, &sign_sync(&stranger, &c, &PAYEE), EPOCH, SYNC_H, &G).unwrap();
    assert_eq!(
        r.release(toy, public_of, &mut t, 0, &c, &k[2], 3333, EPOCH, RELEASE_H, DEPTH, &G),
        Err("release: the first release's link does not derive K1")
    );
    assert_eq!(t.outflow, 0);
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 9.6 (D-134 (b)): tombstones are dropped once their expiry has passed; a `C` pays at most once.

/// Registers `n` awards (expiries `14 + i % 3`), cancels each (the city's own key), and prunes them to tombstones. Returns the registry and the `C`s.
fn tombstoned(n: usize) -> (AwardRegistry, Treasury, Vec<([u8; 32], u32)>) {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(EPOCH).unwrap();
    let mut r = AwardRegistry::new();
    let mut cs = Vec::new();
    for i in 0..n {
        let code = [i as u8 + 1; 32];
        let expiry = 14 + (i as u32 % 3);
        let c = award_commitment(toy, &code, &public_of(&[i as u8 + 1; 32]), expiry, 0).unwrap();
        let tm = AwardTerms { code, city: 0, total: COIN, schedule: vec![10_000], commitment: c, expiry_epoch: expiry };
        r.register(&mut t, &tm, true, EPOCH).unwrap();
        r.cancel(&mut t, &CancelTerms { code, city: 0, commitment: c }, true, EPOCH).unwrap();
        r.prune(&mut t, 0, &c, EPOCH).unwrap();
        cs.push((c, expiry));
    }
    (r, t, cs)
}

#[test]
fn a_tombstone_is_dropped_only_after_its_expiry_has_passed() {
    let (mut r, _t, cs) = tombstoned(3);
    assert_eq!(r.tombstone_count(), 3);
    // epoch == expiry is not past it (the window still admits that expiry).
    assert_eq!(r.drop_tombstones(14, 256), 0);
    assert_eq!(r.drop_tombstones(15, 256), 1, "only the expiry-14 one");
    assert!(!r.is_pruned(0, &cs[0].0) && r.is_pruned(0, &cs[1].0) && r.is_pruned(0, &cs[2].0));
    assert_eq!(r.drop_tombstones(99, 256), 2);
    assert_eq!(r.tombstone_count(), 0);
}

#[test]
fn dropping_is_global_oldest_expiry_first_and_inside_the_budget() {
    let (mut r, _t, cs) = tombstoned(9);
    // Budget 2 at an epoch past everything: the two oldest expiries (14), ties by C.
    assert_eq!(r.drop_tombstones(99, 2), 2);
    let mut oldest: Vec<[u8; 32]> = cs.iter().filter(|(_, e)| *e == 14).map(|(c, _)| *c).collect();
    oldest.sort();
    assert!(!r.is_pruned(0, &oldest[0]) && !r.is_pruned(0, &oldest[1]) && r.is_pruned(0, &oldest[2]));
    assert!(cs.iter().filter(|(_, e)| *e > 14).all(|(c, _)| r.is_pruned(0, c)));
    assert_eq!(r.drop_tombstones(99, 0), 0, "a spent budget drops nothing");
    assert_eq!(r.drop_tombstones(99, 256), 7);
}

#[test]
fn a_dropped_c_registered_again_under_another_expiry_can_never_sync_or_pay() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    for (i, bps) in THIRDS.iter().enumerate() {
        w.release(w.k[i + 2], *bps, EPOCH).unwrap();
    }
    w.r.prune(&mut w.t, 0, &w.c, EPOCH).unwrap();
    // While the tombstone lives, the same C cannot register.
    assert_eq!(w.r.drop_tombstones(18, 256), 0);
    let code = [0x0C; 32];
    let again = AwardTerms { expiry_epoch: 24, ..terms(100 * COIN, code, w.c, THIRDS.to_vec()) };
    w.t.open_epoch(20).unwrap();
    assert_eq!(w.r.register(&mut w.t, &again, true, 20), Err("award: duplicate C"));
    // Dropped: the old expiry (18) is refused by the window, and the same C under expiry 24 registers but binds a different C.
    assert_eq!(w.r.drop_tombstones(20, 256), 1);
    let same_expiry = terms(100 * COIN, code, w.c, THIRDS.to_vec());
    assert_eq!(w.r.register(&mut w.t, &same_expiry, true, 20), Err("award: the expiry epoch is already past"));
    w.r.register(&mut w.t, &again, true, 20).expect("the city's own key may register it");
    let k1 = w.k[1];
    let e = w.r.sync::<(), Ed>(toy, 0, &w.c, &public_of(&k1), PAYEE, &sign_sync(&k1, &w.c, &PAYEE), 20, SYNC_H, &G).unwrap_err();
    assert_eq!(e, "sync: H(TAG_AWARD_COMMIT, code, K1, expiry, city) does not equal C", "the sync recomputes C with the registered expiry and fails");
    assert!(w.r.chain_state(0, &w.c).unwrap().payee.is_none(), "nothing bound, so nothing can pay");
    assert!(w.release(w.k[2], 3333, 20).is_err());
}

/// **Story 9.12 (D-204 P-2): a first release waits until its sync is `DEPTH` blocks deep.** One block short is refused by name and
/// changes nothing; the first accepted height is `SYNC_H + DEPTH + 1` (tip `SYNC_H + DEPTH`); later releases are not gated.
#[test]
fn a_first_release_waits_until_the_sync_is_depth_blocks_deep() {
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    assert_eq!(w.r.chain_state(0, &w.c).unwrap().sync_height, SYNC_H);
    for h in [SYNC_H, SYNC_H + 1, RELEASE_H - 1] {
        let e = w.r.release(toy, public_of, &mut w.t, 0, &w.c, &w.k[2], 3333, EPOCH, h, DEPTH, &G);
        assert_eq!(e, Err(ERR_FIRST_RELEASE_TOO_SHALLOW), "height {h}");
    }
    assert_eq!(w.t.outflow, 0);
    assert!(!w.r.chain_state(0, &w.c).unwrap().linked);
    w.r.release(toy, public_of, &mut w.t, 0, &w.c, &w.k[2], 3333, EPOCH, RELEASE_H, DEPTH, &G).unwrap();
    // The gate is for the FIRST release only: the next one (k2 is public now) needs no depth.
    w.r.release(toy, public_of, &mut w.t, 0, &w.c, &w.k[3], 6666, EPOCH, RELEASE_H, DEPTH, &G).unwrap();
}

/// **The attack, replayed (D-204 P-2).** A reorg replaces the branch holding the sync and the first release; the attacker then wants to
/// sync the same award for his own payee, which needs a signature by `k1`. `k1 = H(TAG_PROGRESS_LINK, code, k2)`, so whoever sees the
/// first release's `k2` derives it.
/// CONTROL (depth 0, no rule): the first release is accepted at once, `k2` is public, the attacker derives `k1` and his sync, on the
/// award as the new branch has it (not yet synced), is ACCEPTED and binds HIS payee.
/// WITH the rule: the early first release is refused, so `k2` was never published; the attacker holds only what is public (`K1`, the
/// code, the payee) and a sync signed with any of it is refused, leaving the award unbound for the honest sync.
#[test]
fn the_reorg_attack_has_no_k1_to_use() {
    let code = [0x0C; 32];
    let attacker_payee = [0xEE; 32];
    let attacker_sync = |w: &mut World, seed: [u8; 32]| {
        w.r.sync::<(), Ed>(toy, 0, &w.c, &public_of(&seed), attacker_payee, &sign_sync(&seed, &w.c, &attacker_payee), EPOCH, SYNC_H, &G)
    };

    // CONTROL: no wait.
    let mut old = world(6000 * COIN, THIRDS.to_vec());
    old.sync(old.k[1]).unwrap();
    old.r.release(toy, public_of, &mut old.t, 0, &old.c, &old.k[2], 3333, EPOCH, SYNC_H + 1, 0, &G).expect("depth 0 accepts the first release at once");
    let published_k2 = old.k[2];
    let derived_k1 = progress_link(toy, &code, 18, 0, &G, &published_k2).unwrap();
    assert_eq!(derived_k1, old.k[1], "k1 is derivable by anyone from the released k2");
    // The reorg: the new branch has the award registered and NOT synced (a fresh world is the same award, same keys).
    let mut replaced = world(6000 * COIN, THIRDS.to_vec());
    attacker_sync(&mut replaced, derived_k1).expect("control: the attacker's sync, signed with the derived k1, is accepted");
    assert_eq!(replaced.r.chain_state(0, &replaced.c).unwrap().payee, Some(attacker_payee), "the award is HIS");

    // WITH the rule.
    let mut w = world(6000 * COIN, THIRDS.to_vec());
    w.sync(w.k[1]).unwrap();
    let e = w.r.release(toy, public_of, &mut w.t, 0, &w.c, &w.k[2], 3333, EPOCH, SYNC_H + 1, DEPTH, &G);
    assert_eq!(e, Err(ERR_FIRST_RELEASE_TOO_SHALLOW));
    assert!(!w.r.chain_state(0, &w.c).unwrap().linked, "nothing was published: no k2 on any block");
    let mut replaced = world(6000 * COIN, THIRDS.to_vec());
    // Everything public: K1 (the public key, as a would-be seed), the code, the commitment, the payee.
    for guess in [public_of(&w.k[1]), code, replaced.c, attacker_payee] {
        assert!(attacker_sync(&mut replaced, guess).is_err(), "no public value signs for k1");
    }
    assert!(replaced.r.chain_state(0, &replaced.c).unwrap().payee.is_none());
    replaced.sync(replaced.k[1]).expect("the honest sync still lands");
}
