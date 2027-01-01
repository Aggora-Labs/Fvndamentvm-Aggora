// Copyright 2026. The AggoraCoin Project
//
// Story 2.6a: the tamper matrix, one test per row of the spec's I/O matrix, against a mini-chain: a genesis,
// blocks whose coinbase notes are derived by the node (`derive_coinbase_note`), a real note tree (Story 2.5's, in
// memory), and a block of three payments that spend notes the node derived. ⭐ Story 14.8: the node's tests cannot prove (no Go, no `agc_prover` in
// `node/`), so the payments carry the TEST-ONLY stand-in proof (`PaymentValidator::standin()`: a proof is accepted iff it is the stand-in proof of the
// statement), and a "re-prove" is a new stand-in proof of the changed statement. What this file attacks is the BLOCK's commitment to a body, which does
// not depend on which verifier judges a payment; the REAL verifier is exercised on REAL payments, corpus and chain, in `validation/payment/tests/story_14_8.rs`
// and `tests/story_14_8.rs`.
//
// Every test here is named for what it attacks; the module path carries `agc_block`, so
// `cargo test --release -p tari_core agc_block -- --test-threads=1` runs them all.
//
// **The body-commitment claim is attacked here** (spec: "a test must attack this; if
// any tamper still survives, halt and escalate"): `verdict` runs a tampered block through the three checks a receiver
// has, *each independently* (the header's `body_root`, the recomputed `note_root`, every payment through the validator), and `attack` panics if all
// three let it through, which is the escalation the spec asks for. Recording
// which check fired is the point: `note_root` alone binds the leaves, and a payer who re-proves a spend under another
// `city`, `root`, ciphertext or tag field changes no leaf, so only `body_root` can catch it.
use std::sync::OnceLock;

/// A BN254 field element as 32 big-endian bytes.
type F = [u8; 32];
/// The bytes a payment carries (Story 24.7a, D-904): per output a 40 B ciphertext and a 4 B view tag, and after both a flag and, behind flag 1, the 800 B handshake
/// trailer. Made from the generator, so a fixture is reproducible; `trailer` picks the shape (flag 1 with the trailer, flag 0 without).
fn carried_of(rng: &mut Rng, trailer: bool) -> PairCarried {
    PairCarried {
        ct0: rng.bytes(CT_LEN).try_into().expect("40 bytes"),
        tag0: rng.bytes(PAIR_TAG_LEN).try_into().expect("4 bytes"),
        ct1: rng.bytes(CT_LEN).try_into().expect("40 bytes"),
        tag1: rng.bytes(PAIR_TAG_LEN).try_into().expect("4 bytes"),
        trailer: trailer.then(|| Box::new(rng.bytes(PAIR_TRAILER_LEN).try_into().expect("800 bytes"))),
    }
}

/// A small deterministic generator (SplitMix64), so every fixture value is reproducible.
struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next_u64() as u8).collect()
    }

    /// A canonical field element: the top byte is kept under the modulus' (0x30).
    fn field(&mut self) -> F {
        let mut f: F = self.bytes(32).try_into().expect("32 bytes");
        f[0] %= 0x30;
        f
    }
}

/// The note hashes of the circuit's statement, computed by the node's own Poseidon2 (the one copy).
struct Bb;
impl Bb {
    fn new() -> Self {
        Bb
    }

    fn h(inputs: &[F]) -> F {
        Poseidon2::new().expect("hasher").sponge(inputs).expect("canonical inputs")
    }

    fn pk(&mut self, sk: &F) -> F {
        Self::h(&[poseidon2::tag(poseidon2::TAG_PK_ASCII), *sk])
    }

    /// Story 24.7a (D-900 item 2): `H(TAG_NULLIFIER, sk, commitment, r)`, `r` the note's own blinding (the node's one `Poseidon2::nullifier`).
    fn nullifier(&mut self, sk: &F, commitment: &F, r: &F) -> F {
        Poseidon2::new().expect("hasher").nullifier(sk, commitment, r).expect("canonical inputs")
    }

    fn note(&mut self, pk: &F, amount: u64, r: &F, stamp: u32) -> F {
        Self::h(&[poseidon2::tag(poseidon2::TAG_NOTE_ASCII), *pk, poseidon2::from_u64(amount), *r, poseidon2::from_u64(u64::from(stamp))])
    }
}

/// The public statement of a spend, minus the two digests (the stand-in's words are built from the bytes the payment carries). Story 24.7a: no age and no
/// `k` (the payment publishes `owed` and nothing it was computed from).
#[derive(Clone)]
struct Statement {
    root: F,
    epoch: u32,
    city: u16,
    fee: u64,
    owed: u64,
    nullifier: F,
    out0: F,
    out1: F,
}

/// What the payer knows beside the statement.
#[derive(Clone)]
struct Witness {
    sk: F,
    amount: u64,
    r_in: F,
    stamp: u32,
    index: u64,
    path: Vec<F>,
    to_pk: F,
    v: u64,
    r_to: F,
    change: u64,
    r_chg: F,
    carried: PairCarried,
}

#[derive(Clone)]
struct Spend {
    stmt: Statement,
    wit: Witness,
}

/// The "proof" of a spend: the stand-in proof of the statement the payment will carry, its free bytes salted by the proving run's name.
struct Proved {
    proof: Vec<u8>,
}

struct Circuit;
fn circuit() -> &'static Circuit {
    static C: Circuit = Circuit;
    &C
}
impl Circuit {
    fn prove(&self, name: &str, s: &Spend, _evm: ()) -> Result<Proved, String> {
        let tx = payment_unsealed(s);
        let words = tx.statement_words().map_err(|e| format!("{e:?}"))?;
        Ok(Proved { proof: crate::validation::payment::standin_proof_salted(&words, name) })
    }
}
const EVM: () = ();

mod spend {
    /// The frozen `k` table, used ONLY to compute an honest `owed` here (Story 24.7a: the payment path has no `k`).
    pub(super) fn k_table() -> phase1_math::KTable {
        crate::validation::k_table_for_test()
    }

    pub(super) fn honest_owed(amount: u64, age: u32) -> u64 {
        u64::try_from(phase1_math::owed(u128::from(amount), k_table().k(age))).expect("owed <= amount")
    }
}

use digest::Digest;
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_transaction_components::consensus::{ConsensusConstants, ConsensusConstantsBuilder};
use tari_utilities::epoch_time::EpochTime;

use super::*;
use crate::{
    blocks::genesis_block::get_agc_genesis_block,
    chain_storage::{
        notes::{NoteTree, NoteTreeStorage, TREE_DEPTH},
        nullifiers::NullifierSet,
        poseidon2::{self, Poseidon2},
        roots::RootWindow,
    },
    validation::payment::{
        PairCarried,
        PaymentValidator,
        RejectReason,
        BN254_FR_MODULUS_BE,
        CT_LEN,
        PAIR_FIRST_WIRE_LEN,
        PAIR_STATEMENT_LEN,
        PAIR_TAG_LEN,
        PAIR_TRAILER_LEN,
        PAIR_TWO_INPUT_FIRST_WIRE_LEN,
        PAIR_TWO_INPUT_STATEMENT_LEN,
        PAIR_TWO_INPUT_WIRE_LEN,
        PAIR_WIRE_LEN,
        PROOF_LEN,
    },
};

/// Every hash in these tests is taken for this network, explicitly, so no test depends on the process-wide setting.
const NET: Network = Network::LocalNet;

fn hex(bytes: &[u8]) -> String {
    let mut s = String::from("0x");
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// The constants vector a test builds for itself (Story 2.6u: the AGC note model is the only model, so there is no flag to turn on).
fn agc_constants() -> Vec<ConsensusConstants> {
    vec![ConsensusConstantsBuilder::new(NET).build()]
}

/// `AGC_COINBASE_MATURITY` of the test network (2 on localnet): the one number the matured-coinbase rule reads, never
/// the legacy `coinbase_min_maturity` (which mainnet ramps and which this story leaves untouched).
fn maturity() -> u64 {
    ConsensusConstants::agc_coinbase_maturity(NET)
}

// ---- the root of a list of leaves, twice: by Story 2.5's tree, and independently -------------------------------

/// The note tree's root after appending `leaves` in order: Story 2.5's engine, in memory, at the frozen depth.
fn root_of(hasher: &mut Poseidon2, leaves: &[NoteLeaf]) -> Field {
    let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), TREE_DEPTH, hasher).expect("tree");
    tree.begin_block(0).expect("begin");
    for l in leaves {
        tree.append_output(hasher, l.commitment, l.tag_field).expect("append");
    }
    tree.commit_block().expect("commit")
}

/// The same root with none of `NoteTree`'s code: level by level, an odd node paired with the empty subtree of its
/// height (`Z[0] = 0`, `Z[i+1] = node(Z[i], Z[i])`, README §3.3). It shares only the hash.
fn naive_root(hasher: &mut Poseidon2, leaves: &[NoteLeaf]) -> Field {
    let mut zero = [0u8; 32];
    let mut level: Vec<Field> = leaves.iter().map(|l| l.commitment).collect();
    for _ in 0..TREE_DEPTH {
        let mut next = Vec::new();
        for pair in level.chunks(2) {
            let right = pair.get(1).copied().unwrap_or(zero);
            next.push(hasher.node(&pair[0], &right).expect("node"));
        }
        if next.is_empty() {
            next.push(hasher.node(&zero, &zero).expect("node"));
        }
        zero = hasher.node(&zero, &zero).expect("node");
        level = next;
    }
    level[0]
}

// ---- the real mini-chain ---------------------------------------------------------------------------------------

/// The height of the block under attack. Payments in it spend the notes of blocks 1, 2 and 3, which mature (M = 2)
/// at heights 3, 4 and 5, so all three are in the tree, and under the root of height 5, before block 6.
const H: u64 = 6;
const AMOUNT: u64 = 8_796_000_000_000; // 8,796 AGC: the first block reward at 9 decimals
const FEE: u64 = 2_000_000; // above D-25's floor of 894 B a byte on the longest payment here (1,551 B with its trailer: 1,386,594)
const V: u64 = 400_000_000_000;

struct Fixture {
    /// Heights 0..=H.
    blocks: Vec<AgcBlock>,
    /// The leaves of heights 0..H, in order: what the tree held before block H.
    prefix: Vec<NoteLeaf>,
    /// The same leaves, by the height that appended them (index = height), so a test can rebuild the tree as it stood
    /// at any earlier height and re-prove a spend under that height's root.
    leaves_by_height: Vec<Vec<NoteLeaf>>,
    /// The note of block 4's coinbase, which matures at H.
    matured: CoinbaseNote,
    /// A second real payment spending the same note as `blocks[H].body.payments[1]`, with other outputs: a "swap".
    alt_payment: PaymentTransaction,
    /// The three coinbase notes the payments spend, their owners' secret keys, and the roots of heights 0..H.
    payer_notes: Vec<CoinbaseNote>,
    payer_keys: Vec<F>,
    roots: Vec<Field>,
}


fn pk_of(bb: &mut Bb, seed: u64) -> (F, F) {
    let sk = Rng(seed).field();
    (sk, bb.pk(&sk))
}

/// A spend of a coinbase note the node derived: the same statement `spend::build` makes, with the input note given
/// rather than invented. `trailer` picks the payment's shape (Story 24.7a: flag 1 with the 800 B handshake trailer, or flag 0). Its "proof" is the test-only stand-in's (Story 14.8: the node's tests cannot prove), so this checks the
/// statement the validator builds from the node's tree, not the circuit; that the PLONK circuit accepts a node-derived note is
/// `wallet/tests/public_notes.rs::the_wallet_spends_a_coinbase_a_foundation_and_a_release_note_its_scan_found` (the `prover` CI job).
#[allow(clippy::too_many_arguments)]
fn spend_of_coinbase(
    bb: &mut Bb,
    trailer: bool,
    sk: F,
    note: &CoinbaseNote,
    index: u64,
    path: Vec<F>,
    root: F,
    epoch: u32,
    v: u64,
    seed: u64,
) -> Spend {
    let mut rng = Rng(seed);
    let age = epoch - note.stamp;
    let owed = spend::honest_owed(note.amount, age);
    let change = note.amount - owed - FEE - v;
    let (to_pk, r_to, r_chg) = (rng.field(), rng.field(), rng.field());
    let pk = bb.pk(&sk);
    assert_eq!(pk, note.pk, "the miner's key is the one the note was derived for");
    let carried = carried_of(&mut rng, trailer);
    let stmt = Statement {
        root,
        epoch,
        city: 12345,
        fee: FEE,
        owed,
        nullifier: bb.nullifier(&sk, &note.commitment, &note.r),
        out0: bb.note(&to_pk, v, &r_to, epoch),
        out1: bb.note(&pk, change, &r_chg, epoch),
    };
    let wit = Witness {
        sk,
        amount: note.amount,
        r_in: note.r,
        stamp: note.stamp,
        index,
        path,
        to_pk,
        v,
        r_to,
        change,
        r_chg,
        carried,
    };
    Spend { stmt, wit }
}

/// The payment of a spend, with no proof yet.
fn payment_unsealed(s: &Spend) -> PaymentTransaction {
    PaymentTransaction {
        root: s.stmt.root,
        nullifier: s.stmt.nullifier,
        out0: s.stmt.out0,
        out1: s.stmt.out1,
        epoch: s.stmt.epoch,
        city: s.stmt.city,
        fee: s.stmt.fee,
        owed: s.stmt.owed,
        carried: s.wit.carried.clone(),
        proof: Vec::new(),
    }
}

fn payment_of(s: &Spend, proved: &Proved) -> PaymentTransaction {
    PaymentTransaction { proof: proved.proof.clone(), ..payment_unsealed(s) }
}

/// Applies `leaves` to the running tree as the block at `height`, and returns the root it reaches.
fn apply(tree: &mut NoteTree, hasher: &mut Poseidon2, height: u64, leaves: &[NoteLeaf]) -> Field {
    tree.begin_block(height).expect("begin");
    for l in leaves {
        tree.append_output(hasher, l.commitment, l.tag_field).expect("append");
    }
    tree.commit_block().expect("commit")
}

/// A block at `height` whose header commits to exactly this body, through `body_root` (and `note_root` as given).
fn block_at(height: u64, prev: FixedHash, note_root: Field, body: AgcBlockBody) -> AgcBlock {
    let body_root = body.body_root_for_network(NET, 0).expect("a body the layout can hold has a body_root");
    AgcBlock {
        header: AgcBlockHeader {
            version: 0,
            height,
            prev_hash: prev,
            timestamp: EpochTime::from(1_790_000_000 + height * 120),
            note_root,
            body_root,
            pow: ProofOfWork { pow_algo: PowAlgorithm::RandomXM, ..ProofOfWork::default() },
            nonce: height,
        },
        body,
    }
}

fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(build_fixture)
}

fn build_fixture() -> Fixture {
    let m = maturity();
    assert_eq!(m, 2, "the test chain is laid out for localnet's maturity of 2");
    let mut hasher = Poseidon2::new().expect("the hasher");
    let mut bb = Bb::new();
    let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), TREE_DEPTH, &mut hasher).expect("tree");

    // Height 0: the genesis. Its root is the root of the tree holding the network's first leaf alone (Story 16.38), and the tree's own agrees. That leaf
    // sits at index 0, so every note after it is one index later: `leaves_by_height[0]` and `prefix` carry it, so a test that rebuilds the tree from them gets the genesis tree.
    let genesis = get_agc_genesis_block(NET);
    let mut blocks = vec![genesis.clone()];
    let first_leaf = NoteLeaf { commitment: crate::blocks::genesis_block::network_leaf(NET), tag_field: [0u8; 32] };
    let mut roots = vec![apply(&mut tree, &mut hasher, 0, &[first_leaf])];
    let mut leaves_by_height: Vec<Vec<NoteLeaf>> = vec![vec![first_leaf]];
    assert_eq!(roots[0], genesis.header.note_root);

    // Heights 1..=5: one coinbase each (the node derives the note); payers are the miners of blocks 1, 2 and 3.
    let mut keys = Vec::new(); // (sk, note) of the coinbases of heights 1..=5
    let mut prefix = vec![first_leaf];
    let mut coinbase_notes: Vec<CoinbaseNote> = Vec::new();
    for h in 1..=H - 1 {
        let (sk, pk) = pk_of(&mut bb, 100 + h);
        let out = CoinbaseOutput::new(pk, [h as u8; TAG_FIELD_LEN]).expect("canonical pk");
        let note = out.derive_note(&mut hasher, u128::from(AMOUNT), h, phase1_math::BLOCKS_PER_EPOCH).expect("derive");
        // What matures at h: the coinbase of block h - M, if that block has one.
        let matured = h.checked_sub(m).filter(|b| *b >= 1).map(|b| coinbase_notes[(b - 1) as usize].clone());
        let leaves = note_leaves(h, m, matured.as_ref(), &[]).expect("leaves");
        let root = apply(&mut tree, &mut hasher, h, &leaves);
        prefix.extend(leaves.clone());
        leaves_by_height.push(leaves);
        let prev = blocks.last().expect("previous").hash_for_network(NET);
        blocks.push(block_at(h, prev, root, AgcBlockBody { coinbase: Some(out), payments: Vec::new(), ..Default::default() }));
        roots.push(root);
        keys.push(sk);
        coinbase_notes.push(note);
    }
    // After heights 1..=5 the tree holds the network's first leaf at index 0 and the coinbase notes of blocks 1, 2 and 3, at indices 1, 2 and 3.
    assert_eq!(prefix.len(), 4);
    let r5 = *roots.last().expect("root of height 5");
    let payer_notes: Vec<CoinbaseNote> = coinbase_notes[..3].to_vec();

    // Height 6: the block under attack. Three real payments, each spending one node-derived coinbase note. Story 24.7a: BOTH shapes ride in it: payment 1 is
    // a FIRST payment (flag 1, the 800 B trailer: 1,551 B), payments 0 and 2 are flag 0 (751 B).
    let mut payments = Vec::new();
    for i in 0..3usize {
        let path = tree.path(i as u64 + 1).expect("path");
        let s = spend_of_coinbase(&mut bb, i == 1, keys[i], &payer_notes[i], i as u64 + 1, path, r5, 0, V, 1_000 + i as u64);
        let proved = circuit().prove(&format!("p{i}"), &s, EVM).expect("the node-derived coinbase note is spendable");
        payments.push(payment_of(&s, &proved));
    }
    // A second, different, real payment of the note at index 1 (other recipient amount and randomness): a "swap".
    let path1 = tree.path(2).expect("path");
    let s_alt = spend_of_coinbase(&mut bb, true, keys[1], &payer_notes[1], 2, path1, r5, 0, V + 7, 2_001);
    let alt_payment = payment_of(&s_alt, &circuit().prove("alt", &s_alt, EVM).expect("alt proves"));

    let (_, pk6) = pk_of(&mut bb, 106);
    let cb6 = CoinbaseOutput::new(pk6, [0xC6; TAG_FIELD_LEN]).expect("canonical pk");
    let matured = coinbase_notes[(H - m - 1) as usize].clone();
    assert_eq!(matured.height, H - m);
    let leaves6 = note_leaves_for_network(NET, H, Some(&matured), &payments).expect("leaves of block 6");
    let root6 = apply(&mut tree, &mut hasher, H, &leaves6);
    let prev = blocks.last().expect("previous").hash_for_network(NET);
    blocks.push(block_at(H, prev, root6, AgcBlockBody { coinbase: Some(cb6), payments, ..Default::default() }));
    let payer_keys = keys[..3].to_vec();
    Fixture { blocks, prefix, leaves_by_height, matured, alt_payment, payer_notes, payer_keys, roots }
}

fn block6() -> &'static AgcBlock {
    &fixture().blocks[H as usize]
}

// ---- row: Round trip -------------------------------------------------------------------------------------------

#[test]
fn agc_block_round_trip_is_byte_identical_with_a_stable_hash_and_stable_transaction_ids() {
    for block in &fixture().blocks {
        let bytes = block.to_bytes().expect("encode");
        let back = AgcBlock::from_bytes(&bytes).expect("decode");
        assert_eq!(back.to_bytes().expect("re-encode"), bytes, "height {}: encode, decode, encode", block.header.height);
        assert_eq!(back.hash_for_network(NET), block.hash_for_network(NET), "the block hash");
        assert_eq!(back.header, block.header);
        assert_eq!(back.body.coinbase, block.body.coinbase);
        assert_eq!(
            back.body.transaction_ids_for_network(NET).expect("ids"),
            block.body.transaction_ids_for_network(NET).expect("ids"),
            "every transaction id"
        );
    }
    let b = block6();
    let bytes = b.to_bytes().expect("encode");
    // The size is exactly what the layout says: the header, the coinbase, a count, three payments (each as long as ITS flag says: Story 24.7a, 751 B, or
    // 1,551 B behind flag 1 with the 800 B trailer; the fixture has two of the first and one of the second), and the (here empty) extension lists' counts.
    let header_len = borsh::to_vec(&b.header).expect("header").len();
    assert_eq!(bytes.len(), header_len + 64 + 4 + 2 * PAIR_WIRE_LEN + PAIR_FIRST_WIRE_LEN + EMPTY_LISTS_WIRE_BYTES + TWO_INPUT_COUNT_BYTES);
    assert_eq!((PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN, PAIR_STATEMENT_LEN), (751, 1_551, 239), "D-904: 239 B of statement, 751 B a payment, 1,551 B with the trailer");
    assert_eq!(PAIR_FIRST_WIRE_LEN - PAIR_WIRE_LEN, PAIR_TRAILER_LEN, "the trailer is 800 B");
    assert_eq!(b.body.payments.iter().map(|p| p.flag()).collect::<Vec<_>>(), vec![0, 1, 0], "the fixture carries both shapes");
    // Each transaction id is over the compressed canonical bytes (H-7): distinct per payment, stable, not the nullifier.
    let ids = b.body.transaction_ids_for_network(NET).expect("ids");
    assert_eq!(ids.len(), 3);
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
    assert_eq!(ids[0], b.body.payments[0].transaction_id_for_network(NET).expect("id"));
    assert_ne!(ids[0].as_slice(), b.body.payments[0].nullifier.as_slice());
    assert_eq!(ids[1], b.body.payments[1].transaction_id_for_network(NET).expect("id"), "the flag-1 payment too");
    // ...and different on another network.
    assert_ne!(ids[0], b.body.payments[0].transaction_id_for_network(Network::TestNet).expect("id"));
}

#[test]
fn agc_block_hash_covers_every_header_field_and_the_network() {
    let base = block6().header.clone();
    let h = base.hash_for_network(NET);
    let mut variants = Vec::new();
    let mut v = base.clone();
    v.version += 1;
    variants.push(v);
    let mut v = base.clone();
    v.height += 1;
    variants.push(v);
    let mut v = base.clone();
    v.prev_hash = FixedHash::from([9u8; 32]);
    variants.push(v);
    let mut v = base.clone();
    v.timestamp = EpochTime::from(1);
    variants.push(v);
    let mut v = base.clone();
    v.note_root[31] ^= 1;
    variants.push(v);
    let mut v = base.clone();
    v.body_root = FixedHash::from([7u8; 32]);
    variants.push(v);
    let mut v = base.clone();
    v.nonce += 1;
    variants.push(v);
    let mut v = base.clone();
    v.pow.pow_data = tari_transaction_components::tari_proof_of_work::PowData::from_bytes_truncate(b"other");
    variants.push(v);
    for (i, v) in variants.iter().enumerate() {
        assert_ne!(v.hash_for_network(NET), h, "header variant {i} must change the block hash");
    }
    assert_ne!(base.hash_for_network(Network::MainNet), h, "the network byte is in the hash");
    // The mining hash leaves out exactly the proof of work and the nonce, so mining can vary them.
    let mut m = base.clone();
    m.nonce += 1;
    m.pow.pow_data = tari_transaction_components::tari_proof_of_work::PowData::from_bytes_truncate(b"other");
    assert_eq!(m.mining_hash_for_network(NET), base.mining_hash_for_network(NET));
    assert_ne!(base.mining_hash_for_network(NET), h);
}

// ---- row: Coinbase derivation ----------------------------------------------------------------------------------

#[test]
fn agc_block_coinbase_note_is_derived_as_the_tagged_poseidon2_of_the_circuits_note() {
    let mut hasher = Poseidon2::new().expect("bb");
    let mut bb = Bb::new();
    let (_, pk) = pk_of(&mut bb, 5);
    let tag = [0xAB; TAG_FIELD_LEN];
    // Heights across an epoch boundary (`BLOCKS_PER_EPOCH`: 43,200 since Story 1.25, 21,600 at 120 s): `stamp = epoch_at_height(height)`, `r = height`.
    let epoch = phase1_math::BLOCKS_PER_EPOCH;
    for height in [1u64, epoch - 1, epoch, epoch + 1, 3 * epoch + 5, u64::from(u32::MAX)] {
        let note = derive_coinbase_note(&mut hasher, &pk, &tag, u128::from(AMOUNT), height, phase1_math::BLOCKS_PER_EPOCH).expect("derive");
        assert_eq!(note.height, height);
        assert_eq!(note.r, poseidon2::from_u64(height), "r = height");
        assert_eq!(note.stamp, phase1_math::epoch_at_height(height), "stamp = epoch_at_height");
        assert_eq!(note.amount, AMOUNT);
        // The circuit's `note` role, computed by the harness's own `Bb` (never by this module's code).
        assert_eq!(note.commitment, bb.note(&pk, AMOUNT, &note.r, note.stamp), "height {height}");
        assert_eq!(note.leaf(), NoteLeaf { commitment: note.commitment, tag_field: tag });
    }
    // Story 8.7a: at a short epoch the stamp is the network's epoch, asserted against literals, and the commitment follows it. A
    // call site that swapped `height` and `blocks_per_epoch` (both `u64`) or passed mainnet's length would fail here.
    for (height, stamp) in [(9u64, 0u32), (10, 1), (11, 1), (25, 2)] {
        let note = derive_coinbase_note(&mut hasher, &pk, &tag, u128::from(AMOUNT), height, 10).expect("derive");
        assert_eq!(note.stamp, stamp, "height {height} at a 10-block epoch");
        assert_eq!(note.commitment, bb.note(&pk, AMOUNT, &note.r, stamp), "height {height}");
    }
    let short = derive_coinbase_note(&mut hasher, &pk, &tag, u128::from(AMOUNT), 25, 10).expect("derive");
    let main = derive_coinbase_note(&mut hasher, &pk, &tag, u128::from(AMOUNT), 25, phase1_math::BLOCKS_PER_EPOCH).expect("derive");
    assert_ne!(short.commitment, main.commitment, "the epoch length reaches the commitment");
    // Two coinbases can never share a commitment: `r` differs by block, whatever the key and amount.
    let a = derive_coinbase_note(&mut hasher, &pk, &tag, u128::from(AMOUNT), 10, phase1_math::BLOCKS_PER_EPOCH).expect("derive");
    let b = derive_coinbase_note(&mut hasher, &pk, &tag, u128::from(AMOUNT), 11, phase1_math::BLOCKS_PER_EPOCH).expect("derive");
    assert_ne!(a.commitment, b.commitment);
    // Refusals, by name: an amount a note cannot hold, and a `pk` that is not a field element.
    assert!(matches!(
        derive_coinbase_note(&mut hasher, &pk, &tag, u128::from(u64::MAX) + 1, 10, phase1_math::BLOCKS_PER_EPOCH),
        Err(NoteDeriveError::Block(AgcBlockError::CoinbaseAmountTooLarge { amount })) if amount == u128::from(u64::MAX) + 1
    ));
    assert!(derive_coinbase_note(&mut hasher, &pk, &tag, u128::from(u64::MAX), 10, phase1_math::BLOCKS_PER_EPOCH).is_ok());
    assert!(matches!(
        derive_coinbase_note(&mut hasher, &BN254_FR_MODULUS_BE, &tag, 1, 10, phase1_math::BLOCKS_PER_EPOCH),
        Err(NoteDeriveError::Block(AgcBlockError::CoinbaseNonCanonicalPk))
    ));
}

/// Story 14.8: renamed from `agc_block_a_real_spend_proof_accepts_the_note_the_node_derived` (it runs on the stand-in, so it is no longer a
/// real-proof test; the register says where the real-circuit property moved).
#[test]
fn agc_block_a_spend_of_the_note_the_node_derived_passes_the_validator_on_the_standin() {
    // The fixture builds three spends of node-derived coinbase notes against the node's own tree; the validator below checks their
    // statements (root in the window, nullifier unspent, the ten words) with the stand-in in place of the proof check.
    let fx = fixture();
    let mut v = PaymentValidator::standin();
    let (roots, nulls) = state_before(fx, H);
    for (i, p) in block6().body.payments.iter().enumerate() {
        assert_eq!(v.validate(p, H, &roots, &nulls), Ok(()), "payment {i} spends a note the node derived");
    }
    // The three spent notes are exactly the coinbase notes of blocks 1, 2 and 3.
    for (i, n) in fx.payer_notes.iter().enumerate() {
        assert_eq!(n.height, i as u64 + 1);
    }
}

