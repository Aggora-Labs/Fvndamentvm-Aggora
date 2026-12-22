//! Story 17.26a (D-837, D-900, D-901, D-904, D-907) `[CANDIDATE]`: the vectors of the payment statement (`payment`, `payment2`), written to
//! `testdata/cases.json` and `testdata/cases2.json`. Written beside the old statement's by Story 17.26a (`payment_v2`, `testdata/cases_v2.json`);
//! Story 24.7a made them the running names and removed the old ones.
//!
//!     cargo run --release --locked -- json  > ../testdata/cases.json
//!     cargo run --release --locked -- json2 > ../testdata/cases2.json
//!
//! Go computes none of it. The nullifier, the two output digests and the trailer hash are written out HERE from `agc-poseidon2`'s sponge:
//! the crate's `ciphertext_digest` is the running statement's and is not called. `k` and its path come from `reference/phase1-math`.
//!
//! A case is a COMPLETE witness with exactly the relations it means to break broken. An attack case also carries `forge`: what a freed wire
//! would have to hold for it to solve (the real circuit has no such wire; the mutation suites make one).
use super::*;
use phase1_math::k_tree::{FrozenKTree, K_TREE_DEPTH};

/// Story 18.20 criterion 5: the generator of valid statements (`gen` subcommand), a child module so it builds with these builders; it
/// writes nothing to `json` or `json2`.
#[path = "gen.rs"]
pub(crate) mod generator;

// ---- a sparse note tree: exactly the given leaves, every other subtree a fixed filler ----------------------------------------------

fn filler(level: usize, idx: u64) -> BigUint {
    h(&[&tag("AGC/test/filler"), &u(level as u128), &u(idx as u128)])
}
/// A node of a sparse tree holding exactly `leaves` (index, commitment); every other subtree is a fixed filler.
fn node(level: usize, idx: u64, leaves: &[(u64, BigUint)]) -> BigUint {
    if !leaves.iter().any(|(i, _)| (i >> level) == idx) {
        return filler(level, idx);
    }
    if level == 0 {
        return leaves.iter().find(|(i, _)| *i == idx).unwrap().1.clone();
    }
    h_node(&node(level - 1, 2 * idx, leaves), &node(level - 1, 2 * idx + 1, leaves))
}
fn path_of(i: u64, leaves: &[(u64, BigUint)]) -> Vec<BigUint> {
    (0..DEPTH).map(|l| node(l, (i >> l) ^ 1, leaves)).collect()
}


/// Both view tags are 4 bytes (D-904 item 4, D-907 item 1).
const VTAG: usize = 4;
/// What each digest binds of the bytes carried: ciphertext || tag.
const BLOB2: usize = CT + VTAG;
/// The handshake trailer of a first payment (D-848 item 2).
const HANDSHAKE: usize = 800;
const K_LEAVES: u32 = 1 << K_TREE_DEPTH;

const PUBLIC_ONE: [&str; 10] = ["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"];
const PUBLIC_TWO: [&str; 13] = ["root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"];

// ---- the roles that are new -----------------------------------------------------------------------------------------------------

/// H(TAG_NULLIFIER, sk, commitment, r) (D-900 item 2).
fn h_null_r(sk: &BigUint, c: &BigUint, r: &BigUint) -> BigUint {
    h(&[&tag("AGC/v1/nullifier"), sk, c, r])
}

/// The OLD statement's nullifier, H(TAG_NULLIFIER, sk, commitment), with no `r`: what a wallet or node of before Story 24.7a would publish. The
/// circuits refuse it (the attack cases that use it); nothing else computes it.
fn h_null_old(sk: &BigUint, c: &BigUint) -> BigUint {
    h(&[&tag("AGC/v1/nullifier"), sk, c])
}

/// The words of a byte string: 31-byte big-endian words from the front, the last one shorter, never padded.
fn words(bytes: &[u8]) -> Vec<BigUint> {
    bytes.chunks(31).map(BigUint::from_bytes_be).collect()
}

/// Slot 0: H(TAG_CIPHERTEXT, 44, w0, w1, h). Slot 1 (`trailer_hash` = None): H(TAG_CIPHERTEXT, 44, w0, w1).
fn h_digest(ct: &[u8], vtag: &[u8], trailer_hash: Option<&BigUint>) -> BigUint {
    let blob = [ct, vtag].concat();
    let (t, len, w) = (tag("AGC/v1/ciphertext"), u(blob.len() as u128), words(&blob));
    let mut v: Vec<&BigUint> = vec![&t, &len];
    v.extend(w.iter());
    v.extend(trailer_hash);
    h(&v)
}

/// h = H(TAG_TRAILER, L, words) over `flag || trailer` (D-901 item 1, D-907 item 4): L is 1 (flag 0) or 801 (flag 1 and the handshake).
fn h_trailer(flag_and_trailer: &[u8]) -> BigUint {
    let (t, len, w) = (tag("AGC/v1/trailer"), u(flag_and_trailer.len() as u128), words(flag_and_trailer));
    let mut v: Vec<&BigUint> = vec![&t, &len];
    v.extend(w.iter());
    h(&v)
}

fn handshake() -> Vec<u8> {
    let mut b = vec![1u8];
    b.extend(bytes_seed(HANDSHAKE, 7));
    b
}

fn k_tree() -> &'static FrozenKTree {
    use std::sync::OnceLock;
    static T: OnceLock<FrozenKTree> = OnceLock::new();
    T.get_or_init(|| FrozenKTree::build(k_table(), |x| hash(x)).expect("every input is a canonical field element"))
}

/// The path of the leaf of `age`; an age with no leaf gets the path of its low 13 bits, which a gadget that forgot to bound it would walk.
fn k_path(age: &BigUint) -> Vec<BigUint> {
    let index = u32::try_from(age % u(K_LEAVES as u128)).expect("13 bits");
    k_tree().path(index).expect("an age with a leaf").iter().map(|x| from_field(x)).collect()
}

/// The table's entry for an age that is a u32 (clamped past the end, as `KTable::k`); zero for anything wider.
fn k_at(age: &BigUint) -> BigUint {
    u32::try_from(age).map(|a| u(k_of(a))).unwrap_or_else(|_| u(0))
}

/// `amount - spent` as the field sees it.
fn less(amount: &BigUint, spent: &BigUint) -> BigUint {
    if amount >= spent {
        amount - spent
    } else {
        p() - (spent - amount)
    }
}

fn q(x: &BigUint) -> String {
    format!("\"{}\"", hx(x))
}
fn list(v: &[BigUint]) -> String {
    v.iter().map(q).collect::<Vec<_>>().join(",")
}

struct Case<S> {
    name: String,
    expect: &'static str,
    why: &'static str,
    forge: Vec<(BigUint, BigUint)>,
    s: S,
}

struct Cases<S>(Vec<Case<S>>);

impl<S> Cases<S> {
    fn accept(&mut self, name: &str, s: S) {
        self.0.push(Case { name: name.into(), expect: "accept", why: "", forge: vec![], s });
    }
    fn refuse(&mut self, name: &str, why: &'static str, s: S) {
        self.0.push(Case { name: name.into(), expect: "refuse", why, forge: vec![], s });
    }
    fn attack(&mut self, name: &str, why: &'static str, forge: Vec<(BigUint, BigUint)>, s: S) {
        self.0.push(Case { name: name.into(), expect: "refuse", why, forge, s });
    }
}

fn json_cases<S>(cases: &[Case<S>], witness: fn(&S) -> String) -> String {
    cases
        .iter()
        .map(|c| {
            let forge = c.forge.iter().map(|(a, b)| format!("[{},{}]", q(a), q(b))).collect::<Vec<_>>().join(",");
            format!(
                "{{\"name\":\"{}\",\"expect\":\"{}\",\"why\":\"{}\",\"forge\":[{forge}],\"w\":{{{}}}}}",
                esc(&c.name),
                esc(c.expect),
                esc(c.why),
                witness(&c.s)
            )
        })
        .collect::<Vec<_>>()
        .join(",\n    ")
}

// ---- Story 24.7c (D-909 1(a)): one attack case per FREED WIRE ------------------------------------------------------------------------
//
// A multi-site wire is load-bearing at a site when a prover who may choose what THAT site reads can prove something false. Each case
// below is the complete witness of one such lie, and `forge` says what the freed copy must answer: (the wire's honest value, the value the
// prover puts there). The circuit has no freed copy and refuses every one; the mutant of ../mutants_v2.py (or ../mutants2_v2.py) that
// frees that one site accepts it, and no other does. `mutants_v2.py` holds the table that ties wire, site, mutant and case.

fn addf(a: &BigUint, b: &BigUint) -> BigUint {
    (a + b) % p()
}
fn subf(a: &BigUint, b: &BigUint) -> BigUint {
    (a + p() - (b % p())) % p()
}

/// H(TAG_K_LEAF, age, k), written out as the other new roles are.
fn k_leaf_of(age: &BigUint, k: &BigUint) -> BigUint {
    h(&[&tag("AGC/v1/k-leaf"), age, k])
}

/// A note that is not the spender's: the one the attacks borrow a place in the tree from.
fn borrowed_note() -> BigUint {
    h_note(&h_pk(&u(0xbeef)), &u(COIN), &u(9), &u(3))
}
const VICTIM_SK: u128 = 0x71c7;

/// The six reads of one level of a tree walk (`left = Select(bit, path, cur)`, `right = cur + path - left`, `H(left, right)`): the
/// sibling, the running node and the left child are each read twice.
const WALK_SITES: [(&str, &str); 6] =
    [("path", "select"), ("path", "sum"), ("node", "select"), ("node", "sum"), ("left", "sum"), ("left", "hash")];

/// The bit of the position at the lie's level that each site's lie needs (a copy that is not read on a side is not load-bearing there).
fn walk_bit(wire: &str, site: &str) -> u32 {
    u32::from(!matches!((wire, site), ("node", "select") | ("left", "hash")))
}

/// The lie at one level: the walk arrives with `cur`, which is not a child of the real node (`lr`, `rr`), and still reaches that node.
/// Returns the sibling the witness carries and what the freed copy answers.
fn walk_lie(wire: &str, site: &str, cur: &BigUint, lr: &BigUint, rr: &BigUint) -> (BigUint, (BigUint, BigUint)) {
    let both = subf(&addf(lr, rr), cur); // lr + rr - cur
    match (wire, site) {
        // left = path', right = cur + path - path'
        ("path", "select") => (both.clone(), (both, lr.clone())),
        // left = path = lr, right = cur + path' - lr
        ("path", "sum") => (lr.clone(), (lr.clone(), both)),
        // left = cur', right = cur + path - cur'
        ("node", "select") => (both, (cur.clone(), lr.clone())),
        // left = path = lr, right = cur'
        ("node", "sum") => (lr.clone(), (cur.clone(), rr.clone())),
        // left = path = lr, right = cur + lr - left'
        ("left", "sum") => (lr.clone(), (lr.clone(), subf(&addf(cur, lr), rr))),
        // left = cur, right = path = rr, the node hashes (left', rr)
        ("left", "hash") => (rr.clone(), (cur.clone(), lr.clone())),
        _ => unreachable!("not a walk site"),
    }
}

