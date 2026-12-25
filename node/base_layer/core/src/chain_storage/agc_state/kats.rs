//   Copyright 2026. The AGC Project
//   SPDX-License-Identifier: BSD-3-Clause

//! **Story 26.10: the order in which a block is applied, for the genesis manifest.** A short chain over a memory store,
//! built and applied by the node's own template and apply code (`preview_body`, `apply_authenticated`); only the proof
//! of work is absent. Its genesis hash is a fixed dummy (so making the manifest never asks for the real one), its first
//! leaf, its city key and its Foundation signer are fixed, and its network is LocalNet for all three networks'
//! manifests.
//!
//! The three signatures that cannot be made at start-up (an award's, a cancellation's, a Foundation payment's: each is
//! a hybrid with SLH-DSA) are committed in `blocks/genesis_kat_vectors/apply.txt`; `story_26_10_print_the_vectors`
//! makes them.

use phase1_math::{AwardTerms, COIN, CancelTerms};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;

use super::{AgcChainState, HeaderFacts};
use crate::{
    blocks::{
        agc_block::{AgcBlock, AgcBlockBody, AgcBlockHeader, CoinbaseOutput, StageAction, lists},
        genesis_kats::{GENESIS, Kat},
    },
    chain_storage::{
        atomic::MemAtomicStore,
        awards::{SignedAward, SignedCancel},
        foundation::{FoundationPayment, FoundationSignerSet},
        poseidon2::{Poseidon2, from_u64},
    },
    consensus::BaseNodeConsensusManager,
    proof_of_work::randomx_factory::RandomXFactory,
    validation::payment::{PaymentValidator, TAG_FIELD_LEN},
};

/// What the scripted chain has of its own, in place of the network's.
pub(crate) struct KatChain {
    pub(super) genesis: [u8; 32],
    pub(super) city: u32,
    pub(super) city_key: [u8; 64],
    pub(super) signers: FoundationSignerSet,
}

const NETWORK: Network = Network::LocalNet;
const CITY: u32 = 5;
const PAYEE: [u8; 32] = [0x09; 32];
const CODE_A: [u8; 32] = [0x0a; 32];
const CODE_B: [u8; 32] = [0x0b; 32];
const EXPIRY: u32 = 6;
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

fn chain(hasher: &mut Poseidon2, code: [u8; 32]) -> Chain {
    let k2 = from_u64(0x2222);
    let seed = hasher
        .progress_link(&code, EXPIRY, CITY, &GENESIS, &k2)
        .expect("canonical");
    let k1 = ed25519_dalek::SigningKey::from_bytes(&seed);
    let c = hasher
        .award_commitment(&code, &k1.verifying_key().to_bytes(), EXPIRY, CITY)
        .expect("canonical");
    Chain { k1, k2, c }
}

fn award_terms(code: [u8; 32], c: [u8; 32]) -> AwardTerms {
    AwardTerms {
        code,
        city: CITY,
        total: COIN.saturating_mul(2),
        schedule: vec![5_000, 10_000],
        commitment: c,
        expiry_epoch: EXPIRY,
    }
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

fn open(kat: &KatChain) -> AgcChainState<PaymentValidator> {
    let rules = BaseNodeConsensusManager::for_kats(NETWORK);
    let validator = PaymentValidator::new().expect("the compiled keys");
    let mut state = AgcChainState::open_inner(
        NETWORK,
        rules,
        Box::new(MemAtomicStore::default()),
        validator,
        RandomXFactory::default(),
        false,
        Some(kat),
    )
    .expect("a memory store");
    state.apply_kat_genesis(kat);
    state
}

impl AgcChainState<PaymentValidator> {
    fn apply_kat_genesis(&mut self, kat: &KatChain) {
        let leaf = from_u64(0x1eaf);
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
            target: 1,
            adjusted: 1,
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
        true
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

/// **The scripted chain**, five blocks. Block 1 holds two awards and the first sync of one (awards go before stage
/// actions). Blocks 2 to 4 hold a coinbase alone. Block 5 releases a tranche of that award and cancels the rest of it
/// (stage actions before cancellations) and pays from the Foundation: its leaves are the matured coinbase, the release
/// note and the Foundation's note.
pub(crate) fn kat_block_apply(k: &mut Kat) {
    let _ = script(k);
}

/// `false`: a block was refused and the script stopped there.
fn script(k: &mut Kat) -> bool {
    let kat = kat_chain();
    let mut state = open(&kat);
    let mut hasher = Poseidon2::new().expect("a hasher");
    let (a, b) = (chain(&mut hasher, CODE_A), chain(&mut hasher, CODE_B));
    let cities = [CITY];
    let awards = [a.c, b.c];
    let signed_a = SignedAward {
        terms: award_terms(CODE_A, a.c),
        signature: array("award_a "),
    };
    let signed_b = SignedAward {
        terms: award_terms(CODE_B, b.c),
        signature: array("award_b "),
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
    let block = AgcBlockBody {
        awards: vec![signed_a, signed_b],
        stage_actions: vec![sync],
        ..body(1)
    };
    if !state.kat_next(block, k) {
        return false;
    }
    state.kat_state(&cities, &awards, k);
    for height in 2..=4u64 {
        if !state.kat_next(body(height), k) {
            return false;
        }
    }
    let terms = CancelTerms {
        code: CODE_A,
        city: CITY,
        commitment: a.c,
    };
    let mut pay = foundation_payment();
    pay.signatures = vec![(0, array("foundation_sig "))];
    let block = AgcBlockBody {
        stage_actions: vec![StageAction::Release {
            c: a.c,
            k_i: a.k2,
            bps: 5_000,
        }],
        cancels: vec![SignedCancel {
            terms,
            signature: array("cancel_a "),
        }],
        foundation_payments: vec![pay],
        ..body(5)
    };
    if !state.kat_next(block, k) {
        return false;
    }
    state.kat_state(&cities, &awards, k);
    true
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
        let (a, b) = (chain(&mut hasher, CODE_A), chain(&mut hasher, CODE_B));
        let (city, foundation) = (secret(0x41), secret(0x51));
        println!("city_key {}", hex::encode(city.public()));
        println!("foundation_key {}", hex::encode(foundation.public()));
        for (name, code, c) in [("award_a", CODE_A, a.c), ("award_b", CODE_B, b.c)] {
            println!(
                "{name} {}",
                hex::encode(city.sign(&award_terms(code, c).digest(&GENESIS)))
            );
        }
        let cancel = CancelTerms {
            code: CODE_A,
            city: CITY,
            commitment: a.c,
        };
        println!("cancel_a {}", hex::encode(city.sign(&cancel.digest(&GENESIS))));
        let mut pay = foundation_payment();
        pay.sign_as(&GENESIS, 0, &foundation);
        println!("foundation_sig {}", hex::encode(pay.signatures[0].1));
    }

    /// Every block of the script is accepted: a refused block would put a line in the manifest that says nothing of the
    /// order.
    #[test]
    fn story_26_10_every_block_of_the_script_is_accepted() {
        assert!(script(&mut Kat::new("block.apply")));
    }
}