/// ⭐ **Story 2.19 (D-127 §1): the note a stage RELEASE created is an ordinary note.** The note is derived by the node's
/// `derive_release_note` from public data only (`C`, the checkpoint, the payee's `pk`, `due`, the epoch), checked against the note hash
/// of its opening, placed in a real note tree, and spent; the validator checks the spend's statement with the stand-in in place of the proof
/// check. Story 14.8: renamed from `agc_block_a_real_spend_proof_accepts_the_note_a_release_created`. The node's tests cannot prove, and the
/// note hash here is the node's own Poseidon2, so this is no longer a second implementation; that the PLONK circuit spends a release note is
/// `wallet/tests/public_notes.rs::the_wallet_spends_a_coinbase_a_foundation_and_a_release_note_its_scan_found` (the `prover` CI job).
#[test]
fn agc_block_the_note_a_release_created_is_its_openings_note_and_passes_the_validator_on_the_standin() {
    let mut hasher = Poseidon2::new().expect("the hasher");
    let mut bb = Bb::new();
    let (sk, pk) = pk_of(&mut bb, 777);
    let c = poseidon2::from_u64(0xC0DE);
    let (bps, due, stamp) = (2500u16, 2_500_000_000u128, 0u32);
    let leaf = derive_release_note(&mut hasher, &c, bps, &pk, due, stamp).expect("derive");

    // The opening a wallet rebuilds from the block: the blinding from `C` and the checkpoint, then the note hash of that opening.
    let r = hasher.sponge(&[poseidon2::tag("AGC/v1/release-note"), c, poseidon2::from_u64(u64::from(bps))]).expect("r");
    let amount = u64::try_from(due).unwrap();
    let commitment = bb.note(&pk, amount, &r, stamp);
    assert_eq!(commitment, leaf.commitment, "the node's note is the circuit's note of (payee, due, r, stamp)");
    assert_ne!(commitment, bb.note(&pk, amount + 1, &r, stamp), "the amount is bound");
    assert_eq!(leaf.tag_field, [0u8; TAG_FIELD_LEN]);

    // A real tree: the genesis (the network's first leaf at index 0), then a block of three filler leaves and the release's note at index 4.
    let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), TREE_DEPTH, &mut hasher).expect("tree");
    let root0 = apply(&mut tree, &mut hasher, 0, &[NoteLeaf { commitment: crate::blocks::genesis_block::network_leaf(NET), tag_field: [0u8; 32] }]);
    let filler: Vec<NoteLeaf> = (1..=3u64).map(|i| NoteLeaf { commitment: poseidon2::from_u64(900 + i), tag_field: [i as u8; TAG_FIELD_LEN] }).collect();
    let mut leaves = filler;
    leaves.push(leaf);
    let root1 = apply(&mut tree, &mut hasher, 1, &leaves);
    let path = tree.path(4).expect("path");

    // The release note spent as an ordinary note, in the epoch it was stamped, paying 1 AGC away and the rest back.
    let note = CoinbaseNote { height: 0, pk, amount, r, stamp, commitment, tag_field: leaf.tag_field };
    let spend = spend_of_coinbase(&mut bb, false, sk, &note, 4, path, root1, 0, 1_000_000_000, 4_242);
    let proved = circuit().prove("release_note", &spend, EVM).expect("the release's note is spendable by the existing circuit");
    let payment = payment_of(&spend, &proved);
    let mut roots = RootWindow::in_memory();
    roots.push(0, root0).expect("push");
    roots.push(1, root1).expect("push");
    let mut v = PaymentValidator::standin();
    assert_eq!(v.validate(&payment, 2, &roots, &NullifierSet::in_memory()), Ok(()), "the validator accepts the spend's statement (stand-in proof check)");
}

/// The root window and nullifier set a receiver holds at `height`: the roots of heights `0..height`.
fn state_before(fx: &Fixture, height: u64) -> (RootWindow, NullifierSet) {
    let mut roots = RootWindow::in_memory();
    for h in 0..height {
        roots.push(h, fx.roots[h as usize]).expect("push");
    }
    (roots, NullifierSet::in_memory())
}

// ---- rows: Coinbase tamper, Coinbase shape ---------------------------------------------------------------------

#[test]
fn agc_block_swapping_the_coinbase_pk_or_tag_field_breaks_the_body_root() {
    let b = block6();
    assert_eq!(b.check_body_root_for_network(NET), Ok(()));
    let real = b.body.coinbase.expect("coinbase");
    for (what, mut swapped) in [("pk", real), ("tag_field", real)] {
        if what == "pk" {
            swapped.pk[31] ^= 1;
        } else {
            swapped.tag_field[0] ^= 1;
        }
        let mut t = b.clone();
        t.body.coinbase = Some(swapped);
        assert_ne!(t.body.body_root_for_network(NET, 0).expect("root"), b.header.body_root, "swapped {what}");
        assert_eq!(t.check_body_root_for_network(NET), Err(AgcBlockError::BodyRootMismatch), "swapped {what}");
    }
    // ...and a coinbase that is a different miner's whole, as a relay peer stealing the reward would substitute.
    let mut thief = b.clone();
    thief.body.coinbase = Some(CoinbaseOutput::new([1u8; 32], [2u8; TAG_FIELD_LEN]).expect("canonical"));
    assert_eq!(thief.check_body_root_for_network(NET), Err(AgcBlockError::BodyRootMismatch));
    // Nothing else changed: the block hash, the proof of work and `note_root` are untouched by the swap (block 6's
    // coinbase note enters the tree only M blocks later), so only `body_root` can catch it.
    assert_eq!(thief.hash_for_network(NET), b.hash_for_network(NET));
    assert_eq!(thief.header.note_root, b.header.note_root);
    // The body root is not the root of nothing: dropping the coinbase is caught too.
    let mut none = b.clone();
    none.body.coinbase = None;
    assert_eq!(none.check_body_root_for_network(NET), Err(AgcBlockError::BodyRootMismatch));
    // The presence of a coinbase and the network are both in it.
    let with = body_root_for_network(NET, 0, Some(&real), &[]).expect("root");
    assert_ne!(body_root_for_network(NET, 0, None, &[]).expect("root"), with);
    assert_ne!(body_root_for_network(Network::TestNet, 0, Some(&real), &[]).expect("root"), with);
}

#[test]
fn agc_block_coinbase_shape_two_outputs_a_non_canonical_pk_and_a_short_tag_field_are_rejected_by_name() {
    let good_pk = [1u8; 32];
    let good_tag = [2u8; 32];
    assert!(CoinbaseOutput::from_slices(&good_pk, &good_tag).is_ok());
    // A non-canonical pk: the modulus itself, one above it, and all ones.
    let mut above = BN254_FR_MODULUS_BE;
    above[31] += 1;
    for pk in [BN254_FR_MODULUS_BE, above, [0xFF; 32]] {
        assert_eq!(CoinbaseOutput::from_slices(&pk, &good_tag), Err(AgcBlockError::CoinbaseNonCanonicalPk));
    }
    // One below the modulus is the largest canonical value.
    let mut below = BN254_FR_MODULUS_BE;
    below[31] -= 1;
    assert!(CoinbaseOutput::from_slices(&below, &good_tag).is_ok());
    // A short (or long) tag field, and a pk of the wrong length.
    for len in [0usize, 31, 33, 64] {
        assert_eq!(
            CoinbaseOutput::from_slices(&good_pk, &vec![0u8; len]),
            Err(AgcBlockError::CoinbaseFieldLength { field: "tag_field", expected: 32, found: len })
        );
    }
    assert_eq!(
        CoinbaseOutput::from_slices(&good_pk[..31], &good_tag),
        Err(AgcBlockError::CoinbaseFieldLength { field: "pk", expected: 32, found: 31 })
    );

    // Two outputs, through the message a peer sends: refused by count, whatever the outputs are.
    let one = crate::proto::types::AgcCoinbaseOutput { pk: good_pk.to_vec(), tag_field: good_tag.to_vec() };
    let mut msg = crate::proto::core::AgcBlock::try_from(block6()).expect("to message");
    let body = msg.body.as_mut().expect("body");
    body.coinbase = vec![one.clone(), one.clone()];
    assert_eq!(AgcBlock::try_from(msg.clone()).err(), Some(AgcBlockError::CoinbaseOutputCount { found: 2 }));
    // A non-canonical pk and a short tag field through the same message, by name.
    let body = msg.body.as_mut().expect("body");
    body.coinbase = vec![crate::proto::types::AgcCoinbaseOutput { pk: BN254_FR_MODULUS_BE.to_vec(), tag_field: good_tag.to_vec() }];
    assert_eq!(AgcBlock::try_from(msg.clone()).err(), Some(AgcBlockError::CoinbaseNonCanonicalPk));
    let body = msg.body.as_mut().expect("body");
    body.coinbase = vec![crate::proto::types::AgcCoinbaseOutput { pk: good_pk.to_vec(), tag_field: good_tag[..31].to_vec() }];
    assert_eq!(
        AgcBlock::try_from(msg.clone()).err(),
        Some(AgcBlockError::CoinbaseFieldLength { field: "tag_field", expected: 32, found: 31 })
    );
    // No coinbase above the genesis, and one in the genesis.
    let body = msg.body.as_mut().expect("body");
    body.coinbase = Vec::new();
    assert_eq!(AgcBlock::try_from(msg).err(), Some(AgcBlockError::CoinbasePlacement { height: H, present: false }));
    let mut genesis = get_agc_genesis_block(NET);
    genesis.body.coinbase = Some(CoinbaseOutput::new(good_pk, good_tag).expect("canonical"));
    assert_eq!(genesis.check_shape(), Err(AgcBlockError::CoinbasePlacement { height: 0, present: true }));
    assert!(genesis.to_bytes().is_err(), "a genesis with a coinbase cannot be encoded either");

    // The same three through the canonical bytes: a non-canonical pk is refused before any payment is decoded.
    let mut bytes = block6().to_bytes().expect("encode");
    let header_len = borsh::to_vec(&block6().header).expect("header").len();
    bytes[header_len..header_len + 32].copy_from_slice(&BN254_FR_MODULUS_BE);
    assert_eq!(AgcBlock::from_bytes(&bytes).err(), Some(AgcBlockError::CoinbaseNonCanonicalPk));
    // A short tag field shifts every later byte, so the count no longer fits the payments: named, never accepted.
    let mut short = block6().to_bytes().expect("encode");
    short.remove(header_len + 40);
    // Which count the shifted bytes are read as depends on the tag bytes (they derive from the chain's genesis, so a genesis move, Story 17.23, changed which
    // refusal fires): either way a NAMED count refusal, never an accepted block.
    assert!(
        matches!(AgcBlock::from_bytes(&short), Err(AgcBlockError::PaymentCountMismatch { .. } | AgcBlockError::ListCountMismatch { .. })),
        "a short tag field is refused by a named count error: {:?}",
        AgcBlock::from_bytes(&short).err()
    );
}

// ---- row: Non-canonical proof ----------------------------------------------------------------------------------

/// The wire bytes of a real payment of shape FLAG 0 (payment 0 of block 6: 751 B), and the offset of its proof (the statement's 239 B).
fn real_wire() -> (Vec<u8>, usize) {
    (block6().body.payments[0].to_wire_bytes().expect("encode"), PAIR_STATEMENT_LEN)
}

/// Story 24.7a: the wire bytes of a real payment of shape FLAG 1 (payment 1 of block 6: 1,551 B, the 800 B trailer between the statement and the proof), and
/// the offset of its proof (the statement's 1,039 B).
fn real_wire_first() -> (Vec<u8>, usize) {
    (block6().body.payments[1].to_wire_bytes().expect("encode"), PAIR_STATEMENT_LEN + PAIR_TRAILER_LEN)
}

fn decode_err(bytes: &[u8]) -> agc_plonk_verifier::Error {
    match PaymentTransaction::from_wire_bytes(bytes) {
        Err(WireError::Proof(r)) => r,
        other => panic!("expected the codec's own named reason, got {other:?}"),
    }
}

/// Story 14.8: every refusal of the strict proof codec (`agc_plonk_verifier::Proof::from_bytes`, Story 14.5), reached through the payment's wire decode and each named.
/// (This was the D-33 codec's `StrayFlagBits`, `XNotReduced`, `NotOnCurve`, `InfinitySignSet`, `ScalarNotReduced` and `WrongLength`; the rows are the new codec's.)
#[test]
fn agc_block_a_non_canonical_proof_is_rejected_at_decode_with_the_codecs_own_named_reason() {
    // Both shapes: the proof's own codec is the same behind flag 0 and behind flag 1; only its offset moves (by the 800 B trailer).
    for (wire, at) in [real_wire(), real_wire_first()] {
        every_proof_codec_refusal_by_name(&wire, at);
    }
}

fn every_proof_codec_refusal_by_name(wire: &[u8], at: usize) {
    use agc_plonk_verifier::Error as E;
    assert!(PaymentTransaction::from_wire_bytes(wire).is_ok(), "control: the payment decodes");
    assert_eq!(wire.len() - at, 512, "the proof is the last 512 B");

    // Flag bits 00: gnark's uncompressed form, not a legal compressed point.
    let mut w = wire.to_vec();
    w[at] &= 0x3F;
    assert_eq!(decode_err(&w), E::PointUncompressed { slot: "LRO[0]" });

    // x >= p: the base-field modulus itself in the first point's word (flag bits kept).
    let p: [u8; 32] = [
        0x30, 0x64, 0x4e, 0x72, 0xe1, 0x31, 0xa0, 0x29, 0xb8, 0x50, 0x45, 0xb6, 0x81, 0x81, 0x58, 0x5d, 0x97, 0x81, 0x6a,
        0x91, 0x68, 0x71, 0xca, 0x8d, 0x3c, 0x20, 0x8c, 0x16, 0xd8, 0x7c, 0xfd, 0x47,
    ];
    let mut w = wire.to_vec();
    w[at..at + 32].copy_from_slice(&p);
    w[at] |= 0x80;
    assert_eq!(decode_err(&w), E::PointXNotCanonical { slot: "LRO[0]" });

    // Off the curve: the first x whose x^3 + 3 is not a square. Found by asking the codec itself.
    let mut found = None;
    for x in 2u64..200 {
        let mut w = wire.to_vec();
        w[at..at + 32].fill(0);
        w[at + 24..at + 32].copy_from_slice(&x.to_be_bytes());
        w[at] |= 0x80;
        if let Err(WireError::Proof(E::PointNotOnCurve { slot: "LRO[0]" })) = PaymentTransaction::from_wire_bytes(&w) {
            found = Some(x);
            break;
        }
    }
    assert!(found.is_some(), "some small x is off the curve, and the codec names it");

    // The identity (flag bits 01): refused in every slot of a proof.
    let mut w = wire.to_vec();
    w[at..at + 32].fill(0);
    w[at] = 0x40;
    assert_eq!(decode_err(&w), E::PointIdentity { slot: "LRO[0]" });

    // A scalar word >= r: the first scalar slot is at proof offset 256.
    let mut w = wire.to_vec();
    let scalar_at = at + 256;
    w[scalar_at..scalar_at + 32].copy_from_slice(&BN254_FR_MODULUS_BE);
    assert!(matches!(decode_err(&w), E::ScalarNotCanonical { .. }));
}

/// Story 24.7a: the decode is by EXACT LENGTH, and the length is the flag's (D-813 item 4): 751 B behind flag 0, 1,551 B behind flag 1, and nothing else.
/// (Rewritten from the 778 B `WrongLength`: the old UltraHonk and 778 B lengths are refused by the new rule.)
#[test]
fn agc_block_a_payment_of_the_wrong_length_is_refused_by_the_length_its_flag_implies() {
    let (wire, _) = real_wire();
    let (first, _) = real_wire_first();
    assert_eq!((wire.len(), first.len()), (PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN));
    // Flag 0: one byte short, one byte long, the statement alone.
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&wire[..wire.len() - 1]).err(),
        Some(WireError::WrongLength { expected: PAIR_WIRE_LEN, found: PAIR_WIRE_LEN - 1 })
    );
    let mut long = wire.clone();
    long.push(0);
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&long).err(),
        Some(WireError::WrongLength { expected: PAIR_WIRE_LEN, found: PAIR_WIRE_LEN + 1 })
    );
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&wire[..PAIR_STATEMENT_LEN]).err(),
        Some(WireError::WrongLength { expected: PAIR_WIRE_LEN, found: PAIR_STATEMENT_LEN })
    );
    // Flag 1: the same, with the trailer's 800 B in the length.
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&first[..first.len() - 1]).err(),
        Some(WireError::WrongLength { expected: PAIR_FIRST_WIRE_LEN, found: PAIR_FIRST_WIRE_LEN - 1 })
    );
    let mut long = first.clone();
    long.push(0);
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&long).err(),
        Some(WireError::WrongLength { expected: PAIR_FIRST_WIRE_LEN, found: PAIR_FIRST_WIRE_LEN + 1 })
    );
    // A flag-1 payment with its trailer cut out is 751 B with a flag that says 1,551: refused by its own flag. A flag-0 payment padded to 1,551 B likewise.
    let mut cut = first.clone();
    cut.drain(PAIR_STATEMENT_LEN..PAIR_STATEMENT_LEN + PAIR_TRAILER_LEN);
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&cut).err(),
        Some(WireError::WrongLength { expected: PAIR_FIRST_WIRE_LEN, found: PAIR_WIRE_LEN })
    );
    let mut padded = wire.clone();
    padded.splice(PAIR_STATEMENT_LEN..PAIR_STATEMENT_LEN, vec![0u8; PAIR_TRAILER_LEN]);
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&padded).err(),
        Some(WireError::WrongLength { expected: PAIR_WIRE_LEN, found: PAIR_FIRST_WIRE_LEN }),
        "the flag says 0, so 800 more bytes are not a trailer"
    );
    // The flag is 0 or 1: any other value is named, and a payment too short to reach the flag names that.
    let mut bad_flag = wire.clone();
    bad_flag[150] = 2;
    assert_eq!(PaymentTransaction::from_wire_bytes(&bad_flag).err(), Some(WireError::BadFlag { flag: 2 }));
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&wire[..100]).err(),
        Some(WireError::NoFlag { flag_at: 150, found: 100 })
    );
    // The old payments are refused by length: the 778 B PLONK payment (flag byte then the old statement's bytes) and the 6,920 B UltraHonk one.
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&vec![0u8; 778]).err(),
        Some(WireError::WrongLength { expected: PAIR_WIRE_LEN, found: 778 }),
        "the old 778 B payment is refused by length"
    );
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&vec![1u8; 6_920]).err(),
        Some(WireError::WrongLength { expected: PAIR_FIRST_WIRE_LEN, found: 6_920 }),
        "the old UltraHonk payment is refused by length"
    );
}

#[test]
fn agc_block_the_proof_is_checked_before_anything_else_in_a_transaction() {
    // Both shapes: behind flag 0 and behind flag 1 (the trailer sits between the statement and the proof).
    for (wire, at) in [real_wire(), real_wire_first()] {
        // A transaction that is wrong in two ways: a `root` at the field modulus AND a stray flag bit in its proof. The
        // proof's reason is the one returned, "before anything else".
        let mut w = wire.clone();
        w[..32].copy_from_slice(&BN254_FR_MODULUS_BE);
        w[at] &= 0x3F;
        assert_eq!(decode_err(&w), agc_plonk_verifier::Error::PointUncompressed { slot: "LRO[0]" });
        // With a good proof, the field element is what is refused, and named by field.
        for (i, name) in ["root", "nullifier", "out0", "out1"].into_iter().enumerate() {
            let mut w = wire.clone();
            w[32 * i..32 * i + 32].copy_from_slice(&BN254_FR_MODULUS_BE);
            assert_eq!(
                PaymentTransaction::from_wire_bytes(&w).err(),
                Some(WireError::NonCanonicalField { field: name }),
                "{name}"
            );
        }
    }
    // The block path: a bad proof in payment 1 (the FLAG-1 payment: 1,551 B, so its proof sits behind its 1,039 B statement) is reported for payment 1, by the
    // codec's own reason; payment 0 (751 B) is read first and is as long as its flag says.
    let mut bytes = block6().to_bytes().expect("encode");
    let header_len = borsh::to_vec(&block6().header).expect("header").len();
    let payment1 = header_len + 64 + 4 + PAIR_WIRE_LEN;
    bytes[payment1 + PAIR_STATEMENT_LEN + PAIR_TRAILER_LEN] &= 0x3F;
    assert_eq!(
        AgcBlock::from_bytes(&bytes).err(),
        Some(AgcBlockError::Payment {
            index: 1,
            source: WireError::Proof(agc_plonk_verifier::Error::PointUncompressed { slot: "LRO[0]" })
        })
    );
}

