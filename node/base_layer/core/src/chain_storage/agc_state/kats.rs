//   Copyright 2026. The AGC Project
//   SPDX-License-Identifier: BSD-3-Clause

//! **Story 26.10: the order in which a block is applied, for the genesis manifest.** A short chain over a memory store,
//! built and applied by the node's own template and apply code (`preview_body`, `apply_authenticated`); only the proof
//! of work is absent. Its genesis hash is a fixed dummy (so making the manifest never asks for the real one), its first
//! leaf, its city key and its Foundation signer are fixed, and its network is LocalNet for all three networks'
//! manifests.
//!
//! What cannot be made at start-up is committed in `blocks/genesis_kat_vectors/apply.txt`: the signatures (an award's,
//! a cancellation's, a Foundation payment's and a term seal's, each a hybrid with SLH-DSA;
//! `story_26_10_print_the_vectors` makes them), and the genesis leaf with the payment that spends it (`agc_node`'s
//! `write_the_story_26_10_payment` makes both, with the pinned prover).

use phase1_math::{AwardTerms, CITY_ACCRUAL_CEILING, COIN, CancelTerms};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;

use super::{ALGO, AgcChainState, HeaderFacts, WindowSample};
use crate::{
    blocks::{
        agc_block::{AgcBlock, AgcBlockBody, AgcBlockHeader, CoinbaseOutput, StageAction, lists},
        genesis_kats::{GENESIS, Kat},
    },
    chain_storage::{
        atomic::MemAtomicStore,
        awards::{SignedAward, SignedCancel},
        foundation::{
            FoundationPayment,
            FoundationSignerSet,
            term::{TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem, merkle_root},
        },
        poseidon2::{Poseidon2, from_u64},
        term_resolver::TermResolver,
    },
    consensus::BaseNodeConsensusManager,
    proof_of_work::randomx_factory::RandomXFactory,
    validation::payment::{PaymentTransaction, PaymentValidator, TAG_FIELD_LEN},
};

/// What the scripted chain has of its own, in place of the network's.
pub(crate) struct KatChain {
    pub(super) genesis: [u8; 32],
    pub(super) city: u32,
    pub(super) city_key: [u8; 64],
    pub(super) signers: FoundationSignerSet,
}

const NETWORK: Network = Network::LocalNet;
/// The first city the Foundation's spill reaches at the boundary of epoch 1, so the block that opens the epoch, spills,
/// credits, prunes and takes items moves one city's counters in each step.
const CITY: u32 = 16_716;
const PAYEE: [u8; 32] = [0x09; 32];
const CODE_A: [u8; 32] = [0x0a; 32];
const CODE_B: [u8; 32] = [0x0b; 32];
const CODE_D: [u8; 32] = [0x0d; 32];
const EXPIRY: u32 = 6;
/// The award that expires with the first epoch: the boundary block prunes it.
const EXPIRY_FIRST: u32 = 0;
/// The award registered in the boundary block.
const EXPIRY_NEXT: u32 = 7;
/// The height of the block that opens epoch 1 (LocalNet's epoch is ten blocks).
const BOUNDARY: u64 = 10;
/// The term the scripted decision is for.
const TERM: u32 = 300;
const VECTORS: &str = include_str!("../../blocks/genesis_kat_vectors/apply.txt");

fn vector(name: &str) -> Vec<u8> {
    let line = VECTORS
        .lines()
        .find_map(|l| l.strip_prefix(name))
        .expect("a committed vector");
    hex::decode(line.trim()).expect("hex")
}

fn array<const N: usize>(name: &str) -> [u8; N] {
    <[u8; N]>::try_from(vector(name).as_slice()).expect("a committed vector of its width")
}

/// The award chain of `code`: `k2` is the link the one release reveals, `k1`'s seed is the link before it, and `C`
/// commits to `k1`'s public key.
struct Chain {
    k1: ed25519_dalek::SigningKey,
    k2: [u8; 32],
    c: [u8; 32],
}

fn chain(hasher: &mut Poseidon2, code: [u8; 32], expiry: u32) -> Chain {
    let k2 = from_u64(0x2222);
    let seed = hasher
        .progress_link(&code, expiry, CITY, &GENESIS, &k2)
        .expect("canonical");
    let k1 = ed25519_dalek::SigningKey::from_bytes(&seed);
    let c = hasher
        .award_commitment(&code, &k1.verifying_key().to_bytes(), expiry, CITY)
        .expect("canonical");
    Chain { k1, k2, c }
}

