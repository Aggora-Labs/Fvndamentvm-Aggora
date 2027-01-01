//! Story 26.9 (D-919, D-925): the **known-answer lines** of the genesis manifest. Each `kat.<name>` line is the SHA-256
//! of what the LIVE consensus functions return on fixed inputs, so a changed formula, wire order or refusal moves the
//! genesis id although no constant moved. A kat samples a function; it does not define it.
//!
//! Rules of this file: no genesis id is read (the manifest is what makes it: the dummy [`GENESIS`] stands in), nothing
//! depends on the current network, the clock, a random number or the thread count, every output is written
//! length-prefixed, and a refusal is written as a flag only (a reworded error text must not move the id). Fixed inputs
//! are in `genesis_kat_vectors/`; a change there moves G.

use std::sync::OnceLock;

use phase1_math as math;
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;

/// The stand-in for the genesis hash.
pub(crate) const GENESIS: [u8; 32] = [0x11; 32];

/// One line's running hash. The line's name is its domain.
pub(crate) struct Kat(
    Sha256,
    /// How many outputs of this line were a refusal (`false`, `None`, a refusal code): the test names the number each
    /// line's inputs are meant to give, so an input meant to be accepted that is refused turns it red.
    #[cfg(test)]
    u32,
);

impl Kat {
    pub(crate) fn new(name: &str) -> Self {
        let mut k = Kat(
            Sha256::new(),
            #[cfg(test)]
            0,
        );
        k.bytes(b"agc-kat-v1");
        k.bytes(name.as_bytes());
        k
    }

    pub(crate) fn bytes(&mut self, b: impl AsRef<[u8]>) {
        let b = b.as_ref();
        self.0.update((b.len() as u64).to_be_bytes());
        self.0.update(b);
    }

    pub(crate) fn num(&mut self, n: impl Into<u128>) {
        self.bytes(n.into().to_be_bytes());
    }

    pub(crate) fn flag(&mut self, b: bool) {
        self.refused_if(!b);
        self.bytes([u8::from(b)]);
    }

    /// A refusal as a fixed number (0: accepted), never its Rust name.
    pub(crate) fn code(&mut self, code: u32) {
        self.refused_if(code != 0);
        self.num(code);
    }

    fn refused_if(&mut self, _refused: bool) {
        #[cfg(test)]
        if _refused {
            self.1 = self.1.saturating_add(1);
        }
    }

    /// An accepted value, or the fact of a refusal and nothing about its text.
    pub(crate) fn opt<T: AsRef<[u8]>>(&mut self, v: Option<T>) {
        self.flag(v.is_some());
        if let Some(v) = v {
            self.bytes(v);
        }
    }

    pub(crate) fn onum<T: Into<u128>>(&mut self, v: Option<T>) {
        self.flag(v.is_some());
        if let Some(v) = v {
            self.num(v.into());
        }
    }

    pub(crate) fn finish(self) -> String {
        hex::encode(self.0.finalize())
    }
}