#[test]
fn agc_block_structural_decode_errors_are_named() {
    let b = block6();
    let bytes = b.to_bytes().expect("encode");
    let header_len = borsh::to_vec(&b.header).expect("header").len();
    // Truncated inside the header, the coinbase, and the payments.
    assert!(matches!(AgcBlock::from_bytes(&bytes[..10]), Err(AgcBlockError::HeaderDecode(_))));
    assert!(matches!(AgcBlock::from_bytes(&bytes[..header_len + 10]), Err(AgcBlockError::Truncated { section: "coinbase", .. })));
    assert!(matches!(
        AgcBlock::from_bytes(&bytes[..header_len + 64 + 2]),
        Err(AgcBlockError::Truncated { section: "payment count", .. })
    ));
    // The last list's count is cut short (Story 2.18: the lists follow the payments; Story 14.8a: the two-input list is the last).
    assert!(matches!(
        AgcBlock::from_bytes(&bytes[..bytes.len() - 1]),
        Err(AgcBlockError::Truncated { section: "two-input count", needed: 4, found: 3 })
    ));
    // Cut inside the payments: the declared count is more than the bytes can hold.
    assert!(matches!(
        AgcBlock::from_bytes(&bytes[..header_len + 64 + 4 + PAIR_WIRE_LEN]),
        Err(AgcBlockError::PaymentCountMismatch { count: 3, each: PAIR_WIRE_LEN, .. })
    ));
    // Story 24.7a: cut after the bytes three SMALLEST payments would take (the count's bound holds), the flag-1 payment 1 is then short of ITS length: named for payment 1.
    assert_eq!(
        AgcBlock::from_bytes(&bytes[..header_len + 64 + 4 + 3 * PAIR_WIRE_LEN]).err(),
        Some(AgcBlockError::Payment {
            index: 1,
            source: WireError::WrongLength { expected: PAIR_FIRST_WIRE_LEN, found: 2 * PAIR_WIRE_LEN }
        })
    );
    // A trailing byte is refused by name: a block has exactly one encoding.
    let mut long = bytes.clone();
    long.push(0);
    assert_eq!(AgcBlock::from_bytes(&long).err(), Some(AgcBlockError::TrailingBytes { found: 1 }));
    // A count that claims fewer payments leaves payment bytes where a list's count should be: refused, never decoded.
    {
        let mut w = bytes.clone();
        let at = header_len + 64;
        w[at..at + 4].copy_from_slice(&2u32.to_le_bytes());
        assert!(AgcBlock::from_bytes(&w).is_err(), "a count of 2 leaves a payment's bytes in the lists' place");
    }
    // Story 24.7a: a count is bounded by the SMALLEST payment (751 B), so five (3,755 B) cannot be backed by the 3,077 B that remain, and is refused
    // without allocating for it; four (3,004 B) can, by the bytes alone, and is then refused when the fourth payment has no flag to read.
    for claimed in [5u32, u32::MAX] {
        let mut w = bytes.clone();
        let at = header_len + 64;
        w[at..at + 4].copy_from_slice(&claimed.to_le_bytes());
        assert!(
            matches!(AgcBlock::from_bytes(&w), Err(AgcBlockError::PaymentCountMismatch { count, each: PAIR_WIRE_LEN, .. }) if count == claimed),
            "a count of {claimed} must be refused without allocating for it"
        );
    }
    {
        let mut w = bytes.clone();
        let at = header_len + 64;
        w[at..at + 4].copy_from_slice(&4u32.to_le_bytes());
        assert!(
            matches!(AgcBlock::from_bytes(&w), Err(AgcBlockError::Payment { index: 3, source: WireError::NoFlag { flag_at: 150, .. } })),
            "{:?}",
            AgcBlock::from_bytes(&w).err()
        );
    }
    // Above the ceiling: refused before anything is parsed.
    let huge = vec![0u8; MAX_BLOCK_BYTES + 1];
    assert_eq!(AgcBlock::from_bytes(&huge).err(), Some(AgcBlockError::TooLarge { found: MAX_BLOCK_BYTES + 1, max: MAX_BLOCK_BYTES }));
    // A block above the genesis needs its coinbase, and the genesis must have none: both by the header's height.
    let mut no_coinbase = b.clone();
    no_coinbase.body.coinbase = None;
    assert_eq!(no_coinbase.to_bytes().err(), Some(AgcBlockError::CoinbasePlacement { height: H, present: false }));
    // A genesis that declares payments is refused by its count, by name, **before a single payment is decoded**: the
    // bytes after the count are a full payment's worth of 0xFF (a proof no codec accepts), so a decoder that looked
    // at the payment first would name the proof instead.
    let genesis_bytes = get_agc_genesis_block(NET).to_bytes().expect("encode");
    // The payment count sits before the three (empty) lists' counts.
    let count_at = genesis_bytes.len() - 4 - EMPTY_LISTS_WIRE_BYTES - TWO_INPUT_COUNT_BYTES;
    let mut with_payment = genesis_bytes.clone();
    with_payment[count_at..count_at + 4].copy_from_slice(&1u32.to_le_bytes());
    with_payment.extend(std::iter::repeat(0xFF).take(PAIR_WIRE_LEN));
    assert_eq!(AgcBlock::from_bytes(&with_payment).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    // Even a count the bytes cannot back is a genesis that is not empty first.
    let mut lying = genesis_bytes.clone();
    lying[count_at..count_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(AgcBlock::from_bytes(&lying).err(), Some(AgcBlockError::GenesisNotEmpty { found: u32::MAX as usize }));
    // An unknown proof-of-work algorithm byte is a header that does not decode, never one that decodes as another.
    let genesis = get_agc_genesis_block(NET);
    let mut w = genesis.to_bytes().expect("encode");
    let algo_at = 2 + 8 + 32 + 8 + 32 + 32; // version, height, prev_hash, timestamp, note_root, body_root
    assert_eq!(w[algo_at], PowAlgorithm::RandomXM as u8);
    w[algo_at] = 200;
    assert!(matches!(AgcBlock::from_bytes(&w), Err(AgcBlockError::HeaderDecode(_))));
}

// ---- rows: Body tamper, Payer re-proves, Proof bytes only ------------------------------------------------------

/// Which of a receiver's three independent checks a tampered block fails. Recording each one separately is the point:
/// a tamper is only *bound* by the header if the check the claim rests on fires.
#[derive(Debug, PartialEq, Eq)]
struct Verdict {
    /// The header's `body_root` is not the body's `body_root` (or the body has none: a payment the layout cannot hold).
    body_root: bool,
    /// The recomputed `note_root` differs from the header's (or the leaves cannot be built).
    note_root: bool,
    /// The first payment the real validator rejects, at height H against the real state, and why. `None`: all verify.
    proof: Option<RejectReason>,
}

impl Verdict {
    const SURVIVED: Verdict = Verdict { body_root: false, note_root: false, proof: None };
    fn caught(&self) -> bool {
        *self != Self::SURVIVED
    }
}

/// Runs a block through the three checks, each on its own.
fn verdict(tampered: &AgcBlock) -> Verdict {
    let fx = fixture();
    let body_root = tampered.check_body_root_for_network(NET).is_err();
    let mut hasher = Poseidon2::new().expect("bb");
    let note_root = match tampered.body.note_leaves_for_network(NET, H, Some(&fx.matured)) {
        Err(_) => true,
        Ok(leaves) => {
            let mut all = fx.prefix.clone();
            all.extend(leaves);
            root_of(&mut hasher, &all) != tampered.header.note_root
        },
    };
    let mut v = PaymentValidator::standin();
    let (roots, nulls) = state_before(fx, H);
    let proof = tampered.body.payments.iter().find_map(|p| v.validate(p, H, &roots, &nulls).err());
    Verdict { body_root, note_root, proof }
}

/// [`verdict`], and **panics if the tamper gets through all three checks**: that is the halt-and-escalate the spec
/// requires ("if any tamper still survives, halt and escalate").
fn attack(tampered: &AgcBlock) -> Verdict {
    let v = verdict(tampered);
    if !v.caught() {
        panic!("A TAMPER SURVIVED all three checks: the header would need a fuller body commitment (D-41; halt and escalate)");
    }
    v
}

fn with_payments(f: impl FnOnce(&mut Vec<PaymentTransaction>)) -> AgcBlock {
    let mut t = block6().clone();
    f(&mut t.body.payments);
    t
}

/// Caught by the header twice over: by `body_root` and, because the leaves changed, by `note_root`.
fn assert_caught_by_body_root_and_note_root(t: &AgcBlock, what: &str) {
    let v = attack(t);
    assert!(v.body_root && v.note_root, "{what}: {v:?}");
}

/// **Story 14.8's size measurement, on a block (Story 24.7a: the pair-key sizes):** a payment is 751 B on the wire behind flag 0 and 1,551 B behind flag 1 (the
/// 800 B handshake trailer), and a block of N payments is the framing plus the sum of THEIR lengths (no per-payment length prefix: a payment is as long as its
/// flag says). Measured on the encoded bytes of the fixture block (flags 0, 1, 0) with 0 to 3 of its payments.
#[test]
fn agc_block_a_block_of_n_payments_is_the_framing_plus_each_payments_own_length() {
    let b = block6();
    let framing = with_payments(|p| p.clear()).to_bytes().expect("encode").len();
    let mut sum = 0usize;
    for n in 0..=b.body.payments.len() {
        let t = with_payments(|p| p.truncate(n));
        let bytes = t.to_bytes().expect("encode");
        assert_eq!(bytes.len(), framing + sum, "{n} payments: the framing plus their own lengths");
        assert_eq!(t.encoded_len().expect("len"), bytes.len(), "the weight is the encoded length");
        if let Some(p) = b.body.payments.get(n) {
            sum += p.to_wire_bytes().expect("wire").len();
        }
    }
    assert_eq!(b.body.payments[0].to_wire_bytes().expect("wire").len(), PAIR_WIRE_LEN);
    assert_eq!(b.body.payments[1].to_wire_bytes().expect("wire").len(), PAIR_FIRST_WIRE_LEN);
    assert_eq!(framing, b.to_bytes().expect("encode").len() - (2 * PAIR_WIRE_LEN + PAIR_FIRST_WIRE_LEN));
}

#[test]
fn agc_block_the_untampered_block_survives_all_three_checks_so_the_attack_harness_can_tell() {
    // The control: the real block passes the body root, the note root and every proof. `attack` panics on a survivor,
    // so the honest block must be shown to be one, or every "caught" below would be vacuous.
    let fx = fixture();
    let b = block6();
    assert_eq!(verdict(b), Verdict::SURVIVED);
    assert_eq!(b.check_body_root_for_network(NET), Ok(()));
    let mut hasher = Poseidon2::new().expect("bb");
    let leaves = b.body.note_leaves_for_network(NET, H, Some(&fx.matured)).expect("leaves");
    let mut all = fx.prefix.clone();
    all.extend(leaves.clone());
    assert_eq!(root_of(&mut hasher, &all), b.header.note_root);
    // The consensus order: the matured coinbase of block H - M first, then out0 and out1 of each
    // payment in body order, and the leaves are one per output (1 + 3 * 2).
    assert_eq!(leaves.len(), 7);
    assert_eq!(leaves[0], fx.matured.leaf());
    assert_eq!(fx.matured.height, H - maturity());
    for (i, p) in b.body.payments.iter().enumerate() {
        assert_eq!(leaves[1 + 2 * i].commitment, p.out0);
        assert_eq!(leaves[1 + 2 * i].tag_field, tag_field_of(p.carried.tag0), "the leaf's 32 B tag field is the 4 B view tag then zeros");
        assert_eq!(leaves[2 + 2 * i].commitment, p.out1);
        assert_eq!(leaves[2 + 2 * i].tag_field, tag_field_of(p.carried.tag1));
    }
    // ...and a tamper the harness must call caught is called caught.
    assert!(verdict(&with_payments(|p| p.clear())).caught());
}

#[test]
#[should_panic(expected = "A TAMPER SURVIVED")]
fn agc_block_the_attack_harness_panics_on_a_survivor() {
    attack(block6());
}

#[test]
fn agc_block_body_tamper_dropping_reordering_duplicating_or_swapping_a_payment_is_caught_twice() {
    let fx = fixture();
    // Drop: each single payment, and all of them.
    for i in 0..3 {
        assert_caught_by_body_root_and_note_root(&with_payments(|p| drop(p.remove(i))), &format!("drop payment {i}"));
    }
    assert_caught_by_body_root_and_note_root(&with_payments(|p| p.clear()), "drop them all");
    // Reorder: every permutation but the identity.
    for perm in [[1, 0, 2], [0, 2, 1], [2, 1, 0], [1, 2, 0], [2, 0, 1]] {
        let t = with_payments(|p| {
            let old = p.clone();
            for (slot, from) in perm.into_iter().enumerate() {
                p[slot] = old[from].clone();
            }
        });
        assert_caught_by_body_root_and_note_root(&t, &format!("reorder {perm:?}"));
    }
    // Duplicate: a payment twice, in place and at the end.
    assert_caught_by_body_root_and_note_root(&with_payments(|p| p.insert(0, p[0].clone())), "duplicate in place");
    assert_caught_by_body_root_and_note_root(&with_payments(|p| p.push(p[2].clone())), "duplicate at the end");
    // Swap: a different, real, valid payment (of the same note, other outputs) in the middle's place. Every proof
    // verifies, so only the header can catch it.
    let swapped = with_payments(|p| p[1] = fx.alt_payment.clone());
    assert_eq!(attack(&swapped), Verdict { body_root: true, note_root: true, proof: None }, "swap for a valid payment");
    // Swap the two outputs of one payment: the leaves change order, and the proof fails besides.
    let v = attack(&with_payments(|p| {
        let (a, b) = (p[0].out0, p[0].out1);
        p[0].out0 = b;
        p[0].out1 = a;
    }));
    assert!(v.body_root && v.note_root && v.proof == Some(RejectReason::ProofVerificationFailed), "{v:?}");
}

#[test]
fn agc_block_body_tamper_altering_a_public_input_or_a_ciphertext_byte_is_caught_by_body_root_and_the_proof() {
    // None of these changes a leaf, so `note_root` alone would not catch them (it does not fire here). Each is a
    // field of the statement, so `body_root` fires, and the proof, verified against the altered public inputs, fails
    // too: the two defences are independent, and the reasons are the validator's real ones.
    let by_body_root_and_proof = |t: AgcBlock, what: &str| {
        let v = attack(&t);
        assert_eq!(
            v,
            Verdict { body_root: true, note_root: false, proof: Some(RejectReason::ProofVerificationFailed) },
            "{what}"
        );
    };
    by_body_root_and_proof(with_payments(|p| p[1].fee += 1), "a fee raised by one unit");
    by_body_root_and_proof(with_payments(|p| p[1].fee -= 1), "a fee lowered by one unit");
    by_body_root_and_proof(with_payments(|p| p[2].carried.ct0[10] ^= 1), "a ciphertext byte");
    by_body_root_and_proof(with_payments(|p| p[0].carried.ct1[39] ^= 0x80), "the last ciphertext byte");
    // Each view tag (four bytes on the wire, D-904) is bound too.
    by_body_root_and_proof(with_payments(|p| p[0].carried.tag1[0] ^= 1), "the change's view tag");
    by_body_root_and_proof(with_payments(|p| p[1].carried.tag0[3] ^= 1), "the recipient's view tag (its last byte)");
    // Story 24.7a: the handshake trailer of a first payment (flag 1: payment 1 of the fixture) is bound by the statement's digests: its ephemeral key (the first
    // 32 bytes), its ML-KEM ciphertext (the last 768), and its PRESENCE (the flag): a trailer added to a flag-0 payment and one taken from the flag-1 payment.
    by_body_root_and_proof(with_payments(|p| p[1].carried.trailer.as_mut().expect("payment 1 is flag 1")[31] ^= 1), "the trailer's ephemeral key");
    by_body_root_and_proof(with_payments(|p| p[1].carried.trailer.as_mut().expect("payment 1 is flag 1")[799] ^= 1), "the trailer's last byte");
    by_body_root_and_proof(with_payments(|p| p[0].carried.trailer = Some(Box::new([7u8; PAIR_TRAILER_LEN]))), "a trailer added to a flag-0 payment");
    by_body_root_and_proof(with_payments(|p| p[1].carried.trailer = None), "the trailer taken from the flag-1 payment");
    // Every other public input: owed, city, nullifier.
    by_body_root_and_proof(with_payments(|p| p[0].owed += 1), "owed");
    by_body_root_and_proof(with_payments(|p| p[0].city += 1), "city");
    by_body_root_and_proof(with_payments(|p| p[0].nullifier[31] ^= 1), "nullifier");
    // The epoch is checked against the chain before any proof is: a cheaper, distinctly named reason (N-2).
    let v = attack(&with_payments(|p| p[2].epoch += 1));
    assert_eq!(
        v,
        Verdict { body_root: true, note_root: false, proof: Some(RejectReason::WrongEpoch { claimed: 1, expected: 0 }) },
        "epoch"
    );
}

#[test]
fn agc_block_body_tamper_altering_only_a_proof_changes_the_body_root_and_is_caught_by_the_header_and_the_proof() {
    // D-86 (founder, 2026-10-09): the proof bytes are BOUND. This test was named `..._altering_only_a_proof_leaves_the_body_
    // root_and_is_caught_by_the_proof` and asserted `body_root: false` (H-7: "the header does not catch a proof tamper").
    // That sentence stopped being true on purpose: a proof-variant is now a different body, so a different header, so a
    // block needing fresh proof of work. The verifier still rejects the tampered proof too; the header now says so first.
    let only_the_proof = |t: AgcBlock, what: &str, want: RejectReason| {
        assert_eq!(attack(&t), Verdict { body_root: true, note_root: false, proof: Some(want) }, "{what}");
    };
    // A proof moved between payments, and a point's sign bit flipped (it decodes to the negated point).
    only_the_proof(
        with_payments(|p| {
            let a = p[0].proof.clone();
            p[0].proof = p[1].proof.clone();
            p[1].proof = a;
        }),
        "proofs exchanged",
        RejectReason::ProofVerificationFailed,
    );
    // The stand-in verifier ignores the point slots by design (a re-proved proof differs there), so a flipped sign bit is caught by the HEADER alone here; that the
    // REAL verifier refuses every proof bit flip is `validation/payment/tests/story_14_8.rs::every_single_bit_flip_of_a_valid_payment_is_refused`.
    assert_eq!(
        attack(&with_payments(|p| p[2].proof[0] ^= 0x40)),
        Verdict { body_root: true, note_root: false, proof: None },
        "a flipped sign bit"
    );
    // A non-canonical proof is caught even earlier, by the validator's own decode step, by the codec's name.
    let v = attack(&with_payments(|p| p[0].proof[0] &= 0x3F));
    assert!(
        v.body_root
            && !v.note_root
            && matches!(v.proof, Some(RejectReason::ProofDecodeRejected(agc_plonk_verifier::Error::PointUncompressed { .. }))),
        "{v:?}"
    );
}

#[test]
fn agc_block_body_tamper_the_coinbase_is_bound_by_body_root_and_never_by_the_proofs() {
    // The only defence a swapped coinbase has: it changes no leaf (block 6's note enters the tree M blocks later) and
    // no proof, so the note root and every verifier are satisfied, and `body_root` is what refuses it.
    for (what, tweak) in [
        ("pk", (|c: &mut CoinbaseOutput| c.pk[0] ^= 1) as fn(&mut CoinbaseOutput)),
        ("tag_field", |c| c.tag_field[31] ^= 1),
    ] {
        let mut t = block6().clone();
        let mut cb = t.body.coinbase.expect("coinbase");
        tweak(&mut cb);
        t.body.coinbase = Some(cb);
        assert_eq!(attack(&t), Verdict { body_root: true, note_root: false, proof: None }, "{what}");
    }
}

/// Re-proves payment `i` of block 6 with the real prover, **as its payer would**: the same spend (the same seeds, so the
/// same nullifier and the same two outputs), under the root of height `root_height` (any root of the window that holds
/// the note), after `tweak` has changed whatever the payer is free to change. The "proof" is the test-only stand-in's for the new
/// statement, salted by `name` as a real re-proof would differ (Story 14.8: the node's tests cannot prove); the stand-in validator accepts it.
fn reprove(
    i: usize,
    root_height: usize,
    name: &str,
    tweak: impl FnOnce(&mut Bb, &mut Spend),
) -> PaymentTransaction {
    let fx = fixture();
    let mut hasher = Poseidon2::new().expect("the hasher");
    let mut bb = Bb::new();
    // The tree as it stood at `root_height`, rebuilt from the recorded leaves of each height.
    let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), TREE_DEPTH, &mut hasher).expect("tree");
    for h in 0..=root_height {
        apply(&mut tree, &mut hasher, h as u64, &fx.leaves_by_height[h]);
    }
    let root = fx.roots[root_height];
    assert_eq!(tree.root().expect("root"), root, "the rebuilt tree is the one that was");
    let path = tree.path(i as u64 + 1).expect("the note is in the tree at this height");
    let mut s =
        spend_of_coinbase(&mut bb, i == 1, fx.payer_keys[i], &fx.payer_notes[i], i as u64 + 1, path, root, 0, V, 1_000 + i as u64);
    let original = &block6().body.payments[i];
    assert_eq!(s.stmt.nullifier, original.nullifier, "the same spend");
    assert_eq!(s.stmt.out0, original.out0, "the same outputs");
    assert_eq!(s.stmt.out1, original.out1, "the same outputs");
    assert_eq!(s.wit.carried, original.carried, "the same carried bytes (the same shape)");
    tweak(&mut bb, &mut s);
    let proved = circuit().prove(name, &s, EVM).expect("the payer can prove the spend again");
    payment_of(&s, &proved)
}

/// The variant is a *different statement* of the *same spend*: the header of block 6, untouched, still fits every check
/// but `body_root`. Asserts exactly that, plus what makes it dangerous (one block hash, one proof of work, two bodies).
fn assert_payer_variant_is_bound_by_body_root_alone(variant: PaymentTransaction, what: &str) {
    let original = block6().body.payments[1].clone();
    let t = with_payments(|p| p[1] = variant.clone());
    assert_eq!(t.hash_for_network(NET), block6().hash_for_network(NET), "{what}: one block hash for two bodies");
    assert_eq!(t.header.note_root, block6().header.note_root, "{what}: the leaves, and so note_root, are the same");
    assert_eq!(variant.nullifier, original.nullifier, "{what}: the same spend");
    assert_ne!(
        variant.transaction_id_for_network(NET).expect("id"),
        original.transaction_id_for_network(NET).expect("id"),
        "{what}: a different statement is a different transaction"
    );
    // The real validator accepts the variant, and the recomputed `note_root` matches: before `body_root`, this
    // tamper survived every check. Now `body_root` alone refuses it.
    assert_eq!(attack(&t), Verdict { body_root: true, note_root: false, proof: None }, "{what}");
    assert_eq!(t.check_body_root_for_network(NET), Err(AgcBlockError::BodyRootMismatch), "{what}");
}

#[test]
fn agc_block_payer_reproves_the_same_spend_with_another_city_and_body_root_refuses_it() {
    // The tamper that halted the first attempt: `city` is only range-checked by the circuit and is in no leaf.
    let variant = reprove(1, 5, "city-variant", |_, s| {
        assert_eq!(s.stmt.city, 12345);
        s.stmt.city = 20_000;
    });
    assert_eq!(variant.city, 20_000);
    assert_payer_variant_is_bound_by_body_root_alone(variant, "another city");
}

#[test]
fn agc_block_payer_reproves_the_same_spend_under_another_root_from_the_window_and_body_root_refuses_it() {
    // `root` is any root in the window that holds the note: the note of index 1 is in the tree from height 4 on, so
    // the root of height 4 is as good as the root of height 5.
    let variant = reprove(1, 4, "root-variant", |_, _| {});
    assert_eq!(variant.root, fixture().roots[4]);
    assert_ne!(variant.root, block6().body.payments[1].root);
    assert_payer_variant_is_bound_by_body_root_alone(variant, "another root");
}

#[test]
fn agc_block_payer_reproves_the_same_spend_with_another_consistent_ciphertext_or_tag_field_and_body_root_refuses_it() {
    // "Consistent": the digest the circuit binds is recomputed for the new bytes, so the proof is valid for them.
    let ct = reprove(1, 5, "ct-variant", |_, s| {
        s.wit.carried.ct0[3] ^= 0x01;
    });
    assert_ne!(ct.carried.ct0, block6().body.payments[1].carried.ct0);
    assert_payer_variant_is_bound_by_body_root_alone(ct, "another ciphertext");
    // The tag field, whose first four bytes are the view tag: it is stored beside the leaf but is no part of the root.
    let tag = reprove(1, 5, "tag-variant", |_, s| {
        s.wit.carried.tag1[0] ^= 0x01;
    });
    assert_ne!(tag.carried.tag1, block6().body.payments[1].carried.tag1);
    assert_payer_variant_is_bound_by_body_root_alone(tag, "another tag field");
    // Story 24.7a: the handshake trailer of the first payment (flag 1), consistent with its new digest, is the same kind of variant.
    let trailer = reprove(1, 5, "trailer-variant", |_, s| {
        s.wit.carried.trailer.as_mut().expect("payment 1 is flag 1")[400] ^= 0x01;
    });
    assert_ne!(trailer.carried.trailer, block6().body.payments[1].carried.trailer);
    assert_payer_variant_is_bound_by_body_root_alone(trailer, "another trailer");
    // All three at once, and on the last payment (index 2, whose note is in the tree only from height 5).
    let all = reprove(2, 5, "all-variant", |_, s| {
        s.stmt.city = 3;
        s.wit.carried.ct0[0] ^= 0x80;
    });
    let t = with_payments(|p| p[2] = all);
    assert_eq!(attack(&t), Verdict { body_root: true, note_root: false, proof: None }, "city and ciphertext together");
}

#[test]
fn agc_block_the_same_statement_re_proved_is_a_different_block_and_needs_fresh_proof_of_work() {
    // D-86 (founder, 2026-10-09). This test was `..._re_proved_is_the_same_block_and_only_the_transaction_id_differs` and
    // asserted H-7 as it stood: the proof bytes were outside the header, so a payer could retransmit a block with another
    // valid proof of the same payment at an unchanged block hash. That sentence stopped being true on purpose. A re-proved
    // payment now changes its transaction id, so `body_root`, so the header, so the block hash: the variant needs a fresh
    // proof of work, which is what kills the "change one proof byte and resubmit" speed attack.
    let again = reprove(1, 5, "same-statement-again", |_, _| {});
    let original = block6().body.payments[1].clone();
    // Every statement field is identical...
    assert_eq!(again.to_statement_bytes(), original.to_statement_bytes());
    // ...and only the proof bytes differ (zero-knowledge randomness: every proof of one statement is new).
    assert_ne!(again.proof, original.proof, "a re-proved proof is a different string of bytes");
    let t = with_payments(|p| p[1] = again.clone());
    // The body, and so the root the header must carry, is different...
    assert_ne!(t.body.body_root_for_network(NET, 0).expect("root"), block6().body.body_root_for_network(NET, 0).expect("root"));
    // ...so the unchanged header no longer commits to this body, and a header that does is another block hash.
    assert_eq!(t.check_body_root_for_network(NET), Err(AgcBlockError::BodyRootMismatch));
    let mut rehead = t.clone();
    rehead.header.body_root = t.body.body_root_for_network(NET, 0).expect("root");
    assert_ne!(rehead.hash_for_network(NET), block6().hash_for_network(NET), "a proof-variant is a different block");
    assert_ne!(
        rehead.header.mining_hash_for_network(NET),
        block6().header.mining_hash_for_network(NET),
        "the merge-mining tag moves, so the old proof of work does not carry over"
    );
    // The statement is the same, so consensus state is the same: the real validator accepts it. Only the header objects.
    assert_eq!(verdict(&t), Verdict { body_root: true, note_root: false, proof: None });
    assert_ne!(again.transaction_id_for_network(NET).expect("id"), original.transaction_id_for_network(NET).expect("id"));
    assert_ne!(t.to_bytes().expect("encode"), block6().to_bytes().expect("encode"));
    // The double-spend guard is still the nullifier, which is the same.
    assert_eq!(again.nullifier, original.nullifier);
}

// ---- the leaves, in consensus order ----------------------------------------------------------------------------

#[test]
fn agc_block_note_root_of_the_leaves_equals_an_independent_build() {
    let fx = fixture();
    let mut hasher = Poseidon2::new().expect("bb");
    let leaves = block6().body.note_leaves(H, maturity(), Some(&fx.matured)).expect("leaves");
    let mut all = fx.prefix.clone();
    all.extend(leaves);
    let by_the_tree = root_of(&mut hasher, &all);
    let independently = naive_root(&mut hasher, &all);
    assert_eq!(by_the_tree, independently, "Story 2.5's NoteTree and a from-scratch fold agree");
    assert_eq!(by_the_tree, block6().header.note_root);
    // The root of every earlier height, likewise, from the running tree's own record.
    let mut so_far = vec![fx.prefix[0]];
    assert_eq!(naive_root(&mut hasher, &so_far), fixture().roots[0]);
    for h in 1..H as usize {
        let m = usize::try_from(maturity()).expect("maturity");
        let leaves = fixture().blocks[h].body.note_leaves(h as u64, maturity(), h.checked_sub(m).filter(|b| *b >= 1).map(|b| &fx.payer_notes[b - 1]));
        so_far.extend(leaves.expect("leaves"));
        assert_eq!(naive_root(&mut hasher, &so_far), fixture().roots[h], "height {h}");
    }
}

fn synthetic_payment(n: u8) -> PaymentTransaction {
    PaymentTransaction {
        root: [0; 32],
        nullifier: [n; 32],
        out0: [n + 1; 32],
        out1: [n + 2; 32],
        epoch: 0,
        city: 0,
        fee: 0,
        owed: 0,
        carried: PairCarried { ct0: [0; CT_LEN], tag0: [n + 3; PAIR_TAG_LEN], ct1: [0; CT_LEN], tag1: [n + 4; PAIR_TAG_LEN], trailer: None },
        proof: Vec::new(),
    }
}

/// The 32 B tag field of a leaf made from a payment's 4 B view tag (D-904): the tag in bytes 0..4, zeros after.
fn tag_field_of(tag: [u8; PAIR_TAG_LEN]) -> [u8; 32] {
    let mut f = [0u8; 32];
    f[..PAIR_TAG_LEN].copy_from_slice(&tag);
    f
}

fn synthetic_note(height: u64) -> CoinbaseNote {
    CoinbaseNote {
        height,
        pk: [1; 32],
        amount: 1,
        r: poseidon2::from_u64(height),
        stamp: 0,
        commitment: [height as u8; 32],
        tag_field: [9; 32],
    }
}

#[test]
fn agc_block_leaves_are_the_matured_coinbase_then_each_payments_recipient_then_change() {
    let m = 2;
    let payments = vec![synthetic_payment(10), synthetic_payment(20)];
    // At h = 5: block 3's coinbase matures, first; then out0, out1 of payment 0, then of payment 1.
    let leaves = note_leaves(5, m, Some(&synthetic_note(3)), &payments).expect("leaves");
    let commitments: Vec<Field> = leaves.iter().map(|l| l.commitment).collect();
    assert_eq!(commitments, vec![[3; 32], [11; 32], [12; 32], [21; 32], [22; 32]]);
    assert_eq!(leaves[1].tag_field, tag_field_of([13; PAIR_TAG_LEN]), "the recipient's tag field goes with the recipient's commitment");
    assert_eq!(leaves[2].tag_field, tag_field_of([14; PAIR_TAG_LEN]), "and the change's with the change's");
    assert_eq!(&leaves[1].tag_field[PAIR_TAG_LEN..], &[0u8; 28], "the 4 B tag, then zeros to the 32 B field");
    // No payments: the matured coinbase alone. No matured coinbase and no payments: nothing.
    assert_eq!(note_leaves(5, m, Some(&synthetic_note(3)), &[]).expect("leaves").len(), 1);
    assert_eq!(note_leaves(2, m, None, &[]).expect("leaves").len(), 0);
}

#[test]
fn agc_block_the_matured_coinbase_must_be_exactly_the_note_of_block_h_minus_m() {
    let m = 2;
    // While h < M there is no block h - M; at h = M it is block 0, the genesis, which has no coinbase; from h = M + 1
    // it is block h - M >= 1, which always has one.
    for h in [0u64, 1, 2] {
        assert_eq!(note_leaves(h, m, None, &[]).expect("none").len(), 0, "height {h}");
        assert_eq!(
            note_leaves(h, m, Some(&synthetic_note(1)), &[]),
            Err(AgcBlockError::MaturedCoinbase { height: h, maturity: m, expected: None, given: Some(1) }),
            "height {h}: nothing has matured"
        );
    }
    assert_eq!(note_leaves(3, m, Some(&synthetic_note(1)), &[]).expect("block 1 matures at 3").len(), 1);
    // The wrong block's note, and none at all, are refused by name (a caller must not build a different tree).
    assert_eq!(
        note_leaves(3, m, Some(&synthetic_note(2)), &[]),
        Err(AgcBlockError::MaturedCoinbase { height: 3, maturity: m, expected: Some(1), given: Some(2) })
    );
    assert_eq!(
        note_leaves(9, m, None, &[]),
        Err(AgcBlockError::MaturedCoinbase { height: 9, maturity: m, expected: Some(7), given: None })
    );
    // Block h's own coinbase is appended at h + M, never at h.
    assert_eq!(
        note_leaves(7, m, Some(&synthetic_note(7)), &[]),
        Err(AgcBlockError::MaturedCoinbase { height: 7, maturity: m, expected: Some(5), given: Some(7) })
    );
    // A maturity of 0 would append a block's own coinbase note in the block that mined it: refused, whatever else is right.
    for h in [0u64, 1, 5] {
        assert_eq!(note_leaves(h, 0, None, &[]), Err(AgcBlockError::ZeroMaturity), "height {h}");
        assert_eq!(note_leaves(h, 0, Some(&synthetic_note(h)), &[]), Err(AgcBlockError::ZeroMaturity), "height {h}");
    }
    // The network's maturity is `AGC_COINBASE_MATURITY`, read from the constants and never a ramp (1,440, 6, 2 since Story 1.25; 720 on mainnet at 120 s).
    for (network, m) in [(Network::MainNet, 1_440u64), (Network::TestNet, 6), (Network::LocalNet, 2)] {
        assert_eq!(ConsensusConstants::agc_coinbase_maturity(network), m);
        assert_eq!(note_leaves_for_network(network, m, None, &[]).expect("block 0 has no coinbase").len(), 0, "{network}");
        assert_eq!(
            note_leaves_for_network(network, m + 1, Some(&synthetic_note(1)), &[]).expect("block 1 matures at M + 1").len(),
            1,
            "{network}"
        );
        // Mainnet's inherited ramp would have turned M into 540 at height 5,040: the rule never sees it.
        assert_eq!(
            note_leaves_for_network(network, 5_040 + m, Some(&synthetic_note(5_040)), &[]).expect("still M").len(),
            1,
            "{network}: a block mined at 5,040 matures exactly M later"
        );
    }
    // Story 24.7a P4: removed, the payment tag is a `[u8; 4]` now, so no length can be wrong and `AgcBlockError::PaymentTagLength` is gone (a message's tag of the
    // wrong length is `WireError::BadLength`, refused by `agc_block_proto_conversion_refuses_what_the_binary_decode_refuses`).
}

// ---- row: Genesis ----------------------------------------------------------------------------------------------

#[test]
fn agc_block_genesis_has_the_first_leaf_tree_and_two_builds_give_one_hash() {
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        let a = get_agc_genesis_block(network);
        let b = get_agc_genesis_block(network);
        assert_eq!(a.hash_for_network(network), b.hash_for_network(network), "{network}: two builds, one hash");
        assert_eq!(a.to_bytes().expect("encode"), b.to_bytes().expect("encode"), "{network}: one encoding");
        // Empty: nothing is allocated (FR3), and the body holds no coinbase and no payment.
        assert!(a.body.coinbase.is_none() && a.body.payments.is_empty(), "{network}");
        assert_eq!(a.check_shape(), Ok(()));
        assert_eq!(a.header.height, 0);
        assert_eq!(a.header.prev_hash, FixedHash::zero());
        assert_eq!(a.header.body_root, body_root_for_network(network, 0, None, &[]).expect("the empty body's root"));
        assert_eq!(a.check_body_root_for_network(network), Ok(()));
        // Story 16.38: the note root is the depth-40 root of ONE leaf, the network's own (never the empty tree's `EMPTY_NOTE_ROOT_DEPTH_40`, D-227).
        assert_eq!(a.header.note_root, crate::blocks::genesis_block::genesis_note_root(network), "{network}");
        assert_ne!(a.header.note_root, EMPTY_NOTE_ROOT_DEPTH_40, "{network}: the genesis tree is not empty");
        // It decodes back to itself.
        let back = AgcBlock::from_bytes(&a.to_bytes().expect("encode")).expect("decode");
        assert_eq!(back.hash_for_network(network), a.hash_for_network(network));
        // And its proof-of-work data names its own chain: one is never another's. (Compared as bytes, and hashed
        // under one network, so the network byte in the hasher's tag cannot be what makes them differ.)
        let other = if network == Network::MainNet { Network::TestNet } else { Network::MainNet };
        let theirs = get_agc_genesis_block(other);
        assert_ne!(theirs.header.pow.pow_data, a.header.pow.pow_data, "{network}: its own not-before text");
        let mut swapped = a.header.clone();
        swapped.pow.pow_data = theirs.header.pow.pow_data.clone();
        assert_ne!(swapped.hash_for_network(network), a.hash_for_network(network), "{network}: pow_data is hashed");
    }
}

#[test]
fn agc_block_genesis_note_root_is_the_empty_tree_of_an_independently_built_note_tree() {
    let mut hasher = Poseidon2::new().expect("bb");
    let tree = NoteTree::new(NoteTreeStorage::in_memory(), TREE_DEPTH, &mut hasher).expect("tree");
    assert_eq!(tree.root().expect("root"), tree.zero_hash(40));
    assert_eq!(naive_root(&mut hasher, &[]), EMPTY_NOTE_ROOT_DEPTH_40);
    assert_eq!(root_of(&mut hasher, &[]), EMPTY_NOTE_ROOT_DEPTH_40);
}