// ---- one input ----------------------------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct One {
    sk: BigUint,
    amount: BigUint,
    r_in: BigUint,
    stamp: BigUint,
    index: BigUint,
    path: Vec<BigUint>,
    epoch: BigUint,
    age: BigUint,
    k: BigUint,
    k_path: Vec<BigUint>,
    city: BigUint,
    fee: BigUint,
    owed: BigUint,
    pk0: BigUint,
    v0: BigUint,
    r0: BigUint,
    pk1: BigUint,
    v1: BigUint,
    r1: BigUint,
    c0: Vec<u8>,
    t0: Vec<u8>,
    c1: Vec<u8>,
    t1: Vec<u8>,
    th: BigUint,
    // derived (derive() recomputes them; a case overrides them afterwards to break exactly one relation)
    root: BigUint,
    nullifier: BigUint,
    out0: BigUint,
    out1: BigUint,
    d0: BigUint,
    d1: BigUint,
}

impl One {
    fn c_in(&self) -> BigUint {
        h_note(&h_pk(&self.sk), &self.amount, &self.r_in, &self.stamp)
    }
    fn derive(&mut self) {
        let c = self.c_in();
        self.root = up(&c, &self.index, &self.path);
        self.nullifier = h_null_r(&self.sk, &c, &self.r_in);
        self.out0 = h_note(&self.pk0, &self.v0, &self.r0, &self.epoch);
        self.out1 = h_note(&self.pk1, &self.v1, &self.r1, &self.epoch);
        self.d0 = h_digest(&self.c0, &self.t0, Some(&self.th));
        self.d1 = h_digest(&self.c1, &self.t1, None);
    }
    /// Slot 1 takes what is left, so conservation holds in the field whatever the other terms are.
    fn balance(&mut self) {
        self.v1 = less(&self.amount, &(&self.v0 + &self.owed + &self.fee));
        self.derive();
    }
    /// `k` and its path replaced, `owed` the minimum for that `k`, slot 1 rebalanced.
    fn at_k(&mut self, k: BigUint, path: Vec<BigUint>) {
        self.k = k;
        self.k_path = path;
        self.owed = owed_honest(&self.amount, &self.k);
        self.balance();
    }
    /// The age claimed, with the table's own k and path for it. The stamp and epoch are left as they are.
    fn at_age(&mut self, age: BigUint) {
        self.age = age.clone();
        self.at_k(k_at(&age), k_path(&age));
    }
}

fn one(amount: u128, stamp: u128, epoch: u128, v0: u128, fee: u128) -> One {
    let age = u(epoch - stamp);
    let owed = owed_honest(&u(amount), &k_at(&age));
    let mut s = One {
        sk: u(0x5eed), amount: u(amount), r_in: u(7), stamp: u(stamp), index: u(12345), path: (0..DEPTH as u128).map(|i| u(1000 + i)).collect(),
        epoch: u(epoch), age: age.clone(), k: k_at(&age), k_path: k_path(&age), city: u(12345), fee: u(fee), owed,
        pk0: u(99), v0: u(v0), r0: u(11), pk1: h_pk(&u(0x5eed)), v1: u(0), r1: u(13),
        c0: bytes_seed(CT, 3), t0: vec![5, 6, 7, 8], c1: bytes_seed(CT, 11), t1: vec![13, 14, 15, 16], th: h_trailer(&[0]),
        root: u(0), nullifier: u(0), out0: u(0), out1: u(0), d0: u(0), d1: u(0),
    };
    s.balance();
    s
}

/// 1,000 AGC held 12 epochs (stamp 3, epoch 15), 400 AGC to slot 0, a fee of 1,000 base units, the rest to slot 1.
fn valid_one() -> One {
    one(1000 * COIN, 3, 15, 400 * COIN, 1000)
}

fn cases_one() -> Vec<Case<One>> {
    let mut c: Cases<One> = Cases(vec![]);
    let b = valid_one();
    let scale = pow2(64);
    let with = |f: &dyn Fn(&mut One)| {
        let mut s = valid_one();
        f(&mut s);
        s
    };
    // derived again after the change
    let derived = |f: &dyn Fn(&mut One)| {
        let mut s = valid_one();
        f(&mut s);
        s.derive();
        s
    };

    // ---- accepted ----
    c.accept("valid", b.clone());
    c.accept("age_0_owes_nothing", one(5 * COIN, 9, 9, 5 * COIN - 10, 10));
    for age in [1u128, 7_908, 7_909, 7_910, 8_000, 8_191] {
        c.accept(&format!("age_{age}"), one(1000 * COIN, 5, 5 + age, 0, 0));
    }
    c.accept("largest_note", one(MAX64, 3, 15, 1000, 7));
    c.accept("largest_note_at_k_zero", one(MAX64, 0, 8000, 0, 0));
    c.accept("zero_note", one(0, 3, 15, 0, 0));
    c.accept("city_0", with(&|s| s.city = u(0)));
    c.accept("city_65535", with(&|s| s.city = u(65535)));
    for (name, index) in [("index_0", u(0)), ("index_2_pow_32", pow2(32)), ("index_last_leaf", pow2(40) - u(1))] {
        c.accept(name, derived(&|s| s.index = index.clone()));
    }
    {
        let other = derived(&|s| s.index = u(54321));
        assert_eq!(other.nullifier, b.nullifier, "the nullifier must not depend on the index");
        assert_ne!(other.root, b.root);
        c.accept("nullifier_does_not_depend_on_the_index", other);
    }
    c.accept("both_outputs_to_other_keys", derived(&|s| s.pk1 = u(0xdead)));
    c.accept("both_outputs_to_the_spender", derived(&|s| s.pk0 = h_pk(&s.sk)));
    c.accept(
        "outputs_in_either_order",
        derived(&|s| {
            std::mem::swap(&mut s.pk0, &mut s.pk1);
            std::mem::swap(&mut s.v0, &mut s.v1);
            std::mem::swap(&mut s.r0, &mut s.r1);
            std::mem::swap(&mut s.c0, &mut s.c1);
            std::mem::swap(&mut s.t0, &mut s.t1);
        }),
    );
    {
        // the sweep's zero change, now to any key: slot 0 takes everything, slot 1 is worth nothing
        let all: u128 = (&b.v0 + &b.v1).try_into().unwrap();
        let mut s = one(1000 * COIN, 3, 15, all, 1000);
        assert_eq!(s.v1, u(0));
        s.pk1 = u(0x0b0b);
        s.derive();
        c.accept("zero_value_output_to_a_key_nobody_holds", s);
    }
    c.accept("handshake_trailer", derived(&|s| s.th = h_trailer(&handshake())));
    c.accept("trailer_hash_p_minus_1", derived(&|s| s.th = p() - u(1)));
    c.accept(
        "ciphertext_that_does_not_decrypt",
        derived(&|s| {
            s.c0 = bytes_seed(CT, 200);
            s.t0 = vec![255; VTAG];
        }),
    );
    for (name, byte) in [("bytes_all_zero", 0u8), ("bytes_all_255", 255)] {
        c.accept(
            name,
            derived(&|s| {
                s.c0 = vec![byte; CT];
                s.c1 = vec![byte; CT];
                s.t0 = vec![byte; VTAG];
                s.t1 = vec![byte; VTAG];
            }),
        );
    }
    c.accept("sk_zero", derived(&|s| s.sk = u(0)));
    c.accept("sk_p_minus_1", derived(&|s| s.sk = p() - u(1)));
    c.accept("blindings_zero", derived(&|s| { s.r_in = u(0); s.r0 = u(0); s.r1 = u(0); }));
    c.accept("epoch_u32_max", one(1000 * COIN, u32::MAX as u128 - 12, u32::MAX as u128, 400 * COIN, 1000));
    {
        let w = one(COIN, 3, 15, 0, 0);
        assert_eq!(w.owed, u(58_377_194), "the worked example (design 4.1)");
        c.accept("worked_example_owes_58377194", w);
    }

    // ---- owed and conservation ----
    c.refuse("overpaid_owed", "owed", with(&|s| { s.owed = &s.owed + u(1); s.balance(); }));
    c.refuse("underpaid_owed", "owed", with(&|s| { s.owed = &s.owed - u(1); s.balance(); }));
    c.refuse("owes_nothing_at_age_12", "owed", with(&|s| { s.owed = u(0); s.balance(); }));
    c.refuse("owed_2_pow_64", "range", with(&|s| s.owed = pow2(64)));
    c.refuse("value_created", "conservation", derived(&|s| s.v1 = &s.v1 + u(1)));
    c.refuse("value_destroyed", "conservation", derived(&|s| s.v1 = &s.v1 - u(1)));
    c.refuse("fee_plus_1", "conservation", with(&|s| s.fee = &s.fee + u(1)));
    c.refuse(
        "both_outputs_take_the_larger_value",
        "conservation",
        derived(&|s| {
            let m = s.v0.clone().max(s.v1.clone());
            s.v0 = m.clone();
            s.v1 = m;
        }),
    );
    c.refuse("values_exchanged_commitments_kept", "out0", with(&|s| std::mem::swap(&mut s.v0, &mut s.v1)));
    c.refuse("commitments_exchanged_in_the_statement", "out0", with(&|s| std::mem::swap(&mut s.out0, &mut s.out1)));
    c.refuse("city_65536", "city", with(&|s| s.city = u(65536)));
    c.refuse("city_u32_max", "city", with(&|s| s.city = u(u32::MAX as u128)));

    // ---- the tree ----
    c.refuse("note_outside_the_tree", "tree", with(&|s| s.root = addm(&s.root, 1)));
    c.refuse("wrong_path", "tree", with(&|s| s.path[DEPTH - 1] = addm(&s.path[DEPTH - 1], 1)));
    c.refuse("wrong_leaf_index", "tree", with(&|s| s.index = &s.index ^ u(1)));
    c.refuse("amount_not_committed", "tree", with(&|s| s.amount = addm(&s.amount, 1)));
    c.refuse("key_that_does_not_own_the_note", "tree", with(&|s| s.sk = addm(&s.sk, 1)));
    c.refuse("r_in_not_committed", "tree", with(&|s| s.r_in = addm(&s.r_in, 1)));
    {
        let mut z = derived(&|s| s.index = u(0));
        z.index = pow2(40);
        c.refuse("index_2_pow_40", "range", z);
        let mut alias = derived(&|s| s.index = u(5));
        alias.index = pow2(40) + u(5);
        c.refuse("index_aliasing_a_real_leaf_modulo_2_pow_40", "range", alias);
    }

    // ---- the nullifier ----
    c.refuse("wrong_nullifier", "nullifier", with(&|s| s.nullifier = addm(&s.nullifier, 1)));
    c.refuse("nullifier_of_the_old_statement_without_r", "nullifier", with(&|s| s.nullifier = h_null_old(&s.sk, &s.c_in())));
    c.refuse("nullifier_from_pk", "nullifier", with(&|s| s.nullifier = h_null_r(&h_pk(&s.sk), &s.c_in(), &s.r_in)));
    for (name, other) in [("free_r_in_the_nullifier", u(0x1234)), ("r_plus_1_in_the_nullifier", &b.r_in + u(1)), ("r_zero_in_the_nullifier", u(0))] {
        let s = with(&|s| s.nullifier = h_null_r(&s.sk, &s.c_in(), &other));
        c.attack(name, "nullifier", vec![(b.r_in.clone(), other.clone())], s);
    }
    for (name, other) in [("nullifier_over_slot_0s_r", b.r0.clone()), ("nullifier_over_slot_1s_r", b.r1.clone())] {
        let s = with(&|s| s.nullifier = h_null_r(&s.sk, &s.c_in(), &other));
        c.attack(name, "nullifier", vec![(b.r_in.clone(), other.clone())], s);
    }

    // ---- the age and the table ----
    for (name, age) in [("age_one_below", 11u128), ("age_one_above", 13), ("age_zero_claimed_stamp_kept", 0)] {
        // k, its path, owed and the outputs are all honest for the claimed age: only `stamp + age == epoch` is false
        c.refuse(name, "age", with(&|s| s.at_age(u(age))));
    }
    {
        let mut s = one(5 * COIN, 15, 15, 5 * COIN, 0);
        s.stamp = u(16);
        s.derive();
        c.refuse("note_from_the_future", "age", s);
    }
    c.refuse("k_of_another_age", "k_lookup", with(&|s| s.at_k(k_at(&u(13)), k_path(&u(13)))));
    c.refuse("k_plus_1", "k_lookup", with(&|s| { let (k, path) = (&s.k + u(1), s.k_path.clone()); s.at_k(k, path); }));
    c.refuse("k_minus_1", "k_lookup", with(&|s| { let (k, path) = (&s.k - u(1), s.k_path.clone()); s.at_k(k, path); }));
    c.refuse("k_is_the_scale_nothing_owed", "k_lookup", with(&|s| { let path = s.k_path.clone(); s.at_k(scale.clone(), path); }));
    c.refuse("wrong_k_path", "k_lookup", with(&|s| s.k_path[K_TREE_DEPTH - 1] = addm(&s.k_path[K_TREE_DEPTH - 1], 1)));
    c.refuse("k_path_of_another_age", "k_lookup", with(&|s| s.k_path = k_path(&u(13))));
    {
        let mut s = one(0, 3, 15, 0, 0);
        s.k = &scale + u(1);
        c.refuse("k_above_the_scale_zero_note", "k_lookup", s.clone());
        s.k = p() - u(1);
        c.refuse("k_is_p_minus_1_zero_note", "range", s);
    }
    c.refuse("age_8192_has_no_leaf", "k_lookup", one(1000 * COIN, 0, 8_192, 0, 0));
    {
        // (i) a free lookup age: the age equation holds with the true age 12, the lookup is asked for age 0, whose k = 2^64 owes nothing
        let mut s = b.clone();
        s.at_k(scale.clone(), k_path(&u(0)));
        assert_eq!(s.owed, u(0));
        c.attack("free_lookup_age_owes_nothing", "k_lookup", vec![(b.age.clone(), u(0))], s);
        // (ii) a free k into the demurrage check: the lookup holds with the table's k(12), the owed is computed at 2^64
        let mut s = b.clone();
        s.owed = u(0);
        s.balance();
        c.attack("free_k_into_owed_owes_nothing", "owed", vec![(b.k.clone(), scale.clone())], s);
    }

    // ---- the outputs ----
    c.refuse("wrong_out0", "out0", with(&|s| s.out0 = addm(&s.out0, 1)));
    c.refuse("wrong_out1", "out1", with(&|s| s.out1 = addm(&s.out1, 1)));
    c.refuse("out0_stamped_with_another_epoch", "out0", with(&|s| s.out0 = h_note(&s.pk0, &s.v0, &s.r0, &(&s.epoch + u(1)))));
    c.refuse("out1_stamped_with_another_epoch", "out1", with(&|s| s.out1 = h_note(&s.pk1, &s.v1, &s.r1, &(&s.epoch + u(1)))));
    c.refuse("out0_to_a_key_other_than_the_witness", "out0", with(&|s| s.out0 = h_note(&u(0xbad), &s.v0, &s.r0, &s.epoch)));
    c.refuse("out1_to_a_key_other_than_the_witness", "out1", with(&|s| s.out1 = h_note(&u(0xbad), &s.v1, &s.r1, &s.epoch)));

    // ---- the digests ----
    c.refuse("cipher0_first_byte_swapped", "digest0", with(&|s| s.c0[0] ^= 1));
    c.refuse("cipher0_last_byte_swapped", "digest0", with(&|s| s.c0[CT - 1] ^= 1));
    c.refuse("tag0_first_byte_swapped", "digest0", with(&|s| s.t0[0] ^= 1));
    c.refuse("tag0_last_byte_swapped", "digest0", with(&|s| s.t0[VTAG - 1] ^= 1));
    c.refuse("cipher1_first_byte_swapped", "digest1", with(&|s| s.c1[0] ^= 1));
    c.refuse("cipher1_last_byte_swapped", "digest1", with(&|s| s.c1[CT - 1] ^= 1));
    c.refuse("tag1_first_byte_swapped", "digest1", with(&|s| s.t1[0] ^= 1));
    c.refuse("tag1_last_byte_swapped", "digest1", with(&|s| s.t1[VTAG - 1] ^= 1));
    c.refuse(
        "slot_ciphertexts_exchanged",
        "digest0",
        with(&|s| {
            std::mem::swap(&mut s.c0, &mut s.c1);
            std::mem::swap(&mut s.t0, &mut s.t1);
        }),
    );
    c.refuse("trailer_hash_changed_to_a_handshake", "digest0", with(&|s| s.th = h_trailer(&handshake())));
    c.refuse("trailer_hash_plus_1", "digest0", with(&|s| s.th = addm(&s.th, 1)));
    c.refuse("trailer_hash_zero", "digest0", with(&|s| s.th = u(0)));
    c.refuse("digest0_plus_1", "digest0", with(&|s| s.d0 = addm(&s.d0, 1)));
    c.refuse("digest0_minus_1", "digest0", with(&|s| s.d0 = addm(&s.d0, -1)));
    c.refuse("digest1_plus_1", "digest1", with(&|s| s.d1 = addm(&s.d1, 1)));
    c.refuse("digest1_minus_1", "digest1", with(&|s| s.d1 = addm(&s.d1, -1)));
    c.refuse("digest0_in_slot_1s_form", "digest0", with(&|s| s.d0 = h_digest(&s.c0, &s.t0, None)));
    c.refuse("digest1_in_slot_0s_form", "digest1", with(&|s| s.d1 = h_digest(&s.c1, &s.t1, Some(&s.th))));
    c.refuse("digests_exchanged", "digest0", with(&|s| std::mem::swap(&mut s.d0, &mut s.d1)));

    // ---- one negative variable, every other relation consistent: only that variable's range check can refuse ----
    {
        let neg5 = p() - u(5);
        c.refuse("fee_wraps_modulo_p", "range", derived(&|s| { s.v0 = &s.v0 + &s.fee + u(5); s.fee = neg5.clone(); }));
        c.refuse("v0_wraps_modulo_p", "range", derived(&|s| { s.v1 = &s.v1 + &s.v0 + u(5); s.v0 = neg5.clone(); }));
        c.refuse("v1_wraps_modulo_p", "range", derived(&|s| { s.v0 = &s.v0 + &s.v1 + u(5); s.v1 = neg5.clone(); }));
        // stamp = -5 and age = epoch + 5 = 20, a real age of the table: the age equation holds in the field
        c.refuse("stamp_wraps_modulo_p", "range", with(&|s| { s.stamp = neg5.clone(); s.at_age(&s.epoch + u(5)); }));
        c.refuse("age_wraps_modulo_p", "range", derived(&|s| { s.stamp = &s.epoch + u(5); s.age = neg5.clone(); }));
        // an epoch above 2^32 - 1 from a legal u32 stamp and a legal age
        c.refuse(
            "epoch_above_u32",
            "range",
            with(&|s| {
                s.stamp = pow2(32) - u(1);
                s.epoch = &s.stamp + u(4);
                s.at_age(u(4));
            }),
        );
        c.refuse("amount_2_pow_64_consistent", "range", with(&|s| { s.amount = pow2(64); s.at_age(s.age.clone()); }));
    }
    freed_one(&mut c);
    c.0
}