/// `(name, line)` for every kat, without the `kat.` prefix.
pub fn kats(network: Network) -> Vec<(&'static str, String)> {
    static SHARED: OnceLock<Vec<(&'static str, String)>> = OnceLock::new();
    let mut all = SHARED.get_or_init(|| lines(shared())).clone();
    all.extend(lines(of_network(network)));
    all
}

type Maker = (&'static str, Box<dyn Fn(&mut Kat)>);

fn lines(makers: Vec<Maker>) -> Vec<(&'static str, String)> {
    makers
        .into_iter()
        .map(|(name, make)| {
            let mut kat = Kat::new(name);
            make(&mut kat);
            (name, kat.finish())
        })
        .collect()
}

fn m(name: &'static str, f: impl Fn(&mut Kat) + 'static) -> Maker {
    (name, Box::new(f))
}

/// The kats whose functions take no network.
fn shared() -> Vec<Maker> {
    vec![
        m("emission.reward", emission_reward),
        m("width.penalty", width_penalty),
        m("width.median", width_median),
        m("width.limits", width_limits),
        m("width.m3", |k| {
            for median in [0u128, 27_230, 655_379, 655_380, 1 << 25] {
                k.num(math::m3_block_budget(median));
            }
        }),
        m("treasury.entitlement", treasury_entitlement),
        m("treasury.advance", treasury_advance),
        m("treasury.payout", treasury_payout),
        m("foundation.settle", foundation_settle),
        m("difficulty.hash", difficulty_hash),
        m("difficulty.retarget", difficulty_retarget),
        m("difficulty.lwma", difficulty_lwma),
        m("sponge", sponge),
        m("term.tree", term_tree),
        m("signature.verify", signature_verify),
        m("proof", proof),
        m("statement.words", statement_words),
        m("root.window", root_window),
        m("randomx.vectors", randomx_vectors),
        m(
            "difficulty.window",
            crate::chain_storage::agc_state::kat_difficulty_window,
        ),
        m("awards.prune", crate::chain_storage::awards::kat_awards_prune),
        m("fork.choice", crate::chain_storage::agc_state::kat_fork_choice),
        m("fork.retirement", crate::chain_storage::agc_state::kat_retirement),
        m("block.apply", crate::chain_storage::agc_state::kat_block_apply),
        m("aux.params", crate::proof_of_work::monero_rx::kat_aux_params),
        m("aux.slot", crate::proof_of_work::monero_rx::kat_aux_slot),
    ]
}

/// The kats that read the network's rules or domain tags.
fn of_network(network: Network) -> Vec<Maker> {
    vec![
        m("signature.message", move |k| signature_message(k, network)),
        m("fork.checkpoint", move |k| fork_checkpoint(k, network)),
        m("time", move |k| time(k, network)),
        m("merge.header", move |k| {
            crate::proof_of_work::monero_rx::kat_merge_header(k, network)
        }),
        m("fee.floor", move |k| {
            item_fees(k);
            crate::validation::payment::kat_fee_floor(k);
        }),
        m("block.header", move |k| {
            crate::blocks::agc_block::kat_header(k, network)
        }),
        m("block.body_root", move |k| {
            crate::blocks::agc_block::kat_body_root(k, network)
        }),
        m("block.notes", block_notes),
        m("block.wire", block_wire),
    ]
}

fn emission_reward(k: &mut Kat) {
    for generated in [
        0u128,
        17_188_452_873_705_357_311,
        17_188_452_873_709_551_615,
        u128::from(u64::MAX),
        u128::from(u64::MAX) + 1,
        math::MONEY_SUPPLY,
        math::MONEY_SUPPLY + 1,
    ] {
        k.num(math::block_reward(generated));
    }
}

fn width_penalty(k: &mut Kat) {
    let median = 27_230u128;
    for w in [0, median, median + 5, median + 6, 2 * median] {
        k.num(math::width_penalty(w, median));
        k.flag(math::width_penalty_within_fees_above_median(w, median));
        k.onum(math::coinbase_with_width_penalty(
            1_000_000_000_000,
            100_000_000,
            w,
            median,
        ));
        k.onum(math::coinbase_with_width_penalty(1_000_000_000_000, 0, w, median));
    }
    for max in [(1u128 << 24) - 1, 1 << 24, (1 << 24) + 1] {
        k.num(math::width_penalty(2 * max, max));
    }
    // The node's own wrapper, with its four named refusals.
    let rules = tari_transaction_components::consensus::ConsensusManager::builder(Network::MainNet).build();
    for (fees, w, at) in [
        (100_000_000u128, median + 6, median),
        (0, median + 6, median),
        (1, 2 * median + 1, median),
        (1, 1, 0),
    ] {
        k.onum(
            rules
                .calculate_agc_coinbase(1_000_000_000_000, fees, w, at)
                .ok()
                .map(|c| c.amount),
        );
    }
}

fn width_median(k: &mut Kat) {
    for xs in [vec![1u128, 2], vec![1, 4], vec![3, 1, 2], vec![7]] {
        k.num(math::monero_median(&xs));
        k.num(math::long_term_median(&xs));
    }
    for (ml, ms) in [
        (0u128, 0u128),
        (100_000, 300_000),
        (100_000, 300_001),
        (300_000, 100_000),
    ] {
        k.num(math::effective_median(ml, ms));
    }
    // The node's windowed medians: heights pushed one by one, small and large widths.
    let mut windows =
        crate::chain_storage::block_width::BlockWidthWindows::in_memory_with_prefill(math::MEDIAN_FLOOR_BYTES);
    for (height, width) in [1u128, 4, 3, 40_000, 90_000, 2, 1_000_000, 70_000]
        .into_iter()
        .enumerate()
    {
        k.flag(windows.push(height as u64 + 1, width).is_ok());
        k.onum(windows.long_term_median().ok());
        k.onum(windows.short_median().ok());
        k.onum(windows.effective_median().ok());
        k.onum(windows.max_block_bytes().ok());
    }
    for height in 9..=140u64 {
        k.flag(windows.push(height, 500_000).is_ok());
    }
    k.onum(windows.long_term_median().ok());
    k.onum(windows.effective_median().ok());
    k.onum(windows.width_penalty(400_000).ok());
}

fn width_limits(k: &mut Kat) {
    for median in [0u128, 27_230, (1 << 24) - 1, 1 << 24, (1 << 24) + 1] {
        k.num(math::max_block_bytes(median));
    }
    for w in [0u128, 16_016, 16_017, 46_291, 46_292, 1_000_000] {
        k.num(math::clamp_long_term_weight(w, 27_230));
    }
    crate::chain_storage::agc_state::kat_block_size(k);
}

fn treasury_entitlement(k: &mut Kat) {
    let rate = 4_000_000_000_000u128;
    let none = math::TermSchedule::new(vec![]).expect("empty");
    for epoch in [0u32, 1, 3, 12] {
        k.onum(math::deposit_in(rate, epoch, 0).ok());
        k.onum(math::entitlement(rate, &none, epoch, 0).ok());
    }
    let decided = math::TermSchedule::new(vec![(1, 7)]).expect("one term");
    let added = math::TermSchedule::added(vec![]).expect("added, undecided");
    for (schedule, epoch, admission) in [
        (decided.clone(), 299u32, 299u32),
        (decided.clone(), 301, 299),
        (decided.clone().with_removed(Some(300)), 301, 299),
        (added, 40, 12),
        (decided, 11, 12),
    ] {
        k.onum(math::entitlement(11, &schedule, epoch, admission).ok());
    }
    k.onum(math::deposit_in(rate, 1, 2).ok());
    // A treasury that collected demurrage: what is available and the 10 % commitment cap.
    let mut t = math::Treasury::new(rate, 0);
    t.credit_demurrage(1_234_567);
    for epoch in [1u32, 2] {
        k.num(t.available(epoch));
        k.num(t.cap_for(t.available(epoch), epoch));
    }
}

fn treasury_advance(k: &mut Kat) {
    let mut award = math::Award::new(3, 20);
    for (bps, epoch) in [
        (5_000u16, 1u32),
        (10_001, 1),
        (5_000, 2),
        (4_999, 2),
        (10_000, 21),
        (10_000, 20),
        (10_000, 20),
    ] {
        k.onum(award.advance(bps, epoch).ok());
        k.num(award.released);
        k.num(u128::from(award.progress_bps));
    }
}

fn treasury_payout(k: &mut Kat) {
    for (demurrage, outflow, minted, due) in [
        (5u128, 0u128, 0u128, 5u128),
        (5, 0, 0, 6),
        (5, 3, 0, 6),
        (0, 0, 1, 1),
        (1, 3, 0, 1),
    ] {
        k.onum(math::mint_at_payout(demurrage, outflow, minted, due).ok());
    }
    let mut t = math::Treasury::new(4_000_000_000_000, 0);
    t.credit_demurrage(1_000);
    k.flag(t.open_epoch(1).is_ok());
    let mut award = math::Award::new(10_000, 7);
    k.flag(t.claim(&mut award, 1).is_ok());
    for (bps, epoch) in [(2_500u16, 1u32), (10_000, 1)] {
        match t.release_tranche_minting(&mut award, bps, epoch) {
            Ok((due, mint)) => {
                k.num(due);
                k.num(mint);
            },
            Err(_) => k.flag(false),
        }
        k.num(t.outflow);
        k.num(t.minted);
    }
    // A fee: inside the cap, over it (refused), uncapped, and zero.
    for fee in [0u128, 1, 300, u128::from(u64::MAX)] {
        k.onum(t.charge_fee(fee, 1).ok());
        k.onum(t.charge_fee_uncapped(fee, 1).ok());
        k.num(t.outflow);
        k.num(t.minted);
    }
}

fn foundation_settle(k: &mut Kat) {
    let perm = crate::chain_storage::foundation::frozen_permutation()
        .expect("the embedded permutation is checked at start-up");
    for (balance, epoch) in [
        (1u128, 1u64),
        (59_800, 1),
        (59_801, 1),
        (0, 0),
        (0, 12),
        (3_000_000_000_000_000, 1),
    ] {
        let mut state = math::foundation::FoundationState::new();
        state.balance = balance;
        let (owed, credits) = state.settle_epoch(&perm, epoch);
        k.num(owed);
        k.num(state.balance);
        for (city, amount) in credits {
            k.num(u128::from(city));
            k.num(amount);
        }
    }
    for epoch in [0u64, 94, 28_413, 28_414] {
        for position in math::permutation::positions_for_epoch(epoch) {
            k.num(position as u128);
        }
    }
}

fn difficulty_hash(k: &mut Kat) {
    use tari_transaction_components::tari_proof_of_work::{Difficulty, PowAlgorithm};
    // Not covered here: the RandomX hash itself (a VM of 256 MB, about a second to build).
    let mut small = [0u8; 32];
    small[0] = 1;
    let mut top = [0u8; 32];
    top[31] = 0x80;
    for hash in [[0u8; 32], small, [0xff; 32], top, [0x22; 32]] {
        k.onum(Difficulty::little_endian_difficulty(&hash).ok().map(Difficulty::as_u64));
    }
    k.num(u128::from(PowAlgorithm::RandomXM.as_u64()));
}

fn difficulty_retarget(k: &mut Kat) {
    use tari_transaction_components::tari_proof_of_work::{Difficulty, PowAlgorithm};

    use crate::proof_of_work::{PowBackoffTracker, TargetDifficultyWindow, adjust_target, capped_rise};
    let d = |v: u64| Difficulty::from_u64(v).expect("not zero");
    let mut tracker = PowBackoffTracker::new();
    // One algorithm is all this chain has (`RandomXM`), so the run only ever grows.
    for _ in 0..5 {
        for cap in [1u64, 2, 64] {
            k.num(u128::from(tracker.modifier_for(PowAlgorithm::RandomXM, cap)));
        }
        tracker.push(PowAlgorithm::RandomXM);
    }
    for (parent, lwma) in [
        (1u64, u64::MAX),
        (99, u64::MAX),
        (100, u64::MAX),
        (200, u64::MAX),
        (u64::MAX, u64::MAX),
        (1_000, 10),
    ] {
        k.num(u128::from(capped_rise(parent, lwma, 1_010)));
    }
    for (base, modifier, min, max) in [
        (100u64, 1u64, 1u64, 1_000u64),
        (100, 4, 1, 300),
        (1, 1, 60, 100),
        (u64::MAX, 2, 1, u64::MAX),
    ] {
        k.num(u128::from(adjust_target(d(base), modifier, d(min), d(max)).as_u64()));
    }
    // The window: empty, short, equal and backward timestamps, both clamps.
    let stamps: [&[(u64, u64, u64)]; 5] = [
        &[],
        &[(10, 1_000, 1_000)],
        &[(10, 1_000, 1_000), (10, 1_000, 2_000), (5, 1_000, 1_000)],
        &[
            (0, 1_000_000, 1_000_000),
            (1, 1_000_000, 1_000_000),
            (2, 1_000_000, 1_000_000),
        ],
        &[(0, 1_000, 1_000), (361, 1_000, 1_000), (722, 1_000, 1_000)],
    ];
    for entries in stamps {
        let mut window = TargetDifficultyWindow::new(90, 60).expect("a legal window");
        for (time, target, adjusted) in entries {
            window.add_back((*time).into(), d(*target), d(*adjusted));
        }
        for (min, max) in [(1u64, u64::MAX), (600_000, u64::MAX), (1, 500)] {
            let pair = window.calculate_pair(d(min), d(max));
            k.num(u128::from(pair.base.as_u64()));
            k.num(u128::from(pair.adjusted.as_u64()));
        }
    }
}

fn difficulty_lwma(k: &mut Kat) {
    use tari_transaction_components::tari_proof_of_work::Difficulty;

    use crate::proof_of_work::lwma_diff::LinearWeightedMovingAverage;
    let d = |v: u64| Difficulty::from_u64(v).expect("not zero");
    let run = |k: &mut Kat, entries: &[(u64, u64, u64)]| {
        let mut lwma = LinearWeightedMovingAverage::new(90, 60).expect("a legal window");
        for (time, target, adjusted) in entries {
            lwma.add_back((*time).into(), d(*target), d(*adjusted));
        }
        k.onum(lwma.raw_difficulty());
    };
    run(k, &[]);
    run(k, &[(100, 1_000, 1_000)]);
    for solve in [0u64, 1, 360, 361] {
        run(k, &[(100, 1_000, 1_000), (100 + solve, 1_000, 1_000)]);
        run(k, &[
            (100, 1_000, 1_000),
            (100 + solve, 1_000, 1_000),
            (100 + solve + 60, 3_000, 3_000),
        ]);
    }
    run(k, &[(1_000, 1_000, 1_000), (900, 1_000, 1_000), (1_060, 1_000, 1_000)]);
    run(k, &[(0, 1_000, 1_000), (60, 1_000, 2_000), (120, 1_000, 1_000)]);
    let full: Vec<_> = (0..92u64)
        .map(|i| (i * 60 + (i % 7), 1_000 + i * 13, 1_000 + i * 13))
        .collect();
    run(k, &full);
}

fn sponge(k: &mut Kat) {
    use crate::chain_storage::poseidon2::{Poseidon2, from_u64};
    let mut hasher = Poseidon2::new().expect("infallible");
    for n in [0usize, 1, 3, 4, 7] {
        let inputs: Vec<_> = (1..=n as u64).map(from_u64).collect();
        k.opt(hasher.sponge(&inputs).ok());
    }
    let modulus = agc_plonk_field_modulus();
    let mut below = modulus;
    below[31] -= 1;
    k.opt(hasher.sponge(&[below]).ok());
    k.opt(hasher.sponge(&[modulus]).ok());
    k.opt(hasher.node(&from_u64(1), &from_u64(2)).ok());
    k.opt(hasher.nullifier(&from_u64(8), &from_u64(9), &from_u64(10)).ok());
    k.opt(agc_poseidon2::trailer_hash(None).ok());
    k.opt(agc_poseidon2::trailer_hash(Some(&[0x5a; agc_poseidon2::HANDSHAKE_TRAILER_LEN])).ok());
    let ct = [0x61; agc_poseidon2::CT_LEN];
    let tag = [0x62; agc_poseidon2::PAIR_TAG_LEN];
    k.opt(agc_poseidon2::pair_digest_slot0(&ct, &tag, &from_u64(5)).ok());
    k.opt(agc_poseidon2::pair_digest_slot1(&ct, &tag).ok());
}

fn agc_plonk_field_modulus() -> [u8; 32] {
    crate::validation::payment::BN254_FR_MODULUS_BE
}

fn term_tree(k: &mut Kat) {
    use crate::chain_storage::foundation::term::{
        TermEntry,
        leaf_hash,
        merkle_path,
        merkle_root,
        node_hash,
        verify_path,
    };
    let entries = [TermEntry::Rate { city: 3, amount: 4 }, TermEntry::Add {
        city: 28_414,
        zone: 2,
        amount: 5,
        key: [0x33; 64],
    }];
    k.bytes(leaf_hash(300, 1, 0, 2, &entries));
    k.bytes(leaf_hash(300, 1, 0, 2, &[]));
    k.bytes(node_hash(&[1; 32], &[2; 32]));
    for n in [0usize, 1, 2, 3, 5] {
        let leaves: Vec<[u8; 32]> = (0..n).map(|i| [i as u8 + 1; 32]).collect();
        let root = merkle_root(&leaves);
        k.bytes(root);
        for (i, leaf) in leaves.iter().enumerate() {
            let path = merkle_path(&leaves, i).expect("the index is in range");
            let (index, size) = (i as u64, n as u64);
            k.flag(verify_path(leaf, index, size, &path, &root));
            k.flag(verify_path(leaf, index + 1, size, &path, &root));
            k.flag(verify_path(leaf, index, size + 1, &path, &root));
            k.flag(verify_path(&[0x77; 32], index, size, &path, &root));
            let mut longer = path.clone();
            longer.push([9; 32]);
            k.flag(verify_path(leaf, index, size, &longer, &root));
        }
    }
}

/// `public key (64) ‖ message (32) ‖ signature (7,920)`, made once with a throwaway key.
const HYBRID_VECTOR: &[u8] = include_bytes!("genesis_kat_vectors/hybrid.bin");

fn signature_verify(k: &mut Kat) {
    use math::SignatureScheme;

    use crate::chain_storage::{
        authority_sig::HybridStrict,
        city_keys::{Ed25519Strict, RememberedHybrid},
    };
    // RFC 8032, test 1 (the empty message).
    let key: [u8; 32] = fixed("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    let signature: [u8; 64] = fixed(
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    );
    k.flag(Ed25519Strict::verify(&key, b"", &signature));
    k.flag(Ed25519Strict::verify(&key, b"x", &signature));
    // S + L: the same point equation, not the canonical scalar.
    let order: [u8; 32] = fixed("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010");
    let mut malleable = signature;
    let mut carry = 0u16;
    for (s, l) in malleable[32..].iter_mut().zip(order) {
        let sum = u16::from(*s) + u16::from(l) + carry;
        *s = sum.to_le_bytes()[0];
        carry = sum >> 8;
    }
    k.flag(Ed25519Strict::verify(&key, b"", &malleable));
    // A small-order key with the identity as R and S = 0.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    let mut trivial = [0u8; 64];
    trivial[0] = 1;
    k.flag(Ed25519Strict::verify(&identity, b"", &trivial));

    let public: [u8; 64] = HYBRID_VECTOR[..64].try_into().expect("64 bytes");
    let message = &HYBRID_VECTOR[64..96];
    let signature = &HYBRID_VECTOR[96..];
    let flipped = |at: usize| {
        let mut s = signature.to_vec();
        s[at] ^= 1;
        s
    };
    let (ed_wrong, slh_wrong) = (flipped(0), flipped(signature.len() - 1));
    let mut equal_halves = public;
    equal_halves.copy_within(0..32, 32);
    for (key, msg, sig) in [
        (&public, message, signature),
        (&public, message, ed_wrong.as_slice()),
        (&public, message, slh_wrong.as_slice()),
        (&public, &message[..31], signature),
        (&public, message, &signature[..signature.len() - 1]),
        (&equal_halves, message, signature),
    ] {
        k.flag(HybridStrict::verify(key, msg, sig));
        k.flag(RememberedHybrid::verify(key, msg, sig));
    }
    // The rule itself: what each half is handed, and the order (the second is not asked when the first refuses).
    for first in [true, false] {
        let mut seen = Vec::new();
        let mut context_seen = Vec::new();
        k.flag(math::verify_hybrid(
            &public,
            message,
            signature,
            |key, _, _| {
                seen.extend_from_slice(key);
                first
            },
            |key, context, _, _| {
                context_seen.extend_from_slice(context);
                context_seen.extend_from_slice(key);
                true
            },
        ));
        k.bytes(seen);
        k.bytes(context_seen);
    }
    // The context is part of the SLH-DSA signature.
    let slh_public = slh_dsa::VerifyingKey::<slh_dsa::Sha2_128s>::try_from(&public[32..]);
    let slh_signature = slh_dsa::Signature::<slh_dsa::Sha2_128s>::try_from(&signature[64..]);
    if let (Ok(key), Ok(sig)) = (slh_public, slh_signature) {
        k.flag(key.try_verify_with_context(message, math::HYBRID_CONTEXT, &sig).is_ok());
        k.flag(key.try_verify_with_context(message, b"", &sig).is_ok());
    }
}

fn fixed<const N: usize>(text: &str) -> [u8; N] {
    hex::decode(text).expect("hex").try_into().expect("the length")
}

/// A committed real payment: `(wire bytes, the public-input words it verifies under)`.
pub(crate) struct Golden {
    pub wire: Vec<u8>,
    pub words: Vec<[u8; 32]>,
}

pub(crate) fn golden(line: &str) -> Golden {
    let mut parts = line.split_whitespace().skip(2);
    let wire = hex::decode(parts.next().expect("the wire")).expect("hex");
    let words = parts.next().expect("the words").split(',').map(|w| fixed(w)).collect();
    Golden { wire, words }
}

pub(crate) const PAYMENT: &str = include_str!("genesis_kat_vectors/payment.txt");
pub(crate) const PAYMENT_FIRST: &str = include_str!("genesis_kat_vectors/payment_first.txt");
pub(crate) const PAYMENT_TWO: &str = include_str!("genesis_kat_vectors/payment2.txt");

fn proof(k: &mut Kat) {
    use agc_plonk_verifier::Shape;

    use crate::validation::payment::{GENESIS_VK, GENESIS_VK_TWO_INPUT, PaymentTransaction, TwoInputPayment};
    for (shape, vk, line) in [
        (Shape::OneInput, GENESIS_VK, PAYMENT),
        (Shape::TwoInput, GENESIS_VK_TWO_INPUT, PAYMENT_TWO),
    ] {
        let golden = golden(line);
        let proof = &golden.wire[golden.wire.len() - agc_plonk_verifier::PROOF_LEN..];
        let vk = agc_plonk_verifier::VerifyingKey::from_bytes_for(shape, vk).expect("the pinned key parses");
        // The words are the payment's own, derived from its bytes, as the node derives them.
        let derived = match shape {
            Shape::OneInput => PaymentTransaction::from_wire_bytes(&golden.wire)
                .expect("the committed payment decodes")
                .statement_words()
                .expect("its digests")
                .to_vec(),
            Shape::TwoInput => TwoInputPayment::from_wire_bytes(&golden.wire)
                .expect("the committed payment decodes")
                .statement_words()
                .expect("its digests")
                .to_vec(),
        };
        k.flag(agc_plonk_verifier::verify(&vk, proof, &derived).is_ok());
        for challenge in agc_plonk_verifier::transcript_values(&vk, proof, &derived)
            .into_iter()
            .flatten()
        {
            k.bytes(challenge);
        }
        let mut words = derived.clone();
        words[0][31] ^= 1;
        k.flag(agc_plonk_verifier::verify(&vk, proof, &words).is_ok());
        k.flag(agc_plonk_verifier::verify(&vk, proof, &derived[1..]).is_ok());
        let mut bent = proof.to_vec();
        bent[agc_plonk_verifier::SCALAR_OFFSETS[0] + 31] ^= 1;
        k.flag(agc_plonk_verifier::verify(&vk, &bent, &derived).is_ok());
        k.flag(agc_plonk_verifier::verify(&vk, &proof[1..], &derived).is_ok());
    }
}

/// The public inputs of both payment shapes, in the order the circuit reads them. Every field is made different
/// first, so that two words changing places moves the line.
fn statement_words(k: &mut Kat) {
    use crate::validation::payment::{PaymentTransaction, TwoInputPayment};
    for line in [PAYMENT, PAYMENT_FIRST] {
        let mut payment =
            PaymentTransaction::from_wire_bytes(&golden(line).wire).expect("the committed payment decodes");
        (payment.epoch, payment.city, payment.fee, payment.owed) = (1, 2, 3, 4);
        for word in payment.statement_words().expect("its digests") {
            k.bytes(word);
        }
    }
    let mut two = TwoInputPayment::from_wire_bytes(&golden(PAYMENT_TWO).wire).expect("the committed payment decodes");
    (two.epoch, two.city_a, two.owed_a, two.city_b, two.owed_b, two.fee) = (1, 2, 3, 4, 5, 6);
    for word in two.statement_words().expect("its digests") {
        k.bytes(word);
    }
}

/// The recent-root window at its edge: the newest root, the oldest one still accepted, and the one before it.
fn root_window(k: &mut Kat) {
    use crate::chain_storage::{
        poseidon2::from_u64,
        roots::{ROOT_WINDOW_LEN, RootWindow},
    };
    let mut window = RootWindow::in_memory();
    let tip = ROOT_WINDOW_LEN.saturating_add(1);
    for height in 1..=tip {
        window.push(height, from_u64(height)).expect("in order");
    }
    for height in [tip, 2, 1] {
        k.flag(window.contains(&from_u64(height)).expect("a memory store"));
    }
}

/// RandomX's published vectors and the two real Monero blocks, as the build holds them: the file a test hashes through
/// the node's own difficulty function (Story 19.12). The hash itself is too slow to run at start-up.
fn randomx_vectors(k: &mut Kat) {
    k.bytes(Sha256::digest(include_bytes!(
        "../../tests/data/story_19_12/randomx_vectors.tsv"
    )));
}

fn signature_message(k: &mut Kat, network: Network) {
    use crate::chain_storage::{
        awards::{AwardDigest, CancelDigest, SignedAward, SignedCancel},
        foundation::{
            FoundationPayment,
            rekey::{CityRekeyBatch, RekeyEntry},
            term::{TermDecisionSeal, TermRemoval},
        },
        poseidon2::Poseidon2,
    };
    let award = SignedAward {
        terms: sample::award(2),
        signature: [0; phase1_math::HYBRID_SIGNATURE_BYTES],
    };
    let cancel = SignedCancel {
        terms: sample::cancel(),
        signature: [0; phase1_math::HYBRID_SIGNATURE_BYTES],
    };
    k.bytes(award.terms.canonical_bytes(&GENESIS));
    k.bytes(award.terms.digest(&GENESIS));
    k.bytes(cancel.terms.canonical_bytes(&GENESIS));
    k.bytes(cancel.terms.digest(&GENESIS));
    let payment: FoundationPayment = sample::foundation();
    k.bytes(payment.digest(&GENESIS));
    let seal = TermDecisionSeal {
        boundary_epoch: 300,
        revision: 2,
        chunk_count: 3,
        merkle_root: [0x41; 32],
        total: 5,
        removals: vec![TermRemoval {
            city: 6,
            reason_code: 7,
            reason_text: b"reason".to_vec(),
        }],
        signatures: vec![],
    };
    k.bytes(seal.digest(&GENESIS));
    let batch = CityRekeyBatch {
        not_after_epoch: 8,
        reason_code: 9,
        reason_text: b"why".to_vec(),
        entries: vec![RekeyEntry {
            city: 10,
            new_key: [0x42; 64],
            revision: 11,
        }],
        foundation_signatures: vec![],
        founder_signatures: vec![],
    };
    k.bytes(batch.foundation_digest(&GENESIS));
    k.bytes(batch.founder_digest(&GENESIS));
    k.bytes(crate::consensus::checkpoints::checkpoint_digest(
        network,
        &GENESIS,
        12,
        &[0x43; 32].into(),
    ));
    let mut hasher = Poseidon2::new().expect("infallible");
    let mut sponge = |inputs: &[[u8; 32]]| hasher.sponge(inputs);
    let field = crate::chain_storage::poseidon2::from_u64;
    k.opt(math::award_commitment(&mut sponge, &field(0x44), &[0x45; 32], 13, 14).ok());
    k.bytes(math::link_ctx(13, 14));
    k.opt(math::progress_link(&mut sponge, &field(0x44), 13, 14, &GENESIS, &field(0x46)).ok());
    k.bytes(math::sync_message(&GENESIS, &[0x47; 32], &[0x48; 32]));
}

fn fork_checkpoint(k: &mut Kat, network: Network) {
    use primitive_types::U512;

    use crate::consensus::checkpoints::work_parity_honours;
    let _ = network;
    for (named, heaviest) in [
        (0u64, 0u64),
        (0, 1),
        (1, 2),
        (1, 3),
        (2, 3),
        (3, 3),
        (4, 3),
        (49, 100),
        (50, 100),
        (51, 100),
    ] {
        k.flag(work_parity_honours(U512::from(named), U512::from(heaviest)));
    }
    k.flag(work_parity_honours(U512::MAX, U512::MAX));
    k.flag(work_parity_honours(U512::MAX / 2, U512::MAX));
}

/// A header with fixed fields: the real one computes its hashes under the CURRENT network.
pub(crate) struct FixedHeader {
    pub height: u64,
    pub timestamp: u64,
    pub pow: tari_transaction_components::tari_proof_of_work::ProofOfWork,
    pub merge_mining_hash: tari_common_types::types::FixedHash,
}

impl crate::blocks::HeaderFields for FixedHeader {
    fn version(&self) -> u16 {
        1
    }

    fn height(&self) -> u64 {
        self.height
    }

    fn prev_hash(&self) -> tari_common_types::types::FixedHash {
        [0x51; 32].into()
    }

    fn timestamp(&self) -> tari_utilities::epoch_time::EpochTime {
        self.timestamp.into()
    }

    fn pow(&self) -> &tari_transaction_components::tari_proof_of_work::ProofOfWork {
        &self.pow
    }

    fn nonce(&self) -> u64 {
        0
    }

    fn merge_mining_hash(&self) -> tari_common_types::types::FixedHash {
        self.merge_mining_hash
    }

    fn header_hash(&self) -> tari_common_types::types::FixedHash {
        [0x52; 32].into()
    }
}

impl FixedHeader {
    pub(crate) fn at(timestamp: u64) -> Self {
        FixedHeader {
            height: 1,
            timestamp,
            pow: Default::default(),
            merge_mining_hash: [0x53; 32].into(),
        }
    }
}

fn time(k: &mut Kat, network: Network) {
    use tari_utilities::epoch_time::EpochTime;

    use crate::{
        consensus::BaseNodeConsensusManager,
        validation::{header::check_timestamp_ftl, helpers},
    };
    let rules = BaseNodeConsensusManager::for_kats(network);
    let now = 1_800_000_000u64;
    for ahead in [0u64, 1, 239, 240, 241, 360, 361, 7_200, 7_201, 100_000] {
        k.flag(check_timestamp_ftl(&FixedHeader::at(now + ahead), &rules, EpochTime::from(now)).is_ok());
    }
    let windows: [&[u64]; 7] = [&[], &[7], &[1, 2], &[1, 4], &[u64::MAX, u64::MAX], &[9, 3, 7, 1, 5], &[
        2, 2, 8, 8,
    ]];
    for window in windows {
        let stamps: Vec<EpochTime> = window.iter().map(|t| EpochTime::from(*t)).collect();
        let median = helpers::calc_median_timestamp(&stamps).ok().map(|t| t.as_u64());
        k.onum(median);
        if let Some(median) = median {
            for at in [median, median.saturating_add(1)] {
                k.flag(helpers::check_header_timestamp_greater_than_median(&FixedHeader::at(at), &stamps).is_ok());
            }
        }
    }
    // How far a stamp may be below the highest of its parents, with this network's own limit: to the second, for a highest stamp that is
    // not the newest, for one near zero and for no parents.
    let limit = rules.consensus_constants(1).future_time_limit_seconds();
    for window in [&[][..], &[now][..], &[now - 9_000, now, now - 5][..], &[3][..]] {
        let stamps: Vec<EpochTime> = window.iter().map(|t| EpochTime::from(*t)).collect();
        k.onum(helpers::lowest_timestamp_below_highest(&stamps, limit).map(|t| t.as_u64()));
        for at in [0, now - limit - 1, now - limit, now] {
            let header = FixedHeader::at(at);
            k.flag(helpers::check_header_timestamp_not_far_below_highest(&header, &stamps, limit).is_ok());
        }
    }
}

fn item_fees(k: &mut Kat) {
    use crate::blocks::agc_block::{StageAction, item_fee};
    k.num(item_fee(&sample::signed_award(1)));
    k.num(item_fee(&sample::signed_award(3)));
    k.num(item_fee(&sample::signed_cancel()));
    k.num(item_fee(&sample::foundation()));
    k.num(item_fee(&StageAction::Release {
        c: [1; 32],
        k_i: [2; 32],
        bps: 3,
    }));
}

fn block_notes(k: &mut Kat) {
    use crate::{
        blocks::agc_block::{NoteLeaf, derive_coinbase_note, note_leaves_with_two_input, release_note_opening},
        chain_storage::{foundation::foundation_note_opening, poseidon2::Poseidon2},
        validation::payment::{PaymentTransaction, TwoInputPayment},
    };
    let mut hasher = Poseidon2::new().expect("infallible");
    let leaf = |k: &mut Kat, leaf: NoteLeaf| {
        k.bytes(leaf.commitment);
        k.bytes(leaf.tag_field);
    };
    let tag_field = [0x61; crate::validation::payment::TAG_FIELD_LEN];
    let pk = crate::chain_storage::poseidon2::from_u64(0x62);
    for (amount, height) in [
        (1u128, 1u64),
        (u128::from(u64::MAX), 43_199),
        (7, 43_200),
        (u128::from(u64::MAX) + 1, 1),
    ] {
        let note = derive_coinbase_note(&mut hasher, &pk, &tag_field, amount, height, 43_200).ok();
        k.flag(note.is_some());
        if let Some(note) = note {
            leaf(k, note.leaf());
            k.bytes(note.r());
            k.num(u128::from(note.stamp()));
        }
    }
    k.flag(derive_coinbase_note(&mut hasher, &[0xff; 32], &tag_field, 1, 1, 43_200).is_ok());
    for (bps, due, epoch) in [
        (1u16, 1u128, 0u32),
        (10_000, u128::from(u64::MAX), 9),
        (1, u128::from(u64::MAX) + 1, 0),
    ] {
        let note = release_note_opening(&mut hasher, &[0x0c; 32], bps, &pk, due, epoch).ok();
        k.flag(note.is_some());
        if let Some(note) = note {
            leaf(k, note.leaf());
            k.bytes(note.r);
        }
    }
    let payment = sample::foundation();
    for height in [1u64, 43_200] {
        let note = foundation_note_opening(&mut hasher, &payment, height, 43_200).ok();
        k.flag(note.is_some());
        if let Some(note) = note {
            leaf(k, note.leaf());
            k.bytes(note.r);
        }
    }
    // The leaves of a block: the matured coinbase first, then each payment's outputs, one-input before two-input.
    let one = PaymentTransaction::from_wire_bytes(&golden(PAYMENT).wire).expect("the committed payment decodes");
    let two = TwoInputPayment::from_wire_bytes(&golden(PAYMENT_TWO).wire).expect("the committed payment decodes");
    let matured = derive_coinbase_note(&mut hasher, &pk, &tag_field, 5, 3, 43_200).expect("canonical");
    for (height, maturity, coinbase) in [
        (5u64, 2u64, Some(&matured)),
        (2, 2, None),
        (5, 0, None),
        (6, 2, Some(&matured)),
    ] {
        let leaves = note_leaves_with_two_input(
            height,
            maturity,
            coinbase,
            std::slice::from_ref(&one),
            std::slice::from_ref(&two),
        )
        .ok();
        k.flag(leaves.is_some());
        for l in leaves.into_iter().flatten() {
            leaf(k, l);
        }
    }
}

fn block_wire(k: &mut Kat) {
    use crate::{
        blocks::agc_block::{AgcBlock, AgcBlockBody, StageAction, WireItem},
        chain_storage::foundation::term::{TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem, TermRemoval},
        validation::payment::{PaymentTransaction, TwoInputPayment},
    };
    let item = |k: &mut Kat, item: &dyn Fn(&mut Vec<u8>)| {
        let mut out = Vec::new();
        item(&mut out);
        k.bytes(out);
    };
    for steps in [1usize, 3] {
        item(k, &|out| sample::signed_award(steps).write_wire(out));
    }
    item(k, &|out| sample::signed_cancel().write_wire(out));
    item(k, &|out| sample::foundation().write_wire(out));
    let sync = StageAction::Sync {
        c: [1; 32],
        k1_public: [2; 32],
        payee: [3; 32],
        signature: [4; 64],
    };
    let release = StageAction::Release {
        c: [5; 32],
        k_i: [6; 32],
        bps: 7,
    };
    item(k, &|out| sync.write_wire(out));
    item(k, &|out| release.write_wire(out));
    for count in [0u32, 2] {
        let removals = (0..count)
            .map(|i| TermRemoval {
                city: i,
                reason_code: 7,
                reason_text: b"r".to_vec(),
            })
            .collect();
        let entries = (0..count).map(|i| TermEntry::Rate { city: i, amount: 8 }).collect();
        let seal = TermItem::Seal(TermDecisionSeal {
            boundary_epoch: 300,
            revision: 1,
            chunk_count: count,
            merkle_root: [9; 32],
            total: 10,
            removals,
            signatures: vec![(0, [11; phase1_math::HYBRID_SIGNATURE_BYTES])],
        });
        let chunk = TermItem::Chunk(TermDecisionChunk {
            boundary_epoch: 300,
            index: count,
            entries,
            merkle_path: vec![[12; 32]],
        });
        item(k, &|out| seal.write_wire(out));
        item(k, &|out| chunk.write_wire(out));
    }
    let rekey = TermItem::Rekey(sample::rekey());
    item(k, &|out| rekey.write_wire(out));

    // Payments: flag 0 and flag 1 of the one-input shape, the two-input shape, and the refusals.
    for line in [PAYMENT, PAYMENT_FIRST] {
        let golden = golden(line);
        let payment = PaymentTransaction::from_wire_bytes(&golden.wire).expect("the committed payment decodes");
        k.bytes(payment.to_statement_bytes());
        k.opt(payment.to_wire_bytes().ok());
    }
    let golden_two = golden(PAYMENT_TWO);
    let two = TwoInputPayment::from_wire_bytes(&golden_two.wire).expect("the committed payment decodes");
    k.bytes(two.to_statement_bytes());
    k.opt(two.to_wire_bytes().ok());
    crate::validation::payment::kat_wire_shapes(k, &golden(PAYMENT).wire, &golden_two.wire);

    // A block: a body with a coinbase alone and one with both payment shapes; a trailing and a missing byte are
    // refused. (The sample header is above the genesis, so each body has its coinbase.)
    let coinbase_alone = AgcBlockBody {
        coinbase: Some(sample::coinbase()),
        ..AgcBlockBody::default()
    };
    for body in [coinbase_alone.clone(), AgcBlockBody {
        payments: vec![PaymentTransaction::from_wire_bytes(&golden(PAYMENT).wire).expect("decodes")],
        two_input_payments: vec![two.clone()],
        ..coinbase_alone
    }] {
        let block = AgcBlock {
            header: sample::header(),
            body,
        };
        let bytes = block.to_bytes().ok();
        k.opt(bytes.as_ref());
        if let Some(bytes) = bytes {
            let decode = |b: &[u8]| AgcBlock::from_bytes(b).ok().and_then(|b| b.to_bytes().ok());
            k.opt(decode(&bytes));
            let mut long = bytes.clone();
            long.push(0);
            k.opt(decode(&long));
            k.opt(decode(&bytes[..bytes.len() - 1]));
        }
    }
}

/// Small fixed items, each message field a different repeated byte.
pub(crate) mod sample {
    use phase1_math::{AwardTerms, CancelTerms, HYBRID_SIGNATURE_BYTES};

    use crate::{
        blocks::agc_block::{AgcBlockHeader, CoinbaseOutput},
        chain_storage::{
            awards::{SignedAward, SignedCancel},
            foundation::{
                FoundationPayment,
                rekey::{CityRekeyBatch, RekeyEntry},
            },
        },
    };

    pub(crate) fn award(steps: usize) -> AwardTerms {
        AwardTerms {
            code: [0x21; 32],
            city: 2,
            total: 3,
            schedule: (1..=steps as u16).map(|i| i * 100).collect(),
            commitment: [0x24; 32],
            expiry_epoch: 5,
        }
    }

    pub(crate) fn signed_award(steps: usize) -> SignedAward {
        SignedAward {
            terms: award(steps),
            signature: [0x25; HYBRID_SIGNATURE_BYTES],
        }
    }

    pub(crate) fn cancel() -> CancelTerms {
        CancelTerms {
            code: [0x26; 32],
            city: 7,
            commitment: [0x28; 32],
        }
    }

    pub(crate) fn signed_cancel() -> SignedCancel {
        SignedCancel {
            terms: cancel(),
            signature: [0x29; HYBRID_SIGNATURE_BYTES],
        }
    }

    pub(crate) fn foundation() -> FoundationPayment {
        FoundationPayment {
            seq: 0x31,
            amount: 0x32,
            pk: crate::chain_storage::poseidon2::from_u64(0x33),
            tag_field: [0x34; crate::validation::payment::TAG_FIELD_LEN],
            purpose: b"purpose".to_vec(),
            fee: 0x36,
            expiry_height: 0x37,
            signatures: vec![(0, [0x38; HYBRID_SIGNATURE_BYTES])],
        }
    }

    pub(crate) fn rekey() -> CityRekeyBatch {
        CityRekeyBatch {
            not_after_epoch: 0x39,
            reason_code: 0x3a,
            reason_text: b"why".to_vec(),
            entries: vec![RekeyEntry {
                city: 0x3b,
                new_key: [0x3c; 64],
                revision: 0x3d,
            }],
            foundation_signatures: vec![(0, [0x3e; HYBRID_SIGNATURE_BYTES])],
            founder_signatures: vec![(0, [0x3f; HYBRID_SIGNATURE_BYTES])],
        }
    }

    pub(crate) fn coinbase() -> CoinbaseOutput {
        CoinbaseOutput {
            pk: crate::chain_storage::poseidon2::from_u64(0x71),
            tag_field: [0x72; crate::validation::payment::TAG_FIELD_LEN],
        }
    }

    pub(crate) fn header() -> AgcBlockHeader {
        AgcBlockHeader {
            version: crate::blocks::agc_block::lists::GENESIS_VERSION,
            height: 2,
            prev_hash: [0x73; 32].into(),
            timestamp: 3.into(),
            note_root: [0x74; 32],
            body_root: [0x75; 32].into(),
            pow: Default::default(),
            nonce: 4,
        }
    }
}

#[cfg(test)]
mod story_26_9 {
    use std::time::Instant;

    use super::*;
    use crate::{
        chain_storage::authority_sig::HybridStrict,
        consensus::BaseNodeConsensusManager,
        validation::payment::{GENESIS_VK, GENESIS_VK_TWO_INPUT, PaymentTransaction, TwoInputPayment},
    };

    /// A kat over refused inputs only would pin nothing but the refusal: each fixed input that is meant to pass does.
    #[test]
    fn story_26_9_every_fixed_input_that_should_pass_passes() {
        use agc_plonk_verifier::{Shape, VerifyingKey};
        for (shape, vk, line) in [
            (Shape::OneInput, GENESIS_VK, PAYMENT),
            (Shape::TwoInput, GENESIS_VK_TWO_INPUT, PAYMENT_TWO),
        ] {
            let golden = golden(line);
            let proof = &golden.wire[golden.wire.len() - agc_plonk_verifier::PROOF_LEN..];
            let vk = VerifyingKey::from_bytes_for(shape, vk).unwrap();
            agc_plonk_verifier::verify(&vk, proof, &golden.words).unwrap();
            assert!(agc_plonk_verifier::transcript_values(&vk, proof, &golden.words).is_some());
        }
        for line in [PAYMENT, PAYMENT_FIRST] {
            let wire = golden(line).wire;
            assert_eq!(
                PaymentTransaction::from_wire_bytes(&wire)
                    .unwrap()
                    .to_wire_bytes()
                    .unwrap(),
                wire
            );
        }
        let wire = golden(PAYMENT_TWO).wire;
        assert_eq!(
            TwoInputPayment::from_wire_bytes(&wire)
                .unwrap()
                .to_wire_bytes()
                .unwrap(),
            wire
        );
        assert!(<HybridStrict as math::SignatureScheme<[u8; 64]>>::verify(
            HYBRID_VECTOR[..64].try_into().unwrap(),
            &HYBRID_VECTOR[64..96],
            &HYBRID_VECTOR[96..]
        ));
        let block =
            crate::blocks::agc_block::AgcBlock::from_bytes(include_bytes!("genesis_kat_vectors/merge_block.bin"))
                .unwrap();
        let mut header = FixedHeader::at(1_796_939_279);
        header.merge_mining_hash =
            tari_utilities::hex::from_hex("a89e8ef0654c26899fe1bfe869e26a69f885f6b8d2af6ff09ef870f8eec8c6fa")
                .unwrap()
                .try_into()
                .unwrap();
        header.pow = block.header.pow;
        let chain_id: tari_common_types::types::FixedHash =
            tari_utilities::hex::from_hex("aa41d36de7e221701ed4c34704b838c772f5457ab2d5c344e25165ed1bed63e8")
                .unwrap()
                .try_into()
                .unwrap();
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let rules = BaseNodeConsensusManager::for_kats(network);
            crate::proof_of_work::monero_rx::verify_header_at_rules_height(&header, &chain_id, &rules, 1).unwrap();
        }
    }

    /// How many refusals (`false`, `None`, a refusal code) each line gives. Each number is the line's inputs that are
    /// MEANT to be refused (or answers that are meant to be "no"): an input meant to be accepted that the function
    /// refuses raises it, and a line not named here fails.
    const REFUSALS: &[(&str, u32)] = &[
        ("emission.reward", 0),
        // two above the median with no fees; the wrapper: no fees, over twice the median, a zero median
        ("width.penalty", 5),
        ("width.median", 0),
        // a fee weight or a size past the block's limit
        ("width.limits", 11),
        ("width.m3", 0),
        ("treasury.entitlement", 0),
        // past 100 %, not above the progress (twice), past the expiry, a repeat
        ("treasury.advance", 5),
        // two payouts that cannot be minted; a fee of u64::MAX, capped and uncapped
        ("treasury.payout", 4),
        ("foundation.settle", 0),
        // the zero hash
        ("difficulty.hash", 1),
        ("difficulty.retarget", 0),
        // an empty window and one of one entry
        ("difficulty.lwma", 2),
        // the field modulus
        ("sponge", 1),
        // paths checked against a wrong index, size, leaf or length
        ("term.tree", 38),
        // the wrong message, the malleable and small-order Ed25519, each bad hybrid input
        ("signature.verify", 15),
        // a bent word, a missing word, a bent scalar, a short proof, for each shape
        ("proof", 8),
        ("statement.words", 0),
        // the root before the oldest
        ("root.window", 1),
        ("randomx.vectors", 0),
        ("difficulty.window", 0),
        // planted awards already gone, and unsettled flags
        ("awards.prune", 1823),
        // branches not strictly stronger, and tips that do not reach the refused one
        ("fork.choice", 8),
        // heights at which no rule holds yet
        ("fork.retirement", 21),
        // awards not settled, not found or with no payee yet: no block of the script is refused
        ("block.apply", 7),
        // chain counts and varints outside the legal ones
        ("aux.params", 33),
        // branches of a wrong length
        ("aux.slot", 15),
        ("signature.message", 0),
        // named work under half of the heaviest
        ("fork.checkpoint", 3),
        // 14: stamps past the future limit, and not above the median; 9 too far below the highest parent: no parent at all (the
        // bound and its four stamps), and two stamps under the limit for each of two windows
        ("time", 23),
        // each changed field or byte
        ("merge.header", 25),
        // each case of each shape but the first
        ("fee.floor", 8),
        ("block.header", 0),
        ("block.body_root", 0),
        // an amount past u64, a non-canonical key, a release past u64, a block with no matured coinbase due
        ("block.notes", 5),
        // wrong flags and lengths, and a block with a byte more or less
        ("block.wire", 26),
    ];

    #[test]
    fn story_26_9_every_line_refuses_only_what_it_is_meant_to() {
        let mut wrong = Vec::new();
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            for (name, make) in shared().into_iter().chain(of_network(network)) {
                let mut kat = Kat::new(name);
                make(&mut kat);
                let meant = REFUSALS.iter().find(|(n, _)| *n == name).map(|(_, count)| *count);
                // LocalNet's future limit is longer: 241, 360 and 361 seconds ahead are inside it.
                let meant = meant.map(|m| {
                    if name == "time" && network == Network::LocalNet {
                        m.saturating_sub(3)
                    } else {
                        m
                    }
                });
                if meant != Some(kat.1) {
                    wrong.push(format!("(\"{name}\", {}),", kat.1));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "lines whose refusals are not the named number:\n{}",
            wrong.join("\n")
        );
    }

    /// `cargo test --release -- story_26_9_the_cost --ignored --nocapture`: each line's time, and every line, for two
    /// builds to compare.
    #[test]
    #[ignore = "a measurement, printed"]
    fn story_26_9_the_cost_of_each_line() {
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let mut total = 0.0;
            for (name, make) in shared().into_iter().chain(of_network(network)) {
                let start = Instant::now();
                let mut kat = Kat::new(name);
                make(&mut kat);
                let line = kat.finish();
                let ms = start.elapsed().as_secs_f64() * 1e3;
                total += ms;
                println!("{network} kat.{name} {line} {ms:.2} ms");
            }
            println!("{network} total {total:.1} ms");
        }
    }
}