/// Story 16.38: the genesis `note_root` of every network is the root of a tree built the way the chain builds it (a `NoteTree`) and the root of a naive
/// level-by-level fold, each holding the network's first leaf alone, at index 0.
#[test]
fn agc_block_genesis_note_root_is_the_one_leaf_tree_of_an_independently_built_note_tree() {
    let mut hasher = Poseidon2::new().expect("bb");
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        let leaf = NoteLeaf { commitment: crate::blocks::genesis_block::network_leaf(network), tag_field: [0u8; 32] };
        let root = get_agc_genesis_block(network).header.note_root;
        assert_eq!(root, root_of(&mut hasher, &[leaf]), "{network}: a NoteTree holding the leaf");
        assert_eq!(root, naive_root(&mut hasher, &[leaf]), "{network}: the naive fold");
    }
}

/// The empty root at depth 40 is pinned by the committed golden hashing record (`poseidon2/golden/hashing-golden.txt`, taken from the pinned reference
/// implementation before the hasher moved in-process, Story 14.3), read at test time, so a change to either is noticed.
#[test]
fn agc_block_genesis_note_root_matches_the_registry_in_the_readme() {
    let golden = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../poseidon2/golden/hashing-golden.txt")).expect("poseidon2/golden/hashing-golden.txt");
    let line = golden.lines().find(|l| l.starts_with("empty40 = ")).expect("the golden record's empty40 line");
    assert!(line.contains(&hex(&EMPTY_NOTE_ROOT_DEPTH_40)), "the golden record says {line}");
}

// ---- row: Flag (Story 2.6u: there is none) -----------------------------------------------------------------

/// Story 2.6u: the note-model flag is gone. The AGC note model is the only model, so no network's serialized constants carry the
/// key, and a test's own vector (`agc_constants`) is the live constants unchanged.
#[test]
fn agc_block_there_is_no_note_model_flag_on_any_network() {
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        let json = serde_json::to_value(ConsensusConstants::for_network(network)).expect("serializes");
        for entry in json.as_array().expect("a vector") {
            assert!(entry.get("agc_note_model").is_none(), "{network}");
        }
    }
    assert_eq!(agc_constants(), ConsensusConstants::for_network(NET));
}

pub(crate) const BLOCK_REACHABILITY_ALLOWED: &[&str] = &[
    // Stories 26.9 and 26.10: the known answers of the genesis manifest. They call the live functions, and the state they open is a
    // memory store that lives for one line; no node is served from it. NAMED BY EXACT FILE.
    "base_layer/core/src/blocks/genesis_kats.rs",
    "base_layer/core/src/proof_of_work/monero_rx/kats.rs",
    "base_layer/core/src/blocks/agc_block/",
    // Story 2.6b: the state that applies these blocks. It is itself reachable from no live path
    // (`agc_state_is_reachable_from_no_live_path` scans for it), so exempting it opens nothing.
    "base_layer/core/src/chain_storage/agc_state/",
    // Story 2.6c: the mempool, relay, template and view tags of the note model. Itself reachable from no live path
    // (`agc_service_is_reachable_from_no_live_path` scans for it), so exempting it opens nothing.
    "base_layer/core/src/agc_service/",
    // Story 8.5 (⛔ DW-199, allowlisted by D-90 §5): the Foundation account table. `derive_foundation_note` names
    // `NoteLeaf`, and this file is reached from `agc_state/` and nowhere else — every other reference to it is a
    // comment or a test. `agc_state` is itself guarded as reachable from no live path, and Story 8.3 had already
    // put this directory in THAT guard's allowlist; it was never added here, which is the whole of DW-199.
    // ⭐ Exempting a file reachable only from an already-guarded module opens nothing — the same argument that
    // admitted `city_counters`, `city_keys`, `awards` and `mint` there.
    // Story 2.6s (DW-239): NARROWED to the one file that names a needle (`foundation/tests.rs` names none).
    "base_layer/core/src/chain_storage/foundation.rs",
    "base_layer/core/src/proto/agc_block.rs",
    "applications/minotari_app_grpc/src/conversions/agc_block.rs",
    // Story 2.6g (D-103): the two AGC block RPCs' handler. It converts a proto message to and from a block at the gRPC boundary,
    // exactly as the conversions above do, and reaches the engine ONLY through the byte-typed `ChainModelDriver` (no AGC type
    // crosses it). It is served only when the driver slot is filled, i.e. always on a live node (Story 2.6u removed the `agc_note_model` flag).
    "applications/agc_node/src/grpc/agc_blocks.rs",
    // Story 16.14 (DW-944): the reachable-method table names the AGC block RPCs as STRINGS (`"SubmitAgcBlock"`), builds no block and imports no type.
    "applications/agc_node/src/surface.rs",
    // Story 3.3c: the two-wallet end-to-end test. A `#[cfg(test)]` module (declared in `grpc/mod.rs` under that attribute), so it is
    // not compiled into any node; it names the block type to read back the blocks a real node kept and to mine on top of them.
    "applications/agc_node/src/grpc/agc_payment_e2e.rs",
    // Story 12.14: the poll hand-off test (a fake peer and a fake chain model). A `#[cfg(test)]` file declared in `lib.rs` under that
    // attribute, so compiled into no node; NAMED BY EXACT FILE, never `agc_peer_sync.rs` (which is live code) or a directory.
    "applications/agc_node/src/agc_peer_sync_handoff_tests.rs",
    // Story 12.15: the sync gate's virtual-time test (a fake peer); `#[cfg(test)]`, compiled into no node, NAMED BY EXACT FILE.
    "applications/agc_node/src/agc_peer_sync_gate_tests.rs",
    // Story 3.3d (D-109), MOVED by Story 4.8 T3: the real-payment example's chain reader, now shared by `agc_pay` and `agc_load` (test tooling).
    // NOT compiled into any node: only `cargo build --examples` builds it; localnet-only and `[CANDIDATE]`; it reaches the engine only through
    // the node's own RPCs and the `.agcblock` files a real node kept, decoded with `AgcBlock::from_bytes` to rebuild the note tree and check
    // every `note_root`. ONE file, not the `examples/` directory (D-109, Heiko and Jean): it replaces the old `examples/agc_pay.rs` entry.
    "applications/agc_node/examples/agc_chain/mod.rs",
    // Story 2.6j (D-105): the peer wire for AGC's chain (`t/agcsync/1`: the server, the header-first synchronizer) and the handler a
    // gossiped block is handed to. They convert the two consensus messages at the wire boundary exactly as the conversions above
    // do, and reach the engine ONLY through the byte-typed `ChainModelDriver` (no AGC state type crosses it). The server answers
    // `not_implemented` and the handler is never built unless the driver slot is filled, i.e. on every live node (the
    // `agc_note_model` flag was removed by Story 2.6u). NARROW on purpose: one directory and one file, no module root.
    "base_layer/core/src/base_node/sync/agc_sync/",
    "base_layer/core/src/base_node/comms_interface/agc_blocks.rs",
    // Story 12.7 / DW-579: the negative-PoW attack rows drive `AgcChainState::apply_block` from an integration test. NAMED BY EXACT FILE, never
    // `base_layer/core/tests/` (D-55 section 4: a directory entry would blind this guard to every future file there;
    // `reachability_allowlists_name_files_never_directories` fails if one is added).
    "base_layer/core/tests/known_attacks.rs",
    // Story 12.24: Vikram's L-17 regression test builds an `AgcBlockHeader` and `AgcHeaderView` to feed hostile Monero coinbases through
    // the peer path (`verify_header_at_rules_height`). Exact file, never the directory.
    "base_layer/core/tests/vikram_l17.rs",
    // Story 7.4a (FR3): `genesis_allocates_nothing` reads the AGC genesis block of every network (its empty body, its note root and the digest it
    // carries). An integration test, compiled into no node. Exact file, never the directory.
    "base_layer/core/tests/genesis_allocates_nothing.rs",
    // Story 16.26 (D-817): `agc_digest`, the OFFLINE weekly chain-health tool, decodes the blocks a node serves (`AgcBlock::from_bytes`), checks each body
    // root and its hash link from the network's genesis, and feeds them to Story 16.4's `PoolFold`. A read-only operator tool (it holds no key, takes no action
    // and nothing it writes is read by a node: `digest_guards.rs` shows each), no more a live reader than `agc_pay.rs`. NAMED BY EXACT FILE, with its
    // `#[cfg(test)]` mock-chain tests; an entry that covers no offending line fails below.
    "applications/agc_node/src/digest.rs",
    "applications/agc_node/src/digest_tests.rs",
    // Story 18.14: the one-fold guard's integration test writes small LocalNet block files (`AgcBlock`, `CoinbaseOutput`) and runs the `agc_supply_audit`
    // binary over them. An integration test, compiled into no node; the tool reads block files only and nothing it writes is read by a node. NAMED BY
    // EXACT FILE, never the `tests/` directory; an entry that covers no offending line fails below.
    "applications/agc_node/tests/story_18_14_one_fold.rs",
    // D-852 (the room, DW-1313): the serving side of the hostile test peer (Story 20.8). TEST TOOLING, compiled only as part of the example
    // `agc_hostile_peer` and into no node; its sole includer is that example (`the_hostile_peers_serve_file_is_included_by_its_example_alone`).
    // It serves, over the node's real wire and to private addresses only, the blocks a donor node served, with deliberate lies (the tip claim,
    // refusals, timing, junk pieces); it builds and alters no block. The node's own `AgcSyncService` signature forces these names. NAMED BY
    // EXACT FILE: never `verdict.rs`, the driver or the directory.
    "applications/agc_node/examples/hostile_peer/serve.rs",
    // Story 19.19 (Story 16.40, D-926): the example-only PoW-attack file of the hostile test peer. It forges and converts block HEADERS (`AgcBlockHeader`) to
    // serve over the test peer's wire; it is compiled only as part of the example `agc_hostile_peer` through its `#[path]`
    // (`examples/agc_hostile_peer.rs`, its sole includer) and into no node; it builds no block and holds no state. The sibling `serve.rs` entry (D-852) is the
    // precedent. NAMED BY EXACT FILE, never `verdict.rs`, the driver or the directory; an entry that covers no offending line fails below.
    "applications/agc_node/examples/hostile_peer/pow_attack.rs",
];

/// D-852, Jean's condition: a `#[path]` or `include!` of the exempt `serve.rs` from live code would name no needle, so the scan below would stay
/// green. The one non-comment line under `node/` that names the file's path is the example's own `#[path]`. This stops direct inclusion, not
/// every indirect `mod` trick. The needle is split so this test does not find itself.
#[test]
fn the_hostile_peers_serve_file_is_included_by_its_example_alone() {
    let needle = concat!("hostile_peer/", "serve.rs");
    let node = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut stack = vec![node.clone()];
    let mut found = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("entry").path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path.strip_prefix(&node).expect("under node").to_string_lossy().replace('\\', "/");
                let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{rel}: {e}"));
                // the allowlist's own string is an entry, not an inclusion
                let own_entry = format!("\"applications/agc_node/examples/{needle}\",");
                let hits = text.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains(needle) && l.trim() != own_entry).count();
                found.extend(std::iter::repeat_n(rel, hits));
            }
        }
    }
    assert_eq!(found, vec!["applications/agc_node/examples/agc_hostile_peer.rs".to_string()], "D-852: only the example includes the exempt file");
}

/// "No AGC type is reachable from any live path": no source file outside the AGC modules, the message conversions and
/// the genesis names an AGC block type, a coinbase output, the AGC genesis or the note-leaf function. Comment lines are
/// skipped (the docs name them to say they are not live); the needles are split so this test does not find itself.
#[test]
fn agc_block_types_are_reachable_from_no_live_path() {
    let needles = [
        concat!("Agc", "Block"),
        concat!("get_agc", "_genesis_block"),
        concat!("Coinbase", "Output"),
        // The bare name, so an aliased import (`note_leaves as nl`) is found, and `note_leaves_for_network` with it.
        concat!("note", "_leaves"),
        concat!("derive_coinbase", "_note"),
        concat!("Coinbase", "Note"),
        concat!("Note", "Leaf"),
        concat!("body_root", "_for_network"),
    ];
    // The files that define or convert the types (and name them), each by its path from `node/`. The module roots
    // that declare them (`blocks/mod.rs`, `proto/mod.rs`, `conversions/mod.rs`) hold live code and are scanned: a
    // `pub mod agc_block;` line names no needle, so it needs no exemption.
    let allowed = BLOCK_REACHABILITY_ALLOWED;
    let node = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut stack = vec![node.clone()];
    let mut scanned = 0usize;
    let mut offenders = Vec::new();
    // Story 2.6s (D-125 §3.6, DW-239): the stale-entry check `agc_state_is_reachable_from_no_live_path` has. An entry is USED only if a
    // file it covers holds a line that would otherwise be an offender, so a moved or no-longer-needed exception fails here.
    let mut used = vec![false; allowed.len()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("entry").path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                scanned += 1;
                let rel = path.strip_prefix(&node).expect("under node").to_string_lossy().replace('\\', "/");
                let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{rel}: {e}"));
                let covering: Vec<usize> = (0..allowed.len()).filter(|&i| rel.starts_with(allowed[i])).collect();
                if !covering.is_empty() {
                    let names_a_needle = text
                        .lines()
                        .any(|line| !line.trim_start().starts_with("//") && needles.iter().any(|needle| line.contains(needle)));
                    if names_a_needle {
                        for i in covering {
                            used[i] = true;
                        }
                    }
                    continue;
                }
                // The genesis file holds live code (`get_genesis_block`) beside the AGC genesis, so it is not exempt
                // as a whole: only the AGC genesis's own item, and the `use` that brings the AGC types in, are.
                let skip = if rel == GENESIS_FILE { agc_genesis_lines(&text).to_vec() } else { Vec::new() };
                for (n, line) in text.lines().enumerate() {
                    if skip.iter().any(|r| r.contains(&n)) {
                        continue;
                    }
                    if line.trim_start().starts_with("//") {
                        continue;
                    }
                    if needles.iter().any(|needle| line.contains(needle)) {
                        offenders.push(format!("{rel}:{}", n + 1));
                    }
                }
            }
        }
    }
    assert!(scanned > 1_000, "the scan must actually have walked the node workspace ({scanned} files)");
    let stale: Vec<&str> = allowed.iter().zip(&used).filter(|(_, u)| !**u).map(|(a, _)| *a).collect();
    assert!(stale.is_empty(), "allowlist entries that exempt no offending line (renamed, moved or no longer needed?): {stale:?}");
    assert!(offenders.is_empty(), "an AGC type is reachable from a live path: {offenders:?}");
}

const GENESIS_FILE: &str = "base_layer/core/src/blocks/genesis_block.rs";

/// The lines of `genesis_block.rs` the reachability scan exempts: the `use crate::blocks::agc_block::{ .. };` import
/// (an import alone reaches nothing; a live use of what it imports is on another line, which is scanned) and the item
/// `get_agc_genesis_block`, to the first line after its signature that is exactly `}`, and (Story 17.23) `genesis_with_digest` and the test-only `derivations_for_digest`, and (Story 12.1, D-212) the item `agc_genesis_id`,
/// which names that function to hash the AGC genesis into the chain prefix every signature is bound to. Everything else in the file,
/// `get_genesis_block` included, is scanned like any live file. Panics if a marker moves, so the exemption can never
/// silently widen to the whole file.
fn agc_genesis_lines(text: &str) -> Vec<std::ops::Range<usize>> {
    let lines: Vec<&str> = text.lines().collect();
    let span = |start: &str, end: &str| {
        let from = lines.iter().position(|l| l.starts_with(start)).unwrap_or_else(|| panic!("{GENESIS_FILE}: {start}"));
        // An item written on one line ends on that line: searching on for a closing line would reach into the next
        // item and exempt live code.
        if lines[from].trim_end().ends_with(end) {
            return from..from + 1;
        }
        let to = from + lines[from..].iter().position(|l| *l == end).unwrap_or_else(|| panic!("{GENESIS_FILE}: {end}"));
        from..to + 1
    };
    // Story 16.38: the genesis block's builder and the first-leaf derivations (`pre_leaf_genesis_id`, `network_leaf`, `genesis_note_root`) name the AGC block to hash it
    // (G0 is a hash of the genesis with a fixed root): each exempt item is named, so the exemption cannot widen to the file.
    vec![
        span("use crate::blocks::agc_block::{", "};"),
        span("pub fn get_agc_genesis_block(", "}"),
        span("pub fn pre_leaf_genesis_id(", "}"),
        span("pub fn network_leaf(", "}"),
        span("pub fn genesis_note_root(", "}"),
        span("fn genesis_with_note_root(", "}"),
        span("fn genesis_with_digest(", "}"),
        span("pub(crate) fn derivations_for_digest(", "}"),
        span("pub fn agc_genesis_id(", "}"),
        // Story 17.25: the genesis stamp as a `u64`, the same shape of accessor as `agc_genesis_id` (no AGC type leaves it).
        // Ratified by the room in D-851 (2026-11-26), which also rules the practice: a span here is the room's (D-118) and
        // covers only an item that builds or hashes the AGC genesis or returns a primitive derived from it.
        span("pub fn agc_genesis_timestamp(", "}"),
    ]
}

// ---- the message conversions (p2p), against the real block ------------------------------------------------------

#[test]
fn agc_block_proto_round_trip_is_byte_identical() {
    for block in &fixture().blocks {
        let msg = crate::proto::core::AgcBlock::try_from(block).expect("to message");
        let back = AgcBlock::try_from(msg).expect("from message");
        assert_eq!(back.to_bytes().expect("encode"), block.to_bytes().expect("encode"), "height {}", block.header.height);
        assert_eq!(back.hash_for_network(NET), block.hash_for_network(NET));
    }
}

#[test]
fn agc_block_proto_conversion_refuses_what_the_binary_decode_refuses() {
    let msg = crate::proto::core::AgcBlock::try_from(block6()).expect("to message");
    // A non-canonical proof, named by the codec; the payment's index rides along.
    let mut bad = msg.clone();
    bad.body.as_mut().expect("body").payments[1].proof[0] &= 0x3F;
    assert_eq!(
        AgcBlock::try_from(bad).err(),
        Some(AgcBlockError::Payment {
            index: 1,
            source: WireError::Proof(agc_plonk_verifier::Error::PointUncompressed { slot: "LRO[0]" })
        })
    );
    // A field element at the modulus, a 31-byte nullifier, a ciphertext, a tag and a trailer of the wrong length.
    let mut bad = msg.clone();
    bad.body.as_mut().expect("body").payments[0].root = BN254_FR_MODULUS_BE.to_vec();
    assert_eq!(
        AgcBlock::try_from(bad).err(),
        Some(AgcBlockError::Payment { index: 0, source: WireError::NonCanonicalField { field: "root" } })
    );
    let mut bad = msg.clone();
    bad.body.as_mut().expect("body").payments[2].nullifier.pop();
    assert_eq!(
        AgcBlock::try_from(bad).err(),
        Some(AgcBlockError::Payment {
            index: 2,
            source: WireError::BadLength { field: "nullifier", expected: 32, found: 31 }
        })
    );
    let mut bad = msg.clone();
    bad.body.as_mut().expect("body").payments[0].ct0.pop();
    assert_eq!(
        AgcBlock::try_from(bad).err(),
        Some(AgcBlockError::Payment {
            index: 0,
            source: WireError::BadLength { field: "ct0", expected: 40, found: 39 }
        })
    );
    // Story 24.7a: a view tag is FOUR bytes (D-904), and a trailer is empty (flag 0) or exactly 800 B (flag 1): nothing between.
    let mut bad = msg.clone();
    bad.body.as_mut().expect("body").payments[0].tag0.pop();
    assert_eq!(
        AgcBlock::try_from(bad).err(),
        Some(AgcBlockError::Payment { index: 0, source: WireError::BadLength { field: "tag0", expected: 4, found: 3 } })
    );
    assert_eq!(msg.body.as_ref().expect("body").payments[1].trailer.len(), PAIR_TRAILER_LEN, "payment 1 of the fixture is a first payment");
    let mut bad = msg.clone();
    bad.body.as_mut().expect("body").payments[1].trailer.pop();
    assert_eq!(
        AgcBlock::try_from(bad).err(),
        Some(AgcBlockError::Payment { index: 1, source: WireError::BadLength { field: "trailer", expected: 800, found: 799 } })
    );
    // A city too wide for the 2 wire bytes (Story 24.7a: the age is gone; the city is never narrowed).
    let mut bad = msg.clone();
    bad.body.as_mut().expect("body").payments[0].city = 70_000;
    assert_eq!(
        AgcBlock::try_from(bad).err(),
        Some(AgcBlockError::Payment {
            index: 0,
            source: WireError::FieldTooWide { field: "city", value: 70_000, bytes: 2 }
        })
    );
    // A header field of the wrong length, and a missing header, body and proof of work.
    let mut bad = msg.clone();
    bad.header.as_mut().expect("header").note_root.pop();
    assert_eq!(
        AgcBlock::try_from(bad).err(),
        Some(AgcBlockError::BadFieldLength { field: "note_root", expected: 32, found: 31 })
    );
    let mut bad = msg.clone();
    bad.header = None;
    assert!(matches!(AgcBlock::try_from(bad), Err(AgcBlockError::Invalid(_))));
    let mut bad = msg.clone();
    bad.body = None;
    assert!(matches!(AgcBlock::try_from(bad), Err(AgcBlockError::Invalid(_))));
    let mut bad = msg;
    bad.header.as_mut().expect("header").pow = None;
    assert!(matches!(AgcBlock::try_from(bad), Err(AgcBlockError::Invalid(_))));
}

// ---- the ceiling, and encoding refusing what decoding refuses ----------------------------------------------------

#[test]
fn agc_block_the_byte_ceiling_is_the_reference_models_constant_not_a_copy_of_its_value() {
    assert_eq!(MAX_BLOCK_BYTES as u128, phase1_math::BLOCK_CEILING_BYTES);
    assert_eq!(MAX_BLOCK_BYTES, 1 << 25, "D-815 §1 (Story 1.25): 2^25 B at the 60 s target (2^26 B at 120 s, D-142/D-234)");
    // The ceiling is enforced exactly at the boundary, by the codec, before anything is parsed: a block of exactly
    // 2^25 zero bytes gets past the size check (its header decodes; the zero counts leave the rest as trailing bytes)...
    assert!(matches!(
        AgcBlock::from_bytes(&vec![0u8; MAX_BLOCK_BYTES]).err(),
        Some(AgcBlockError::TrailingBytes { .. })
    ));
    assert_eq!(
        AgcBlock::from_bytes(&vec![0u8; MAX_BLOCK_BYTES + 1]).err(),
        Some(AgcBlockError::TooLarge { found: MAX_BLOCK_BYTES + 1, max: MAX_BLOCK_BYTES })
    );
}