/// The freed-wire cases of the one-input circuit.
fn freed_one(c: &mut Cases<One>) {
    let b = valid_one();
    let scale = pow2(64);
    let x = u(7 * COIN);
    let c_in = b.c_in();
    let pk = h_pk(&b.sk);
    let with = |f: &dyn Fn(&mut One)| {
        let mut s = valid_one();
        f(&mut s);
        s
    };
    let mut add = |name: &str, why: &'static str, from: BigUint, to: BigUint, s: One| c.attack(name, why, vec![(from, to)], s);

    // sk: the key derivation and the nullifier
    let other_sk = &b.sk + u(1);
    add("freed_sk_at_key", "tree", other_sk.clone(), b.sk.clone(), with(&|s| {
        s.sk = other_sk.clone();
        s.nullifier = h_null_r(&s.sk, &c_in, &s.r_in);
    }));
    add("freed_sk_at_nullifier", "nullifier", b.sk.clone(), other_sk.clone(), with(&|s| s.nullifier = h_null_r(&other_sk, &c_in, &s.r_in)));
    // pk (DW-1896): a thief's sk, the victim's note in the tree, the nullifier H(thief_sk, c_victim, r)
    let victim = h_pk(&u(VICTIM_SK));
    add("freed_pk_at_commitment", "tree", pk.clone(), victim.clone(), with(&|s| {
        let theirs = h_note(&victim, &s.amount, &s.r_in, &s.stamp);
        s.root = up(&theirs, &s.index, &s.path);
        s.nullifier = h_null_r(&s.sk, &theirs, &s.r_in);
    }));
    // amount: the commitment, the demurrage check, conservation
    add("freed_amount_at_commitment", "tree", b.amount.clone(), u(COIN), with(&|s| {
        let small = h_note(&pk, &u(COIN), &s.r_in, &s.stamp);
        s.root = up(&small, &s.index, &s.path);
        s.nullifier = h_null_r(&s.sk, &small, &s.r_in);
    }));
    add("freed_amount_at_demurrage", "owed", b.amount.clone(), u(0), with(&|s| {
        s.owed = u(0);
        s.balance();
    }));
    add("freed_amount_at_conservation", "conservation", b.amount.clone(), &b.amount + &x, with(&|s| {
        s.v0 = &s.v0 + &x;
        s.derive();
    }));
    // owed: the demurrage check, conservation
    add("freed_owed_at_demurrage", "owed", u(0), b.owed.clone(), with(&|s| {
        s.owed = u(0);
        s.balance();
    }));
    add("freed_owed_at_conservation", "conservation", b.owed.clone(), &b.owed - u(7), with(&|s| {
        s.v0 = &s.v0 + u(7);
        s.derive();
    }));
    // stamp: the commitment, the age equation
    let young = || {
        let mut s = valid_one();
        s.at_age(u(0));
        s
    };
    add("freed_stamp_at_age", "age", b.stamp.clone(), b.epoch.clone(), young());
    add("freed_stamp_at_commitment", "tree", b.epoch.clone(), b.stamp.clone(), {
        let mut s = young();
        s.stamp = s.epoch.clone();
        s.derive();
        s.root = b.root.clone();
        s.nullifier = b.nullifier.clone();
        s
    });
    // epoch: the age equation, each output's stamp
    add("freed_epoch_at_age", "age", b.epoch.clone(), b.stamp.clone(), young());
    let next = &b.epoch + u(1);
    add("freed_epoch_at_out0", "out0", b.epoch.clone(), next.clone(), with(&|s| s.out0 = h_note(&s.pk0, &s.v0, &s.r0, &next)));
    add("freed_epoch_at_out1", "out1", b.epoch.clone(), next.clone(), with(&|s| s.out1 = h_note(&s.pk1, &s.v1, &s.r1, &next)));
    // r: the commitment (the nullifier's half is free_r_in_the_nullifier above)
    let other_r = u(0x4321);
    add("freed_r_at_commitment", "tree", other_r.clone(), b.r_in.clone(), with(&|s| {
        s.r_in = other_r.clone();
        s.nullifier = h_null_r(&s.sk, &c_in, &s.r_in);
    }));
    // the commitment: the tree walk, the nullifier
    let borrowed = borrowed_note();
    add("freed_cin_at_walk", "tree", c_in.clone(), borrowed.clone(), with(&|s| s.root = up(&borrowed, &s.index, &s.path)));
    add("freed_cin_at_nullifier", "nullifier", c_in.clone(), addm(&c_in, 1), with(&|s| s.nullifier = h_null_r(&s.sk, &addm(&c_in, 1), &s.r_in)));
    // age: the age equation (the lookup's half is free_lookup_age_owes_nothing)
    add("freed_age_at_equation", "age", u(0), b.age.clone(), young());
    // k: the lookup (the demurrage's half is free_k_into_owed_owes_nothing)
    add("freed_k_at_lookup", "k_lookup", scale.clone(), b.k.clone(), with(&|s| {
        let path = s.k_path.clone();
        s.at_k(scale.clone(), path);
    }));
    // each output's value: conservation, the commitment
    add("freed_v0_at_conservation", "conservation", &b.v0 + &x, b.v0.clone(), with(&|s| {
        s.v0 = &s.v0 + &x;
        s.out0 = h_note(&s.pk0, &s.v0, &s.r0, &s.epoch);
    }));
    add("freed_v0_at_out0", "out0", b.v0.clone(), &b.v0 + &x, with(&|s| s.out0 = h_note(&s.pk0, &(&s.v0 + &x), &s.r0, &s.epoch)));
    add("freed_v1_at_conservation", "conservation", &b.v1 + &x, b.v1.clone(), with(&|s| {
        s.v1 = &s.v1 + &x;
        s.out1 = h_note(&s.pk1, &s.v1, &s.r1, &s.epoch);
    }));
    add("freed_v1_at_out1", "out1", b.v1.clone(), &b.v1 + &x, with(&|s| s.out1 = h_note(&s.pk1, &(&s.v1 + &x), &s.r1, &s.epoch)));
    // fee: the miner is credited the public fee, the outputs conserve less
    add("freed_fee_at_conservation", "conservation", b.fee.clone(), &b.fee - u(500), with(&|s| {
        s.v1 = &s.v1 + u(500);
        s.derive();
    }));

    // inside the note tree's walk: a note that is in no tree reaches the root of a tree that holds another. The lie is at LEVEL 1: at
    // level 0 the running node IS the commitment, so a lie there is also accepted by freeing the commitment's own read (`cin` at the walk).
    for (wire, site) in WALK_SITES {
        let borrowed = borrowed_note();
        let root = up(&borrowed, &b.index, &b.path);
        // 12345 = ...01 in binary: at level 0 the borrowed note is the right child, at level 1 its parent is the left child
        let (lr, rr) = (h_node(&b.path[0], &borrowed), b.path[1].clone());
        let cur = h_node(&b.path[0], &c_in);
        let (sibling, forge) = walk_lie(wire, site, &cur, &lr, &rr);
        let mut s = b.clone();
        s.index = u(12345 + 2 * u128::from(walk_bit(wire, site)));
        s.path[1] = sibling;
        s.root = root;
        assert_ne!(up(&c_in, &s.index, &s.path), s.root, "the honest walk must not reach the root");
        add(&format!("freed_{wire}_at_walk_{site}"), "tree", forge.0, forge.1, s);
    }
    // inside the k tree's walk: a k that is not the table's (2^64, nothing owed) reaches the table's root
    for (wire, site) in WALK_SITES {
        let bit = walk_bit(wire, site);
        let mut s = one(1000 * COIN, 3 - u128::from(bit), 15, 400 * COIN, 1000); // age 12 or 13
        assert_eq!(s.age, u(u128::from(12 + bit)));
        let path = s.k_path.clone();
        let truth = k_leaf_of(&s.age, &s.k);
        let (lr, rr) = if bit == 1 { (path[0].clone(), truth) } else { (truth, path[0].clone()) };
        let lie = k_leaf_of(&s.age, &scale);
        let (sibling, forge) = walk_lie(wire, site, &lie, &lr, &rr);
        s.at_k(scale.clone(), path);
        s.k_path[0] = sibling;
        assert_eq!(s.owed, u(0));
        add(&format!("freed_k{wire}_at_kwalk_{site}"), "k_lookup", forge.0, forge.1, s);
    }
}