fn award_terms(code: [u8; 32], c: [u8; 32], expiry: u32) -> AwardTerms {
    AwardTerms {
        code,
        city: CITY,
        total: COIN.saturating_mul(2),
        schedule: vec![5_000, 10_000],
        commitment: c,
        expiry_epoch: expiry,
    }
}

/// The term decision for epoch 300: one city's amount a coin below its genesis one, so the total is a coin below the
/// ceiling; one chunk, and the seal that commits to it (unsigned).
fn term_decision(genesis_rate: u128) -> (TermDecisionSeal, TermDecisionChunk) {
    let coin_less = |v: u128| u64::try_from(v.saturating_sub(COIN)).expect("base units");
    let chunk = TermDecisionChunk {
        boundary_epoch: TERM,
        index: 0,
        entries: vec![TermEntry::Rate {
            city: CITY,
            amount: coin_less(genesis_rate),
        }],
        merkle_path: Vec::new(),
    };
    let seal = TermDecisionSeal {
        boundary_epoch: TERM,
        revision: 1,
        chunk_count: 1,
        merkle_root: merkle_root(&[chunk.leaf(1, 1)]),
        total: coin_less(CITY_ACCRUAL_CEILING),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    (seal, chunk)
}

fn foundation_payment() -> FoundationPayment {
    FoundationPayment {
        seq: 0,
        amount: 5_000_000_000,
        pk: from_u64(0x61),
        tag_field: [0x62; TAG_FIELD_LEN],
        purpose: b"kat".to_vec(),
        fee: 40_000_000,
        expiry_height: 100,
        signatures: Vec::new(),
    }
}

fn kat_chain() -> KatChain {
    let signer: [u8; 64] = array("foundation_key ");
    KatChain {
        genesis: GENESIS,
        city: CITY,
        city_key: array("city_key "),
        signers: FoundationSignerSet::new(vec![signer], 1).expect("one signer"),
    }
}

fn open_empty(kat: &KatChain) -> AgcChainState<PaymentValidator> {
    let rules = BaseNodeConsensusManager::for_kats(NETWORK);
    let validator = PaymentValidator::new().expect("the compiled keys");
    AgcChainState::open_inner(
        NETWORK,
        rules,
        Box::new(MemAtomicStore::default()),
        validator,
        RandomXFactory::default(),
        false,
        Some(kat),
    )
    .expect("a memory store")
}

fn open(kat: &KatChain) -> AgcChainState<PaymentValidator> {
    let mut state = open_empty(kat);
    state.apply_kat_genesis(kat);
    state
}

impl AgcChainState<PaymentValidator> {
    fn apply_kat_genesis(&mut self, kat: &KatChain) {
        // A note of 1,000 coins, stamped epoch 0: the scripted payment spends it.
        let leaf: [u8; 32] = array("leaf ");
        let note_root = self.kat_root(leaf);
        let header = AgcBlockHeader {
            version: lists::GENESIS_VERSION,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: 1_000.into(),
            note_root,
            body_root: AgcBlockBody::default()
                .body_root_for_network(NETWORK, lists::GENESIS_VERSION)
                .expect("an empty body"),
            pow: Default::default(),
            nonce: 0,
        };
        self.apply_genesis_block(
            AgcBlock {
                header,
                body: AgcBlockBody::default(),
            },
            leaf,
            Some(kat),
        )
        .expect("the scripted genesis");
    }

    /// The root of a tree holding `leaf` alone (staged and taken back).
    fn kat_root(&mut self, leaf: [u8; 32]) -> [u8; 32] {
        self.notes.begin_block(0).expect("an empty tree");
        self.notes
            .append_output(&mut self.hasher, leaf, [0u8; TAG_FIELD_LEN])
            .expect("one leaf");
        let root = self.notes.root().expect("a root");
        self.notes.abort_block().expect("taken back");
        self.staged.discard();
        root
    }

    /// The next block over `body`: the node's template judgement, then its apply. `None`: refused.
    fn kat_next(&mut self, body: AgcBlockBody, k: &mut Kat) -> bool {
        let tip = self.tip.expect("a tip");
        let height = tip.height.saturating_add(1);
        let preview = match self.preview_body(&body, 0) {
            Ok(preview) => preview,
            Err(_e) => {
                #[cfg(test)]
                eprintln!("block {height} refused: {_e:?}");
                k.flag(false);
                return false;
            },
        };
        let header = AgcBlockHeader {
            version: lists::GENESIS_VERSION,
            height,
            prev_hash: tip.hash,
            timestamp: height.saturating_mul(60).saturating_add(1_000).into(),
            note_root: preview.note_root,
            body_root: preview.body_root,
            pow: Default::default(),
            nonce: 0,
        };
        let facts = HeaderFacts {
            timestamp: header.timestamp.as_u64(),
            // Different from one another and from block to block, so a record that kept the wrong one would show.
            target: height.saturating_add(1),
            adjusted: height.saturating_add(1).saturating_mul(3),
            seed: Vec::new(),
            seed_is_new: false,
        };
        let applied = self.apply_authenticated(&AgcBlock { header, body }, preview.fee_weight, facts);
        k.flag(applied.is_ok());
        #[cfg(test)]
        if let Err(e) = &applied {
            eprintln!("block {height} not applied: {e:?}");
        }
        let Ok(applied) = applied else { return false };
        k.bytes(applied.hash.as_slice());
        k.bytes(applied.note_root);
        k.num(applied.leaves_appended as u128);
        k.num(applied.coinbase_amount);
        k.num(applied.width_penalty);
        let record = self.record(height).ok().flatten();
        k.flag(record.is_some());
        if let Some(record) = record {
            k.num(record.target_difficulty);
            k.num(record.adjusted_target);
            k.num(record.accumulated_difficulty);
            k.num(record.generated_after);
        }
        true
    }

    /// The schedule the node reads for the city once the decision is in: the amounts either side of the term.
    fn kat_term(&self, k: &mut Kat) {
        let tables = self.cities.term_tables().ok();
        k.flag(tables.is_some());
        let Some(tables) = tables else { return };
        k.flag(tables.removals_at(TERM).is_some());
        let schedule = TermResolver::schedule_in(&tables, CITY).ok();
        let rate = self.genesis_rate_of_the_city();
        k.flag(schedule.is_some());
        let Some(schedule) = schedule else { return };
        // Up to the term's first epoch and up to a year into it.
        for epoch in [TERM, TERM.saturating_add(12)] {
            k.onum(phase1_math::entitlement(rate, &schedule, epoch, 0).ok());
        }
    }

    fn genesis_rate_of_the_city(&self) -> u128 {
        self.cities
            .roster()
            .and_then(|r| r.get(CITY))
            .expect("a city of the frozen roster")
            .genesis_rate()
    }

    /// Everything the block's items and payments moved.
    fn kat_state(&self, cities: &[u32], awards: &[[u8; 32]], k: &mut Kat) {
        for city in cities {
            let s = self.cities.state(*city).unwrap_or_default();
            for n in [
                s.demurrage_in,
                s.outflow,
                s.encumbered_total,
                s.disencumbered_total,
                s.epoch_cap,
                s.claimed_in_epoch,
                s.minted,
            ] {
                k.num(n);
            }
        }
        k.opt(self.foundation.balance().map(|b| b.to_be_bytes()));
        for c in awards {
            let stored = self.awards.get_for(CITY, c).ok().flatten();
            k.flag(stored.is_some());
            if let Some(stored) = stored {
                k.num(stored.award.released);
                k.num(stored.award.encumbered);
                k.flag(stored.award.settled);
                k.opt(stored.chain.payee);
                k.bytes(stored.chain.last_link);
                k.num(stored.chain.sync_height);
            }
        }
    }
}

fn coinbase(height: u64) -> CoinbaseOutput {
    CoinbaseOutput {
        pk: from_u64(height.saturating_add(0x700)),
        tag_field: [0x72; TAG_FIELD_LEN],
    }
}

fn body(height: u64) -> AgcBlockBody {
    AgcBlockBody {
        coinbase: Some(coinbase(height)),
        ..AgcBlockBody::default()
    }
}

/// **The scripted chain**, ten blocks. Block 1 holds three awards (one expiring with the epoch) and the first sync of
/// one (awards go before stage actions). Block 5 releases a tranche of that award and cancels the rest of it (stage
/// actions before cancellations) and pays from the Foundation. Block 6 carries the term decision for epoch 300. Block
/// 10 opens epoch 1: the epoch is opened, the Foundation's spill reaches the city, a payment credits it, the expired
/// award is pruned and a new one registered. The other blocks hold a coinbase alone.
pub(crate) fn kat_block_apply(k: &mut Kat) {
    let _ = script(k);
}

/// `None`: a block was refused and the script stopped there.
fn script(k: &mut Kat) -> Option<AgcChainState<PaymentValidator>> {
    let kat = kat_chain();
    let mut state = open(&kat);
    let mut hasher = Poseidon2::new().expect("a hasher");
    let a = chain(&mut hasher, CODE_A, EXPIRY);
    let b = chain(&mut hasher, CODE_B, EXPIRY_FIRST);
    let d = chain(&mut hasher, CODE_D, EXPIRY_NEXT);
    let cities = [CITY];
    let awards = [a.c, b.c, d.c];
    let signed = |code: [u8; 32], c: [u8; 32], expiry: u32, name: &str| SignedAward {
        terms: award_terms(code, c, expiry),
        signature: array(name),
    };
    let sync = {
        use ed25519_dalek::Signer;
        let message = phase1_math::sync_message(&GENESIS, &a.c, &PAYEE);
        StageAction::Sync {
            c: a.c,
            k1_public: a.k1.verifying_key().to_bytes(),
            payee: PAYEE,
            signature: a.k1.sign(&message).to_bytes(),
        }
    };
    let terms = CancelTerms {
        code: CODE_A,
        city: CITY,
        commitment: a.c,
    };
    let mut pay = foundation_payment();
    pay.signatures = vec![(0, array("foundation_sig "))];
    let (mut seal, chunk) = term_decision(state.genesis_rate_of_the_city());
    seal.signatures = vec![(0, array("term_sig "))];
    let payment = PaymentTransaction::from_wire_bytes(&vector("payment ")).expect("the committed payment decodes");
    for height in 1..=BOUNDARY {
        let mut block = body(height);
        match height {
            1 => {
                block.awards = vec![
                    signed(CODE_A, a.c, EXPIRY, "award_a "),
                    signed(CODE_B, b.c, EXPIRY_FIRST, "award_b "),
                ];
                block.stage_actions = vec![sync.clone()];
            },
            5 => {
                block.stage_actions = vec![StageAction::Release {
                    c: a.c,
                    k_i: a.k2,
                    bps: 5_000,
                }];
                block.cancels = vec![SignedCancel {
                    terms: terms.clone(),
                    signature: array("cancel_a "),
                }];
                block.foundation_payments = vec![pay.clone()];
            },
            6 => block.term_items = vec![TermItem::Seal(seal.clone()), TermItem::Chunk(chunk.clone())],
            BOUNDARY => {
                block.payments = vec![payment.clone()];
                block.awards = vec![signed(CODE_D, d.c, EXPIRY_NEXT, "award_d ")];
            },
            _ => {},
        }
        if !state.kat_next(block, k) {
            return None;
        }
        if matches!(height, 1 | 5 | BOUNDARY) {
            state.kat_state(&cities, &awards, k);
        }
        if height == 6 {
            state.kat_term(k);
        }
    }
    Some(state)
}

/// **The difficulty a block must clear, over the chain's own window**, under MainNet's limits: the walk `target_for`
/// does for the header check, over steady, fast, slow and short histories, and one window with a backoff modifier of 2
/// (the window applies it; the walk never sets one).
pub(crate) fn kat_difficulty_window(k: &mut Kat) {
    use tari_transaction_components::tari_proof_of_work::Difficulty;
    use tari_utilities::epoch_time::EpochTime;

    let kat = kat_chain();
    let mut state = open_empty(&kat);
    state.rules = BaseNodeConsensusManager::for_kats(Network::MainNet);
    let constants = state.rules.consensus_constants(1);
    let (min, max) = (constants.min_pow_difficulty(ALGO), constants.max_pow_difficulty(ALGO));
    k.num(min.as_u64());
    k.num(max.as_u64());
    let history = |length: u64, level: u64, solve: u64| -> Vec<WindowSample> {
        (1..=length)
            .map(|height| {
                let target = min
                    .as_u64()
                    .saturating_mul(level)
                    .saturating_add(height.saturating_mul(1_000));
                WindowSample {
                    timestamp: height.saturating_mul(solve).saturating_add(height % 7),
                    target,
                    adjusted: target.saturating_add(5),
                }
            })
            .collect()
    };
    for (parent, level, solve) in [
        (200u64, 3u64, 60u64),
        (200, 3, 5),
        (200, 3, 600),
        (100, 1, 7_200),
        (92, 1_000, 60),
    ] {
        let target = state.target_for(parent, 0, &history(parent, level, solve)).ok();
        k.flag(target.is_some());
        if let Some(target) = target {
            k.num(target.base.as_u64());
            k.num(target.adjusted.as_u64());
        }
    }
    let mut window = state.rules.new_target_difficulty(ALGO, 201).expect("a legal window");
    for sample in history(200, 3, 60) {
        let target = Difficulty::from_u64(sample.target).expect("not zero");
        let adjusted = Difficulty::from_u64(sample.adjusted).expect("not zero");
        window.add_back(EpochTime::from(sample.timestamp), target, adjusted);
    }
    window.set_next_modifier(2);
    let pair = window.calculate_pair(min, max);
    k.num(pair.base.as_u64());
    k.num(pair.adjusted.as_u64());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain_storage::{
        authority_sig::HybridSecret,
        awards::{AwardDigest, CancelDigest},
    };

    /// Fixed, worthless keys of the scripted chain: the city's and the Foundation signer's.
    fn secret(tag: u8) -> HybridSecret {
        HybridSecret {
            ed_seed: [tag; 32].into(),
            slh_seed_material: [tag.wrapping_add(1); 48].into(),
        }
    }

    /// Prints `blocks/genesis_kat_vectors/apply.txt`. The hybrid signatures are hedged, so each run prints other bytes.
    #[test]
    #[ignore = "prints the committed vectors"]
    fn story_26_10_print_the_vectors() {
        let mut hasher = Poseidon2::new().unwrap();
        let (city, foundation) = (secret(0x41), secret(0x51));
        println!("city_key {}", hex::encode(city.public()));
        println!("foundation_key {}", hex::encode(foundation.public()));
        for (name, code, expiry) in [
            ("award_a", CODE_A, EXPIRY),
            ("award_b", CODE_B, EXPIRY_FIRST),
            ("award_d", CODE_D, EXPIRY_NEXT),
        ] {
            let terms = award_terms(code, chain(&mut hasher, code, expiry).c, expiry);
            println!("{name} {}", hex::encode(city.sign(&terms.digest(&GENESIS))));
        }
        let cancel = CancelTerms {
            code: CODE_A,
            city: CITY,
            commitment: chain(&mut hasher, CODE_A, EXPIRY).c,
        };
        println!("cancel_a {}", hex::encode(city.sign(&cancel.digest(&GENESIS))));
        let mut pay = foundation_payment();
        pay.sign_as(&GENESIS, 0, &foundation);
        println!("foundation_sig {}", hex::encode(pay.signatures[0].1));
        let roster = crate::chain_storage::city_counters::Roster::frozen().expect("the frozen roster");
        let (mut seal, _) = term_decision(roster.get(CITY).expect("a roster city").genesis_rate());
        seal.sign_as(&GENESIS, 0, &foundation);
        println!("term_sig {}", hex::encode(seal.signatures[0].1));
    }

    /// Every block of the script is accepted: a refused block would put a line in the manifest that says nothing of the
    /// order.
    /// And each step of the boundary block happened: the payment's `owed` and the spill reached the city, the expired
    /// award was pruned, the new one registered, and the term decision is the one in force for epoch 300.
    #[test]
    fn story_26_10_every_block_of_the_script_is_accepted() {
        let state = script(&mut Kat::new("block.apply")).expect("every block is accepted");
        let mut hasher = Poseidon2::new().unwrap();
        let owed = PaymentTransaction::from_wire_bytes(&vector("payment ")).unwrap().owed;
        assert!(owed > 0);
        let city = state.cities.state(CITY).unwrap();
        assert!(
            city.demurrage_in > 1_000 * COIN + u128::from(owed),
            "the manual credit, the payment and the spill"
        );
        let pruned = chain(&mut hasher, CODE_B, EXPIRY_FIRST).c;
        assert!(state.awards.get_for(CITY, &pruned).unwrap().is_none());
        let new = chain(&mut hasher, CODE_D, EXPIRY_NEXT).c;
        assert!(state.awards.get_for(CITY, &new).unwrap().is_some());
        let tables = state.cities.term_tables().unwrap();
        assert!(tables.removals_at(TERM).is_some(), "the decision is complete");
        let schedule = TermResolver::schedule_in(&tables, CITY).unwrap();
        let rate = state.genesis_rate_of_the_city();
        assert_ne!(
            phase1_math::entitlement(rate, &schedule, TERM + 12, 0).unwrap(),
            phase1_math::entitlement(rate, &phase1_math::TermSchedule::new(vec![]).unwrap(), TERM + 12, 0).unwrap(),
        );
    }

    /// The city of the script is the first the spill of epoch 1 reaches.
    #[test]
    fn story_26_10_the_scripted_city_is_spilled_to_at_the_boundary() {
        let perm = crate::chain_storage::foundation::frozen_permutation().expect("the embedded permutation");
        let first = phase1_math::permutation::positions_for_epoch(1)[0];
        assert_eq!(u32::from(perm[first]), CITY);
    }

    /// A scripted chain has parts of its own: rebuilding it from its store as the network's would ask for the genesis
    /// id while the manifest that makes it is being computed. It is refused instead.
    #[test]
    fn story_26_10_a_scripted_chain_is_not_reopened() {
        let mut state = open(&kat_chain());
        assert!(state.try_reload().is_err());
    }
}