#[test]
fn agc_block_encoding_refuses_what_decoding_refuses() {
    let b = block6();
    assert!(b.to_bytes().is_ok(), "control");
    // A coinbase `pk` at or above the field modulus.
    let mut t = b.clone();
    t.body.coinbase.as_mut().expect("coinbase").pk = BN254_FR_MODULUS_BE;
    assert_eq!(t.to_bytes().err(), Some(AgcBlockError::CoinbaseNonCanonicalPk));
    assert_eq!(t.check_shape(), Err(AgcBlockError::CoinbaseNonCanonicalPk));
    assert_eq!(
        crate::proto::core::AgcBlock::try_from(&t).err(),
        Some(AgcBlockError::CoinbaseNonCanonicalPk),
        "the outbound message conversion refuses it too"
    );
    // A payment's field element at the modulus, a non-canonical proof, and a payment the layout cannot hold.
    let mut t = b.clone();
    t.body.payments[2].out1 = BN254_FR_MODULUS_BE;
    let want = Some(AgcBlockError::Payment { index: 2, source: WireError::NonCanonicalField { field: "out1" } });
    assert_eq!(t.to_bytes().err(), want);
    assert_eq!(crate::proto::core::AgcBlock::try_from(&t).err(), want);
    let mut t = b.clone();
    t.body.payments[1].proof[0] &= 0x3F;
    let want = Some(AgcBlockError::Payment {
        index: 1,
        source: WireError::Proof(agc_plonk_verifier::Error::PointUncompressed { slot: "LRO[0]" }),
    });
    assert_eq!(t.to_bytes().err(), want);
    assert_eq!(crate::proto::core::AgcBlock::try_from(&t).err(), want);
    // Story 24.7a: a ciphertext or a tag cannot be the wrong length in memory (they are arrays), so the payment the layout cannot hold is one whose proof is short.
    let mut t = b.clone();
    t.body.payments[0].proof.pop();
    let want = Some(AgcBlockError::Payment {
        index: 0,
        source: WireError::Proof(agc_plonk_verifier::Error::ProofLength { got: 511 }),
    });
    assert_eq!(t.to_bytes().err(), want);
    assert_eq!(crate::proto::core::AgcBlock::try_from(&t).err(), want);
    // A payment the layout cannot hold has no `body_root`, and so no `check_body_root`: refused by name, not compared.
    assert_eq!(t.check_body_root_for_network(NET), Err(want.clone().expect("a refusal")));
    // Through the payment's own outbound message conversion. Story 24.7a P4: the age row is removed (the age is gone, and the city is a `u16` in memory, so a
    // city too wide is only a MESSAGE's: `agc_block_proto_conversion_refuses_what_the_binary_decode_refuses`).
    assert!(crate::proto::types::AgcPaymentTransaction::try_from(&b.body.payments[0]).is_ok());
    assert!(crate::proto::types::AgcPaymentTransaction::try_from(&b.body.payments[1]).is_ok(), "the flag-1 payment too");
    // The genesis with payments cannot be written either.
    let mut g = get_agc_genesis_block(NET);
    g.body.payments.push(b.body.payments[0].clone());
    assert_eq!(g.to_bytes().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
}

#[test]
fn agc_block_a_message_is_bounded_by_the_ceiling_before_any_payment_is_built() {
    let msg = crate::proto::core::AgcBlock::try_from(block6()).expect("to message");
    let header = AgcBlockHeader::try_from(msg.header.clone().expect("header")).expect("header");
    let header_len = borsh::to_vec(&header).expect("header").len();
    // A bound on a COUNT is the smallest payment (751 B); the six empty lists' counts are the floor of what a block carries beside them.
    let each = PAIR_WIRE_LEN;
    // The most payments a block of this header can hold, exactly.
    let most = (MAX_BLOCK_BYTES - header_len - 64 - 4 - EMPTY_LISTS_WIRE_BYTES - TWO_INPUT_COUNT_BYTES) / each;
    let with = |n: usize| {
        let mut m = msg.clone();
        let body = m.body.as_mut().expect("body");
        // An empty message per payment: building any one of them would fail, by name, as `Payment { index: 0, .. }`.
        body.payments = vec![Default::default(); n];
        m
    };
    // At the limit the conversion reaches the first payment and refuses *that*...
    assert!(matches!(AgcBlock::try_from(with(most)).err(), Some(AgcBlockError::Payment { index: 0, .. })));
    // ...one more and it is refused by size, before any payment is looked at.
    let over = AgcBlock::try_from(with(most + 1)).err();
    assert!(
        matches!(over, Some(AgcBlockError::TooLarge { found, max }) if found > MAX_BLOCK_BYTES && max == MAX_BLOCK_BYTES),
        "{over:?}"
    );
    // A message with hundreds of thousands of payments is refused just as cheaply.
    assert!(matches!(AgcBlock::try_from(with(400_000)).err(), Some(AgcBlockError::TooLarge { .. })));
}

/// Review patch: `to_bytes` and the outbound message conversions refuse a block above the ceiling, by its counts and
/// before any payment is encoded or built, as the decoders do ("a node never writes or sends what it would refuse").
#[test]
fn agc_block_the_encoder_and_the_outbound_conversion_refuse_a_block_over_the_ceiling() {
    let b = block6();
    let each = PAIR_WIRE_LEN;
    let header_len = borsh::to_vec(&b.header).expect("header").len();
    let most = (MAX_BLOCK_BYTES - header_len - 64 - 4 - EMPTY_LISTS_WIRE_BYTES - TWO_INPUT_COUNT_BYTES) / each;
    // Canonical payments (an all-zero proof is canonical at the codec level), so only the size can refuse the block.
    let mut big = AgcBlock::new(
        b.header.clone(),
        AgcBlockBody { coinbase: b.body.coinbase.clone(), payments: vec![kat_payment(0); most], ..Default::default() },
    );
    assert_eq!(big.check_shape(), Ok(()), "control: exactly the most a block of this header can hold");
    big.body.payments.push(kat_payment(0));
    let is_over = |e: Option<AgcBlockError>| {
        matches!(e, Some(AgcBlockError::TooLarge { found, max }) if found > MAX_BLOCK_BYTES && max == MAX_BLOCK_BYTES)
    };
    assert!(is_over(big.check_shape().err()));
    assert!(is_over(big.to_bytes().err()), "the encoder refuses it, by size, before encoding a payment");
    assert!(is_over(crate::proto::core::AgcBlock::try_from(&big).err()), "and so does the outbound conversion");
    // Follow-up review patch: a body that fits with every item at its SMALLEST, but not at its EXACT length, is refused too
    // (`check_shape`'s exact-length check). An award is counted at its minimum (an empty schedule) and is 32 bytes longer with
    // 16 checkpoints, so filling the last payment's room with awards and then giving them schedules crosses the ceiling.
    // Story 23.3 (D-844): an award is 8,009 B at its minimum, 10 times a payment, so the room is made by dropping payments until the awards that fill it leave less than their
    // 32 extra bytes (16 checkpoints of 2 B each) over.
    big.body.payments.truncate(most - 1);
    let mut award = kat_award(0);
    award.terms.schedule.clear();
    let award_len = hand_award(&award).len();
    let slack_one = MAX_BLOCK_BYTES - big.encoded_len().expect("len");
    let dropped = (0..most - 1)
        .find(|k| {
            let slack = slack_one + k * each;
            let n = slack / award_len;
            n >= 1 && n * 32 > slack - n * award_len
        })
        .expect("some number of dropped payments leaves room for awards that 16 checkpoints each push over");
    big.body.payments.truncate(most - 1 - dropped);
    let slack = MAX_BLOCK_BYTES - big.encoded_len().expect("len");
    let n = slack / award_len;
    assert!(n * 32 > slack - n * award_len, "16 checkpoints each cannot fit in what is left");
    big.body.awards = vec![award; n];
    assert_eq!(big.check_shape(), Ok(()), "control: every award at its minimum fits");
    for a in &mut big.body.awards {
        a.terms.schedule = vec![625; 16];
    }
    assert!(is_over(big.check_shape().err()), "the exact length is over the ceiling");
    assert!(is_over(big.to_bytes().err()));
    assert!(is_over(crate::proto::core::AgcBlock::try_from(&big).err()));
}

/// Review patch: the message boundary narrows the header `version` from 4 bytes to 2, and refuses what does not fit,
/// by name, rather than aliasing another header (`version as u16`).
#[test]
fn agc_block_a_message_header_version_wider_than_two_bytes_is_refused_by_name() {
    let msg = crate::proto::core::AgcBlock::try_from(block6()).expect("to message");
    for version in [65_536u32, u32::MAX] {
        let mut bad = msg.clone();
        bad.header.as_mut().expect("header").version = version;
        assert_eq!(
            AgcBlock::try_from(bad).err(),
            Some(AgcBlockError::Invalid("header version too large".into())),
            "version {version}"
        );
    }
    let mut widest = msg;
    widest.header.as_mut().expect("header").version = 65_535;
    // Story 17.20: the widest version that fits two bytes passes the narrowing and is then refused by the list-set table, by name.
    assert_eq!(AgcBlock::try_from(widest).err(), Some(AgcBlockError::UnknownListSet(65_535)));
}

/// Review patch: a proof of the wrong length is refused with the codec's own reason (`Error::ProofLength`) on the
/// message path exactly as on the binary path, not with a layout error of the message's own.
#[test]
fn agc_block_a_message_proof_of_the_wrong_length_is_refused_by_the_codecs_reason_like_the_bytes() {
    let want_reason = WireError::Proof(agc_plonk_verifier::Error::ProofLength { got: 511 });
    // The binary path: a payment's bytes one short is refused by its TOTAL length first (Story 24.7a: the wire has two lengths, 751 and, behind flag 1, 1,551; this
    // is the flag-1 payment).
    let wire = block6().body.payments[1].to_wire_bytes().expect("encode");
    assert_eq!(
        PaymentTransaction::from_wire_bytes(&wire[..wire.len() - 1]).err(),
        Some(WireError::WrongLength { expected: PAIR_FIRST_WIRE_LEN, found: PAIR_FIRST_WIRE_LEN - 1 })
    );
    // The message path, and the encoder, give that reason, with the payment's index.
    let want = Some(AgcBlockError::Payment { index: 1, source: want_reason });
    let mut msg = crate::proto::core::AgcBlock::try_from(block6()).expect("to message");
    msg.body.as_mut().expect("body").payments[1].proof.pop();
    assert_eq!(AgcBlock::try_from(msg).err(), want);
    let mut t = block6().clone();
    t.body.payments[1].proof.pop();
    assert_eq!(t.to_bytes().err(), want);
    assert_eq!(crate::proto::core::AgcBlock::try_from(&t).err(), want);
}

#[test]
fn agc_block_a_genesis_message_with_payments_is_refused_by_its_count_before_they_are_built() {
    let genesis = get_agc_genesis_block(NET);
    let mut msg = crate::proto::core::AgcBlock::try_from(&genesis).expect("to message");
    // One payment whose proof is garbage: were it built first, the codec's reason would be what came back.
    msg.body.as_mut().expect("body").payments = vec![crate::proto::types::AgcPaymentTransaction {
        root: vec![0; 32],
        nullifier: vec![0; 32],
        out0: vec![0; 32],
        out1: vec![0; 32],
        ct0: vec![0; 40],
        tag0: vec![0; 4],
        ct1: vec![0; 40],
        tag1: vec![0; 4],
        proof: vec![0xFF; 512],
        ..Default::default()
    }];
    assert_eq!(AgcBlock::try_from(msg).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
}

// ---- known-answer vectors (review: only `note_root` was pinned, so a label or preimage change went unseen) ---------

/// The 800 B trailer of the known-answer vectors: the ephemeral key's 32 bytes, then the ML-KEM ciphertext's 768, every byte a function of its place and of `n`.
fn kat_trailer(n: u8) -> Box<[u8; PAIR_TRAILER_LEN]> {
    Box::new(std::array::from_fn(|i| (i as u8).wrapping_mul(13).wrapping_add(n).wrapping_add((i >> 8) as u8)))
}

/// A payment with pairwise-distinct, recognisable field values and a canonical proof that verifies nothing, so nothing here needs a prover, and the vectors do not depend on proving randomness.
/// Story 24.7a: payment 0 is flag 0 (751 B); payment 1 is a FIRST payment, flag 1 with the 800 B trailer (1,551 B); both shapes are pinned.
fn kat_payment(n: u8) -> PaymentTransaction {
    PaymentTransaction {
        root: [0x01 + n; 32],
        nullifier: [0x10 + n; 32],
        out0: [0x20 + n; 32],
        out1: [0x28 + n; 32],
        epoch: 7 + u32::from(n),
        city: 12_345 + u16::from(n),
        fee: 2_000_000 + u64::from(n),
        owed: 555,
        carried: PairCarried {
            ct0: std::array::from_fn(|i| (i as u8).wrapping_mul(3).wrapping_add(n)),
            tag0: [0x66 + n; PAIR_TAG_LEN],
            ct1: std::array::from_fn(|i| (i as u8).wrapping_mul(5).wrapping_add(n)),
            tag1: [0x88 - n; PAIR_TAG_LEN],
            trailer: (n == 1).then(|| kat_trailer(n)),
        },
        proof: kat_proof(),
    }
}

/// Story 14.8a: a TWO-input payment with pairwise-distinct, recognisable values (none equal to `kat_payment`'s), its nullifiers in the canonical order,
/// and the same canonical do-nothing proof. `kat_independent.py`'s `pay2` mirrors it byte for byte.
fn kat_two_input() -> TwoInputPayment {
    TwoInputPayment {
        root: [0x03; 32],
        nf_a: [0x14; 32],
        nf_b: [0x15; 32],
        out0: [0x24; 32],
        out1: [0x2C; 32],
        epoch: 9,
        city_a: 23_456,
        owed_a: 777,
        city_b: 23_457,
        owed_b: 888,
        fee: 2_000_000,
        carried: PairCarried {
            ct0: std::array::from_fn(|i| (i as u8).wrapping_mul(7).wrapping_add(1)),
            tag0: [0x6A; PAIR_TAG_LEN],
            ct1: std::array::from_fn(|i| (i as u8).wrapping_mul(11).wrapping_add(2)),
            tag1: [0x8C; PAIR_TAG_LEN],
            trailer: None,
        },
        proof: kat_proof(),
    }
}

/// Story 24.7a: a two-input payment of the OTHER shape: flag 1, the 800 B trailer (1,593 B), every other value distinct from `kat_two_input`'s, its nullifiers in order.
fn kat_two_input_first() -> TwoInputPayment {
    TwoInputPayment {
        root: [0x04; 32],
        nf_a: [0x16; 32],
        nf_b: [0x17; 32],
        out0: [0x25; 32],
        out1: [0x2D; 32],
        epoch: 10,
        city_a: 23_458,
        owed_a: 779,
        city_b: 23_459,
        owed_b: 889,
        fee: 2_000_001,
        carried: PairCarried {
            ct0: std::array::from_fn(|i| (i as u8).wrapping_mul(17).wrapping_add(3)),
            tag0: [0x6B; PAIR_TAG_LEN],
            ct1: std::array::from_fn(|i| (i as u8).wrapping_mul(19).wrapping_add(4)),
            tag1: [0x8D; PAIR_TAG_LEN],
            trailer: Some(kat_trailer(2)),
        },
        proof: kat_proof(),
    }
}

/// A canonical proof that verifies nothing: G1's generator, compressed (`0x80`, `x = 1`), in each of the nine point slots; every scalar zero. (The identity is refused
/// in every slot of a proof, Story 14.5.)
fn kat_proof() -> Vec<u8> {
    let mut p = vec![0u8; 512];
    for o in [0usize, 32, 64, 96, 128, 160, 192, 224, 448] {
        p[o] = 0x80;
        p[o + 31] = 1;
    }
    p
}

// ---- Story 2.18: the extension lists' items, with values every one of which differs (`kat_independent.py` mirrors them) ------

fn kat_award(n: u8) -> SignedAward {
    SignedAward {
        terms: phase1_math::AwardTerms {
            code: [0x30 + n; 32],
            city: 1000 + u32::from(n),
            total: 5_000_000_000 + u128::from(n),
            schedule: if n == 0 { vec![2500, 5000, 10_000] } else { vec![10_000] },
            commitment: [0x40 + n; 32],
            expiry_epoch: 6 + u32::from(n),
        },
        signature: [0x50 + n; phase1_math::HYBRID_SIGNATURE_BYTES],
    }
}

fn kat_cancel() -> SignedCancel {
    SignedCancel {
        terms: phase1_math::CancelTerms { code: [0x60; 32], city: 77, commitment: [0x40; 32] },
        signature: [0x70; phase1_math::HYBRID_SIGNATURE_BYTES],
    }
}

fn kat_sync() -> StageAction {
    StageAction::Sync { c: [0x80; 32], k1_public: [0x81; 32], payee: [0x82; 32], signature: [0x85; 64] }
}

fn kat_release() -> StageAction {
    StageAction::Release { c: [0x83; 32], k_i: [0x84; 32], bps: 5000 }
}

/// Story 8.7d (D-206): one Foundation payment with every field distinct (`kat_independent.py`'s `foundation_payment` mirrors it).
fn kat_foundation() -> FoundationPayment {
    FoundationPayment {
        seq: 3,
        amount: 5_000_000_000,
        pk: [0x90; 32],
        tag_field: [0x91; TAG_FIELD_LEN],
        purpose: b"Lagos translation of the wallet guide".to_vec(),
        fee: 123_456,
        expiry_height: 1_000_000,
        signatures: vec![(0, [0x92; phase1_math::HYBRID_SIGNATURE_BYTES])],
    }
}

/// Story 10.2 (D-215): one term-decision SEAL with every field distinct (`kat_independent.py`'s `term_seal` mirrors it). Its values need not be
/// a decision the chain would accept: the block's wire form is what is pinned here.
fn kat_term_seal() -> TermItem {
    use items::{TermDecisionSeal, TermRemoval};
    TermItem::Seal(TermDecisionSeal {
        boundary_epoch: 300,
        revision: 2,
        chunk_count: 1,
        merkle_root: [0xA0; 32],
        total: 307_000_000_000_000_000,
        removals: vec![
            TermRemoval { city: 7, reason_code: 3, reason_text: b"no outflow in the term".to_vec() },
            TermRemoval { city: 9, reason_code: 1, reason_text: b"dormant".to_vec() },
        ],
        signatures: vec![(0, [0xA1; phase1_math::HYBRID_SIGNATURE_BYTES])],
    })
}

/// Story 10.2: one term-decision CHUNK (a rate entry, an addition and a two-hash path), mirrored by `kat_independent.py`'s `term_chunk`.
fn kat_term_chunk() -> TermItem {
    use items::{TermDecisionChunk, TermEntry};
    TermItem::Chunk(TermDecisionChunk {
        boundary_epoch: 300,
        index: 0,
        entries: vec![
            TermEntry::Rate { city: 4, amount: 1_000_000_000 },
            TermEntry::Add { city: 40_000, zone: 2, amount: 5, key: [0xA2; 64] },
        ],
        merkle_path: vec![[0xA3; 32], [0xA4; 32]],
    })
}

fn kat_block() -> AgcBlock {
    let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
        coinbase: Some(CoinbaseOutput::new([0x0C; 32], [0xCB; TAG_FIELD_LEN]).expect("canonical")),
        payments: vec![kat_payment(0), kat_payment(1)],
        awards: vec![kat_award(0), kat_award(1)],
        stage_actions: vec![kat_sync(), kat_release()],
        cancels: vec![kat_cancel()],
        foundation_payments: vec![kat_foundation()],
        term_items: vec![kat_term_seal(), kat_term_chunk()],
        // Story 14.8a: the sixth list carries two-input payments (Story 24.7a: one of each shape), so its root and ids are pinned too.
        two_input_payments: vec![kat_two_input(), kat_two_input_first()],
    };
    let mut block = block_at(5, FixedHash::from([0xAA; 32]), [0x05; 32], body);
    block.header.version = 0; // Story 17.20: was 1; a block carries only a version with a list set, and the hashes below were re-derived
    block.header.timestamp = EpochTime::from(1_790_000_600);
    block.header.pow.pow_data = tari_transaction_components::tari_proof_of_work::PowData::from_bytes_truncate(b"agc-kat");
    block.header.nonce = 42;
    block
}

/// tari_crypto's domain-separation tag, written out by hand (`{len u64 LE}{domain}.v{version}.{label}`), and a
/// Blake2b-256 that has absorbed it: an independent reading of what `DomainSeparatedConsensusHasher` does, so the
/// vectors below are checked against the *documented* encoding and not only against the code that made them.
fn tagged(label: &str, network: Network) -> blake2::Blake2b<digest::consts::U32> {
    let full = format!("{label}.n{}", network.as_byte());
    let domain = b"com.tari.base_layer.core.blocks";
    let version = b".v0."; // two ".", the "v" and the version's one digit: 4 bytes
    let len = (domain.len() + version.len() + full.len()) as u64;
    let mut h = blake2::Blake2b::<digest::consts::U32>::new();
    h.update(len.to_le_bytes());
    h.update(domain);
    h.update(version);
    h.update(full.as_bytes());
    h
}

/// Review patch: `kat_independent.py --check` (a derivation that shares no code with the node) is **run by this
/// suite**, not only documented, so a consistent edit to the code, `hand_*` and the `KAT_*` constants that leaves the
/// independent derivation behind fails here. Needs `python3` on the PATH (CI pins it).
#[test]
fn agc_block_the_independent_python_derivation_agrees_with_the_known_answer_vectors() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/blocks/agc_block/kat_independent.py");
    let out = std::process::Command::new("python3")
        .arg(script)
        .arg("--check")
        .output()
        .expect("python3 must be on the PATH: the independent derivation is part of this suite");
    assert!(
        out.status.success(),
        "kat_independent.py --check failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// One extension list's root by hand, from `body_root_for_network`'s documented encoding (Story 2.18): the list's wire bytes
/// (u32 LE count, then each item's bytes), length-prefixed as a byte string is, under `agc_body.<list>`.
fn hand_list_root(network: Network, label: &str, items: &[Vec<u8>]) -> [u8; 32] {
    let mut buf = (items.len() as u32).to_le_bytes().to_vec();
    for i in items {
        buf.extend_from_slice(i);
    }
    let mut h = tagged(label, network);
    h.update((buf.len() as u32).to_le_bytes());
    h.update(&buf);
    h.finalize().into()
}

/// An award's wire bytes by hand (`items.rs`'s documented layout), field by field.
fn hand_award(a: &SignedAward) -> Vec<u8> {
    let t = &a.terms;
    let mut out = Vec::new();
    out.extend_from_slice(&t.code);
    out.extend_from_slice(&t.city.to_le_bytes());
    out.extend_from_slice(&t.total.to_le_bytes());
    out.extend_from_slice(&t.expiry_epoch.to_le_bytes());
    out.extend_from_slice(&t.commitment);
    out.push(t.schedule.len() as u8);
    for b in &t.schedule {
        out.extend_from_slice(&b.to_le_bytes());
    }
    out.extend_from_slice(&a.signature);
    out
}

fn hand_cancel(c: &SignedCancel) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&c.terms.code);
    out.extend_from_slice(&c.terms.city.to_le_bytes());
    out.extend_from_slice(&c.terms.commitment);
    out.extend_from_slice(&c.signature);
    out
}

/// A term item's wire bytes by hand (`foundation/term.rs`'s documented layout, every integer little-endian).
fn hand_term(item: &TermItem) -> Vec<u8> {
    use items::TermEntry;
    let mut out = Vec::new();
    match item {
        TermItem::Seal(s) => {
            out.push(0);
            out.extend_from_slice(&s.boundary_epoch.to_le_bytes());
            out.extend_from_slice(&s.revision.to_le_bytes());
            out.extend_from_slice(&s.chunk_count.to_le_bytes());
            out.extend_from_slice(&s.merkle_root);
            out.extend_from_slice(&s.total.to_le_bytes());
            out.extend_from_slice(&(s.removals.len() as u16).to_le_bytes());
            for r in &s.removals {
                out.extend_from_slice(&r.city.to_le_bytes());
                out.extend_from_slice(&r.reason_code.to_le_bytes());
                out.extend_from_slice(&(r.reason_text.len() as u16).to_le_bytes());
                out.extend_from_slice(&r.reason_text);
            }
            out.extend_from_slice(&(s.signatures.len() as u16).to_le_bytes());
            for (index, signature) in &s.signatures {
                out.extend_from_slice(&index.to_le_bytes());
                out.extend_from_slice(signature);
            }
        },
        TermItem::Chunk(c) => {
            out.push(1);
            out.extend_from_slice(&c.boundary_epoch.to_le_bytes());
            out.extend_from_slice(&c.index.to_le_bytes());
            out.extend_from_slice(&(c.entries.len() as u16).to_le_bytes());
            for e in &c.entries {
                match e {
                    TermEntry::Rate { city, amount } => {
                        out.push(0);
                        out.extend_from_slice(&city.to_le_bytes());
                        out.extend_from_slice(&amount.to_le_bytes());
                    },
                    TermEntry::Add { city, zone, amount, key } => {
                        out.push(1);
                        out.extend_from_slice(&city.to_le_bytes());
                        out.push(*zone);
                        out.extend_from_slice(&amount.to_le_bytes());
                        out.extend_from_slice(key);
                    },
                }
            }
            out.push(c.merkle_path.len() as u8);
            for h in &c.merkle_path {
                out.extend_from_slice(h);
            }
        },
        // Story 16.24: a city re-key batch, laid out by hand from `mechanisms.md` §5 item 11 (an independent encoding, little-endian).
        TermItem::Rekey(r) => {
            out.push(2);
            out.extend_from_slice(&r.not_after_epoch.to_le_bytes());
            out.extend_from_slice(&r.reason_code.to_le_bytes());
            out.extend_from_slice(&(r.reason_text.len() as u16).to_le_bytes());
            out.extend_from_slice(&r.reason_text);
            out.extend_from_slice(&(r.entries.len() as u16).to_le_bytes());
            for e in &r.entries {
                out.extend_from_slice(&e.city.to_le_bytes());
                out.extend_from_slice(&e.new_key);
                out.extend_from_slice(&e.revision.to_le_bytes());
            }
            // Stories 23.4 and 23.5: both halves' signatures are hybrid (7,920 B).
            fn half<const N: usize>(out: &mut Vec<u8>, signatures: &[(u32, [u8; N])]) {
                out.push(signatures.len() as u8);
                for (index, signature) in signatures {
                    out.extend_from_slice(&index.to_le_bytes());
                    out.extend_from_slice(signature);
                }
            }
            half(&mut out, &r.foundation_signatures);
            half(&mut out, &r.founder_signatures);
        },
    }
    out
}

/// A Foundation payment's wire bytes by hand (`items.rs`'s documented layout, every integer little-endian).
fn hand_foundation(p: &FoundationPayment) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&p.seq.to_le_bytes());
    out.extend_from_slice(&p.amount.to_le_bytes());
    out.extend_from_slice(&p.pk);
    out.extend_from_slice(&p.tag_field);
    out.extend_from_slice(&(p.purpose.len() as u16).to_le_bytes());
    out.extend_from_slice(&p.purpose);
    out.extend_from_slice(&p.fee.to_le_bytes());
    out.extend_from_slice(&p.expiry_height.to_le_bytes());
    out.extend_from_slice(&(p.signatures.len() as u16).to_le_bytes());
    for (index, signature) in &p.signatures {
        out.extend_from_slice(&index.to_le_bytes());
        out.extend_from_slice(signature);
    }
    out
}

fn hand_stage(a: &StageAction) -> Vec<u8> {
    let mut out = Vec::new();
    match a {
        StageAction::Sync { c, k1_public, payee, signature } => {
            out.push(0);
            out.extend_from_slice(c);
            out.extend_from_slice(k1_public);
            out.extend_from_slice(payee);
            out.extend_from_slice(signature);
        },
        StageAction::Release { c, k_i, bps } => {
            out.push(1);
            out.extend_from_slice(c);
            out.extend_from_slice(k_i);
            out.extend_from_slice(&bps.to_le_bytes());
        },
    }
    out
}

/// `body_root` by hand, from `body_root_for_network`'s documented encoding: count, presence byte, coinbase, each payment's
/// transaction id (D-86; itself built by hand in `hand_transaction_id`), then the extension lists' roots (Story 2.18; five since Story 10.2).
fn hand_body_root(network: Network, body: &AgcBlockBody) -> [u8; 32] {
    let mut h = tagged("agc_body", network);
    h.update((body.payments.len() as u32).to_le_bytes());
    match body.coinbase.as_ref() {
        None => h.update([0u8]),
        Some(c) => {
            h.update([1u8]);
            h.update(c.pk);
            h.update(c.tag_field);
        },
    }
    for p in &body.payments {
        h.update(hand_transaction_id(network, p));
    }
    let awards: Vec<Vec<u8>> = body.awards.iter().map(hand_award).collect();
    let stages: Vec<Vec<u8>> = body.stage_actions.iter().map(hand_stage).collect();
    let cancels: Vec<Vec<u8>> = body.cancels.iter().map(hand_cancel).collect();
    h.update(hand_list_root(network, "agc_body.awards", &awards));
    h.update(hand_list_root(network, "agc_body.stage_actions", &stages));
    h.update(hand_list_root(network, "agc_body.cancels", &cancels));
    // Story 8.7d (D-206): the Foundation's payments, the FOURTH root, appended at the end.
    let foundation: Vec<Vec<u8>> = body.foundation_payments.iter().map(hand_foundation).collect();
    h.update(hand_list_root(network, "agc_body.foundation", &foundation));
    // Story 10.2 (D-215): the term decision's items, the FIFTH root, appended after it.
    let term: Vec<Vec<u8>> = body.term_items.iter().map(hand_term).collect();
    h.update(hand_list_root(network, "agc_body.term", &term));
    // Story 14.8a (D-813 item 1): the two-input payments, the SIXTH root, appended LAST, built from their transaction ids.
    h.update(hand_two_input_root(network, &body.two_input_payments));
    h.finalize().into()
}

/// Story 14.8a: the sixth list's root by hand: `H("agc_body.two_input", network ‖ u32 LE count ‖ id_0 ‖ …)`, ids NOT length-prefixed.
fn hand_two_input_root(network: Network, two: &[TwoInputPayment]) -> [u8; 32] {
    let mut h = tagged("agc_body.two_input", network);
    h.update((two.len() as u32).to_le_bytes());
    for p in two {
        h.update(hand_two_input_id(network, p));
    }
    h.finalize().into()
}

/// The carried bytes by hand (Story 24.7a, `wire_pair.rs`'s documented layout): the flag, `ct0`, `tag0`, `ct1`, `tag1`, then the trailer when the flag is 1.
fn hand_carried(out: &mut Vec<u8>, c: &PairCarried) {
    out.push(u8::from(c.trailer.is_some()));
    out.extend_from_slice(&c.ct0);
    out.extend_from_slice(&c.tag0);
    out.extend_from_slice(&c.ct1);
    out.extend_from_slice(&c.tag1);
    if let Some(t) = &c.trailer {
        out.extend_from_slice(&t[..]);
    }
}

/// A one-input payment's wire bytes by hand (Story 24.7a), field by field: `root, nullifier, out0, out1, epoch u32, city u16, fee u64, owed u64`, the carried
/// bytes, then the 512 B proof. 239 B of statement behind flag 0, 1,039 B behind flag 1.
fn hand_payment_wire(p: &PaymentTransaction) -> Vec<u8> {
    let mut out = Vec::new();
    for f in [p.root, p.nullifier, p.out0, p.out1] {
        out.extend_from_slice(&f);
    }
    out.extend_from_slice(&p.epoch.to_le_bytes());
    out.extend_from_slice(&p.city.to_le_bytes());
    out.extend_from_slice(&p.fee.to_le_bytes());
    out.extend_from_slice(&p.owed.to_le_bytes());
    assert_eq!(out.len(), 150, "the flag is at offset 150");
    hand_carried(&mut out, &p.carried);
    assert_eq!(out.len(), if p.carried.trailer.is_some() { PAIR_STATEMENT_LEN + PAIR_TRAILER_LEN } else { PAIR_STATEMENT_LEN }, "the statement is 239 B, or 1,039 B");
    out.extend_from_slice(&p.proof);
    out
}

/// Story 14.8a: a two-input payment's wire bytes by hand, from `wire_pair.rs`'s documented layout, field by field (Story 24.7a: no ages, no `epk`, the carried bytes).
fn hand_two_input_wire(p: &TwoInputPayment) -> Vec<u8> {
    let mut out = Vec::new();
    for f in [p.root, p.nf_a, p.nf_b, p.out0, p.out1] {
        out.extend_from_slice(&f);
    }
    out.extend_from_slice(&p.epoch.to_le_bytes());
    for (city, owed) in [(p.city_a, p.owed_a), (p.city_b, p.owed_b)] {
        out.extend_from_slice(&city.to_le_bytes());
        out.extend_from_slice(&owed.to_le_bytes());
    }
    out.extend_from_slice(&p.fee.to_le_bytes());
    assert_eq!(out.len(), 192, "the flag is at offset 192");
    hand_carried(&mut out, &p.carried);
    assert_eq!(out.len(), if p.carried.trailer.is_some() { PAIR_TWO_INPUT_STATEMENT_LEN + PAIR_TRAILER_LEN } else { PAIR_TWO_INPUT_STATEMENT_LEN }, "the statement is 281 B, or 1,081 B");
    out.extend_from_slice(&p.proof);
    out
}

/// Story 14.8a: a two-input payment's transaction id by hand: `H("agc_transaction.two_input" ‖ H(statement) ‖ H(proof))`, the proof being the last 512 B.
fn hand_two_input_id(network: Network, p: &TwoInputPayment) -> [u8; 32] {
    let wire = hand_two_input_wire(p);
    let (statement, proof) = wire.split_at(wire.len() - 512);
    let digest = |b: &[u8]| -> [u8; 32] { blake2::Blake2b::<digest::consts::U32>::digest(b).into() };
    let mut h = tagged("agc_transaction.two_input", network);
    h.update(digest(statement));
    h.update(digest(proof));
    h.finalize().into()
}

fn hand_mining_hash(network: Network, hd: &AgcBlockHeader) -> [u8; 32] {
    let mut h = tagged("agc_block_header.mining", network);
    h.update(hd.version.to_le_bytes());
    h.update(hd.height.to_le_bytes());
    h.update(hd.prev_hash.as_slice());
    h.update(hd.timestamp.as_u64().to_le_bytes());
    h.update(hd.note_root);
    h.update(hd.body_root.as_slice());
    h.finalize().into()
}

/// Story 15.1 (DW-107): the digest of `pow_data`, by hand: the label, then the `u32` LE length and the bytes.
fn hand_pow_data_digest(network: Network, hd: &AgcBlockHeader) -> [u8; 32] {
    let mut h = tagged("agc_block_header.pow_data", network);
    h.update((hd.pow.pow_data.len() as u32).to_le_bytes());
    h.update(&hd.pow.pow_data[..]);
    h.finalize().into()
}

/// Story 15.1: the header hash chains the mining hash, the algorithm byte, `H(pow_data)` and the nonce.
fn hand_header_hash(network: Network, hd: &AgcBlockHeader) -> [u8; 32] {
    let mut h = tagged("agc_block_header", network);
    h.update(hand_mining_hash(network, hd));
    h.update([hd.pow.pow_algo as u8]);
    h.update(hand_pow_data_digest(network, hd));
    h.update(hd.nonce.to_le_bytes());
    h.finalize().into()
}

/// The header hash BEFORE Story 15.1, kept to show the new one is not it: the raw `ProofOfWork` bytes were chained.
fn legacy_header_hash(network: Network, hd: &AgcBlockHeader) -> [u8; 32] {
    let mut h = tagged("agc_block_header", network);
    h.update(hand_mining_hash(network, hd));
    h.update(borsh::to_vec(&hd.pow).expect("pow"));
    h.update(hd.nonce.to_le_bytes());
    h.finalize().into()
}