fn witness_one(s: &One) -> String {
    let n = |x: &BigUint| format!("\"{}\"", dec(x));
    format!(
        "\"root\":{},\"nullifier\":{},\"out0\":{},\"out1\":{},\"epoch\":{},\"city\":{},\"fee\":{},\"owed\":{},\"ct0\":{},\"ct1\":{},\
\"sk\":{},\"amount\":{},\"r_in\":{},\"stamp\":{},\"index\":{},\"path\":[{}],\"age\":{},\"k\":{},\"k_path\":[{}],\
\"pk0\":{},\"v0\":{},\"r0\":{},\"pk1\":{},\"v1\":{},\"r1\":{},\"cipher0\":\"{}\",\"tag0\":\"{}\",\"cipher1\":\"{}\",\"tag1\":\"{}\",\"trailer_hash\":{}",
        q(&s.root), q(&s.nullifier), q(&s.out0), q(&s.out1), n(&s.epoch), n(&s.city), n(&s.fee), n(&s.owed), q(&s.d0), q(&s.d1),
        q(&s.sk), n(&s.amount), q(&s.r_in), n(&s.stamp), n(&s.index), list(&s.path), n(&s.age), n(&s.k), list(&s.k_path),
        q(&s.pk0), n(&s.v0), q(&s.r0), q(&s.pk1), n(&s.v1), q(&s.r1), hex_bytes(&s.c0), hex_bytes(&s.t0), hex_bytes(&s.c1), hex_bytes(&s.t1), q(&s.th)
    )
}

/// Known answers for the roles the Go package hashes: the unchanged roles and the changed ones.
fn hash_vectors() -> String {
    let mut o: Vec<String> = vec![];
    let v = |role: &str, ins: &[&BigUint], out: &BigUint| {
        format!("{{\"role\":\"{role}\",\"in\":[{}],\"out\":{}}}", ins.iter().map(|x| q(x)).collect::<Vec<_>>().join(","), q(out))
    };
    let mut r = Rng(1726);
    let (a6, a7, a8, a9, a10) = (u(6), u(7), u(8), u(9), u(10));
    o.push(v("node", &[&a6, &a7], &h_node(&a6, &a7)));
    o.push(v("nullifier", &[&a8, &a9, &a10], &h_null_r(&a8, &a9, &a10)));
    for _ in 0..4 {
        let (x, y, z) = (r.field(), r.field(), r.field());
        o.push(v("node", &[&x, &y], &h_node(&x, &y)));
        o.push(v("nullifier", &[&x, &y, &z], &h_null_r(&x, &y, &z)));
    }
    let (zero, top) = (u(0), p() - u(1));
    o.push(v("node", &[&zero, &zero], &h_node(&zero, &zero)));
    o.push(v("nullifier", &[&top, &top, &top], &h_null_r(&top, &top, &top)));
    // the two roles the circuits take from the old statement unchanged: the known answers of REGISTRY.md section 4, then random inputs
    // (drawn after every vector above, so those do not move)
    let (a1, a2, a3, a4, a5) = (u(1), u(2), u(3), u(4), u(5));
    o.push(v("pk", &[&a1], &h_pk(&a1)));
    o.push(v("note", &[&a2, &a3, &a4, &a5], &h_note(&a2, &a3, &a4, &a5)));
    for _ in 0..4 {
        let (x, y, z, w) = (r.field(), r.field(), u(r.next() as u128), r.field());
        o.push(v("pk", &[&x], &h_pk(&x)));
        o.push(v("note", &[&x, &z, &y, &w], &h_note(&x, &z, &y, &w)));
    }
    o.join(",\n    ")
}

fn digest_vectors() -> String {
    let mut o: Vec<String> = vec![];
    let mut push = |ct: &[u8], vtag: &[u8], th: Option<&BigUint>| {
        o.push(format!(
            "{{\"slot\":{},\"ct\":\"{}\",\"tag\":\"{}\",\"h\":\"{}\",\"out\":{}}}",
            if th.is_some() { 0 } else { 1 },
            hex_bytes(ct),
            hex_bytes(vtag),
            th.map(hx).unwrap_or_default(),
            q(&h_digest(ct, vtag, th))
        ));
    };
    let (ct, vtag, th) = (bytes_seed(CT, 3), bytes_seed(VTAG, 5), u(11));
    push(&ct, &vtag, Some(&th));
    push(&ct, &vtag, None);
    // every byte of ciphertext || tag flipped in turn, in both slots: each is bound
    for i in 0..BLOB2 {
        let (mut c, mut t) = (ct.clone(), vtag.clone());
        if i < CT {
            c[i] ^= 1;
        } else {
            t[i - CT] ^= 1;
        }
        assert_ne!(h_digest(&c, &t, Some(&th)), h_digest(&ct, &vtag, Some(&th)), "byte {i} of slot 0 is not bound");
        assert_ne!(h_digest(&c, &t, None), h_digest(&ct, &vtag, None), "byte {i} of slot 1 is not bound");
        push(&c, &t, Some(&th));
        push(&c, &t, None);
    }
    push(&[255u8; CT], &[255u8; VTAG], Some(&(p() - u(1))));
    push(&[0u8; CT], &[0u8; VTAG], None);
    o.join(",\n    ")
}

pub fn json_one() -> String {
    format!(
        "{{\n  \"layout\":{{\"depth\":{DEPTH},\"k_depth\":{K_TREE_DEPTH},\"ct\":{CT},\"tag\":{VTAG},\"blob\":{BLOB2},\"public_inputs\":[{}]}},\n  \
\"hash_vectors\":[\n    {}\n  ],\n  \"digest_vectors\":[\n    {}\n  ],\n  \"tree\":{},\n  \"cases\":[\n    {}\n  ]\n}}\n",
        PUBLIC_ONE.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(","),
        hash_vectors(),
        digest_vectors(),
        tree_vectors(),
        json_cases(&cases_one(), witness_one)
    )
}

// ---- two inputs ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Note {
    amount: BigUint,
    r: BigUint,
    stamp: BigUint,
    index: BigUint,
    path: Vec<BigUint>,
    age: BigUint,
    k: BigUint,
    k_path: Vec<BigUint>,
    city: BigUint,
    owed: BigUint,
}

#[derive(Clone)]
struct Two {
    sk: BigUint,
    n: [Note; 2],
    epoch: BigUint,
    fee: BigUint,
    pk0: BigUint,
    v0: BigUint,
    r0: BigUint,
    pk1: BigUint,
    v1: BigUint,
    r1: BigUint,
    c0: Vec<u8>,
    t0: Vec<u8>,
    c1: Vec<u8>,
    t1: Vec<u8>,
    th: BigUint,
    root: BigUint,
    nf: [BigUint; 2],
    out0: BigUint,
    out1: BigUint,
    d0: BigUint,
    d1: BigUint,
}

const A: usize = 0;
const B: usize = 1;

impl Two {
    fn c(&self, i: usize) -> BigUint {
        let n = &self.n[i];
        h_note(&h_pk(&self.sk), &n.amount, &n.r, &n.stamp)
    }
    /// Everything from the raw numbers: the tree holds both notes at their indices (when the indices differ), and the paths follow.
    fn derive(&mut self) {
        let ix: Vec<u64> = self.n.iter().map(|n| n.index.clone().try_into().unwrap_or(0)).collect();
        let leaves = if ix[A] == ix[B] { vec![(ix[A], self.c(A))] } else { vec![(ix[A], self.c(A)), (ix[B], self.c(B))] };
        for i in [A, B] {
            self.n[i].path = path_of(ix[i], &leaves);
        }
        self.root = node(DEPTH, 0, &leaves);
        self.rest();
    }
    /// Everything but the tree.
    fn rest(&mut self) {
        for i in [A, B] {
            self.nf[i] = h_null_r(&self.sk, &self.c(i), &self.n[i].r);
        }
        self.out0 = h_note(&self.pk0, &self.v0, &self.r0, &self.epoch);
        self.out1 = h_note(&self.pk1, &self.v1, &self.r1, &self.epoch);
        self.d0 = h_digest(&self.c0, &self.t0, Some(&self.th));
        self.d1 = h_digest(&self.c1, &self.t1, None);
    }
    fn balance(&mut self) {
        let total = &self.n[A].amount + &self.n[B].amount;
        self.v1 = less(&total, &(&self.v0 + &self.n[A].owed + &self.n[B].owed + &self.fee));
        self.rest();
    }
    fn at_k(&mut self, i: usize, k: BigUint, path: Vec<BigUint>) {
        self.n[i].k = k;
        self.n[i].k_path = path;
        self.n[i].owed = owed_honest(&self.n[i].amount, &self.n[i].k);
        self.balance();
    }
    fn at_age(&mut self, i: usize, age: BigUint) {
        self.n[i].age = age.clone();
        self.at_k(i, k_at(&age), k_path(&age));
    }
}

struct Spec {
    amount: u128,
    stamp: u128,
    index: u64,
    city: u128,
}

fn two(a: Spec, b: Spec, epoch: u128, v0: u128, fee: u128) -> Two {
    let note = |s: &Spec, r: u128| {
        let age = u(epoch - s.stamp);
        let k = k_at(&age);
        Note {
            amount: u(s.amount), r: u(r), stamp: u(s.stamp), index: u(s.index as u128), path: vec![], age: age.clone(),
            owed: owed_honest(&u(s.amount), &k), k, k_path: k_path(&age), city: u(s.city),
        }
    };
    let mut s = Two {
        sk: u(0x5eed), n: [note(&a, 7), note(&b, 8)], epoch: u(epoch), fee: u(fee),
        pk0: u(99), v0: u(v0), r0: u(11), pk1: h_pk(&u(0x5eed)), v1: u(0), r1: u(13),
        c0: bytes_seed(CT, 3), t0: vec![5, 6, 7, 8], c1: bytes_seed(CT, 11), t1: vec![13, 14, 15, 16], th: h_trailer(&[0]),
        root: u(0), nf: [u(0), u(0)], out0: u(0), out1: u(0), d0: u(0), d1: u(0),
    };
    s.balance();
    s.derive();
    s
}

/// 600 AGC held 57 epochs (city 12345) and 500 AGC held 40 epochs (city 777), 500 AGC to slot 0.
fn valid_two() -> Two {
    two(
        Spec { amount: 600 * COIN, stamp: 3, index: 12345, city: 12345 },
        Spec { amount: 500 * COIN, stamp: 20, index: 987654321, city: 777 },
        60,
        500 * COIN,
        1000,
    )
}

fn cases_two() -> Vec<Case<Two>> {
    let mut c: Cases<Two> = Cases(vec![]);
    let b = valid_two();
    let scale = pow2(64);
    let with = |f: &dyn Fn(&mut Two)| {
        let mut s = valid_two();
        f(&mut s);
        s
    };
    let rested = |f: &dyn Fn(&mut Two)| {
        let mut s = valid_two();
        f(&mut s);
        s.rest();
        s
    };
    let spec = |amount: u128, stamp: u128, index: u64, city: u128| Spec { amount, stamp, index, city };

    // ---- accepted ----
    c.accept("valid", b.clone());
    c.accept("same_age_same_city", two(spec(600 * COIN, 3, 5, 9), spec(500 * COIN, 3, 6, 9), 60, 500 * COIN, 1000));
    c.accept("one_input_at_age_zero", two(spec(600 * COIN, 60, 5, 9), spec(500 * COIN, 3, 6, 10), 60, 500 * COIN, 1000));
    c.accept("adjacent_leaves", two(spec(600 * COIN, 3, 4, 9), spec(500 * COIN, 20, 5, 10), 60, 500 * COIN, 1000));
    c.accept("first_and_last_leaf", two(spec(600 * COIN, 3, 0, 0), spec(500 * COIN, 20, (1u64 << 40) - 1, 65535), 60, 500 * COIN, 1000));
    c.accept("zero_notes", two(spec(0, 3, 1, 1), spec(0, 3, 2, 1), 15, 0, 0));
    c.accept("maximum_amounts_of_both_inputs", two(spec(MAX64, 15, 1, 1), spec(MAX64, 15, 2, 2), 15, MAX64, 5));
    c.accept("ages_at_the_ends_of_the_table", two(spec(600 * COIN, 10, 5, 9), spec(500 * COIN, 8_201, 6, 10), 8_201, 0, 0));
    c.accept("cities_exchanged_is_honest", with(&|s| { let x = s.n[A].city.clone(); s.n[A].city = s.n[B].city.clone(); s.n[B].city = x; }));
    c.accept("both_outputs_to_other_keys", rested(&|s| s.pk1 = u(0xdead)));
    c.accept(
        "outputs_in_either_order",
        rested(&|s| {
            std::mem::swap(&mut s.pk0, &mut s.pk1);
            std::mem::swap(&mut s.v0, &mut s.v1);
            std::mem::swap(&mut s.r0, &mut s.r1);
            std::mem::swap(&mut s.c0, &mut s.c1);
            std::mem::swap(&mut s.t0, &mut s.t1);
        }),
    );
    c.accept("handshake_trailer", rested(&|s| s.th = h_trailer(&handshake())));
    c.accept("ciphertext_that_does_not_decrypt", rested(&|s| { s.c0 = bytes_seed(CT, 200); s.t0 = vec![255; VTAG]; }));

    // ---- conservation over both inputs and both slots ----
    c.refuse("value_created", "conservation", rested(&|s| s.v1 = &s.v1 + u(1)));
    c.refuse("value_destroyed", "conservation", rested(&|s| s.v1 = &s.v1 - u(1)));
    c.refuse("fee_plus_one", "conservation", with(&|s| s.fee = &s.fee + u(1)));
    c.refuse("value_of_input_a_ignored", "conservation", rested(&|s| { s.v0 = u(0); s.v1 = &s.n[B].amount - &s.n[B].owed - &s.fee; }));
    c.refuse("values_exchanged_commitments_kept", "out0", with(&|s| std::mem::swap(&mut s.v0, &mut s.v1)));
    c.refuse("commitments_exchanged_in_the_statement", "out0", with(&|s| std::mem::swap(&mut s.out0, &mut s.out1)));
    {
        let mut s = two(spec(MAX64, 15, 1, 1), spec(MAX64, 15, 2, 2), 15, MAX64, 0);
        s.v0 = u(MAX64 - 7);
        s.v1 = u(MAX64 + 7);
        s.rest();
        c.refuse("maximum_amounts_slot_1_above_a_u64", "range", s);
        let mut s = two(spec(10, 15, 1, 1), spec(10, 15, 2, 2), 15, 0, 0);
        s.v0 = u(MAX64);
        s.v1 = u(21);
        s.rest();
        c.refuse("balance_only_modulo_2_pow_64", "conservation", s);
    }
    {
        let neg5 = p() - u(5);
        c.refuse("fee_wraps_modulo_p", "range", rested(&|s| { s.v0 = &s.v0 + &s.fee + u(5); s.fee = neg5.clone(); }));
        c.refuse("v0_wraps_modulo_p", "range", rested(&|s| { s.v1 = &s.v1 + &s.v0 + u(5); s.v0 = neg5.clone(); }));
        c.refuse("v1_wraps_modulo_p", "range", rested(&|s| { s.v0 = &s.v0 + &s.v1 + u(5); s.v1 = neg5.clone(); }));
        c.refuse("owed_a_wraps_modulo_p", "range", rested(&|s| { s.v0 = &s.v0 + &s.n[A].owed + u(5); s.n[A].owed = neg5.clone(); }));
        c.refuse("owed_b_wraps_modulo_p", "range", rested(&|s| { s.v0 = &s.v0 + &s.n[B].owed + u(5); s.n[B].owed = neg5.clone(); }));
    }

    // ---- each input's tuple is its own ----
    c.refuse(
        "tuples_exchanged_between_the_inputs",
        "age",
        with(&|s| {
            let (a, b) = (s.n[A].clone(), s.n[B].clone());
            for (i, from) in [(A, &b), (B, &a)] {
                s.n[i].age = from.age.clone();
                s.n[i].k = from.k.clone();
                s.n[i].k_path = from.k_path.clone();
                s.n[i].city = from.city.clone();
                s.n[i].owed = from.owed.clone();
            }
        }),
    );
    c.refuse("owed_exchanged_only", "owed", with(&|s| { let x = s.n[A].owed.clone(); s.n[A].owed = s.n[B].owed.clone(); s.n[B].owed = x; }));
    for (i, side) in [(A, "a"), (B, "b")] {
        c.refuse(&format!("owed_{side}_plus_1"), "owed", with(&|s| { s.n[i].owed = &s.n[i].owed + u(1); s.balance(); }));
        c.refuse(&format!("owed_{side}_minus_1"), "owed", with(&|s| { s.n[i].owed = &s.n[i].owed - u(1); s.balance(); }));
        c.refuse(&format!("age_{side}_one_below"), "age", with(&|s| s.at_age(i, &s.n[i].age - u(1))));
        c.refuse(&format!("age_{side}_one_above"), "age", with(&|s| s.at_age(i, &s.n[i].age + u(1))));
        c.refuse(&format!("k_{side}_of_another_age"), "k_lookup", with(&|s| { let other = &s.n[i].age + u(1); s.at_k(i, k_at(&other), k_path(&other)); }));
        c.refuse(&format!("k_{side}_plus_1"), "k_lookup", with(&|s| { let (k, path) = (&s.n[i].k + u(1), s.n[i].k_path.clone()); s.at_k(i, k, path); }));
        c.refuse(&format!("wrong_k_path_{side}"), "k_lookup", with(&|s| s.n[i].k_path[0] = addm(&s.n[i].k_path[0], 1)));
        c.refuse(&format!("city_{side}_65536"), "city", with(&|s| s.n[i].city = u(65536)));
        // (i) a free lookup age and (ii) a free k into the demurrage check, on this input
        let mut s = b.clone();
        s.at_k(i, scale.clone(), k_path(&u(0)));
        c.attack(&format!("free_lookup_age_{side}_owes_nothing"), "k_lookup", vec![(b.n[i].age.clone(), u(0))], s);
        let mut s = b.clone();
        s.n[i].owed = u(0);
        s.balance();
        c.attack(&format!("free_k_{side}_into_owed_owes_nothing"), "owed", vec![(b.n[i].k.clone(), scale.clone())], s);
    }
    {
        // (iii) input B's lookup fed input A's age and k, which leaves B's own k free: B claims 2^64 and owes nothing
        let mut s = b.clone();
        s.n[B].k = scale.clone();
        s.n[B].k_path = b.n[A].k_path.clone();
        s.n[B].owed = u(0);
        s.balance();
        c.attack("lookup_b_fed_input_as_age_and_k", "k_lookup", vec![(b.n[B].age.clone(), b.n[A].age.clone()), (scale.clone(), b.n[A].k.clone())], s);
    }

    // ---- the nullifiers ----
    for (i, side) in [(A, "a"), (B, "b")] {
        c.refuse(&format!("wrong_nullifier_{side}"), "nullifier", with(&|s| s.nf[i] = addm(&s.nf[i], 1)));
        c.refuse(&format!("nullifier_{side}_without_r"), "nullifier", with(&|s| s.nf[i] = h_null_old(&s.sk, &s.c(i))));
        let other = u(0x1234);
        let s = with(&|s| s.nf[i] = h_null_r(&s.sk, &s.c(i), &other));
        c.attack(&format!("free_r_in_nullifier_{side}"), "nullifier", vec![(b.n[i].r.clone(), other.clone())], s);
    }
    {
        // the crossed r: one input's nullifier over the OTHER input's blinding is a second nullifier for one note
        let s = with(&|s| s.nf[B] = h_null_r(&s.sk, &s.c(B), &s.n[A].r));
        c.attack("nullifier_b_over_input_as_r", "nullifier", vec![(b.n[B].r.clone(), b.n[A].r.clone())], s);
        let s = with(&|s| s.nf[A] = h_null_r(&s.sk, &s.c(A), &s.n[B].r));
        c.attack("nullifier_a_over_input_bs_r", "nullifier", vec![(b.n[A].r.clone(), b.n[B].r.clone())], s);
    }

    // ---- two inputs naming one note ----
    {
        let twice = |s: &mut Two, same_index: bool| {
            let index = s.n[B].index.clone();
            s.n[B] = s.n[A].clone();
            if !same_index {
                s.n[B].index = index;
            }
            s.balance();
            s.derive();
        };
        let s = with(&|s| twice(s, true));
        assert_eq!(s.nf[A], s.nf[B]);
        c.refuse("the_same_note_twice", "distinct", s);
        let s = with(&|s| twice(s, false));
        assert_eq!(s.c(A), s.c(B));
        assert_ne!(s.n[A].index, s.n[B].index);
        assert_eq!(s.nf[A], s.nf[B]);
        c.refuse("equal_commitments_at_different_indices", "distinct_nullifier", s);
        c.refuse("different_nullifiers_equal_indices", "tree", with(&|s| { s.n[B].index = s.n[A].index.clone(); s.n[B].path = s.n[A].path.clone(); }));
        c.refuse("nullifier_b_published_equal_to_a", "nullifier", with(&|s| s.nf[B] = s.nf[A].clone()));
    }

    // ---- each input's own tree, key and typed integers ----
    c.refuse("note_outside_the_tree", "tree", with(&|s| s.root = addm(&s.root, 1)));
    c.refuse("key_that_does_not_own_the_notes", "tree", with(&|s| s.sk = addm(&s.sk, 1)));
    {
        let mut s = b.clone();
        let cb = h_note(&h_pk(&u(0xbad)), &s.n[B].amount, &s.n[B].r, &s.n[B].stamp);
        let leaves = vec![(12345u64, s.c(A)), (987654321u64, cb.clone())];
        s.root = node(DEPTH, 0, &leaves);
        s.n[A].path = path_of(12345, &leaves);
        s.n[B].path = path_of(987654321, &leaves);
        s.nf[B] = h_null_r(&s.sk, &cb, &s.n[B].r);
        c.refuse("input_b_under_another_key", "tree", s);
    }
    for (i, side) in [(A, "a"), (B, "b")] {
        c.refuse(&format!("wrong_path_{side}"), "tree", with(&|s| s.n[i].path[DEPTH - 1] = addm(&s.n[i].path[DEPTH - 1], 1)));
        c.refuse(&format!("amount_{side}_not_committed"), "tree", with(&|s| s.n[i].amount = addm(&s.n[i].amount, 1)));
        c.refuse(&format!("index_{side}_aliasing_a_real_leaf_modulo_2_pow_40"), "range", with(&|s| s.n[i].index = &s.n[i].index + pow2(40)));
        // stamp = -5 and age = epoch + 5 = 65, a real age of the table: the age equation holds in the field
        c.refuse(
            &format!("stamp_{side}_wraps_modulo_p"),
            "range",
            with(&|s| {
                s.n[i].stamp = p() - u(5);
                s.at_age(i, &s.epoch + u(5));
                s.derive();
            }),
        );
        c.refuse(&format!("age_{side}_wraps_modulo_p"), "range", with(&|s| { s.n[i].stamp = &s.epoch + u(5); s.n[i].age = p() - u(5); s.derive(); }));
        c.refuse(
            &format!("amount_{side}_2_pow_64_consistent"),
            "range",
            with(&|s| {
                s.n[i].amount = pow2(64);
                s.at_age(i, s.n[i].age.clone());
                s.derive();
            }),
        );
        let mut zero = if i == A {
            two(spec(0, 3, 12345, 1), spec(500 * COIN, 20, 987654321, 2), 60, 100 * COIN, 1000)
        } else {
            two(spec(500 * COIN, 3, 12345, 1), spec(0, 20, 987654321, 2), 60, 100 * COIN, 1000)
        };
        zero.n[i].k = p() - u(1);
        c.refuse(&format!("k_{side}_is_p_minus_1"), "range", zero.clone());
        zero.n[i].k = &scale + u(1);
        c.refuse(&format!("k_{side}_above_the_scale_zero_note"), "k_lookup", zero);
    }
    c.refuse(
        "epoch_above_u32",
        "range",
        with(&|s| {
            let stamp = pow2(32) - u(1);
            s.epoch = &stamp + u(4);
            for i in [A, B] {
                s.n[i].stamp = stamp.clone();
                s.at_age(i, u(4));
            }
            s.derive();
        }),
    );

    // ---- outputs and digests ----
    c.refuse("wrong_out0", "out0", with(&|s| s.out0 = addm(&s.out0, 1)));
    c.refuse("wrong_out1", "out1", with(&|s| s.out1 = addm(&s.out1, 1)));
    c.refuse("out0_stamped_with_another_epoch", "out0", with(&|s| s.out0 = h_note(&s.pk0, &s.v0, &s.r0, &(&s.epoch + u(1)))));
    c.refuse("cipher0_swapped", "digest0", with(&|s| s.c0[0] ^= 1));
    c.refuse("tag0_last_byte_swapped", "digest0", with(&|s| s.t0[VTAG - 1] ^= 1));
    c.refuse("cipher1_swapped", "digest1", with(&|s| s.c1[CT - 1] ^= 1));
    c.refuse("tag1_last_byte_swapped", "digest1", with(&|s| s.t1[VTAG - 1] ^= 1));
    c.refuse("trailer_hash_changed_to_a_handshake", "digest0", with(&|s| s.th = h_trailer(&handshake())));
    c.refuse("trailer_hash_plus_1", "digest0", with(&|s| s.th = addm(&s.th, 1)));
    c.refuse("digest0_plus_1", "digest0", with(&|s| s.d0 = addm(&s.d0, 1)));
    c.refuse("digest1_plus_1", "digest1", with(&|s| s.d1 = addm(&s.d1, 1)));
    c.refuse("digest0_in_slot_1s_form", "digest0", with(&|s| s.d0 = h_digest(&s.c0, &s.t0, None)));
    c.refuse("digest1_in_slot_0s_form", "digest1", with(&|s| s.d1 = h_digest(&s.c1, &s.t1, Some(&s.th))));
    c.refuse("digests_exchanged", "digest0", with(&|s| std::mem::swap(&mut s.d0, &mut s.d1)));
    freed_two(&mut c);
    c.0
}