fn hand_transaction_id(network: Network, p: &PaymentTransaction) -> [u8; 32] {
    let wire = hand_payment_wire(p);
    assert_eq!(wire, p.to_wire_bytes().expect("wire"), "the by-hand layout is the codec's");
    // Story 13.9: H(domain || H(statement) || H(proof)); a [u8; 32] is written by borsh with no length prefix. The proof is the last 512 B whatever the trailer.
    let (statement, proof) = wire.split_at(wire.len() - 512);
    let digest = |b: &[u8]| -> [u8; 32] { blake2::Blake2b::<digest::consts::U32>::digest(b).into() };
    let mut h = tagged("agc_transaction", network);
    h.update(digest(statement));
    h.update(digest(proof));
    h.finalize().into()
}

// The pinned answers: computed by this code, re-derived above by hand from the documented encoding (`hand_*`), and
// re-derived a third time outside Rust by a separate implementation that shares no code with the node
// (`kat_independent.py`, Python's `hashlib.blake2b`: `python3 kat_independent.py --check` compares it with these
// constants). All of them agreed (the eighteen `kat_independent.py` derives) before they were pinned. If one moves, an encoding or a label changed: that is a fork,
// so change a constant here only on purpose.
// Story 14.8a: `kat_block` carries a two-input payment and the body root absorbs a sixth root, so the body root (was 0x950a62bb...bb203d), the mining
// hash (was 0x4b61d250...daa438) and the header hash (was 0xe2ab56c7...30f039) moved; the five list roots and both one-input ids did not.
const KAT_BODY_ROOT: &str = "0x0d5d4123682838c335bc07aeb5649647751f3db954de6b94a026d68e1a5900d4"; // Story 24.7a (the pair-key payments, one of each shape): was 0x5b7853b9... // Story 23.4 (hybrid Foundation signatures): was 0x20c07a5d...
// Story 17.20: `kat_block`'s header version is 0 now (was 1: a block carries only a version with a list set), so the mining hash (was 0x05b2531d...762766e30) and the header hash
// (was 0x68a87092...3a8f69) moved; the body root and every list root did not. A synthetic block's vectors, not a consensus value: no genesis moved.
const KAT_MINING_HASH: &str = "0x156f6b7dfae23e16f45fd5a6d519b399dff385783d4336971455c813c5f1bc97"; // Story 24.7a (the pair-key payments, one of each shape): was 0xe50916a6... // Story 23.4 (hybrid Foundation signatures): was 0x13134406...
// Story 15.1 (DW-107): the header hash chains H(pow_data) now (was 0xccd5e5f8...0558ae, the raw `pow` bytes); `KAT_MINING_HASH` did not move.
const KAT_HEADER_HASH: &str = "0xe1cef3e1158132ec11a0212ad9790c75ad4a968c07d8d0495ab8fc92f993da3f"; // Story 24.7a (the pair-key payments, one of each shape): was 0xd91c8c4f... // Story 23.4 (hybrid Foundation signatures): was 0xb4de6d6d...
const KAT_POW_DATA_DIGEST: &str = "0x1a1b70794ef6614e4dc3df6d65738ac93da5a81985c69e9e00951be1da2584cc";
const KAT_TX_ID_0: &str = "0xa629c4e16e36680e78a9fc00e5bba849ebfef1c1dab39f581e93acca43a77bea"; // Story 24.7a (the pair-key payments, one of each shape): was 0x86255ff0...
const KAT_TX_ID_1: &str = "0x7c147c104aaf64750ae38fa622d5d012366456813a8e7023a80960d26b260edd"; // Story 24.7a (the pair-key payments, one of each shape): was 0x80ba69d6...
// Story 2.18: each extension list's root for `kat_block`'s items, and the FIXED value of an EMPTY list (the hash of the preimage `04 00 00 00 ‖ 00 00 00 00`, a length-prefixed four zero bytes
// under the list's label): a block without items keeps a deterministic root, and these pin it.
const KAT_AWARDS_ROOT: &str = "0x24ac699724ade0b63aaa955b52c9a2ab0af770a22832461492afa6a02d54c10f";
const KAT_STAGE_ACTIONS_ROOT: &str = "0xe46dc87f39868171b1ebf0c0a5fed2fbac237c1aab66253e7e6b0c9259e33cfa";
const KAT_CANCELS_ROOT: &str = "0xbd1cb69449c6aefce3f2c9111d25ae98f491fde99db431a1438a44e2e3a60dea";
const KAT_EMPTY_AWARDS_ROOT_LOCALNET: &str = "0xf329bace33c801bea943da0349a25e57ff7993ca2b3e10d8d19665c79991669d";
const KAT_EMPTY_STAGE_ACTIONS_ROOT_LOCALNET: &str = "0x81d85c22056456c9935352fda16aa278e5c25c20c2251df0edb8da0d55380416";
const KAT_EMPTY_CANCELS_ROOT_LOCALNET: &str = "0x1b71227303813762e2d494f3b8c49cab0c5c7de73f7a66a24b4ae8d3bdb28693";
// Story 8.7d (D-206): the FOURTH list's root, and the empty one (re-derived by `kat_independent.py`, never by the Rust). The three roots above
// did NOT move when it was appended (they are the same constants as before), which is what "appending a list appends one root" means. The
// empty body root and the genesis hash DID move: the empty body now absorbs a fourth empty-list root (a testnet reset, the format being
// built before genesis).
const KAT_FOUNDATION_ROOT: &str = "0x8fde9e8f6999be105391266343de611dee7ea7ba9470a08942c8e6393738f69d"; // Story 23.4 (hybrid Foundation signatures): was 0xc5ee259d...
// Story 10.2 (D-215): the FIFTH list's root, and the empty one (re-derived by `kat_independent.py`). The four roots above did NOT move when it was
// appended; the body root, the header hashes, the empty body roots and the genesis hash DID (the format being built before genesis).
const KAT_TERM_ROOT: &str = "0xae3f36c00c6b516081c9f905cd1eb574f0745134fc6a7a3f229e504e2de4755e"; // Story 23.4 (hybrid Foundation signatures): was 0xea862c3e...
const KAT_EMPTY_TERM_ROOT_LOCALNET: &str = "0x319b05080db843c536e23e2c4a6da004431ccbad0a7351a6c9fe4af736738b0a";
const KAT_EMPTY_FOUNDATION_ROOT_LOCALNET: &str = "0xc4eea9bc4ab159f75bcdd00b2ae3d77ddbabd8250d73d2ebd4ae5a9d9d88aa7a";
// Story 14.8a (D-813): the SIXTH list's root (ids-based), its empty value, and the one two-input transaction id of `kat_block`. The five roots
// above did NOT move when it was appended; the body root, the mining and header hashes, the empty body roots and the genesis hash DID.
const KAT_TWO_INPUT_ROOT: &str = "0x0c3a4e4c658abe9eea41a9e08305f6b6b1f78e9ce9cccef76f0954567730bbc0"; // Story 24.7a (the pair-key payments, one of each shape): was 0x5c8c4409...
const KAT_EMPTY_TWO_INPUT_ROOT_LOCALNET: &str = "0xe8a55b03a857a2d338bb19833bbbd4f34a961a3c88d1cce05ac33041a1bc9826";
const KAT_TX_ID_TWO_INPUT_0: &str = "0x4f6ec4d7a93c8af44b84ca7b29e16e779d38868ca6822d7e1359db9dad84b4b2"; // Story 24.7a (the pair-key payments, one of each shape): was 0x695e8239...
// Story 14.8a: the empty body roots moved with the sixth (empty) root: localnet was 0x479478b9...87bb6ca, mainnet 0x8935a5cc...58ec307.
const KAT_EMPTY_BODY_ROOT_LOCALNET: &str = "0x7e13db1dec54d9a81b07256d27e6b14efe2ee7c76cc152744776ee692b018bc7";
const KAT_EMPTY_BODY_ROOT_MAINNET: &str = "0xa769917c9bf2005fc97b17ef7fe66d70c39cf6f82be19e8cd09786ff971c5299";
const KAT_GENESIS_HASH_LOCALNET: &str = "0x07f49f32d08d8fe2e4710a5a2e209fa7bde14ceff329d03092dab374b9a63647"; // AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key moved the manifest): it was 0x28e9..; Story 19.3 (the 1.010 rise cap's constant and Story 19.2c's per-height RandomX entry moved the manifest): it was 0xb882..; Story 24.7a P6 (the pair-key cutover: the keys and the payment wire constants moved the manifest): it was 0x43cf..; Story 23.7 (the manifest names k1's widths and REKEY_FOUNDER_SIGNATURES, so it moved): it was 0x54cd..; Story 23.5 (the founder checkpoint key is hybrid: the manifest moved): it was 0x39b5..; Story 23.4 (the Foundation signer is hybrid: the manifest moved): it was 0xdf8a..; Story 1.26 (D-843: the roster, the permutation, CITY_ACCRUAL_CEILING and the five allocation lines of the manifest) moved it: it was 0x0056eb6b98237629...c347d. Story 17.24 (D-828, D-829 A7, DW-897: every consensus constant of the register is a manifest input, 41 `constant.*` lines) moved it again: it was 0x7f21cdd1...3f09da. Story 17.16 (D-829 A3: two section 2 values moved) moved it again: it was 0xace09ace7df9ca77...287b. Story 17.19 (D-829 A5: the manifest gains FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS, 10,080) moved it again: it was 0x09865a1171198c2d...a7b45. Story 17.23 (D-829 A7: the manifest gains `launch.nonce`, 1 on every network) moved it again: it was 0x89633187...fc1192. Story 16.38 (D-824 section 1, DW-1024: the genesis note_root is the root of a tree holding the network's first leaf, so G covers it) moved it again: it was 0xe49ca51bc1aa655b...261b86, which is now `pre_leaf_genesis_id` (G0). Story 7.4a: the genesis now carries the manifest digest; provisional until 7.4b. D-806 (2026-11-13) moved it with the 28,536-city roster (was 0x68538f7d...b36ed4), and D-807 with the lean roster file. Story 1.24 (D-808, D-809: 28,414 cities, region zones, per-city amounts, the manifest gains ZONE_POPULATION_FLOOR and COUNTRY_CAP) moved it again: it was 0x1523a6d5c65593fe70a07fcf64277ecdddd72e37e01f7b49574fa775c7927808. Story 15.1 (DW-107: the header hash binds H(pow_data)) moved it again: it was 0x4071d87603da4a2c...5fbdf0e. Story 14.8a (D-813: the sixth list's empty root in the genesis body root, and the manifest's second key line) moved it again: it was 0x3ab7f8b7288aa8f1...6f8d7b. Story 1.25 (D-805: the 60 s target; the manifest's emission, epoch, depth, award-limit and maturity rows, and the two new section 2 rows BLOCK_TARGET and MAX_REWIND_DEPTH) moved it again: it was 0xb33106282c3d0f14...39115e. Story 16.24 (D-812: the city re-key's five section 2 rows REKEY_DELAY_EPOCHS, REKEY_BATCH_MAX_ENTRIES, REKEY_ITEM_MAX_BYTES, REKEY_ITEMS_PER_BLOCK and REKEY_VALID_EPOCHS enter the manifest) moved it again: it was 0x8cc031d56fe97276...64cf3dd.

#[test]
fn agc_block_known_answer_vectors_pin_body_root_the_header_hashes_and_the_transaction_id() {
    let b = kat_block();
    let net = NET;
    // The library and the by-hand encodings agree...
    let body_root = b.body.body_root_for_network(net, 0).expect("root");
    assert_eq!(body_root.as_slice(), &hand_body_root(net, &b.body), "body_root's encoding");
    assert_eq!(b.header.body_root, body_root);
    assert_eq!(b.header.mining_hash_for_network(net).as_slice(), &hand_mining_hash(net, &b.header), "the mining hash's encoding");
    assert_eq!(b.header.hash_for_network(net).as_slice(), &hand_header_hash(net, &b.header), "the header hash's encoding");
    let ids = b.body.transaction_ids_for_network(net).expect("ids");
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(id.as_slice(), &hand_transaction_id(net, &b.body.payments[i]), "transaction {i}'s id encoding");
    }
    // ...and every one is pinned, so a label, a field order, a width or a preimage change is seen.
    let got = [
        ("KAT_BODY_ROOT", hex(body_root.as_slice()), KAT_BODY_ROOT),
        ("KAT_MINING_HASH", hex(b.header.mining_hash_for_network(net).as_slice()), KAT_MINING_HASH),
        ("KAT_HEADER_HASH", hex(b.header.hash_for_network(net).as_slice()), KAT_HEADER_HASH),
        ("KAT_POW_DATA_DIGEST", hex(b.header.pow_data_digest_for_network(net).as_slice()), KAT_POW_DATA_DIGEST),
        ("KAT_TX_ID_0", hex(ids[0].as_slice()), KAT_TX_ID_0),
        ("KAT_TX_ID_1", hex(ids[1].as_slice()), KAT_TX_ID_1),
        (
            "KAT_AWARDS_ROOT",
            hex(&hand_list_root(net, "agc_body.awards", &b.body.awards.iter().map(hand_award).collect::<Vec<_>>())),
            KAT_AWARDS_ROOT,
        ),
        (
            "KAT_STAGE_ACTIONS_ROOT",
            hex(&hand_list_root(net, "agc_body.stage_actions", &b.body.stage_actions.iter().map(hand_stage).collect::<Vec<_>>())),
            KAT_STAGE_ACTIONS_ROOT,
        ),
        (
            "KAT_CANCELS_ROOT",
            hex(&hand_list_root(net, "agc_body.cancels", &b.body.cancels.iter().map(hand_cancel).collect::<Vec<_>>())),
            KAT_CANCELS_ROOT,
        ),
        (
            "KAT_FOUNDATION_ROOT",
            hex(&hand_list_root(net, "agc_body.foundation", &b.body.foundation_payments.iter().map(hand_foundation).collect::<Vec<_>>())),
            KAT_FOUNDATION_ROOT,
        ),
        (
            "KAT_TERM_ROOT",
            hex(&hand_list_root(net, "agc_body.term", &b.body.term_items.iter().map(hand_term).collect::<Vec<_>>())),
            KAT_TERM_ROOT,
        ),
        ("KAT_EMPTY_TERM_ROOT_LOCALNET", hex(&hand_list_root(net, "agc_body.term", &[])), KAT_EMPTY_TERM_ROOT_LOCALNET),
        // Story 14.8a: the sixth list, by the library and by hand.
        ("KAT_TWO_INPUT_ROOT", hex(&hand_two_input_root(net, &b.body.two_input_payments)), KAT_TWO_INPUT_ROOT),
        (
            "KAT_TWO_INPUT_ROOT",
            hex(super::two_input_root_from_ids(net, &b.body.two_input_ids_for_network(net).expect("ids")).expect("root").as_slice()),
            KAT_TWO_INPUT_ROOT,
        ),
        ("KAT_EMPTY_TWO_INPUT_ROOT_LOCALNET", hex(super::two_input_root_from_ids(Network::LocalNet, &[]).expect("root").as_slice()), KAT_EMPTY_TWO_INPUT_ROOT_LOCALNET),
        ("KAT_TX_ID_TWO_INPUT_0", hex(&hand_two_input_id(net, &b.body.two_input_payments[0])), KAT_TX_ID_TWO_INPUT_0),
        (
            "KAT_TX_ID_TWO_INPUT_0",
            hex(b.body.two_input_payments[0].transaction_id_for_network(net).expect("id").as_slice()),
            KAT_TX_ID_TWO_INPUT_0,
        ),
        (
            "KAT_EMPTY_FOUNDATION_ROOT_LOCALNET",
            hex(&hand_list_root(net, "agc_body.foundation", &[])),
            KAT_EMPTY_FOUNDATION_ROOT_LOCALNET,
        ),
        ("KAT_EMPTY_AWARDS_ROOT_LOCALNET", hex(&hand_list_root(net, "agc_body.awards", &[])), KAT_EMPTY_AWARDS_ROOT_LOCALNET),
        (
            "KAT_EMPTY_STAGE_ACTIONS_ROOT_LOCALNET",
            hex(&hand_list_root(net, "agc_body.stage_actions", &[])),
            KAT_EMPTY_STAGE_ACTIONS_ROOT_LOCALNET,
        ),
        ("KAT_EMPTY_CANCELS_ROOT_LOCALNET", hex(&hand_list_root(net, "agc_body.cancels", &[])), KAT_EMPTY_CANCELS_ROOT_LOCALNET),
        (
            "KAT_EMPTY_BODY_ROOT_LOCALNET",
            hex(body_root_for_network(Network::LocalNet, 0, None, &[]).expect("root").as_slice()),
            KAT_EMPTY_BODY_ROOT_LOCALNET,
        ),
        (
            "KAT_EMPTY_BODY_ROOT_MAINNET",
            hex(body_root_for_network(Network::MainNet, 0, None, &[]).expect("root").as_slice()),
            KAT_EMPTY_BODY_ROOT_MAINNET,
        ),
        (
            "KAT_GENESIS_HASH_LOCALNET",
            hex(get_agc_genesis_block(Network::LocalNet).hash_for_network(Network::LocalNet).as_slice()),
            KAT_GENESIS_HASH_LOCALNET,
        ),
    ];
    let wrong: Vec<String> = got
        .iter()
        .filter(|(_, got, want)| got != want)
        .map(|(name, got, want)| format!("const {name}: &str = \"{got}\";  (pinned: {want})"))
        .collect();
    assert!(wrong.is_empty(), "known-answer mismatch:\n{}", wrong.join("\n"));
    // The vectors are per network and per statement: each answer moves with either.
    assert_ne!(b.body.body_root_for_network(Network::MainNet, 0).expect("root"), body_root);
    assert_ne!(ids[0], ids[1]);
    // And the block round-trips through bytes to the same hash and the same ids (all-zero proofs are canonical).
    let back = AgcBlock::from_bytes(&b.to_bytes().expect("encode")).expect("decode");
    assert_eq!(back.hash_for_network(net), b.hash_for_network(net));
    assert_eq!(back.body.transaction_ids_for_network(net).expect("ids"), ids);
}

/// The block's wire bytes by hand, from `codec.rs`'s documented layout, field by field in the header's frozen order
/// (review: the hash vectors chain each header field explicitly and every round trip moves encoder and decoder
/// together, so a reorder of `AgcBlockHeader`'s fields, which borsh follows, changed every block's bytes unseen).
fn hand_block_bytes(b: &AgcBlock) -> Vec<u8> {
    let hd = &b.header;
    let mut out = Vec::new();
    out.extend_from_slice(&hd.version.to_le_bytes());
    out.extend_from_slice(&hd.height.to_le_bytes());
    out.extend_from_slice(hd.prev_hash.as_slice());
    out.extend_from_slice(&hd.timestamp.as_u64().to_le_bytes());
    out.extend_from_slice(&hd.note_root);
    out.extend_from_slice(hd.body_root.as_slice());
    out.push(hd.pow.pow_algo as u8);
    let pow_data: &[u8] = &hd.pow.pow_data;
    out.extend_from_slice(&(pow_data.len() as u32).to_le_bytes()); // borsh writes a byte string's length first
    out.extend_from_slice(pow_data);
    out.extend_from_slice(&hd.nonce.to_le_bytes());
    if let Some(c) = &b.body.coinbase {
        out.extend_from_slice(&c.pk);
        out.extend_from_slice(&c.tag_field);
    }
    out.extend_from_slice(&(b.body.payments.len() as u32).to_le_bytes());
    for p in &b.body.payments {
        out.extend_from_slice(&p.to_wire_bytes().expect("wire"));
    }
    // Story 2.18: the lists (Story 8.7d: four), each a u32 LE count then its items.
    out.extend_from_slice(&(b.body.awards.len() as u32).to_le_bytes());
    for a in &b.body.awards {
        out.extend_from_slice(&hand_award(a));
    }
    out.extend_from_slice(&(b.body.stage_actions.len() as u32).to_le_bytes());
    for a in &b.body.stage_actions {
        out.extend_from_slice(&hand_stage(a));
    }
    out.extend_from_slice(&(b.body.cancels.len() as u32).to_le_bytes());
    for c in &b.body.cancels {
        out.extend_from_slice(&hand_cancel(c));
    }
    // Story 8.7d (D-206): the Foundation's payments, the fourth list.
    out.extend_from_slice(&(b.body.foundation_payments.len() as u32).to_le_bytes());
    for p in &b.body.foundation_payments {
        out.extend_from_slice(&hand_foundation(p));
    }
    // Story 10.2 (D-215): the term decision's items, the fifth list.
    out.extend_from_slice(&(b.body.term_items.len() as u32).to_le_bytes());
    for t in &b.body.term_items {
        out.extend_from_slice(&hand_term(t));
    }
    // Story 14.8a: the two-input payments, the sixth list, LAST: a u32 LE count, then each payment at its own length (793 B, or 1,593 B behind flag 1; no length prefix).
    out.extend_from_slice(&(b.body.two_input_payments.len() as u32).to_le_bytes());
    for p in &b.body.two_input_payments {
        out.extend_from_slice(&hand_two_input_wire(p));
    }
    out
}

#[test]
fn agc_block_the_wire_bytes_follow_the_documented_layout_field_by_field() {
    for b in [kat_block(), get_agc_genesis_block(NET)] {
        let bytes = b.to_bytes().expect("encode");
        assert_eq!(bytes, hand_block_bytes(&b), "height {}: the block's wire layout", b.header.height);
    }
    // Every header field is distinct in `kat_block`, so a swap of two equal-width fields cannot go unseen.
    let hd = kat_block().header;
    let fields: [&[u8]; 3] = [hd.prev_hash.as_slice(), &hd.note_root, hd.body_root.as_slice()];
    assert!(fields[0] != fields[1] && fields[1] != fields[2] && fields[0] != fields[2], "the 32-byte fields differ");
    assert_ne!(hd.height, hd.timestamp.as_u64());
    assert_ne!(hd.height, hd.nonce);
    assert_ne!(hd.timestamp.as_u64(), hd.nonce);
}

// ---- messages, with pairwise-distinct values ---------------------------------------------------------------------

/// A block whose every field differs from every other (heights, nonce, epoch, owed, city, fee, and every byte
/// string), so a conversion that swaps two fields of the same type cannot pass a round trip.
fn distinct_block() -> AgcBlock {
    let mut b = kat_block();
    b.header.version = 0; // Story 17.20: a version with no list set cannot be converted; 0 is the only one a block can carry
    b.header.height = 9;
    b.header.nonce = 77_777;
    b.header.timestamp = EpochTime::from(1_790_001_234);
    b.header.prev_hash = FixedHash::from([0x91; 32]);
    b.header.note_root = [0x07; 32];
    b.body.coinbase = Some(CoinbaseOutput::new([0x0D; 32], [0xDC; TAG_FIELD_LEN]).expect("canonical"));
    for (n, p) in b.body.payments.iter_mut().enumerate() {
        let n = n as u32;
        p.epoch = 101 + n;
        p.city = 3_003 + n as u16;
        p.owed = 40_004 + u64::from(n);
        p.fee = 5_000_005 + u64::from(n);
    }
    b.header.body_root = b.body.body_root_for_network(NET, 0).expect("root");
    b
}

#[test]
fn agc_block_proto_round_trip_of_a_block_with_a_coinbase_and_payments_keeps_every_field_in_its_place() {
    let b = distinct_block();
    let msg = crate::proto::core::AgcBlock::try_from(&b).expect("to message");
    let m_header = msg.header.as_ref().expect("header");
    assert_eq!((m_header.version, m_header.height, m_header.nonce, m_header.timestamp), (0, 9, 77_777, 1_790_001_234));
    assert_eq!(m_header.body_root, b.header.body_root.to_vec());
    let m_body = msg.body.as_ref().expect("body");
    assert_eq!(m_body.coinbase.len(), 1);
    assert_eq!((&m_body.coinbase[0].pk, &m_body.coinbase[0].tag_field), (&vec![0x0D; 32], &vec![0xDC; 32]));
    for (i, p) in m_body.payments.iter().enumerate() {
        let i = i as u32;
        assert_eq!((p.epoch, p.city), (101 + i, 3_003 + i), "payment {i}");
        assert_eq!((p.owed, p.fee), (40_004 + u64::from(i), 5_000_005 + u64::from(i)), "payment {i}");
    }
    let back = AgcBlock::try_from(msg).expect("from message");
    // The canonical bytes cover every field of the header, the coinbase and every payment: identical bytes mean
    // every field came back where it went.
    assert_eq!(back.to_bytes().expect("encode"), b.to_bytes().expect("encode"));
    assert_eq!(back.hash_for_network(NET), b.hash_for_network(NET));
    assert_eq!(back.check_body_root_for_network(NET), Ok(()));
    assert_eq!((back.header.height, back.header.nonce, back.header.version), (9, 77_777, 0));
    assert_eq!(back.body.coinbase, b.body.coinbase);
    for (a, e) in back.body.payments.iter().zip(&b.body.payments) {
        assert_eq!((a.epoch, a.city, a.owed, a.fee), (e.epoch, e.city, e.owed, e.fee));
        assert_eq!(a.to_statement_bytes(), e.to_statement_bytes());
        assert_eq!(a.carried, e.carried, "the carried bytes, trailer or none, come back where they went");
    }
}

/// ⭐ **Jean's I-10 measurement (D-86 §5.2), stated against the test *who can make a node more expensive to run, and must they be
/// real usage to do it?*** Binding the proof bytes means a peer holding a proof-variant of a pooled payment computes a different
/// `body_root` from a header it is sent, and refuses a *valid* block until it re-fetches. This measures the three costs that
/// binding adds, at 1/10 of D-33's 46,296-payment block and scaled to the whole block:
///
/// 1. **`body_root` of a full block**: one Blake2b over 32 B a payment after one 6,920 B hash a payment. Before D-86 it was one hash
///    over 392 B a payment, so **the check is ~17x more hashing than before** (measured below: ~0.6 s against ~0.04 s for a
///    46,296-payment block), a linear pass over bytes the sender had already made the node receive (the bad-block key hashes the
///    same bytes, and the mempool computes the id on admission), and ~0.2% of the verification cost it protects.
/// 2. **A proof-variant sent under a header the attacker paid for** costs that one `body_root` and **zero payment verifications**
///    (`agc_state_a_proof_variant_of_a_refused_block_costs_no_payment_check_...`), against ~46,295 verifications (~270 core-seconds)
///    before. An attacker's only way to a payment verification is a fresh header with fresh proof of work.
/// 3. **The honest-peer cost**: a peer holding a proof-variant of a pooled payment refuses the valid block once and re-fetches
///    the payments that did not match, at most `MAX_RELAY_FETCH_ROUNDS` = 2 rounds (`agc_relay_a_pooled_payment_that_does_not_match_
///    the_header_is_refetched_once_and_repaired`), and the pool keeps the **first** copy it saw, so an attacker cannot evict an honest
///    copy by sending a variant (`mempool.rs`). The bound: the fetch is for the held payments that differ, never more than the block
///    announced, so it is bounded by the block's own size. **Bounded is not zero (D-34's baseline):** a payer, and only a payer,
///    can make a variant, so the party able to cause the re-fetch is a party with a real payment in the block, whose cost to the
///    network is capped by that payment's own bytes. It passes I-10 as written, with that stated.
#[test]
fn agc_block_binding_the_proof_bytes_costs_one_pass_of_hashing_and_no_verification_i10_measurement() {
    const N: usize = 4_630; // one tenth of 46,296
    let payments: Vec<PaymentTransaction> = (0..N)
        .map(|i| {
            let mut p = kat_payment(0);
            p.nullifier[..8].copy_from_slice(&(i as u64).to_le_bytes());
            p.proof = kat_proof();
            p
        })
        .collect();
    let cb = CoinbaseOutput::new([0x0C; 32], [0xCB; TAG_FIELD_LEN]).expect("canonical");
    let started = std::time::Instant::now();
    let bound = body_root_for_network(NET, 0, Some(&cb), &payments).expect("root");
    let took = started.elapsed();
    // The body_root of the previous format, for the comparison: 392 statement bytes a payment.
    let started = std::time::Instant::now();
    let mut h = tagged("agc_body", NET);
    for p in &payments {
        h.update(p.to_statement_bytes());
    }
    let _old: [u8; 32] = h.finalize().into();
    let old_took = started.elapsed();
    let scale = 10.0;
    println!(
        "I-10 (D-86): body_root over {N} payments = {:?} (x10 = {:.2} s for a 46,296-payment block); the previous 392-byte-statement form = {:?}; \
         a payment verification is ~5.9 ms, so one avoided verification pays for ~{:.0} such hashes of a payment",
        took,
        took.as_secs_f64() * scale,
        old_took,
        0.0059 / (took.as_secs_f64() / N as f64),
    );
    assert_eq!(bound.as_slice().len(), 32);
    // Structural claim, not a timing assertion: hashing a full block costs far less than ONE of the verifications it avoids per payment.
    assert!(
        took.as_secs_f64() / (N as f64) < 0.0059,
        "binding must cost less per payment than the single verification it saves ({took:?} for {N})"
    );
}