/// The base of the two-input freed-wire cases: `valid_two` with 450 AGC to slot 0, so that no output's value is a note's amount.
fn forge_two_at(stamp_a: u128, stamp_b: u128) -> Two {
    two(
        Spec { amount: 600 * COIN, stamp: stamp_a, index: 12345, city: 12345 },
        Spec { amount: 500 * COIN, stamp: stamp_b, index: 987654321, city: 777 },
        60,
        450 * COIN,
        1000,
    )
}
fn forge_two() -> Two {
    forge_two_at(3, 20)
}

/// The tree holds exactly these two commitments at the inputs' indices: root and paths follow; the nullifiers are left as they are.
fn plant(s: &mut Two, commitments: [BigUint; 2]) {
    let ix: Vec<u64> = s.n.iter().map(|n| n.index.clone().try_into().expect("a leaf index")).collect();
    let leaves = vec![(ix[A], commitments[A].clone()), (ix[B], commitments[B].clone())];
    s.root = node(DEPTH, 0, &leaves);
    for i in [A, B] {
        s.n[i].path = path_of(ix[i], &leaves);
    }
}

/// The two commitments of `s`, with input `i`'s replaced.
fn replaced(s: &Two, i: usize, commitment: &BigUint) -> [BigUint; 2] {
    let mut c = [s.c(A), s.c(B)];
    c[i] = commitment.clone();
    c
}

/// The freed-wire cases of the two-input circuit. A wire with one value per input has a case per input (`_a`, `_b`); `sk` and `epoch` are
/// the same value on both, but each call is a site: their cases are per input too (DW-2134), and the shared function's mutant for them is
/// not run on this circuit (mutants2_v2.py: it frees both calls with ONE answer, and no one forged answer fits both inputs).
fn freed_two(c: &mut Cases<Two>) {
    let b = forge_two();
    let scale = pow2(64);
    let x = u(7 * COIN);
    let pk = h_pk(&b.sk);
    let victim = h_pk(&u(VICTIM_SK));
    let other_sk = &b.sk + u(1);
    let next = &b.epoch + u(1);
    let with = |f: &dyn Fn(&mut Two)| {
        let mut s = forge_two();
        f(&mut s);
        s
    };
    let mut add = |name: &str, why: &'static str, from: BigUint, to: BigUint, s: Two| c.attack(name, why, vec![(from, to)], s);

    add("freed_sk_at_key", "tree", other_sk.clone(), b.sk.clone(), with(&|s| {
        let commitments = [s.c(A), s.c(B)];
        s.sk = other_sk.clone();
        for i in [A, B] {
            s.nf[i] = h_null_r(&s.sk, &commitments[i], &s.n[i].r);
        }
    }));

    for (i, side) in [(A, "a"), (B, "b")] {
        let c_in = b.c(i);
        let n = b.n[i].clone();
        // pk (DW-1896): the victim's note in the tree, the nullifier H(thief_sk, c_victim, r), the other input the thief's own
        add(&format!("freed_pk_at_commitment_{side}"), "tree", pk.clone(), victim.clone(), with(&|s| {
            let theirs = h_note(&victim, &n.amount, &n.r, &n.stamp);
            let commitments = replaced(s, i, &theirs);
            plant(s, commitments);
            s.nf[i] = h_null_r(&s.sk, &theirs, &n.r);
        }));
        add(&format!("freed_amount_at_commitment_{side}"), "tree", n.amount.clone(), u(COIN), with(&|s| {
            let small = h_note(&pk, &u(COIN), &n.r, &n.stamp);
            let commitments = replaced(s, i, &small);
            plant(s, commitments);
            s.nf[i] = h_null_r(&s.sk, &small, &n.r);
        }));
        add(&format!("freed_amount_at_demurrage_{side}"), "owed", n.amount.clone(), u(0), with(&|s| {
            s.n[i].owed = u(0);
            s.balance();
        }));
        add(&format!("freed_amount_at_conservation_{side}"), "conservation", n.amount.clone(), &n.amount + &x, with(&|s| {
            s.v0 = &s.v0 + &x;
            s.rest();
        }));
        add(&format!("freed_owed_at_demurrage_{side}"), "owed", u(0), n.owed.clone(), with(&|s| {
            s.n[i].owed = u(0);
            s.balance();
        }));
        add(&format!("freed_owed_at_conservation_{side}"), "conservation", n.owed.clone(), &n.owed - u(7), with(&|s| {
            s.v0 = &s.v0 + u(7);
            s.rest();
        }));
        add(&format!("freed_stamp_at_age_{side}"), "age", n.stamp.clone(), b.epoch.clone(), with(&|s| s.at_age(i, u(0))));
        add(&format!("freed_stamp_at_commitment_{side}"), "tree", b.epoch.clone(), n.stamp.clone(), with(&|s| {
            s.n[i].stamp = s.epoch.clone();
            s.at_age(i, u(0));
            s.nf[i] = b.nf[i].clone();
        }));
        let other_r = u(0x4321 + i as u128);
        add(&format!("freed_r_at_commitment_{side}"), "tree", other_r.clone(), n.r.clone(), with(&|s| {
            s.n[i].r = other_r.clone();
            s.nf[i] = h_null_r(&s.sk, &c_in, &other_r);
        }));
        let borrowed = borrowed_note();
        add(&format!("freed_cin_at_walk_{side}"), "tree", c_in.clone(), borrowed.clone(), with(&|s| {
            let commitments = replaced(s, i, &borrowed);
            plant(s, commitments);
        }));
        // DW-2134: sk and epoch are one wire read by BOTH calls, and the circuit's two calls are two sites. A lie at ONE call differs from the
        // truth on one input only: the nullifier of input `i` over another sk (its note, key and conservation stay honest), and input `i`
        // claiming age 0 against its own stamp as the epoch (the other input's age equation is held to the true epoch).
        add(&format!("freed_sk_at_nullifier_{side}"), "nullifier", b.sk.clone(), other_sk.clone(), with(&|s| {
            s.nf[i] = h_null_r(&other_sk, &c_in, &n.r);
        }));
        add(&format!("freed_epoch_at_age_{side}"), "age", b.epoch.clone(), n.stamp.clone(), with(&|s| s.at_age(i, u(0))));
        add(&format!("freed_cin_at_nullifier_{side}"), "nullifier", c_in.clone(), addm(&c_in, 1), with(&|s| {
            s.nf[i] = h_null_r(&s.sk, &addm(&c_in, 1), &n.r);
        }));
        add(&format!("freed_age_at_equation_{side}"), "age", u(0), n.age.clone(), with(&|s| s.at_age(i, u(0))));
        add(&format!("freed_k_at_lookup_{side}"), "k_lookup", scale.clone(), n.k.clone(), with(&|s| {
            let path = s.n[i].k_path.clone();
            s.at_k(i, scale.clone(), path);
        }));
        // two inputs only: the root each walk is held to, each nullifier's own assertion, the index the walk reads
        {
            // this input's note sits in a tree of ANOTHER root; the published tree holds the other input's note alone
            let j = 1 - i;
            let own = vec![(u64::try_from(&n.index).unwrap(), c_in.clone())];
            let published = vec![(u64::try_from(&b.n[j].index).unwrap(), b.c(j))];
            let mut s = forge_two();
            s.root = node(DEPTH, 0, &published);
            s.n[i].path = path_of(own[0].0, &own);
            s.n[j].path = path_of(published[0].0, &published);
            add(&format!("freed_root_at_walk_{side}"), "tree", s.root.clone(), node(DEPTH, 0, &own), s);
        }
        add(&format!("freed_nf_at_assertion_{side}"), "nullifier", addm(&b.nf[i], 1), b.nf[i].clone(), with(&|s| s.nf[i] = addm(&s.nf[i], 1)));
        add(&format!("freed_index_at_walk_{side}"), "tree", &n.index + u(1), n.index.clone(), with(&|s| s.n[i].index = &s.n[i].index + u(1)));

        // inside the note tree's walk, at level 1 (as for one input)
        for (wire, site) in WALK_SITES {
            let j = 1 - i;
            let borrowed = borrowed_note();
            let at = u64::try_from(&n.index).unwrap();
            assert_eq!(at & 3, 1, "both base indices are ...01 in binary");
            let leaves = vec![(at, borrowed.clone()), (u64::try_from(&b.n[j].index).unwrap(), b.c(j))];
            let path = path_of(at, &leaves);
            let cur = h_node(&path[0], &c_in);
            let (sibling, forge) = walk_lie(wire, site, &cur, &h_node(&path[0], &borrowed), &path[1]);
            let mut s = forge_two();
            plant(&mut s, replaced(&b, i, &borrowed));
            s.n[i].index = u((at + 2 * u64::from(walk_bit(wire, site))) as u128);
            s.n[i].path[1] = sibling;
            assert_ne!(up(&c_in, &s.n[i].index, &s.n[i].path), s.root, "the honest walk must not reach the root");
            add(&format!("freed_{wire}_at_walk_{site}_{side}"), "tree", forge.0, forge.1, s);
        }
        // inside the k tree's walk: this input's age is made even or odd as the site needs
        for (wire, site) in WALK_SITES {
            let bit = u128::from(walk_bit(wire, site));
            // A's age 56 or 57, B's 40 or 41 (the epoch is 60)
            let mut s = if i == A { forge_two_at(4 - bit, 20) } else { forge_two_at(3, 20 - bit) };
            let (age, k, path) = (s.n[i].age.clone(), s.n[i].k.clone(), s.n[i].k_path.clone());
            assert_eq!(&age % u(2), u(bit));
            let truth = k_leaf_of(&age, &k);
            let (lr, rr) = if bit == 1 { (path[0].clone(), truth) } else { (truth, path[0].clone()) };
            let (sibling, forge) = walk_lie(wire, site, &k_leaf_of(&age, &scale), &lr, &rr);
            s.at_k(i, scale.clone(), path);
            s.n[i].k_path[0] = sibling;
            assert_eq!(s.n[i].owed, u(0));
            add(&format!("freed_k{wire}_at_kwalk_{site}_{side}"), "k_lookup", forge.0, forge.1, s);
        }
    }

    // epoch: each output's stamp (its read at each input's age equation has a case per input, in the loop above)
    add("freed_epoch_at_out0", "out0", b.epoch.clone(), next.clone(), with(&|s| s.out0 = h_note(&s.pk0, &s.v0, &s.r0, &next)));
    add("freed_epoch_at_out1", "out1", b.epoch.clone(), next.clone(), with(&|s| s.out1 = h_note(&s.pk1, &s.v1, &s.r1, &next)));
    add("freed_v0_at_conservation", "conservation", &b.v0 + &x, b.v0.clone(), with(&|s| {
        s.v0 = &s.v0 + &x;
        s.out0 = h_note(&s.pk0, &s.v0, &s.r0, &s.epoch);
    }));
    add("freed_v0_at_out0", "out0", b.v0.clone(), &b.v0 + &x, with(&|s| s.out0 = h_note(&s.pk0, &(&s.v0 + &x), &s.r0, &s.epoch)));
    add("freed_v1_at_conservation", "conservation", &b.v1 + &x, b.v1.clone(), with(&|s| {
        s.v1 = &s.v1 + &x;
        s.out1 = h_note(&s.pk1, &s.v1, &s.r1, &s.epoch);
    }));
    add("freed_v1_at_out1", "out1", b.v1.clone(), &b.v1 + &x, with(&|s| s.out1 = h_note(&s.pk1, &(&s.v1 + &x), &s.r1, &s.epoch)));
    add("freed_fee_at_conservation", "conservation", b.fee.clone(), &b.fee - u(500), with(&|s| {
        s.v1 = &s.v1 + u(500);
        s.rest();
    }));

    // the two distinctness assertions. Equal commitments at two leaves have equal nullifiers, so only the nullifier distinctness refuses
    // the first; the very same note twice is also refused by the index distinctness, so its lie needs both.
    let twice = |same_index: bool| {
        let mut s = forge_two();
        let index = s.n[B].index.clone();
        s.n[B] = s.n[A].clone();
        if !same_index {
            s.n[B].index = index;
        }
        s.balance();
        s.derive();
        s
    };
    let s = twice(false);
    add("freed_nf_at_distinctness", "distinct_nullifier", s.nf[A].clone(), addm(&s.nf[A], 1), s);
    let s = twice(true);
    let forge = vec![(s.nf[A].clone(), addm(&s.nf[A], 1)), (s.n[A].index.clone(), &s.n[A].index + u(1))];
    c.attack("freed_same_note_twice", "distinct", forge, s);
}

fn witness_two(s: &Two) -> String {
    let n = |x: &BigUint| format!("\"{}\"", dec(x));
    let note = |i: usize, side: &str| {
        let x = &s.n[i];
        format!(
            "\"amount_{side}\":{},\"r_in_{side}\":{},\"stamp_{side}\":{},\"index_{side}\":{},\"path_{side}\":[{}],\"age_{side}\":{},\"k_{side}\":{},\"k_path_{side}\":[{}]",
            n(&x.amount), q(&x.r), n(&x.stamp), n(&x.index), list(&x.path), n(&x.age), n(&x.k), list(&x.k_path)
        )
    };
    format!(
        "\"root\":{},\"nf_a\":{},\"nf_b\":{},\"out0\":{},\"out1\":{},\"epoch\":{},\"city_a\":{},\"owed_a\":{},\"city_b\":{},\"owed_b\":{},\"fee\":{},\"ct0\":{},\"ct1\":{},\
\"sk\":{},{},{},\"pk0\":{},\"v0\":{},\"r0\":{},\"pk1\":{},\"v1\":{},\"r1\":{},\"cipher0\":\"{}\",\"tag0\":\"{}\",\"cipher1\":\"{}\",\"tag1\":\"{}\",\"trailer_hash\":{}",
        q(&s.root), q(&s.nf[A]), q(&s.nf[B]), q(&s.out0), q(&s.out1), n(&s.epoch), n(&s.n[A].city), n(&s.n[A].owed), n(&s.n[B].city), n(&s.n[B].owed), n(&s.fee), q(&s.d0), q(&s.d1),
        q(&s.sk), note(A, "a"), note(B, "b"), q(&s.pk0), n(&s.v0), q(&s.r0), q(&s.pk1), n(&s.v1), q(&s.r1),
        hex_bytes(&s.c0), hex_bytes(&s.t0), hex_bytes(&s.c1), hex_bytes(&s.t1), q(&s.th)
    )
}