// ============================================================================================================================
// Story 2.18: Mechanism 3's items in the block (awards, stage actions, cancellations). The award FORMAT is `[CANDIDATE]` until
// Q-C13 and Story 1.12.
// ============================================================================================================================

/// Where the awards list's count sits in `kat_block`'s bytes (after the header, the coinbase, the payment count and the payments).
fn awards_at(b: &AgcBlock) -> usize {
    borsh::to_vec(&b.header).expect("header").len() + 64 + 4 + b.body.payments.iter().map(|p| p.wire_size() as usize).sum::<usize>()
}

/// ⭐ Story 16.24 (D-812): a city re-key batch is the THIRD kind of item of the fifth list (tag `0x02`). It is built here from the documented layout BYTE BY
/// BYTE (this file names no re-key type: the reachability guard keeps the Foundation's modules out of it), read by the node's own decoder, written back to
/// the same bytes, and it round-trips the block codec, is a term of the list's weight at its `wire_len`, and a block with an EMPTY fifth list encodes and
/// hashes exactly as before (0 bytes, the same `body_root`: the list label and the formula are untouched).
#[test]
fn story_16_24_a_re_key_batch_in_the_fifth_list_is_the_hand_laid_wire_round_trips_and_adds_no_byte_to_a_block_without_one() {
    // tag 0x02 | not_after_epoch u32 | code u16 | len u16 | reason | n u16 | n x (city u32 | key 64 (Story 23.3) | revision u32) | f u8 | f x (index u32 | sig 7,920 (Story 23.4)) | k u8 (exactly 1, Story 23.5) | k x (index u32 | sig 7,920 (Story 23.5))
    let mut wire = vec![2u8];
    wire.extend_from_slice(&12u32.to_le_bytes());
    wire.extend_from_slice(&3u16.to_le_bytes());
    wire.extend_from_slice(&8u16.to_le_bytes());
    wire.extend_from_slice(b"key lost");
    wire.extend_from_slice(&2u16.to_le_bytes());
    for (city, key, revision) in [(7u32, 0xA7u8, 1u32), (9, 0xA9, 2)] {
        wire.extend_from_slice(&city.to_le_bytes());
        wire.extend_from_slice(&[key; 64]);
        wire.extend_from_slice(&revision.to_le_bytes());
    }
    wire.push(1);
    wire.extend_from_slice(&0u32.to_le_bytes());
    wire.extend_from_slice(&[0x11; phase1_math::HYBRID_SIGNATURE_BYTES]);
    wire.push(1);
    wire.extend_from_slice(&0u32.to_le_bytes());
    wire.extend_from_slice(&[0x22; phase1_math::HYBRID_SIGNATURE_BYTES]);
    let mut input: &[u8] = &wire;
    let item = TermItem::read_wire(&mut input).expect("the node reads the documented layout");
    assert!(input.is_empty());
    assert_eq!(item.to_wire(), wire, "and writes it back, byte for byte");
    assert_eq!(item.wire_len(), wire.len());
    assert_eq!(wire.len(), 1 + 4 + 2 + 2 + 8 + 2 + 2 * 72 + 1 + 7_924 + 1 + 7_924, "tag, epoch, code, length, reason, count, entries, then each signature half");
    assert_eq!(item.boundary(), None, "a re-key batch is for no term boundary");
    let empty_before = {
        let mut b = kat_block();
        b.body.term_items.clear();
        (b.body.encoded_len(0).unwrap(), b.body.body_root_for_network(NET, 0).unwrap())
    };
    let mut b = kat_block();
    let t_before = b.body.term_encoded_len();
    b.body.term_items.push(item.clone());
    b.header.body_root = b.body.body_root_for_network(NET, 0).expect("the new root");
    let bytes = b.to_bytes().expect("encode");
    let back = AgcBlock::from_bytes(&bytes).expect("decode");
    assert_eq!(back.body.term_items, b.body.term_items, "the third kind round-trips");
    assert_eq!(back.to_bytes().expect("re-encode"), bytes, "one encoding");
    assert_eq!(back.check_body_root_for_network(NET), Ok(()), "the item is bound by `body_root`");
    assert_eq!(b.body.term_encoded_len(), t_before + wire.len(), "a term of the list's weight, at its wire_len");
    assert_ne!(b.body.body_root_for_network(NET, 0).unwrap(), kat_block().body.body_root_for_network(NET, 0).unwrap(), "a batch moves body_root");
    // A flipped byte inside the batch is a different body root: every field is bound.
    let mut flipped_wire = wire.clone();
    flipped_wire[1 + 4 + 2 + 2 + 8 + 2 + 4] ^= 1; // the first entry's key (its Ed25519 half)
    let flipped_item = TermItem::read_wire(&mut flipped_wire.as_slice()).unwrap();
    let mut flipped = b.clone();
    *flipped.body.term_items.last_mut().unwrap() = flipped_item;
    assert_ne!(flipped.body.body_root_for_network(NET, 0).unwrap(), b.body.body_root_for_network(NET, 0).unwrap());
    // And a block with no re-key and an empty fifth list is exactly as before: the same bytes, the same root.
    let mut again = kat_block();
    again.body.term_items.clear();
    assert_eq!((again.body.encoded_len(0).unwrap(), again.body.body_root_for_network(NET, 0).unwrap()), empty_before);
}

#[test]
fn agc_block_the_lists_round_trip_and_each_lists_encoded_len_is_a_term_of_the_one_weight_authority() {
    let b = kat_block();
    let bytes = b.to_bytes().expect("encode");
    let back = AgcBlock::from_bytes(&bytes).expect("decode");
    assert_eq!(back.body.awards, b.body.awards);
    assert_eq!(back.body.stage_actions, b.body.stage_actions);
    assert_eq!(back.body.cancels, b.body.cancels);
    assert_eq!(back.body.foundation_payments, b.body.foundation_payments, "Story 8.7d: the fourth list");
    assert_eq!(back.body.term_items, b.body.term_items, "Story 10.2: the fifth list");
    assert_eq!(back.to_bytes().expect("re-encode"), bytes, "one encoding");
    assert_eq!(back.check_body_root_for_network(NET), Ok(()));
    // Hook (a) for Story 9.1: every list's bytes are a named term, by arithmetic, and their sum is inside `encoded_len`.
    let (a, st, c) = (b.body.awards_encoded_len(), b.body.stage_actions_encoded_len(), b.body.cancels_encoded_len());
    // Story 8.7d (D-206): the Foundation's payments' bytes are a term of the same weight, not a separate one (`foundation_weight` is gone).
    let f = b.body.foundation_encoded_len();
    assert_eq!(f, 4 + kat_foundation().wire_size(), "a count, then each payment at its `wire_size`");
    assert_eq!(f, 4 + 100 + 37 + 7_924, "100 fixed bytes, the 37-byte purpose and one signature (Story 23.4: 4 + 7,920)");
    assert_eq!(a, 4 + (8_009 + 6) + (8_009 + 2), "a count, then each award at its wire size (Story 23.3: 8,009 B and a checkpoint 2 B)");
    assert_eq!(st, 4 + 161 + 67, "a sync and a release");
    assert_eq!(c, 4 + 7_988, "one cancellation (Story 23.3: 68 B and a 7,920 B signature)");
    // Story 10.2: the term decision's bytes are a term of the same weight, a count and each seal and chunk at its `wire_len`.
    let t = b.body.term_encoded_len();
    assert_eq!(t, 4 + hand_term(&kat_term_seal()).len() + hand_term(&kat_term_chunk()).len());
    assert_eq!(t, 4 + (57 + (8 + 22) + (8 + 7) + 7_924) + (12 + 13 + 78 + 64), "the seal's fixed part, two reasons and a signature; the chunk's, two entries and two hashes");
    let body_len = b.body.encoded_len(0).expect("len");
    // Story 14.8a: and the two-input list, a count and each payment at its own length (Story 24.7a: 793 B, and 1,593 B behind flag 1).
    assert_eq!(b.body.two_input_encoded_len(), 4 + PAIR_TWO_INPUT_WIRE_LEN + PAIR_TWO_INPUT_FIRST_WIRE_LEN);
    // The payments, likewise: flag 0 (751 B) and flag 1 (1,551 B).
    assert_eq!(body_len, 64 + 4 + PAIR_WIRE_LEN + PAIR_FIRST_WIRE_LEN + a + st + c + f + t + b.body.two_input_encoded_len());
    let header_len = borsh::to_vec(&b.header).expect("header").len();
    assert_eq!(bytes.len(), header_len + body_len, "the weight equals the canonical length: D-38's one authority");
    assert_eq!(b.encoded_len().expect("len"), bytes.len());
    // An empty block's lists are three counts and nothing else.
    let mut empty = b.clone();
    empty.body.awards.clear();
    empty.body.stage_actions.clear();
    empty.body.cancels.clear();
    empty.body.foundation_payments.clear();
    empty.body.term_items.clear();
    empty.body.two_input_payments.clear();
    assert_eq!(EMPTY_LISTS_WIRE_BYTES, 20, "five counts");
    assert_eq!(empty.body.encoded_len(0).expect("len"), 64 + 4 + PAIR_WIRE_LEN + PAIR_FIRST_WIRE_LEN + EMPTY_LISTS_WIRE_BYTES + TWO_INPUT_COUNT_BYTES);
}

/// ⭐ Hook (b): a list's declared count is bounded by the bytes that remain (count x that item's smallest size) BEFORE anything is
/// allocated for it; it adds no constant.
#[test]
fn agc_block_a_list_count_the_remaining_bytes_cannot_back_is_refused_before_anything_is_allocated() {
    let b = kat_block();
    let bytes = b.to_bytes().expect("encode");
    let at_awards = awards_at(&b);
    let at_stages = at_awards + b.body.awards_encoded_len();
    let at_cancels = at_stages + b.body.stage_actions_encoded_len();
    let at_foundation = at_cancels + b.body.cancels_encoded_len();
    for (section, at, min_each) in [
        // Story 23.3 (D-844): 89 B of terms and the 7,920 B hybrid signature (153 B and 132 B with a 64 B signature).
        ("awards", at_awards, 8_009usize),
        ("stage actions", at_stages, 67),
        ("cancellations", at_cancels, 7_988),
        // Story 8.7d (D-206): the fourth list, bounded the same way, by its smallest payment (100 B: no purpose, no signature; Story 12.9 added the 8-byte expiry_height).
        ("Foundation payments", at_foundation, 100),
    ] {
        // The third claim is the least the remaining bytes cannot back (Story 23.3: a hybrid cancellation after the stage actions is 7,988 B, so a fixed 50 stage actions of 67 B now FIT the bytes).
        let one_over = ((bytes.len() - at - 4) / min_each + 1) as u32;
        for claimed in [u32::MAX, 1_000_000, one_over] {
            let mut w = bytes.clone();
            w[at..at + 4].copy_from_slice(&claimed.to_le_bytes());
            assert_eq!(
                AgcBlock::from_bytes(&w).err().map(|e| matches!(e, AgcBlockError::ListCountMismatch { section: s, count, min_each: m, .. } if s == section && count == claimed && m == min_each)),
                Some(true),
                "{section}: a count of {claimed} must be refused by the bytes that remain"
            );
        }
    }
    // A count that fits the minimum but not the real items is still refused (an item that ends inside a field), never panicking.
    let mut w = bytes.clone();
    w[at_cancels..at_cancels + 4].copy_from_slice(&1u32.to_le_bytes());
    w.truncate(at_cancels + 4 + 100);
    assert!(AgcBlock::from_bytes(&w).is_err());
}

#[test]
fn agc_block_an_item_that_cannot_be_encoded_or_decoded_is_refused_by_name() {
    let b = kat_block();
    // A schedule above MAX_CHECKPOINTS can never be a stored award (D-52): refused on the way out and on the way in.
    let mut long = b.clone();
    long.body.awards[0].terms.schedule = (1..=17u16).collect();
    long.header.body_root = FixedHash::zero();
    assert!(matches!(long.to_bytes().err(), Some(AgcBlockError::Item { section: "awards", index: 0, .. })));
    // Follow-up review patch: the outbound message conversion refuses it too, so a node never sends what a receiver refuses.
    assert!(matches!(
        crate::proto::core::AgcBlock::try_from(&long).err(),
        Some(AgcBlockError::Item { section: "awards", index: 0, .. })
    ));
    let mut bytes = b.to_bytes().expect("encode");
    let n_at = awards_at(&b) + 4 + 32 + 4 + 16 + 4 + 32;
    assert_eq!(bytes[n_at], 3, "the first award's checkpoint count");
    bytes[n_at] = 17;
    assert!(matches!(AgcBlock::from_bytes(&bytes).err(), Some(AgcBlockError::Item { section: "awards", index: 0, .. })));
    // An unknown stage-action tag.
    let mut bytes = b.to_bytes().expect("encode");
    let tag_at = awards_at(&b) + b.body.awards_encoded_len() + 4;
    assert_eq!(bytes[tag_at], 0, "the first stage action's tag");
    bytes[tag_at] = 9;
    assert!(matches!(AgcBlock::from_bytes(&bytes).err(), Some(AgcBlockError::Item { section: "stage actions", index: 0, .. })));
}

/// ⭐ `body_root` binds EVERY field of EVERY item, and each list's order and membership: the header's proof of work covers them.
#[test]
fn agc_block_body_root_binds_every_field_of_every_item_and_each_lists_order_and_membership() {
    let b = kat_block();
    let root = b.body.body_root_for_network(NET, 0).expect("root");
    assert_eq!(b.header.body_root, root);
    let mut tampers: Vec<(&str, AgcBlockBody)> = Vec::new();
    let mut add = |what: &'static str, f: &dyn Fn(&mut AgcBlockBody)| {
        let mut t = b.body.clone();
        f(&mut t);
        tampers.push((what, t));
    };
    add("award code", &|t| t.awards[0].terms.code[0] ^= 1);
    add("award city", &|t| t.awards[0].terms.city ^= 1);
    add("award total", &|t| t.awards[0].terms.total ^= 1);
    add("award expiry", &|t| t.awards[0].terms.expiry_epoch ^= 1);
    add("award C", &|t| t.awards[0].terms.commitment[0] ^= 1);
    add("award schedule", &|t| t.awards[0].terms.schedule[0] ^= 1);
    add("award schedule length", &|t| {
        t.awards[0].terms.schedule.pop();
    });
    add("award signature", &|t| t.awards[0].signature[63] ^= 1);
    add("awards reordered", &|t| t.awards.swap(0, 1));
    add("award dropped", &|t| {
        t.awards.pop();
    });
    add("award duplicated", &|t| t.awards.push(t.awards[0].clone()));
    add("sync C", &|t| {
        if let StageAction::Sync { c, .. } = &mut t.stage_actions[0] {
            c[0] ^= 1;
        }
    });
    add("sync K1", &|t| {
        if let StageAction::Sync { k1_public, .. } = &mut t.stage_actions[0] {
            k1_public[0] ^= 1;
        }
    });
    add("sync signature", &|t| {
        if let StageAction::Sync { signature, .. } = &mut t.stage_actions[0] {
            signature[63] ^= 1;
        }
    });
    add("sync payee", &|t| {
        if let StageAction::Sync { payee, .. } = &mut t.stage_actions[0] {
            payee[0] ^= 1;
        }
    });
    add("release link", &|t| {
        if let StageAction::Release { k_i, .. } = &mut t.stage_actions[1] {
            k_i[0] ^= 1;
        }
    });
    add("release bps", &|t| {
        if let StageAction::Release { bps, .. } = &mut t.stage_actions[1] {
            *bps ^= 1;
        }
    });
    add("stage actions reordered", &|t| t.stage_actions.swap(0, 1));
    add("stage action dropped", &|t| {
        t.stage_actions.pop();
    });
    add("cancel code", &|t| t.cancels[0].terms.code[0] ^= 1);
    add("cancel city", &|t| t.cancels[0].terms.city ^= 1);
    add("cancel C", &|t| t.cancels[0].terms.commitment[0] ^= 1);
    add("cancel signature", &|t| t.cancels[0].signature[0] ^= 1);
    add("cancel dropped", &|t| t.cancels.clear());
    // Story 8.7d (D-206): every field of the Foundation's payment, and the list's order and membership.
    add("foundation seq", &|t| t.foundation_payments[0].seq ^= 1);
    add("foundation amount", &|t| t.foundation_payments[0].amount ^= 1);
    add("foundation pk", &|t| t.foundation_payments[0].pk[0] ^= 1);
    add("foundation tag_field", &|t| t.foundation_payments[0].tag_field[0] ^= 1);
    add("foundation purpose", &|t| t.foundation_payments[0].purpose[0] ^= 1);
    add("foundation fee", &|t| t.foundation_payments[0].fee ^= 1);
    add("foundation signer index", &|t| t.foundation_payments[0].signatures[0].0 ^= 1);
    add("foundation signature", &|t| t.foundation_payments[0].signatures[0].1[63] ^= 1);
    add("foundation payment dropped", &|t| t.foundation_payments.clear());
    add("foundation payment duplicated", &|t| t.foundation_payments.push(t.foundation_payments[0].clone()));
    // Story 10.2 (D-215): the term decision's items are bound too, every field of the seal and every byte of a chunk.
    add("term seal boundary", &|t| if let TermItem::Seal(s) = &mut t.term_items[0] { s.boundary_epoch ^= 1 });
    add("term seal revision", &|t| if let TermItem::Seal(s) = &mut t.term_items[0] { s.revision ^= 1 });
    add("term seal chunk count", &|t| if let TermItem::Seal(s) = &mut t.term_items[0] { s.chunk_count ^= 1 });
    add("term seal root", &|t| if let TermItem::Seal(s) = &mut t.term_items[0] { s.merkle_root[31] ^= 1 });
    add("term seal total", &|t| if let TermItem::Seal(s) = &mut t.term_items[0] { s.total ^= 1 });
    add("term seal removal reason", &|t| if let TermItem::Seal(s) = &mut t.term_items[0] { s.removals[0].reason_text[0] ^= 1 });
    add("term seal signature", &|t| if let TermItem::Seal(s) = &mut t.term_items[0] { s.signatures[0].1[63] ^= 1 });
    add("term chunk index", &|t| if let TermItem::Chunk(c) = &mut t.term_items[1] { c.index ^= 1 });
    add("term chunk entry amount", &|t| {
        if let TermItem::Chunk(c) = &mut t.term_items[1] {
            if let items::TermEntry::Rate { amount, .. } = &mut c.entries[0] {
                *amount ^= 1
            }
        }
    });
    add("term chunk path", &|t| if let TermItem::Chunk(c) = &mut t.term_items[1] { c.merkle_path[1][0] ^= 1 });
    add("term chunk dropped", &|t| {
        t.term_items.pop();
    });
    add("term items swapped", &|t| t.term_items.swap(0, 1));
    // An item moved to ANOTHER list is a different body too (the lists are separate roots under separate labels).
    add("an award's bytes read as nothing: lists emptied", &|t| {
        t.awards.clear();
        t.stage_actions.clear();
        t.cancels.clear();
    });
    for (what, t) in tampers {
        let mut tampered = b.clone();
        tampered.body = t;
        assert_ne!(tampered.body.body_root_for_network(NET, 0).expect("root"), root, "{what}");
        assert_eq!(tampered.check_body_root_for_network(NET), Err(AgcBlockError::BodyRootMismatch), "{what}");
    }
    // The three roots are separate and each depends on its own list only.
    let no_awards = AgcBlockBody { awards: Vec::new(), ..b.body.clone() };
    let no_cancels = AgcBlockBody { cancels: Vec::new(), ..b.body.clone() };
    assert_ne!(no_awards.body_root_for_network(NET, 0).expect("root"), no_cancels.body_root_for_network(NET, 0).expect("root"));
    // A body without items keeps a deterministic root, and `body_root_for_network` (payments only) is that same root.
    let cb = b.body.coinbase.as_ref();
    let empty = AgcBlockBody { coinbase: cb.copied(), payments: b.body.payments.clone(), ..Default::default() };
    assert_eq!(empty.body_root_for_network(NET, 0).expect("root"), body_root_for_network(NET, 0, cb, &b.body.payments).expect("root"));
}

/// ⭐ **Story 8.7d (D-206): appending the Foundation's list appends ONE root and moves no existing root.** The other three lists' roots
/// for `kat_block` are the constants pinned before the list existed (unchanged), so the body root differs from the three-list one ONLY by
/// the fourth root absorbed at the end; and the body root depends on the Foundation's list through that root alone.
#[test]
fn agc_block_appending_the_foundation_list_moves_no_existing_list_root() {
    let b = kat_block();
    let net = NET;
    let root_of = |label: &str, items: Vec<Vec<u8>>| hex(&hand_list_root(net, label, &items));
    assert_eq!(root_of("agc_body.awards", b.body.awards.iter().map(hand_award).collect()), KAT_AWARDS_ROOT);
    assert_eq!(root_of("agc_body.stage_actions", b.body.stage_actions.iter().map(hand_stage).collect()), KAT_STAGE_ACTIONS_ROOT);
    assert_eq!(root_of("agc_body.cancels", b.body.cancels.iter().map(hand_cancel).collect()), KAT_CANCELS_ROOT);
    // The body with the list EMPTY and the body with it populated differ in exactly the fourth root.
    let mut without = b.body.clone();
    without.foundation_payments.clear();
    let (r_with, r_without) = (b.body.body_root_for_network(net, 0).unwrap(), without.body_root_for_network(net, 0).unwrap());
    assert_ne!(r_with, r_without);
    assert_eq!(r_without.as_slice(), &hand_body_root(net, &without));
    // An empty Foundation list is the fixed, per-network, labelled value; not the other lists' (separate labels).
    assert_eq!(root_of("agc_body.foundation", vec![]), KAT_EMPTY_FOUNDATION_ROOT_LOCALNET);
    assert_ne!(KAT_EMPTY_FOUNDATION_ROOT_LOCALNET, KAT_EMPTY_CANCELS_ROOT_LOCALNET);
}

/// Story 8.7d: the Foundation payment's one wire encoding is bounded on the way in as on the way out: a purpose over
/// `FOUNDATION_PURPOSE_MAX_BYTES` and a signature set over `MAX_FOUNDATION_SIGNATURES` (D-846) are refused by name with nothing allocated for the declared length,
/// and an item that ends inside a field is refused rather than panicking.
#[test]
fn agc_block_a_foundation_payment_is_bounded_on_the_way_in_and_out() {
    let ok = kat_foundation();
    assert_eq!(<FoundationPayment as WireItem>::MIN_WIRE, 100);
    assert_eq!(ok.wire_len(), hand_foundation(&ok).len(), "the wire length IS the fee's size (`wire_size`)");
    let mut input: &[u8] = &hand_foundation(&ok);
    assert_eq!(FoundationPayment::read_wire(&mut input), Ok(ok.clone()));
    assert!(input.is_empty());
    // A purpose past the bound cannot be written (the reader would refuse it) and a length byte cannot make the reader take more.
    let mut long = ok.clone();
    long.purpose = vec![b'x'; items::FOUNDATION_PURPOSE_MAX_BYTES + 1];
    assert!(matches!(items::check_wire_shape(&long, 0), Err(AgcBlockError::Item { section: "Foundation payments", .. })));
    let mut many = ok.clone();
    many.signatures = vec![(0, [1; phase1_math::HYBRID_SIGNATURE_BYTES]); items::MAX_FOUNDATION_SIGNATURES + 1];
    assert!(matches!(items::check_wire_shape(&many, 0), Err(AgcBlockError::Item { section: "Foundation payments", .. })));
    // Story 12.9: a non-trivial expiry_height round-trips through write_wire/read_wire, and a cut that drops its 8 bytes is refused.
    let mut far = ok.clone();
    far.expiry_height = 0x0102_0304_0506_0708;
    let mut wire = Vec::new();
    far.write_wire(&mut wire);
    assert_eq!(wire, hand_foundation(&far));
    let mut input: &[u8] = &wire;
    assert_eq!(FoundationPayment::read_wire(&mut input), Ok(far.clone()));
    // Ends exactly where the expiry_height should begin (before it, the count and the one signature: 8 + 2 + 7,924 bytes): refused.
    let mut input: &[u8] = &wire[..wire.len() - 7_934];
    assert!(FoundationPayment::read_wire(&mut input).is_err());
    // Truncated at every length: an error, never a panic.
    let whole = hand_foundation(&ok);
    for cut in 0..whole.len() {
        let mut input: &[u8] = &whole[..cut];
        assert!(FoundationPayment::read_wire(&mut input).is_err(), "cut at {cut}");
    }
}