pub fn json_two() -> String {
    format!(
        "{{\n  \"layout\":{{\"public_inputs\":[{}]}},\n  \"cases\":[\n    {}\n  ]\n}}\n",
        PUBLIC_TWO.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(","),
        json_cases(&cases_two(), witness_two)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(rel: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(rel);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn unique<S>(cases: &[Case<S>]) {
        let mut names: Vec<&str> = cases.iter().map(|c| c.name.as_str()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), cases.len(), "duplicate case name");
    }

    #[test]
    fn story_17_26a_the_committed_vector_files_are_what_the_generator_writes() {
        unique(&cases_one());
        unique(&cases_two());
        for (rel, written, how) in [
            ("testdata/cases.json", json_one(), "json > ../testdata/cases.json"),
            ("testdata/cases2.json", json_two(), "json2 > ../testdata/cases2.json"),
        ] {
            assert!(read(rel) == written, "{rel} is stale: run `cargo run --release --locked -- {how}` in circuits/plonk/vectors");
        }
    }

    /// The trailer hash's tag is the one new domain tag: named once in the registry, and no other role's.
    #[test]
    fn story_17_26a_the_new_tags_are_distinct_from_every_registry_tag() {
        let registry = read("REGISTRY.md");
        let new = "AGC/v1/trailer";
        let named: Vec<String> = registry
            .match_indices("AGC/v1/")
            .map(|(at, prefix)| {
                let rest = &registry[at + prefix.len()..];
                let end = rest.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')).unwrap_or(rest.len());
                format!("{prefix}{}", &rest[..end])
            })
            .filter(|t| t.len() > "AGC/v1/".len())
            .collect();
        // counted BEFORE the set merges them: a second role under this string must not collapse into one entry
        assert_eq!(named.iter().filter(|t| t.as_str() == new).count(), 1, "the registry names {new} other than once");
        assert!(registry.contains(&format!("0x{}", hex_bytes(new.as_bytes()))), "the registry does not give the tag's hex");
        let mut others: std::collections::BTreeSet<Vec<u8>> = named.iter().filter(|t| t.as_str() != new).map(|t| t.clone().into_bytes()).collect();
        for t in ["pk", "note", "node", "nullifier", "ciphertext", "k-leaf", "k-node"] {
            assert!(others.contains(format!("AGC/v1/{t}").as_bytes()), "the registry lost the circuit tag {t}");
        }
        assert!(others.len() >= 14, "only {} registry tags were read: the scan is broken", others.len());
        others.extend(
            [phase1_math::TAG_AWARD_COMMIT, phase1_math::TAG_SYNC_SIGNATURE, phase1_math::TAG_PROGRESS_LINK, phase1_math::TAG_CITY_PERMUTATION]
                .map(<[u8]>::to_vec),
        );
        assert!(new.len() < 32, "below the field's modulus");
        for old in &others {
            assert_ne!(tag(new), BigUint::from_bytes_be(old), "{new} is taken");
        }
    }

    /// The preimages of the ruling, written out element by element: the digest functions above are what they say.
    #[test]
    fn story_17_26a_the_preimages_are_the_ruled_ones() {
        let (ct, vtag, th) = (bytes_seed(CT, 3), bytes_seed(VTAG, 5), u(11));
        let blob = [ct.clone(), vtag.clone()].concat();
        assert_eq!(blob.len(), 44);
        let (w0, w1) = (BigUint::from_bytes_be(&blob[..31]), BigUint::from_bytes_be(&blob[31..]));
        let t = tag("AGC/v1/ciphertext");
        assert_eq!(h_digest(&ct, &vtag, Some(&th)), h(&[&t, &u(44), &w0, &w1, &th]));
        assert_eq!(h_digest(&ct, &vtag, None), h(&[&t, &u(44), &w0, &w1]));
        assert_eq!(h_null_r(&u(8), &u(9), &u(10)), h(&[&tag("AGC/v1/nullifier"), &u(8), &u(9), &u(10)]));
        assert_eq!(h_trailer(&[0]), h(&[&tag("AGC/v1/trailer"), &u(1), &u(0)]));
        let long = handshake();
        assert_eq!(long.len(), 801);
        assert_eq!(words(&long).len(), 26);
        assert_eq!(words(&long)[25], BigUint::from_bytes_be(&long[775..]), "the last word is the shorter one, never padded");
        let (tt, len, w) = (tag("AGC/v1/trailer"), u(801), words(&long));
        let mut v: Vec<&BigUint> = vec![&tt, &len];
        v.extend(w.iter());
        assert_eq!(h_trailer(&long), h(&v));
    }

    /// REGISTRY.md section 9's known answers.
    #[test]
    fn story_17_26a_the_registrys_known_answers_hold() {
        let registry = read("REGISTRY.md");
        let (ct, vtag) = (bytes_seed(CT, 3), bytes_seed(VTAG, 5));
        for (name, value) in [
            ("nullifier(8, 9, 10)", h_null_r(&u(8), &u(9), &u(10))),
            ("digest0(pat 3, pat 5, 11)", h_digest(&ct, &vtag, Some(&u(11)))),
            ("digest1(pat 3, pat 5)", h_digest(&ct, &vtag, None)),
            ("trailer(flag 0)", h_trailer(&[0])),
            ("trailer(flag 1, pat 7)", h_trailer(&handshake())),
        ] {
            let line = registry.lines().find(|l| l.starts_with(name)).unwrap_or_else(|| panic!("REGISTRY.md has no line for {name}"));
            assert!(line.contains(&hx(&value)), "REGISTRY.md: {name} is {}", hx(&value));
        }
    }

    /// The statement of the one-input circuit, written out against the table and the roles.
    fn holds_one(s: &One) -> bool {
        s.root == up(&s.c_in(), &s.index, &s.path)
            && s.nullifier == h_null_r(&s.sk, &s.c_in(), &s.r_in)
            && &s.stamp + &s.age == s.epoch
            && s.age < u(K_LEAVES as u128)
            && s.k == k_at(&s.age)
            && s.k_path == k_path(&s.age)
            && s.owed == owed_honest(&s.amount, &s.k)
            && s.amount == &s.v0 + &s.v1 + &s.owed + &s.fee
            && s.out0 == h_note(&s.pk0, &s.v0, &s.r0, &s.epoch)
            && s.out1 == h_note(&s.pk1, &s.v1, &s.r1, &s.epoch)
            && s.d0 == h_digest(&s.c0, &s.t0, Some(&s.th))
            && s.d1 == h_digest(&s.c1, &s.t1, None)
    }

    fn holds_two(s: &Two) -> bool {
        [A, B].iter().all(|&i| {
            let n = &s.n[i];
            s.root == up(&s.c(i), &n.index, &n.path)
                && s.nf[i] == h_null_r(&s.sk, &s.c(i), &n.r)
                && &n.stamp + &n.age == s.epoch
                && n.age < u(K_LEAVES as u128)
                && n.k == k_at(&n.age)
                && n.k_path == k_path(&n.age)
                && n.owed == owed_honest(&n.amount, &n.k)
        }) && s.nf[A] != s.nf[B]
            && s.n[A].index != s.n[B].index
            && &s.n[A].amount + &s.n[B].amount == &s.v0 + &s.v1 + &s.n[A].owed + &s.n[B].owed + &s.fee
            && s.out0 == h_note(&s.pk0, &s.v0, &s.r0, &s.epoch)
            && s.out1 == h_note(&s.pk1, &s.v1, &s.r1, &s.epoch)
            && s.d0 == h_digest(&s.c0, &s.t0, Some(&s.th))
            && s.d1 == h_digest(&s.c1, &s.t1, None)
    }

    fn freed_are_attacks<S>(cases: &[Case<S>], holds: fn(&S) -> bool, at_least: usize) {
        assert!(holds(&cases[0].s) && cases[0].name == "valid", "control: the valid case is the statement");
        let freed: Vec<&Case<S>> = cases.iter().filter(|c| c.name.starts_with("freed_")).collect();
        assert!(freed.len() >= at_least, "only {} freed-wire cases", freed.len());
        for c in freed {
            assert_eq!(c.expect, "refuse", "{}", c.name);
            assert!(!c.forge.is_empty(), "{}: no forge", c.name);
            assert!(!holds(&c.s), "{}: the witness is the statement, so it attacks nothing", c.name);
            for (i, (from, to)) in c.forge.iter().enumerate() {
                assert_ne!(from, to, "{}: a forge that changes nothing", c.name);
                assert!(from < &p() && to < &p(), "{}: a forge outside the field", c.name);
                assert!(c.forge.iter().skip(i + 1).all(|(other, _)| other != from), "{}: one key answered twice", c.name);
            }
        }
    }

    /// Story 24.7c (D-909 1(a)): every `freed_` case is a refusal that carries what a freed wire would have to hold.
    #[test]
    fn story_24_7c_every_freed_case_carries_a_forge_and_is_refused() {
        let k_leaf_is_the_trees = k_path(&u(13))[0] == k_leaf_of(&u(12), &k_at(&u(12)));
        assert!(k_leaf_is_the_trees, "the k leaf written out here is not the tree's");
        freed_are_attacks(&cases_one(), holds_one, 35);
        freed_are_attacks(&cases_two(), holds_two, 70);
    }

    /// Every accept case IS the statement, checked here against the table and the roles and not against the builders' own bookkeeping.
    #[test]
    fn story_17_26a_every_accept_case_is_the_statement() {
        let table = |age: &BigUint| u(k_of(u32::try_from(age).expect("an accepted age is a u32")));
        let mut one_accepts = 0;
        for c in cases_one().iter().filter(|c| c.expect == "accept") {
            let s = &c.s;
            one_accepts += 1;
            assert!(c.forge.is_empty());
            assert_eq!(s.root, up(&s.c_in(), &s.index, &s.path), "{}", c.name);
            assert_eq!(s.nullifier, h_null_r(&s.sk, &s.c_in(), &s.r_in), "{}", c.name);
            assert_eq!(&s.stamp + &s.age, s.epoch, "{}", c.name);
            assert!(s.age < u(K_LEAVES as u128), "{}", c.name);
            assert_eq!(s.k, table(&s.age), "{}", c.name);
            assert_eq!(s.owed, owed_honest(&s.amount, &s.k), "{}", c.name);
            assert_eq!(s.amount, &s.v0 + &s.v1 + &s.owed + &s.fee, "{}", c.name);
            assert_eq!(s.out0, h_note(&s.pk0, &s.v0, &s.r0, &s.epoch), "{}", c.name);
            assert_eq!(s.out1, h_note(&s.pk1, &s.v1, &s.r1, &s.epoch), "{}", c.name);
            assert_eq!(s.d0, h_digest(&s.c0, &s.t0, Some(&s.th)), "{}", c.name);
            assert_eq!(s.d1, h_digest(&s.c1, &s.t1, None), "{}", c.name);
        }
        let mut two_accepts = 0;
        for c in cases_two().iter().filter(|c| c.expect == "accept") {
            let s = &c.s;
            two_accepts += 1;
            assert!(c.forge.is_empty());
            assert_eq!(s.out0, h_note(&s.pk0, &s.v0, &s.r0, &s.epoch), "{}", c.name);
            assert_eq!(s.out1, h_note(&s.pk1, &s.v1, &s.r1, &s.epoch), "{}", c.name);
            assert_eq!(s.d0, h_digest(&s.c0, &s.t0, Some(&s.th)), "{}", c.name);
            assert_eq!(s.d1, h_digest(&s.c1, &s.t1, None), "{}", c.name);
            for i in [A, B] {
                let n = &s.n[i];
                assert_eq!(s.root, up(&s.c(i), &n.index, &n.path), "{}", c.name);
                assert_eq!(s.nf[i], h_null_r(&s.sk, &s.c(i), &n.r), "{}", c.name);
                assert_eq!(&n.stamp + &n.age, s.epoch, "{}", c.name);
                assert!(n.age < u(K_LEAVES as u128), "{}", c.name);
                assert_eq!(n.k, table(&n.age), "{}", c.name);
                assert_eq!(n.owed, owed_honest(&n.amount, &n.k), "{}", c.name);
            }
            assert_ne!(s.nf[A], s.nf[B], "{}", c.name);
            assert_eq!(&s.n[A].amount + &s.n[B].amount, &s.v0 + &s.v1 + &s.n[A].owed + &s.n[B].owed + &s.fee, "{}", c.name);
        }
        assert!(one_accepts >= 25 && two_accepts >= 10, "{one_accepts} and {two_accepts} accept cases");
        // the base of the two-input attacks has two different ages, ks, blindings and owed
        let b = valid_two();
        assert!(b.n[A].age != b.n[B].age && b.n[A].k != b.n[B].k && b.n[A].r != b.n[B].r && b.n[A].owed != b.n[B].owed);
        let o = valid_one();
        assert!(o.r_in != o.r0 && o.r_in != o.r1);
    }
}