#[test]
fn agc_block_the_genesis_carries_no_item_by_name_on_every_path() {
    let g = get_agc_genesis_block(NET);
    let mut with_award = g.clone();
    with_award.body.awards.push(kat_award(0));
    assert_eq!(with_award.check_shape().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    assert_eq!(with_award.to_bytes().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    // A binary genesis that declares a cancellation: refused by name.
    let mut bytes = g.to_bytes().expect("encode");
    let n = bytes.len();
    // The cancellations' count is the third of the six trailing counts; the Foundation's, the term list's and (Story 14.8a) the two-input list's
    // (empty) counts follow the one item.
    bytes.truncate(n - 16);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&hand_cancel(&kat_cancel()));
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(AgcBlock::from_bytes(&bytes).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    // Story 14.8a: a genesis that carries a two-input payment is refused by name on every path (a two-input payment is a payment: FR3).
    let mut with_two = g.clone();
    with_two.body.two_input_payments.push(kat_two_input());
    assert_eq!(with_two.check_shape().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    assert_eq!(with_two.to_bytes().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    let mut two_bytes = g.to_bytes().expect("encode");
    let m = two_bytes.len();
    two_bytes.truncate(m - 4);
    two_bytes.extend_from_slice(&1u32.to_le_bytes());
    two_bytes.extend_from_slice(&hand_two_input_wire(&kat_two_input()));
    assert_eq!(AgcBlock::from_bytes(&two_bytes).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    let mut msg = crate::proto::core::AgcBlock::try_from(&g).expect("to message");
    msg.body.as_mut().expect("body").two_input_payments = vec![hand_two_input_wire(&kat_two_input())];
    assert_eq!(AgcBlock::try_from(msg).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    // Story 8.7d: and a genesis that carries a Foundation payment, by every path.
    let mut with_payment = g.clone();
    with_payment.body.foundation_payments.push(kat_foundation());
    assert_eq!(with_payment.check_shape().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    assert_eq!(with_payment.to_bytes().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    let mut msg = crate::proto::core::AgcBlock::try_from(&g).expect("to message");
    msg.body.as_mut().expect("body").foundation_payments = vec![hand_foundation(&kat_foundation())];
    assert_eq!(AgcBlock::try_from(msg).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    // Story 10.2: and a genesis that carries a term-decision item, by every path.
    let mut with_term = g.clone();
    with_term.body.term_items.push(kat_term_chunk());
    assert_eq!(with_term.check_shape().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    assert_eq!(with_term.to_bytes().err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    let mut msg = crate::proto::core::AgcBlock::try_from(&g).expect("to message");
    msg.body.as_mut().expect("body").term_items = vec![hand_term(&kat_term_chunk())];
    assert_eq!(AgcBlock::try_from(msg).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    // And through a message.
    let mut msg = crate::proto::core::AgcBlock::try_from(&g).expect("to message");
    msg.body.as_mut().expect("body").stage_actions = vec![hand_stage(&kat_sync())];
    assert_eq!(AgcBlock::try_from(msg).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
}

#[test]
fn agc_block_a_message_carries_each_item_as_its_wire_bytes_through_the_one_decode() {
    let b = kat_block();
    let msg = crate::proto::core::AgcBlock::try_from(&b).expect("to message");
    let body = msg.body.as_ref().expect("body");
    assert_eq!(body.awards, vec![hand_award(&kat_award(0)), hand_award(&kat_award(1))], "an item's message bytes ARE its wire bytes");
    assert_eq!(body.stage_actions, vec![hand_stage(&kat_sync()), hand_stage(&kat_release())]);
    assert_eq!(body.cancels, vec![hand_cancel(&kat_cancel())]);
    assert_eq!(body.foundation_payments, vec![hand_foundation(&kat_foundation())], "Story 8.7d");
    assert_eq!(body.term_items, vec![hand_term(&kat_term_seal()), hand_term(&kat_term_chunk())], "Story 10.2");
    let back = AgcBlock::try_from(msg.clone()).expect("from message");
    assert_eq!(back.to_bytes().expect("encode"), b.to_bytes().expect("encode"));
    // An item that leaves a byte over, or ends early, is refused by name with its index.
    let mut extra = msg.clone();
    extra.body.as_mut().expect("body").cancels[0].push(0);
    assert!(matches!(AgcBlock::try_from(extra).err(), Some(AgcBlockError::Item { section: "cancellations", index: 0, .. })));
    let mut short = msg.clone();
    short.body.as_mut().expect("body").awards[1].pop();
    assert!(matches!(AgcBlock::try_from(short).err(), Some(AgcBlockError::Item { section: "awards", index: 1, .. })));
    // Many declared items are bounded by the ceiling before any is decoded.
    let mut many = msg;
    many.body.as_mut().expect("body").cancels = vec![Vec::new(); 5_000_000];
    assert!(matches!(AgcBlock::try_from(many).err(), Some(AgcBlockError::TooLarge { .. })));
}

#[test]
fn agc_block_an_items_fee_is_the_payments_price_times_its_wire_size_and_there_is_no_field_to_misstate() {
    for a in [kat_award(0), kat_award(1)] {
        assert_eq!(item_fee(&a), phase1_math::FEE_PRICE_PER_BYTE * hand_award(&a).len() as u128);
    }
    assert_eq!(item_fee(&kat_cancel()), phase1_math::FEE_PRICE_PER_BYTE * 7_988, "Story 23.3 (D-844): 68 B of terms and the 7,920 B hybrid signature");
    assert_eq!(item_fee(&kat_sync()), phase1_math::FEE_PRICE_PER_BYTE * 161);
    assert_eq!(item_fee(&kat_release()), phase1_math::FEE_PRICE_PER_BYTE * 67);
    assert_eq!(phase1_math::FEE_PRICE_PER_BYTE, 894, "D-142/D-234: the payments' price, the one definition");
}

/// Story 9.7 (D-132): a sync's wire form is tag 1 + C 32 + K1 32 + payee 32 + signature 64 = 161 B, and the seed `k1` appears nowhere in it:
/// only the public key and a signature.
#[test]
fn a_sync_on_the_wire_carries_k1_public_and_a_signature_and_never_k1() {
    let seed = [0x5C; 32];
    let sync = super::items::signed_sync(&crate::chain_storage::chain_binding::test_genesis(), [0x10; 32], &seed, [0x0A; 32]);
    assert_eq!(sync.wire_len(), 161);
    let mut out = Vec::new();
    sync.write_wire(&mut out);
    assert_eq!(out.len(), 161);
    assert!(!out.windows(32).any(|w| w == seed), "k1 is never on the wire");
    let StageAction::Sync { k1_public, .. } = sync else { unreachable!() };
    assert_eq!(&out[33..65], &k1_public);
    assert_eq!(k1_public, ed25519_dalek::SigningKey::from_bytes(&seed).verifying_key().to_bytes());
    let mut rest: &[u8] = &out;
    assert_eq!(StageAction::read_wire(&mut rest).unwrap(), sync);
    assert!(rest.is_empty());
}

/// ⭐ **Story 14.8a: the five existing roots do not move** (rewritten from Story 13.8's placeholder `agc_block_a_sixth_payments_shaped_list_moves_no_existing_root`,
/// which hashed WIRE bytes under `agc_body.payments_v2`, against the REAL sixth list: ids-based, under `agc_body.two_input`). The five list roots of
/// `kat_block` and their empty values are the constants pinned before the sixth list existed; the sixth root is a root of its own (not any of the five,
/// not their empty values) and depends on its ids; and the body root is the five roots in order with the sixth absorbed AFTER them.
#[test]
fn story_14_8a_the_five_existing_roots_do_not_move() {
    let b = kat_block();
    let net = NET;
    assert!(!b.body.two_input_payments.is_empty(), "kat_block carries the sixth list");
    let root_of = |label: &str, items: Vec<Vec<u8>>| hex(&hand_list_root(net, label, &items));
    assert_eq!(root_of("agc_body.awards", b.body.awards.iter().map(hand_award).collect()), KAT_AWARDS_ROOT);
    assert_eq!(root_of("agc_body.stage_actions", b.body.stage_actions.iter().map(hand_stage).collect()), KAT_STAGE_ACTIONS_ROOT);
    assert_eq!(root_of("agc_body.cancels", b.body.cancels.iter().map(hand_cancel).collect()), KAT_CANCELS_ROOT);
    assert_eq!(root_of("agc_body.foundation", b.body.foundation_payments.iter().map(hand_foundation).collect()), KAT_FOUNDATION_ROOT);
    assert_eq!(root_of("agc_body.term", b.body.term_items.iter().map(hand_term).collect()), KAT_TERM_ROOT);
    for (label, empty) in [
        ("agc_body.awards", KAT_EMPTY_AWARDS_ROOT_LOCALNET),
        ("agc_body.stage_actions", KAT_EMPTY_STAGE_ACTIONS_ROOT_LOCALNET),
        ("agc_body.cancels", KAT_EMPTY_CANCELS_ROOT_LOCALNET),
        ("agc_body.foundation", KAT_EMPTY_FOUNDATION_ROOT_LOCALNET),
        ("agc_body.term", KAT_EMPTY_TERM_ROOT_LOCALNET),
    ] {
        assert_eq!(root_of(label, vec![]), empty, "{label}: the empty root did not move");
    }
    // The real sixth root: ids-based, its own label, its own value.
    let sixth = hex(&hand_two_input_root(net, &b.body.two_input_payments));
    assert_eq!(sixth, KAT_TWO_INPUT_ROOT);
    for existing in [
        KAT_AWARDS_ROOT,
        KAT_STAGE_ACTIONS_ROOT,
        KAT_CANCELS_ROOT,
        KAT_FOUNDATION_ROOT,
        KAT_TERM_ROOT,
        KAT_EMPTY_AWARDS_ROOT_LOCALNET,
        KAT_EMPTY_STAGE_ACTIONS_ROOT_LOCALNET,
        KAT_EMPTY_CANCELS_ROOT_LOCALNET,
        KAT_EMPTY_FOUNDATION_ROOT_LOCALNET,
        KAT_EMPTY_TERM_ROOT_LOCALNET,
    ] {
        assert_ne!(sixth, existing, "a new label is a new root");
    }
    assert_ne!(sixth, KAT_EMPTY_TWO_INPUT_ROOT_LOCALNET, "and it depends on its ids");
    // The same ids under another label never collide (the label is in the hash); wire bytes are NOT what it hashes.
    let ids: Vec<Vec<u8>> = b.body.two_input_ids_for_network(net).unwrap().iter().map(|i| i.to_vec()).collect();
    assert_ne!(sixth, root_of("agc_body.foundation", ids));
    // Every label differs from every other (D-222 item 1: registered, not improvised).
    let labels = [
        "agc_body",
        "agc_body.awards",
        "agc_body.stage_actions",
        "agc_body.cancels",
        "agc_body.foundation",
        "agc_body.term",
        super::LABEL_TWO_INPUT,
        "agc_block_header",
        "agc_block_header.mining",
        "agc_block_header.pow_data",
        "agc_transaction",
        crate::validation::payment::LABEL_TWO_INPUT_TRANSACTION,
    ];
    let distinct: std::collections::HashSet<&str> = labels.iter().copied().collect();
    assert_eq!(distinct.len(), labels.len(), "every domain label is distinct");
    assert_eq!(super::LABEL_TWO_INPUT, "agc_body.two_input");
    assert_eq!(crate::validation::payment::LABEL_TWO_INPUT_TRANSACTION, "agc_transaction.two_input");
    // The body root: the five roots in order, then the sixth.
    assert_eq!(hex(&hand_body_root(net, &b.body)), KAT_BODY_ROOT);
    assert_eq!(b.body.body_root_for_network(net, 0).unwrap().as_slice(), hand_body_root(net, &b.body));
}

/// Story 14.8a: an empty block's lists end in TWENTY-FOUR zero bytes (six counts: the five item lists' and the two-input list's), after the
/// four-byte payment count; every block grows by exactly 4 B.
#[test]
fn story_14_8a_an_empty_block_ends_in_24_zero_bytes() {
    let mut b = kat_block();
    b.body = AgcBlockBody { coinbase: b.body.coinbase, ..Default::default() };
    b.header.body_root = b.body.body_root_for_network(NET, 0).unwrap();
    let bytes = b.to_bytes().expect("encode");
    let header_len = borsh::to_vec(&b.header).unwrap().len();
    assert_eq!(bytes.len(), header_len + 64 + 4 + 24, "header, coinbase, the payment count, six list counts");
    assert_eq!(&bytes[bytes.len() - 24..], &[0u8; 24], "six counts of zero");
    assert_eq!(EMPTY_LISTS_WIRE_BYTES + TWO_INPUT_COUNT_BYTES, 24);
    assert_eq!(b.body.encoded_len(0).unwrap(), 64 + 4 + 24);
    // The genesis too (no coinbase): the payment count then six zero counts.
    let g = get_agc_genesis_block(NET);
    let gb = g.to_bytes().unwrap();
    assert_eq!(&gb[gb.len() - 28..], &[0u8; 28]);
    // A block with two two-input payments (one of each shape) is 793 + 1,593 bytes longer than one without the list's payments.
    let k = kat_block();
    let mut none = k.clone();
    none.body.two_input_payments.clear();
    assert_eq!(k.body.encoded_len(0).unwrap(), none.body.encoded_len(0).unwrap() + PAIR_TWO_INPUT_WIRE_LEN + PAIR_TWO_INPUT_FIRST_WIRE_LEN);
    assert_eq!(k.to_bytes().unwrap().len(), k.encoded_len().unwrap());
}

/// Story 14.8a: a block of EACH shape (one-input only, two-input only, both) round-trips through bytes, through the message (proto) and through a
/// pruned record (version 4), and its body root is the same every way; the codec refuses a count the bytes cannot back and a byte after the list.
#[test]
fn story_14_8a_a_block_of_each_shape_round_trips_through_bytes_message_and_pruned_record() {
    use crate::blocks::agc_block::pruned::{prune_block_bytes, PrunedBlock};
    let k = kat_block();
    let mut one = k.clone();
    one.body.two_input_payments.clear();
    let mut two = k.clone();
    two.body.payments.clear();
    for (name, mut b) in [("one-input", one), ("two-input", two), ("both", k)] {
        b.header.body_root = b.body.body_root_for_network(NET, 0).unwrap();
        let bytes = b.to_bytes().unwrap();
        let back = AgcBlock::from_bytes(&bytes).unwrap();
        assert_eq!(back.to_bytes().unwrap(), bytes, "{name}: bytes");
        assert_eq!(back.body.two_input_payments, b.body.two_input_payments, "{name}");
        let msg = crate::proto::core::AgcBlock::try_from(&b).unwrap();
        let from_msg = AgcBlock::try_from(msg).unwrap();
        assert_eq!(from_msg.to_bytes().unwrap(), bytes, "{name}: message");
        let pruned = prune_block_bytes(NET, &bytes).unwrap();
        let record = PrunedBlock::from_bytes(&pruned).unwrap();
        record.check_body_root(NET).unwrap();
        assert_eq!(record.two_input.len(), b.body.two_input_payments.len(), "{name}");
        assert_eq!(record.two_input_statements().unwrap().iter().map(|p| p.out1).collect::<Vec<_>>(),
            b.body.two_input_payments.iter().map(|p| p.out1).collect::<Vec<_>>());
        // Story 24.7a: the pruned record keeps the statement WITH its trailer, so a flag-1 payment's carried bytes come back whole.
        assert_eq!(record.statements().unwrap().iter().map(|p| p.carried.clone()).collect::<Vec<_>>(),
            b.body.payments.iter().map(|p| p.carried.clone()).collect::<Vec<_>>(), "{name}");
        assert_eq!(record.two_input_statements().unwrap().iter().map(|p| p.carried.clone()).collect::<Vec<_>>(),
            b.body.two_input_payments.iter().map(|p| p.carried.clone()).collect::<Vec<_>>(), "{name}");
    }
    // The count is bounded by the bytes that remain: one more declared than present, and a byte after the last, are refused by name.
    let b = kat_block();
    let bytes = b.to_bytes().unwrap();
    let two_bytes = PAIR_TWO_INPUT_WIRE_LEN + PAIR_TWO_INPUT_FIRST_WIRE_LEN;
    let at = bytes.len() - two_bytes - 4;
    // Story 24.7a: a count is bounded by the SMALLEST two-input payment (793 B): four (3,172 B) cannot be backed by the 2,386 B that follow the count; three (2,379 B)
    // can, by the bytes alone, and the third payment is then refused when it has no flag to read.
    let mut more = bytes.clone();
    more[at..at + 4].copy_from_slice(&4u32.to_le_bytes());
    assert!(matches!(
        AgcBlock::from_bytes(&more),
        Err(AgcBlockError::TwoInputCountMismatch { count: 4, each: PAIR_TWO_INPUT_WIRE_LEN, found }) if found == two_bytes
    ));
    let mut three = bytes.clone();
    three[at..at + 4].copy_from_slice(&3u32.to_le_bytes());
    assert!(matches!(
        AgcBlock::from_bytes(&three),
        Err(AgcBlockError::TwoInputPayment { index: 2, source: WireError::NoFlag { flag_at: 192, found: 0 } })
    ), "{:?}", AgcBlock::from_bytes(&three).err());
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(matches!(AgcBlock::from_bytes(&trailing), Err(AgcBlockError::TrailingBytes { found: 1 })));
    let mut huge = bytes;
    huge[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(AgcBlock::from_bytes(&huge), Err(AgcBlockError::TwoInputCountMismatch { .. })), "refused before anything is allocated");
}

/// Story 14.8a (Story 24.7a: the pair-key sizes): a pruned two-input payment keeps 313 B (`H(proof)` 32 + statement 281), or 1,113 B behind flag 1 (the trailer is
/// kept: it is part of the statement), and `check_body_root` rebuilds the sixth root from the ids it recomputes with no proof; a record of an older version (5)
/// is refused, never misread.
#[test]
fn story_14_8a_a_pruned_two_input_payment_keeps_its_statement_and_rebuilds_the_root() {
    use crate::blocks::agc_block::pruned::{
        is_pruned_record,
        prune_block_bytes,
        PrunedBlock,
        PrunedError,
        PRUNED_FIRST_TWO_INPUT_BYTES,
        PRUNED_MAGIC,
        PRUNED_TWO_INPUT_BYTES,
    };
    assert_eq!((PRUNED_TWO_INPUT_BYTES, PRUNED_FIRST_TWO_INPUT_BYTES), (313, 1_113));
    let k = kat_block();
    let mut none = k.clone();
    none.body.two_input_payments.clear();
    none.header.body_root = none.body.body_root_for_network(NET, 0).unwrap();
    let with = prune_block_bytes(NET, &k.to_bytes().unwrap()).unwrap();
    let without = prune_block_bytes(NET, &none.to_bytes().unwrap()).unwrap();
    assert_eq!(
        with.len() - without.len(),
        PRUNED_TWO_INPUT_BYTES + PRUNED_FIRST_TWO_INPUT_BYTES,
        "one two-input payment of each shape costs 313 B and 1,113 B in a pruned record"
    );
    let full_header = borsh::to_vec(&k.header).unwrap().len();
    assert_eq!(
        k.to_bytes().unwrap().len() - with.len(),
        4 * (PROOF_LEN - 32) + full_header - 155 - 8,
        "the four proofs dropped for their 32 B digests (whatever the shape), `pow_data` swapped for its digest (Story 15.2), the magic added"
    );
    let record = PrunedBlock::from_bytes(&with).unwrap();
    record.check_body_root(NET).unwrap();
    for (i, p) in k.body.two_input_payments.iter().enumerate() {
        assert_eq!(record.two_input[i].id(NET), p.transaction_id_for_network(NET).unwrap(), "two-input payment {i}");
    }
    // A damaged statement byte breaks the root (the id is rebuilt from it).
    let mut bad = with.clone();
    let n = bad.len();
    bad[n - 1] ^= 1;
    assert_eq!(PrunedBlock::from_bytes(&bad).unwrap().check_body_root(NET), Err(PrunedError::BodyRootMismatch));
    // Version 6 (Story 24.7a): an older record is not a pruned record at all.
    assert_eq!(PRUNED_MAGIC[PRUNED_MAGIC.len() - 1], 6);
    let mut old = with;
    old[PRUNED_MAGIC.len() - 1] = 5;
    assert!(!is_pruned_record(&old));
    assert!(matches!(PrunedBlock::from_bytes(&old), Err(PrunedError::NotPruned)));
}

// ---- Story 13.9 (Q-C40, D-225): the transaction id splits statement and proof ---------------------------------------------

#[test]
fn the_transaction_id_known_answer_vector() {
    // The pinned ids for the fixed KAT payments: derived by hand (`hand_transaction_id`) and by `kat_independent.py`.
    let b = kat_block();
    let ids = b.body.transaction_ids_for_network(NET).expect("ids");
    assert_eq!(hex(ids[0].as_slice()), KAT_TX_ID_0);
    assert_eq!(hex(ids[1].as_slice()), KAT_TX_ID_1);
    assert_eq!(hex(b.body.body_root_for_network(NET, 0).expect("root").as_slice()), KAT_BODY_ROOT);
}

#[test]
fn id_recomputes_from_statement_and_proof_digest() {
    use crate::{
        blocks::agc_block::pruned::{prune_block_bytes, PrunedBlock},
        validation::payment::{proof_digest, transaction_id_of_parts},
    };
    let b = block6();
    for p in &b.body.payments {
        let wire = p.to_wire_bytes().expect("wire");
        let (statement, proof) = wire.split_at(wire.len() - PROOF_LEN);
        assert_eq!(statement.len(), p.statement_len());
        assert_eq!(
            transaction_id_of_parts(NET, statement, &proof_digest(proof)),
            p.transaction_id_for_network(NET).expect("id")
        );
    }
    // A pruned record, with no proof in it, rebuilds every id and the block's body_root, which is the header's.
    let record = prune_block_bytes(NET, &b.to_bytes().expect("encode")).expect("prune");
    let pruned = PrunedBlock::from_bytes(&record).expect("decode");
    let want = b.body.transaction_ids_for_network(NET).expect("ids");
    let got: Vec<_> = pruned.payments.iter().map(|p| p.id(NET)).collect();
    assert_eq!(got, want);
    assert_eq!(pruned.body_root(NET).expect("root"), b.body.body_root_for_network(NET, 0).expect("root"));
    assert_eq!(pruned.body_root(NET).expect("root"), b.header.body_root);
    pruned.check_body_root(NET).expect("belongs to its header");
}

#[test]
fn a_pruned_record_is_bound_to_its_statements_and_its_version() {
    use crate::blocks::agc_block::pruned::{is_pruned_record, prune_block_bytes, PrunedBlock, PrunedError, PRUNED_MAGIC};
    let b = block6();
    let record = prune_block_bytes(NET, &b.to_bytes().expect("encode")).expect("prune");
    // A version-1 record (its slot held the id, not H(proof)) and a version-2 record (the 392 B statement of the 6,920 B payment, before
    // Story 14.8) are refused, never misread at this version's offsets.
    assert_eq!(PRUNED_MAGIC[PRUNED_MAGIC.len() - 1], 6, "Story 14.8 (D-234) changed the statement to 266 B: version 3; Story 14.8a added the sixth list: version 4; Story 15.2 stripped the header: version 5; Story 24.7a (the 239 B pair-key statement, the trailer kept): version 6");
    for old in [1u8, 2, 3, 4, 5] {
        let mut v = record.clone();
        v[PRUNED_MAGIC.len() - 1] = old;
        assert!(!is_pruned_record(&v), "version {old}");
        assert!(matches!(PrunedBlock::from_bytes(&v), Err(PrunedError::NotPruned)), "version {old}");
    }
    // One flipped statement byte no longer rebuilds the header's body_root.
    let mut pruned = PrunedBlock::from_bytes(&record).expect("decode");
    pruned.payments[0].statement[0] ^= 1;
    assert!(matches!(pruned.check_body_root(NET), Err(PrunedError::BodyRootMismatch)));
}

#[test]
fn every_statement_and_proof_byte_reaches_the_id() {
    use crate::validation::payment::transaction_id_of_wire_bytes;
    // Both shapes: flag 0 (751 B) and flag 1 (1,551 B, the trailer inside the statement).
    for (index, want_len, statement_len) in [(0usize, PAIR_WIRE_LEN, PAIR_STATEMENT_LEN), (1, PAIR_FIRST_WIRE_LEN, PAIR_STATEMENT_LEN + PAIR_TRAILER_LEN)] {
        let wire = block6().body.payments[index].to_wire_bytes().expect("wire");
        let base = transaction_id_of_wire_bytes(NET, &wire);
        assert_eq!(wire.len(), want_len);
        let mut seen = std::collections::HashSet::new();
        for i in 0..wire.len() {
            let mut w = wire.clone();
            w[i] ^= 1;
            let id = transaction_id_of_wire_bytes(NET, &w);
            assert_ne!(id, base, "payment {index}: byte {i} ({}) is not in the id", if i < statement_len { "statement" } else { "proof" });
            assert!(seen.insert(id), "payment {index}, byte {i}: two flips gave one id");
        }
        // The split is `PROOF_LEN` from the end, so a trailer is in the statement: the id is exactly the one built from the statement's bytes and the digest of the
        // proof, and not from a split one byte off.
        let (statement, proof) = wire.split_at(wire.len() - PROOF_LEN);
        assert_eq!(statement.len(), statement_len);
        assert_eq!(base, crate::validation::payment::transaction_id_of_parts(NET, statement, &crate::validation::payment::proof_digest(proof)));
        let (s1, p1) = wire.split_at(statement_len + 1);
        assert_ne!(base, crate::validation::payment::transaction_id_of_parts(NET, s1, &crate::validation::payment::proof_digest(p1)));
    }
}

#[test]
fn id_separates_list_and_network() {
    use crate::validation::payment::{proof_digest, transaction_id_of_wire_bytes};
    let wire = block6().body.payments[0].to_wire_bytes().expect("wire");
    let id = transaction_id_of_wire_bytes(NET, &wire);
    assert_ne!(id, transaction_id_of_wire_bytes(Network::TestNet, &wire), "the network byte");
    assert_ne!(id, transaction_id_of_wire_bytes(Network::MainNet, &wire), "the network byte");
    // Same two digests under another list's label (13.8: each list is its own domain) is another hash.
    let (statement, proof) = wire.split_at(PAIR_STATEMENT_LEN);
    let d = |b: &[u8]| -> [u8; 32] { blake2::Blake2b::<digest::consts::U32>::digest(b).into() };
    assert_eq!(d(proof), proof_digest(proof));
    for label in ["agc_body.awards", "agc_body.payments", "agc_transaction_v2"] {
        let mut h = tagged(label, NET);
        h.update(d(statement));
        h.update(d(proof));
        let other: [u8; 32] = h.finalize().into();
        assert_ne!(id.as_slice(), &other, "{label}");
    }
    // The split is not the old one-hash id: no second preimage reading of the same bytes.
    let mut old = tagged("agc_transaction", NET);
    old.update((wire.len() as u32).to_le_bytes());
    old.update(&wire);
    let old: [u8; 32] = old.finalize().into();
    assert_ne!(id.as_slice(), &old);
}

#[test]
fn a_proof_variant_needs_fresh_pow() {
    // D-86 still holds under the split id: another valid proof of one statement changes the id, body_root and header hash.
    let again = reprove(1, 5, "same-statement-again-13-9", |_, _| {});
    let original = block6().body.payments[1].clone();
    assert_eq!(again.to_statement_bytes(), original.to_statement_bytes());
    assert_ne!(again.transaction_id_for_network(NET).unwrap(), original.transaction_id_for_network(NET).unwrap());
    let t = with_payments(|p| p[1] = again.clone());
    let mut rehead = t.clone();
    rehead.header.body_root = t.body.body_root_for_network(NET, 0).expect("root");
    assert_ne!(rehead.hash_for_network(NET), block6().hash_for_network(NET));
}

// ---- Story 15.1 (DW-107, the founder 2026-11-06): the header hash binds a hash of `pow_data` ------------------------------------------

const ALL_NETWORKS: [Network; 3] = [Network::LocalNet, Network::TestNet, Network::MainNet];

fn pow_data_of(bytes: &[u8]) -> tari_transaction_components::tari_proof_of_work::PowData {
    tari_transaction_components::tari_proof_of_work::PowData::from_bytes_truncate(bytes)
}

/// Every fixture this module has: the three genesis blocks, block 6, the KAT header.
fn story_15_1_fixtures() -> Vec<(String, Network, AgcBlockHeader)> {
    let mut v = Vec::new();
    for n in ALL_NETWORKS {
        v.push((format!("genesis {n}"), n, get_agc_genesis_block(n).header));
    }
    v.push(("block6".to_string(), NET, block6().header.clone()));
    v.push(("kat header".to_string(), NET, kat_block().header));
    v
}

#[test]
fn story_15_1_two_headers_equal_but_for_pow_data_hash_differently_on_every_network() {
    let mut base = block6().header.clone();
    base.pow.pow_data = pow_data_of(b"base");
    let mut other = base.clone();
    other.pow.pow_data = pow_data_of(b"other");
    let mut empty = base.clone();
    empty.pow.pow_data = pow_data_of(b"");
    let mut maximal = base.clone();
    maximal.pow.pow_data = pow_data_of(&vec![0xAB; 65_535]);
    assert_eq!(maximal.pow.pow_data.len(), 65_535);
    for n in ALL_NETWORKS {
        let all = [&base, &other, &empty, &maximal];
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate().filter(|(j, _)| *j > i) {
                assert_ne!(a.hash_for_network(n), b.hash_for_network(n), "{n}: headers {i} and {j}");
                assert_ne!(a.pow_data_digest_for_network(n), b.pow_data_digest_for_network(n), "{n}: digests {i} and {j}");
                assert_eq!(a.mining_hash_for_network(n), b.mining_hash_for_network(n), "{n}: the mining hash ignores pow");
            }
        }
    }
}

#[test]
fn story_15_1_the_new_hash_is_not_the_old() {
    for (name, n, hd) in story_15_1_fixtures() {
        assert_ne!(hd.hash_for_network(n).as_slice(), &legacy_header_hash(n, &hd), "{name}: the legacy formula chained the raw pow");
        assert_eq!(hd.hash_for_network(n).as_slice(), &hand_header_hash(n, &hd), "{name}: the by-hand formula");
    }
}

#[test]
fn story_15_1_one_definition_the_parts_function_equals_the_hash_and_the_digest_suffices() {
    for (name, n, hd) in story_15_1_fixtures() {
        let digest = hd.pow_data_digest_for_network(n);
        let from_parts = AgcBlockHeader::header_hash_of_parts(n, &hd.mining_hash_for_network(n), hd.pow.pow_algo, &digest, hd.nonce);
        assert_eq!(from_parts, hd.hash_for_network(n), "{name}");
        // Without the bytes: a clone with its pow_data dropped still names the same header from the digest.
        let mut dropped = hd.clone();
        dropped.pow.pow_data = pow_data_of(b"");
        let from_digest_only =
            AgcBlockHeader::header_hash_of_parts(n, &dropped.mining_hash_for_network(n), dropped.pow.pow_algo, &digest, dropped.nonce);
        assert_eq!(from_digest_only, hd.hash_for_network(n), "{name}: the digest alone suffices");
    }
}

#[test]
fn story_15_1_the_label_is_distinct_and_the_digest_is_domain_separated() {
    let labels = [LABEL_HEADER, LABEL_MINING, LABEL_POW_DATA, LABEL_BODY, "agc_body.awards", "agc_body.stage_actions", "agc_body.cancels", "agc_body.foundation", "agc_body.term", "agc_transaction"];
    for (i, a) in labels.iter().enumerate() {
        for b in labels.iter().skip(i + 1) {
            assert_ne!(a, b);
        }
    }
    assert_eq!(LABEL_POW_DATA, "agc_block_header.pow_data");
    let hd = kat_block().header;
    let digest = hd.pow_data_digest_for_network(NET);
    let plain: [u8; 32] = blake2::Blake2b::<digest::consts::U32>::digest(borsh::to_vec(&hd.pow.pow_data).unwrap()).into();
    assert_ne!(digest.as_slice(), &plain, "not Blake2b of the bytes unlabelled");
    assert_ne!(digest, hd.pow_data_digest_for_network(Network::MainNet), "the network byte is in the digest");
    assert_eq!(digest.as_slice(), &hand_pow_data_digest(NET, &hd));
}

/// Story 15.1 SAVES NO BYTES: `pow_data` is still carried in full, so every encoded header is the length it was.
#[test]
fn story_15_1_nothing_else_moved_and_it_saves_no_bytes() {
    let b = kat_block();
    assert_eq!(hex(b.header.mining_hash_for_network(NET).as_slice()), KAT_MINING_HASH, "the mining hash did not move");
    let header_bytes = borsh::to_vec(&b.header).expect("header");
    // The by-hand layout (`hand_block_bytes`) is untouched, and so is the header's length: 2+8+32+8+32+32 + 1+4+len+8.
    assert_eq!(header_bytes.len(), 2 + 8 + 32 + 8 + 32 + 32 + 1 + 4 + b.header.pow.pow_data.len() + 8);
    assert_eq!(&hand_block_bytes(&b)[..header_bytes.len()], &header_bytes[..]);
    // aux_chain_id is derived from the legacy genesis and did not move: it equals MANIFEST.derived's lines.
    let derived = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../genesis/MANIFEST.derived")).expect("MANIFEST.derived");
    for (net, pinned) in [
        ("mainnet", "e1896a922241badfefc54912ee49ee1b22974cb97cdf5041ad07be5262dc496f"),
        ("testnet", "85526fe49ec0d276bb5416b79b6e65342e955f97ae90b6c12a2b3db096962a05"),
        ("localnet", "b53fa8337bcc51ede3d68ac64f89e8a30200c923759bc586f223d714a1094aa7"),
    ] {
        let want = format!("{net}.aux_chain_id = {pinned}");
        assert!(derived.lines().any(|l| l == want), "{net}: aux_chain_id in MANIFEST.derived moved (only G may)");
    }
}

// Story 17.20 (D-828, D-829 A6): the list set is a function of the header's version; the golden corpus and the table's tests.
#[path = "lists_tests.rs"]
mod lists_tests;
