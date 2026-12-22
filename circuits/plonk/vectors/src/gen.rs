//! Story 18.20 criterion 5 (D-831) `[CANDIDATE]`: the generator of VALID payment statements, for the completeness runs (the solver, the real
//! prover, the wallet). Go computes none of it: every hash is `agc-poseidon2`'s, every `k`, path and `owed` is `reference/phase1-math`'s.
//!
//!     agc-plonk-vectors gen one|two --seed N --count M [--edges-only]
//!     agc-plonk-vectors gen edges one|two
//!     agc-plonk-vectors gen --self-check
//!
//! stdout: one JSON object a line, `{"name":"<name>","w":{<witness>}}`, the witness in exactly the fields and encoding of the vector files'
//! `"w"` objects (`witness_one`, `witness_two`). The edge statements come first, `edge:<edge-name>`, then seeded random ones, `rand:<seed>:<i>`,
//! until M lines in all. stderr: one summary line, `gen: circuit=<one|two> seed=<N> count=<lines> edges=<E> random=<R>`. A usage error is
//! `usage: ...` on stderr and exit 2.
//!
//! Every statement is valid by construction: `owed` is phase1_math's for (amount, k), and `amount == v0 + v1 + owed + fee` over the integers
//! with every term below 2^64 (two inputs: each amount, v0, v1, owed and the fee below 2^64). A builder that would break that PANICS with the
//! edge's name: that is a bug of the edge list, never a case.
//!
//! The edges are DATA: `edges_one()` and `edges_two()` list (name, description, builder, predicate), each built from the constant rows below.
//! `--self-check` and `story_18_20_the_generator_hits_every_listed_edge` share `self_check()`: every edge statement and 50 random ones per
//! circuit hold the statement written out again here (as `holds_one` and `holds_two` of cases.rs's tests), every listed edge is hit by its
//! own statement, no edge predicate is true of everything, and a seed writes the same bytes twice.
use super::*;
use std::io::Write;
use std::sync::OnceLock;

const SCALE: u128 = 1 << 64;
const U32_END: u128 = u32::MAX as u128;
const INDEX_END: u128 = (1 << 40) - 1;
const CITY_END: u128 = (1 << 16) - 1;
/// The epoch of the two-input edges: above every age of the table, so either input can take any age.
const EPOCH_TWO: u128 = 10_000;
/// A key that is not the spender's.
const FOREIGN: u128 = 0xf0e1;

// ---- the edge rows (criterion 5's list) ------------------------------------------------------------------------------------------------

/// The private age: the first leaves, the middle of the table and its last row (8,192 leaves).
const AGES: [u128; 5] = [0, 1, 4_095, 4_096, 8_191];
const AMOUNTS: [(&str, u128); 4] = [("1", 1), ("2", 2), ("2_pow_63", 1 << 63), ("2_pow_64_minus_1", MAX64)];
/// The circuit's city bound is 16 bits; the roster's last city is 28,413 (the roster is the node's, not the circuit's).
const CITIES: [u128; 4] = [0, 28_413, 28_414, CITY_END];
const INDEX_BITS: usize = DEPTH;
const AGE_BITS: usize = K_TREE_DEPTH;

/// The number of edge statements of each circuit (pinned: a list that shrinks or grows changes this line, in a reviewed commit).
pub(crate) const EDGES_ONE: usize = 90;
/// Two inputs: 2 x 78 per-input edges (5 ages, k at both ends, 13 age bits, 4 amounts, 6 rounding rows, 4 cities, 2 index ends, 40 index bits,
/// 2 stamps) and 19 of the pair and the outputs. One input: 90, its 13 age bits and 40 index bits included.
pub(crate) const EDGES_TWO: usize = 175;

const SELF_CHECK_SEED: u64 = 1820;
const SELF_CHECK_RANDOM: u64 = 50;

const USAGE: &str = "usage: agc-plonk-vectors gen one|two --seed N --count M [--edges-only] | gen edges one|two | gen --self-check";

// ---- the edge list ----------------------------------------------------------------------------------------------------------------------

pub(crate) struct Edge<S> {
    pub(crate) name: String,
    pub(crate) what: String,
    build: Box<dyn Fn(&str) -> S>,
    hit: Box<dyn Fn(&S) -> bool>,
}

fn push<S: 'static>(
    v: &mut Vec<Edge<S>>,
    name: impl Into<String>,
    what: impl Into<String>,
    build: impl Fn(&str) -> S + 'static,
    hit: impl Fn(&S) -> bool + 'static,
) {
    v.push(Edge { name: name.into(), what: what.into(), build: Box::new(build), hit: Box::new(hit) });
}

/// How what is left after `owed` is shared between the fee and the two slots.
#[derive(Clone, Copy)]
enum Split {
    /// fee min(1,000, left), the rest halved (slot 1 takes the odd unit)
    Auto,
    /// slot 0 worth nothing, slot 1 the whole
    V0Zero,
    /// slot 0 the whole, slot 1 worth nothing
    V1Zero,
    /// both slots worth nothing: the fee takes what owed leaves
    FeeTakesAll,
    /// this fee, the rest halved
    Fee(u128),
}

/// (v0, fee); panics, naming the edge, if a term would not be a u64 or the parts would not add up to `left`.
fn split(edge: &str, how: Split, left: u128) -> (u128, u128) {
    let fee = match how {
        Split::Fee(f) => f,
        Split::FeeTakesAll => left,
        _ => left.min(1000),
    };
    assert!(fee <= left, "{edge}: the fee {fee} is more than the {left} left after owed");
    let rest = left - fee;
    let v0 = match how {
        Split::V0Zero | Split::FeeTakesAll => 0,
        Split::V1Zero => rest,
        _ => rest / 2,
    };
    let v1 = rest - v0;
    for (n, x) in [("fee", fee), ("v0", v0), ("v1", v1)] {
        assert!(x <= MAX64, "{edge}: {n} = {x} is not below 2^64 (the edge list is wrong, not the circuit)");
    }
    (v0, fee)
}

/// The remainder of the owed equation `amount*(2^64-k) + (2^64-1) = owed*2^64 + rem`, 0 <= rem < 2^64 (None for k above the scale).
fn rem_of(amount: &BigUint, k: &BigUint) -> Option<BigUint> {
    let scale = pow2(64);
    if k > &scale {
        return None;
    }
    Some((amount * (&scale - k) + &scale - u(1)) % &scale)
}

/// The inverse of an odd number modulo 2^64 (Newton: each step doubles the correct low bits, 3 -> 96).
fn inv64(d: u64) -> u64 {
    let mut x = d;
    for _ in 0..6 {
        x = x.wrapping_mul(2u64.wrapping_sub(d.wrapping_mul(x)));
    }
    assert_eq!(d.wrapping_mul(x), 1, "not an inverse");
    x
}

/// The ages and amounts at the owed equation's rounding edges, found in the table: the first nonzero age with an odd deficit
/// d = 2^64 - k (amount = d^-1 mod 2^64: rem = 0) and the first with an even one (t trailing zeros, amount = 2^(64-t): rem = 2^64 - 1).
struct Rounding {
    odd_age: u128,
    inv: u128,
    even_age: u128,
    pow: u128,
}

fn rounding() -> &'static Rounding {
    static R: OnceLock<Rounding> = OnceLock::new();
    R.get_or_init(|| {
        let (mut odd, mut even) = (None, None);
        for age in 1..K_LEAVES {
            let k = k_of(age);
            if k == 0 || k >= SCALE {
                continue; // d = 2^64 (the table's end) or d = 0: not a rounding edge
            }
            let d = SCALE - k;
            if odd.is_none() && d % 2 == 1 {
                let x = inv64(d as u64) as u128;
                if (2..MAX64).contains(&x) {
                    odd = Some((age as u128, x));
                }
            }
            if even.is_none() && d % 2 == 0 {
                let t = d.trailing_zeros(); // 1..=63: 0 < d < 2^64, d even
                even = Some((age as u128, 1u128 << (64 - t)));
            }
            if odd.is_some() && even.is_some() {
                break;
            }
        }
        let (odd_age, inv) = odd.expect("the table has no nonzero age with an odd deficit");
        let (even_age, pow) = even.expect("the table has no nonzero age with an even deficit");
        Rounding { odd_age, inv, even_age, pow }
    })
}

#[derive(Clone, Copy, PartialEq)]
enum RemIs {
    Zero,
    Max,
    /// one unit beside an edge: neither 0 nor 2^64 - 1
    Neither,
}

/// (name, description, age, amount, the remainder the builder must find)
fn rounding_rows() -> Vec<(&'static str, String, u128, u128, RemIs)> {
    let r = rounding();
    vec![
        ("owed_rem_0", format!("the owed remainder 0: age {}, amount d^-1 mod 2^64 = {}", r.odd_age, r.inv), r.odd_age, r.inv, RemIs::Zero),
        ("owed_rem_0_amount_minus_1", "one unit below the remainder-0 amount".into(), r.odd_age, r.inv - 1, RemIs::Neither),
        ("owed_rem_0_amount_plus_1", "one unit above the remainder-0 amount".into(), r.odd_age, r.inv + 1, RemIs::Neither),
        ("owed_rem_max", format!("the owed remainder 2^64 - 1: age {}, amount {}", r.even_age, r.pow), r.even_age, r.pow, RemIs::Max),
        ("owed_rem_max_amount_minus_1", "one unit below the remainder-max amount".into(), r.even_age, r.pow - 1, RemIs::Neither),
        ("owed_rem_max_amount_plus_1", "one unit above the remainder-max amount".into(), r.even_age, r.pow + 1, RemIs::Neither),
    ]
}

/// Panics, naming the edge, unless the remainder at (amount, k) is what the row claims.
fn assert_rem(edge: &str, amount: &BigUint, k: &BigUint, want: RemIs) {
    let rem = rem_of(amount, k).unwrap_or_else(|| panic!("{edge}: k above the scale"));
    let ok = match want {
        RemIs::Zero => rem == u(0),
        RemIs::Max => rem == u(MAX64),
        RemIs::Neither => rem != u(0) && rem != u(MAX64),
    };
    assert!(ok, "{edge}: the owed remainder is {rem}, not the edge's");
}

/// The predicate of a rounding row, over one input's (age, k, amount).
fn rem_hit(want: RemIs, row_age: u128, row_amount: u128, age: &BigUint, k: &BigUint, amount: &BigUint) -> bool {
    let rem = match rem_of(amount, k) {
        Some(r) => r,
        None => return false,
    };
    match want {
        RemIs::Zero => age > &u(0) && rem == u(0),
        RemIs::Max => age > &u(0) && k > &u(0) && rem == u(MAX64),
        RemIs::Neither => age == &u(row_age) && amount == &u(row_amount),
    }
}

fn th0() -> &'static BigUint {
    static T: OnceLock<BigUint> = OnceLock::new();
    T.get_or_init(|| h_trailer(&[0]))
}
fn th1() -> &'static BigUint {
    static T: OnceLock<BigUint> = OnceLock::new();
    T.get_or_init(|| h_trailer(&handshake()))
}

/// Panics, naming the statement, on any integer fault (the cheap half of the checks, run on every statement written).
fn sound<S: Stmt>(name: &str, s: &S) {
    let bad = s.int_problems();
    assert!(bad.is_empty(), "{name}: not a valid {} statement: {}", S::CIRCUIT, bad.join("; "));
}

// ---- one input ----------------------------------------------------------------------------------------------------------------------

/// A one-input statement: `amount` held `age` epochs, spent at `epoch`, owed phase1_math's, the rest shared by `how`.
fn one_of(edge: &str, amount: u128, age: u128, epoch: u128, how: Split) -> One {
    assert!(amount <= MAX64, "{edge}: the amount is not below 2^64");
    assert!(age < K_LEAVES as u128 && age <= epoch && epoch <= U32_END, "{edge}: age {age} at epoch {epoch} is not a table row");
    let owed = owed_of(amount, k_of(age as u32));
    let (v0, fee) = split(edge, how, amount - owed);
    let s = one(amount, epoch - age, epoch, v0, fee);
    sound(edge, &s);
    s
}

/// 1,000 AGC held 12 epochs (stamp 3, epoch 15): the base the edges change one thing of.
fn base_one(edge: &str, how: Split) -> One {
    one_of(edge, 1000 * COIN, 12, 15, how)
}

fn edges_one() -> Vec<Edge<One>> {
    let mut v: Vec<Edge<One>> = vec![];
    for age in AGES {
        push(&mut v, format!("age_{age}"), format!("the private age {age}"), move |e| one_of(e, 1000 * COIN, age, 5 + age, Split::Auto), move |s: &One| {
            s.age == u(age)
        });
    }
    push(&mut v, "k_scale", "k = 2^64 (age 0): owed 0", |e| one_of(e, 1000 * COIN, 0, 5, Split::Auto), |s: &One| s.k == pow2(64) && s.owed == u(0));
    push(&mut v, "k_smallest", "the smallest k, the table's last row (age 8,191)", |e| one_of(e, 1000 * COIN, 8_191, 5 + 8_191, Split::Auto), |s: &One| {
        s.age == u(8_191) && s.k == u(k_of(8_191))
    });
    for i in 0..AGE_BITS {
        let age = 1u128 << i;
        push(&mut v, format!("age_bit_{i}"), format!("a one-bit age at level {i} of the k tree"), move |e| one_of(e, 1000 * COIN, age, 5 + age, Split::Auto), move |s: &One| {
            s.age == u(age)
        });
    }
    for (label, amount) in AMOUNTS {
        push(&mut v, format!("amount_{label}"), format!("the amount {amount}"), move |e| one_of(e, amount, 12, 15, Split::Auto), move |s: &One| s.amount == u(amount));
    }
    for (name, what, age, amount, want) in rounding_rows() {
        push(
            &mut v,
            name,
            what,
            move |e| {
                let s = one_of(e, amount, age, 5 + age, Split::Auto);
                assert_rem(e, &s.amount, &s.k, want);
                s
            },
            move |s: &One| rem_hit(want, age, amount, &s.age, &s.k, &s.amount),
        );
    }
    push(&mut v, "v0_zero_v1_whole", "slot 0 worth nothing, slot 1 the whole", |e| base_one(e, Split::V0Zero), |s: &One| s.v0 == u(0) && s.v1 > u(0));
    push(&mut v, "v0_whole_v1_zero", "slot 0 the whole, slot 1 worth nothing", |e| base_one(e, Split::V1Zero), |s: &One| s.v1 == u(0) && s.v0 > u(0));
    push(&mut v, "v0_v1_both_zero", "both slots worth nothing, the fee takes what owed leaves", |e| base_one(e, Split::FeeTakesAll), |s: &One| {
        s.v0 == u(0) && s.v1 == u(0) && s.fee > u(0)
    });
    push(&mut v, "fee_0", "the fee 0", |e| base_one(e, Split::Fee(0)), |s: &One| s.fee == u(0));
    push(&mut v, "fee_1", "the fee 1", |e| base_one(e, Split::Fee(1)), |s: &One| s.fee == u(1));
    for city in CITIES {
        push(
            &mut v,
            format!("city_{city}"),
            format!("the city {city}"),
            move |e| {
                let mut s = base_one(e, Split::Auto);
                s.city = u(city);
                sound(e, &s);
                s
            },
            move |s: &One| s.city == u(city),
        );
    }
    push(&mut v, "epoch_u32_max", "the epoch 2^32 - 1, the note 12 epochs old", |e| one_of(e, 1000 * COIN, 12, U32_END, Split::Auto), |s: &One| {
        s.epoch == u(U32_END) && s.age > u(0)
    });
    push(&mut v, "stamp_0", "the stamp 0, the note 12 epochs old", |e| one_of(e, 1000 * COIN, 12, 12, Split::Auto), |s: &One| s.stamp == u(0));
    push(&mut v, "stamp_u32_max", "the stamp 2^32 - 1 (age 0)", |e| one_of(e, 1000 * COIN, 0, U32_END, Split::Auto), |s: &One| s.stamp == u(U32_END));
    let mut indices: Vec<(String, u128)> = vec![("index_0".into(), 0), ("index_2_pow_40_minus_1".into(), INDEX_END)];
    indices.extend((0..INDEX_BITS).map(|i| (format!("index_bit_{i}"), 1u128 << i)));
    for (name, index) in indices {
        push(
            &mut v,
            name,
            format!("the leaf index {index}"),
            move |e| {
                let mut s = base_one(e, Split::Auto);
                s.index = u(index);
                s.derive();
                sound(e, &s);
                s
            },
            move |s: &One| s.index == u(index),
        );
    }
    // the four (slot 0, slot 1) key pairs: own is H(TAG_PK, sk)
    for (name, what, own0, own1) in [
        ("out0_key_own", "slot 0 to the spender's own key, slot 1 to another", true, false),
        ("out0_key_foreign", "slot 0 to another key, slot 1 to the spender's own", false, true),
        ("out1_key_own", "both slots to the spender's own key", true, true),
        ("out1_key_foreign", "both slots to other keys", false, false),
    ] {
        let hit: Box<dyn Fn(&One) -> bool> = match name {
            "out0_key_own" => Box::new(|s: &One| s.pk0 == h_pk(&s.sk)),
            "out0_key_foreign" => Box::new(|s: &One| s.pk0 != h_pk(&s.sk)),
            "out1_key_own" => Box::new(|s: &One| s.pk1 == h_pk(&s.sk)),
            _ => Box::new(|s: &One| s.pk1 != h_pk(&s.sk)),
        };
        push(
            &mut v,
            name,
            what,
            move |e| {
                let mut s = base_one(e, Split::Auto);
                let own = h_pk(&s.sk);
                s.pk0 = if own0 { own.clone() } else { u(FOREIGN) };
                s.pk1 = if own1 { own } else { u(FOREIGN + 1) };
                s.derive();
                sound(e, &s);
                s
            },
            move |s: &One| hit(s),
        );
    }
    for (flag, name) in [(0u8, "trailer_flag_0"), (1, "trailer_flag_1")] {
        push(
            &mut v,
            name,
            format!("the trailer hash of flag {flag}"),
            move |e| {
                let mut s = base_one(e, Split::Auto);
                s.th = if flag == 0 { th0().clone() } else { th1().clone() };
                s.derive();
                sound(e, &s);
                s
            },
            move |s: &One| s.th == if flag == 0 { th0().clone() } else { th1().clone() },
        );
    }
    v
}

// ---- two inputs ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Side {
    amount: u128,
    age: u128,
    index: u64,
    city: u128,
}

/// 600 AGC held 57 epochs at leaf 12,345 (city 12,345) and 500 AGC held 40 epochs at leaf 987,654,321 (city 777), as `valid_two`.
const SIDE_A: Side = Side { amount: 600 * COIN, age: 57, index: 12_345, city: 12_345 };
const SIDE_B: Side = Side { amount: 500 * COIN, age: 40, index: 987_654_321, city: 777 };

fn two_of(edge: &str, a: Side, b: Side, epoch: u128, how: Split) -> Two {
    assert!(epoch <= U32_END, "{edge}: the epoch is not below 2^32");
    for (p, x) in [("a", &a), ("b", &b)] {
        assert!(x.amount <= MAX64, "{edge}: amount_{p} is not below 2^64");
        assert!(x.age < K_LEAVES as u128 && x.age <= epoch, "{edge}: age_{p} {} at epoch {epoch} is not a table row", x.age);
        assert!((x.index as u128) <= INDEX_END && x.city <= CITY_END, "{edge}: index_{p} or city_{p} out of range");
    }
    assert_ne!(a.index, b.index, "{edge}: two notes at one leaf");
    let owed = |x: &Side| owed_of(x.amount, k_of(x.age as u32));
    let left = a.amount + b.amount - owed(&a) - owed(&b);
    let (v0, fee) = split(edge, how, left);
    let spec = |x: &Side| Spec { amount: x.amount, stamp: epoch - x.age, index: x.index, city: x.city };
    let s = two(spec(&a), spec(&b), epoch, v0, fee);
    sound(edge, &s);
    s
}

fn base_two(edge: &str, how: Split) -> Two {
    two_of(edge, SIDE_A, SIDE_B, EPOCH_TWO, how)
}

/// The two sides with side `i` changed.
fn sides(i: usize, f: impl Fn(&mut Side)) -> (Side, Side) {
    let mut s = [SIDE_A, SIDE_B];
    f(&mut s[i]);
    (s[A], s[B])
}

fn edges_two() -> Vec<Edge<Two>> {
    let mut v: Vec<Edge<Two>> = vec![];
    // ---- the per-input edges, on input A and on input B ----
    for (i, p) in [(A, "a"), (B, "b")] {
        for age in AGES {
            let (a, b) = sides(i, |x| x.age = age);
            push(&mut v, format!("{p}_age_{age}"), format!("input {p}'s private age {age}"), move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
                s.n[i].age == u(age)
            });
        }
        let (a, b) = sides(i, |x| x.age = 0);
        push(&mut v, format!("{p}_k_scale"), format!("input {p}'s k = 2^64 (age 0): owed 0"), move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
            s.n[i].k == pow2(64) && s.n[i].owed == u(0)
        });
        let (a, b) = sides(i, |x| x.age = 8_191);
        push(&mut v, format!("{p}_k_smallest"), format!("input {p}'s smallest k (age 8,191)"), move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
            s.n[i].age == u(8_191) && s.n[i].k == u(k_of(8_191))
        });
        for j in 0..AGE_BITS {
            let age = 1u128 << j;
            let (a, b) = sides(i, |x| x.age = age);
            push(&mut v, format!("{p}_age_bit_{j}"), format!("input {p}'s one-bit age at level {j}"), move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
                s.n[i].age == u(age)
            });
        }
        for (label, amount) in AMOUNTS {
            let (a, b) = sides(i, |x| x.amount = amount);
            push(&mut v, format!("{p}_amount_{label}"), format!("input {p}'s amount {amount}"), move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
                s.n[i].amount == u(amount)
            });
        }
        for (name, what, age, amount, want) in rounding_rows() {
            let (a, b) = sides(i, |x| {
                x.age = age;
                x.amount = amount;
            });
            push(
                &mut v,
                format!("{p}_{name}"),
                format!("input {p}: {what}"),
                move |e| {
                    let s = two_of(e, a, b, EPOCH_TWO, Split::Auto);
                    assert_rem(e, &s.n[i].amount, &s.n[i].k, want);
                    s
                },
                move |s: &Two| rem_hit(want, age, amount, &s.n[i].age, &s.n[i].k, &s.n[i].amount),
            );
        }
        for city in CITIES {
            let (a, b) = sides(i, |x| x.city = city);
            push(&mut v, format!("{p}_city_{city}"), format!("input {p}'s city {city}"), move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
                s.n[i].city == u(city)
            });
        }
        for (label, index) in [("0", 0u64), ("2_pow_40_minus_1", INDEX_END as u64)] {
            let (a, b) = sides(i, |x| x.index = index);
            push(&mut v, format!("{p}_index_{label}"), format!("input {p} at leaf {index}"), move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
                s.n[i].index == u(index as u128)
            });
        }
        // a one-bit index at each of the 40 levels; the other input keeps its base leaf (12,345 or 987,654,321, neither a power of two), so the
        // two leaves always differ and the sparse tree holds both
        for j in 0..INDEX_BITS {
            let index = 1u64 << j;
            let (a, b) = sides(i, |x| x.index = index);
            push(&mut v, format!("{p}_index_bit_{j}"), format!("input {p} at the one-bit leaf {index} (level {j})"), move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
                s.n[i].index == u(index as u128)
            });
        }
        // the stamp 0 (this input 57 epochs old at epoch 57, the other 40) and 2^32 - 1 (this input age 0 at the last epoch)
        let mut st = [SIDE_A, SIDE_B];
        st[i].age = 57;
        st[1 - i].age = 40;
        let (a, b) = (st[A], st[B]);
        push(&mut v, format!("{p}_stamp_0"), format!("input {p}'s stamp 0"), move |e| two_of(e, a, b, 57, Split::Auto), move |s: &Two| s.n[i].stamp == u(0));
        let (a, b) = sides(i, |x| x.age = 0);
        push(&mut v, format!("{p}_stamp_u32_max"), format!("input {p}'s stamp 2^32 - 1 (age 0)"), move |e| two_of(e, a, b, U32_END, Split::Auto), move |s: &Two| {
            s.n[i].stamp == u(U32_END)
        });
    }
    // ---- the pair ----
    let base = base_two("order_ab", Split::Auto);
    let (nf, root) = (base.nf.clone(), base.root.clone());
    let nf_ab = nf.clone();
    push(&mut v, "order_ab", "the base: input A then input B", |e| base_two(e, Split::Auto), move |s: &Two| s.nf == nf_ab);
    push(
        &mut v,
        "order_ba_mirror",
        "the base's mirror: the same two notes with A and B exchanged (one root, the nullifiers exchanged)",
        |e| {
            let mut s = base_two(e, Split::Auto);
            s.n.swap(A, B);
            s.derive();
            sound(e, &s);
            s
        },
        move |s: &Two| s.nf[A] == nf[B] && s.nf[B] == nf[A] && s.root == root,
    );
    let pair = |f: &dyn Fn(&mut Side, &mut Side)| {
        let (mut a, mut b) = (SIDE_A, SIDE_B);
        f(&mut a, &mut b);
        (a, b)
    };
    let (a, b) = pair(&|_, b| b.amount = SIDE_A.amount);
    push(&mut v, "equal_amounts", "both inputs 600 AGC", move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), |s: &Two| s.n[A].amount == s.n[B].amount);
    let (a, b) = pair(&|a, b| {
        a.age = 40;
        b.age = 40;
    });
    push(&mut v, "equal_stamps", "both inputs stamped at one epoch", move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), |s: &Two| s.n[A].stamp == s.n[B].stamp);
    let adjacent = |s: &Two| {
        let (x, y) = (&s.n[A].index, &s.n[B].index);
        (x + u(1) == *y || y + u(1) == *x).then(|| (x >> 1u32) == (y >> 1u32))
    };
    let (a, b) = pair(&|a, b| {
        a.index = 1_000;
        b.index = 1_001;
    });
    push(&mut v, "adjacent_leaves_siblings", "leaves 1,000 and 1,001 (one parent)", move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
        adjacent(s) == Some(true)
    });
    let (a, b) = pair(&|a, b| {
        a.index = (1 << 39) - 1;
        b.index = 1 << 39;
    });
    push(&mut v, "adjacent_leaves_across_the_root", "leaves 2^39 - 1 and 2^39 (the paths part at the root)", move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), move |s: &Two| {
        adjacent(s) == Some(false)
    });
    let (a, b) = pair(&|a, b| {
        a.age = 1;
        a.city = 0;
        b.age = 8_000;
        b.city = CITY_END;
    });
    push(&mut v, "different_ages_and_cities", "ages 1 and 8,000, cities 0 and 65,535", move |e| two_of(e, a, b, EPOCH_TWO, Split::Auto), |s: &Two| {
        s.n[A].age != s.n[B].age && s.n[A].city != s.n[B].city
    });
    for (flag, name) in [(0u8, "trailer_flag_0"), (1, "trailer_flag_1")] {
        push(
            &mut v,
            name,
            format!("the trailer hash of flag {flag}"),
            move |e| {
                let mut s = base_two(e, Split::Auto);
                s.th = if flag == 0 { th0().clone() } else { th1().clone() };
                s.rest();
                sound(e, &s);
                s
            },
            move |s: &Two| s.th == if flag == 0 { th0().clone() } else { th1().clone() },
        );
    }
    push(&mut v, "v0_zero_v1_whole", "slot 0 worth nothing, slot 1 the whole", |e| base_two(e, Split::V0Zero), |s: &Two| s.v0 == u(0) && s.v1 > u(0));
    push(&mut v, "v0_whole_v1_zero", "slot 0 the whole, slot 1 worth nothing", |e| base_two(e, Split::V1Zero), |s: &Two| s.v1 == u(0) && s.v0 > u(0));
    push(&mut v, "v0_v1_both_zero", "both slots worth nothing, the fee takes what owed leaves", |e| base_two(e, Split::FeeTakesAll), |s: &Two| {
        s.v0 == u(0) && s.v1 == u(0) && s.fee > u(0)
    });
    push(&mut v, "fee_0", "the fee 0", |e| base_two(e, Split::Fee(0)), |s: &Two| s.fee == u(0));
    push(&mut v, "fee_1", "the fee 1", |e| base_two(e, Split::Fee(1)), |s: &Two| s.fee == u(1));
    for (name, what, own0, own1) in [
        ("out0_key_own", "slot 0 to the spender's own key, slot 1 to another", true, false),
        ("out0_key_foreign", "slot 0 to another key, slot 1 to the spender's own", false, true),
        ("out1_key_own", "both slots to the spender's own key", true, true),
        ("out1_key_foreign", "both slots to other keys", false, false),
    ] {
        let hit: Box<dyn Fn(&Two) -> bool> = match name {
            "out0_key_own" => Box::new(|s: &Two| s.pk0 == h_pk(&s.sk)),
            "out0_key_foreign" => Box::new(|s: &Two| s.pk0 != h_pk(&s.sk)),
            "out1_key_own" => Box::new(|s: &Two| s.pk1 == h_pk(&s.sk)),
            _ => Box::new(|s: &Two| s.pk1 != h_pk(&s.sk)),
        };
        push(
            &mut v,
            name,
            what,
            move |e| {
                let mut s = base_two(e, Split::Auto);
                let own = h_pk(&s.sk);
                s.pk0 = if own0 { own.clone() } else { u(FOREIGN) };
                s.pk1 = if own1 { own } else { u(FOREIGN + 1) };
                s.rest();
                sound(e, &s);
                s
            },
            move |s: &Two| hit(s),
        );
    }
    push(&mut v, "epoch_u32_max", "the epoch 2^32 - 1, the inputs 57 and 40 epochs old", |e| two_of(e, SIDE_A, SIDE_B, U32_END, Split::Auto), |s: &Two| {
        s.epoch == u(U32_END)
    });
    v
}

// ---- random statements -----------------------------------------------------------------------------------------------------------------

/// The generator of statement `i` of a seed: the crate's splitmix, seeded with the seed xor a mix of `i`.
fn rng_for(seed: u64, i: u64) -> Rng {
    let mut mix = Rng(i ^ 0x1820_1820_1820_1820);
    Rng(seed ^ mix.next())
}

/// Uniform (to within 2^-64) in [0, n), for 1 <= n <= 2^64.
fn below(r: &mut Rng, n: u128) -> u128 {
    debug_assert!(n >= 1 && n <= SCALE);
    ((r.next() as u128) * n) >> 64
}

fn random_bytes(r: &mut Rng, n: usize) -> Vec<u8> {
    let mut o = Vec::with_capacity(n);
    while o.len() < n {
        let w = r.next().to_le_bytes();
        let take = (n - o.len()).min(8);
        o.extend_from_slice(&w[..take]);
    }
    o
}

/// The spender's own key or another, at even odds.
fn random_key(r: &mut Rng, sk: &BigUint) -> BigUint {
    if r.next() & 1 == 0 {
        h_pk(sk)
    } else {
        r.field()
    }
}

/// The trailer hash of flag 0, or of flag 1 and a random 800-byte handshake, at even odds.
fn random_trailer(r: &mut Rng) -> BigUint {
    if r.next() & 1 == 0 {
        th0().clone()
    } else {
        let mut b = vec![1u8];
        b.extend(random_bytes(r, HANDSHAKE));
        h_trailer(&b)
    }
}

fn random_one(seed: u64, i: u64) -> One {
    let mut r = rng_for(seed, i);
    let amount = r.next() as u128;
    let age = below(&mut r, K_LEAVES as u128);
    let epoch = age + below(&mut r, (1u128 << 32) - age);
    let k = k_of(age as u32);
    let owed = owed_of(amount, k);
    let left = amount - owed;
    let fee = below(&mut r, left + 1);
    let v0 = below(&mut r, left - fee + 1);
    let v1 = left - fee - v0;
    let city = below(&mut r, 1 << 16);
    let index = below(&mut r, 1 << 40);
    let sk = r.field();
    let (r_in, r0, r1) = (r.field(), r.field(), r.field());
    let pk0 = random_key(&mut r, &sk);
    let pk1 = random_key(&mut r, &sk);
    let path: Vec<BigUint> = (0..DEPTH).map(|_| r.field()).collect();
    let (c0, t0, c1, t1) = (random_bytes(&mut r, CT), random_bytes(&mut r, VTAG), random_bytes(&mut r, CT), random_bytes(&mut r, VTAG));
    let th = random_trailer(&mut r);
    let age = u(age);
    let mut s = One {
        sk, amount: u(amount), r_in, stamp: u(epoch) - &age, index: u(index), path, epoch: u(epoch), k_path: k_path(&age), age, k: u(k),
        city: u(city), fee: u(fee), owed: u(owed), pk0, v0: u(v0), r0, pk1, v1: u(v1), r1, c0, t0, c1, t1, th,
        root: u(0), nullifier: u(0), out0: u(0), out1: u(0), d0: u(0), d1: u(0),
    };
    s.derive();
    s
}

fn random_two(seed: u64, i: u64) -> Two {
    let mut r = rng_for(seed, i);
    let amounts = [r.next() as u128, r.next() as u128];
    let ages = [below(&mut r, K_LEAVES as u128), below(&mut r, K_LEAVES as u128)];
    let oldest = ages[A].max(ages[B]);
    let epoch = oldest + below(&mut r, (1u128 << 32) - oldest);
    let ks = [k_of(ages[A] as u32), k_of(ages[B] as u32)];
    let owed = [owed_of(amounts[A], ks[A]), owed_of(amounts[B], ks[B])];
    let left = amounts[A] + amounts[B] - owed[A] - owed[B];
    let fee = below(&mut r, left.min(MAX64) + 1);
    let rest = left - fee;
    let (lo, hi) = (rest.saturating_sub(MAX64), rest.min(MAX64));
    let v0 = lo + below(&mut r, hi - lo + 1);
    let v1 = rest - v0;
    let ia = below(&mut r, 1 << 40) as u64;
    let mut ib = below(&mut r, 1 << 40) as u64;
    while ib == ia {
        ib = below(&mut r, 1 << 40) as u64;
    }
    let index = [ia, ib];
    let cities = [below(&mut r, 1 << 16), below(&mut r, 1 << 16)];
    let sk = r.field();
    let rs = [r.field(), r.field()];
    let (r0, r1) = (r.field(), r.field());
    let pk0 = random_key(&mut r, &sk);
    let pk1 = random_key(&mut r, &sk);
    let (c0, t0, c1, t1) = (random_bytes(&mut r, CT), random_bytes(&mut r, VTAG), random_bytes(&mut r, CT), random_bytes(&mut r, VTAG));
    let th = random_trailer(&mut r);
    let note = |j: usize| {
        let age = u(ages[j]);
        Note {
            amount: u(amounts[j]), r: rs[j].clone(), stamp: u(epoch - ages[j]), index: u(index[j] as u128), path: vec![], k_path: k_path(&age), age,
            k: u(ks[j]), city: u(cities[j]), owed: u(owed[j]),
        }
    };
    let mut s = Two {
        sk, n: [note(A), note(B)], epoch: u(epoch), fee: u(fee), pk0, v0: u(v0), r0, pk1, v1: u(v1), r1, c0, t0, c1, t1, th,
        root: u(0), nf: [u(0), u(0)], out0: u(0), out1: u(0), d0: u(0), d1: u(0),
    };
    s.derive();
    s
}

// ---- the statement, written out again (as `holds_one` and `holds_two` of cases.rs's tests) -------------------------------------------

fn under(bad: &mut Vec<String>, name: &str, x: &BigUint, bits: u32) {
    if x >= &pow2(bits) {
        bad.push(format!("{name} = {x} is not below 2^{bits}"));
    }
}

/// stamp + age == epoch, age < 8,192, k == the table's entry, owed == phase1_math's for (amount, k).
fn age_k_owed(bad: &mut Vec<String>, side: &str, stamp: &BigUint, age: &BigUint, epoch: &BigUint, k: &BigUint, amount: &BigUint, owed: &BigUint) {
    if stamp + age != *epoch {
        bad.push(format!("stamp{side} + age{side} != epoch"));
    }
    match u32::try_from(age) {
        Ok(a) if a < K_LEAVES => {
            if *k != u(k_of(a)) {
                bad.push(format!("k{side} is not the table's entry for age {a}"));
            } else if amount < &pow2(64) && *owed != owed_honest(amount, k) {
                bad.push(format!("owed{side} is not phase1_math's for (amount{side}, k{side})"));
            }
        }
        _ => bad.push(format!("age{side} = {age} has no leaf (not below 8,192)")),
    }
}

fn field_values(bad: &mut Vec<String>, xs: &[(&str, &BigUint)]) {
    let m = p();
    for (name, x) in xs {
        if *x >= &m {
            bad.push(format!("{name} is not below the field's modulus"));
        }
    }
}

fn ints_one(s: &One) -> Vec<String> {
    let mut bad = vec![];
    for (n, x) in [("amount", &s.amount), ("v0", &s.v0), ("v1", &s.v1), ("owed", &s.owed), ("fee", &s.fee)] {
        under(&mut bad, n, x, 64);
    }
    under(&mut bad, "city", &s.city, 16);
    under(&mut bad, "index", &s.index, 40);
    under(&mut bad, "epoch", &s.epoch, 32);
    under(&mut bad, "stamp", &s.stamp, 32);
    age_k_owed(&mut bad, "", &s.stamp, &s.age, &s.epoch, &s.k, &s.amount, &s.owed);
    if s.amount != &s.v0 + &s.v1 + &s.owed + &s.fee {
        bad.push("amount != v0 + v1 + owed + fee over the integers".into());
    }
    if s.path.len() != DEPTH || s.k_path.len() != K_TREE_DEPTH {
        bad.push("a path of the wrong length".into());
    }
    if s.c0.len() != CT || s.c1.len() != CT || s.t0.len() != VTAG || s.t1.len() != VTAG {
        bad.push("a ciphertext or tag of the wrong length".into());
    }
    bad
}

fn hashes_one(s: &One) -> Vec<String> {
    let mut bad = vec![];
    let c = s.c_in();
    if s.root != up(&c, &s.index, &s.path) {
        bad.push("root != the walk of the note up its path".into());
    }
    if s.nullifier != h_null_r(&s.sk, &c, &s.r_in) {
        bad.push("nullifier != H(TAG_NULLIFIER, sk, commitment, r_in)".into());
    }
    if s.age < u(K_LEAVES as u128) && s.k_path != k_path(&s.age) {
        bad.push("k_path is not the table's path of the age".into());
    }
    if s.out0 != h_note(&s.pk0, &s.v0, &s.r0, &s.epoch) {
        bad.push("out0 is not the note of slot 0".into());
    }
    if s.out1 != h_note(&s.pk1, &s.v1, &s.r1, &s.epoch) {
        bad.push("out1 is not the note of slot 1".into());
    }
    if s.d0 != h_digest(&s.c0, &s.t0, Some(&s.th)) {
        bad.push("ct0 is not slot 0's digest".into());
    }
    if s.d1 != h_digest(&s.c1, &s.t1, None) {
        bad.push("ct1 is not slot 1's digest".into());
    }
    let mut xs = vec![("sk", &s.sk), ("r_in", &s.r_in), ("pk0", &s.pk0), ("r0", &s.r0), ("pk1", &s.pk1), ("r1", &s.r1), ("trailer_hash", &s.th)];
    xs.extend(s.path.iter().map(|x| ("path", x)));
    field_values(&mut bad, &xs);
    bad
}

fn ints_two(s: &Two) -> Vec<String> {
    let mut bad = vec![];
    for (i, side) in [(A, "_a"), (B, "_b")] {
        let n = &s.n[i];
        under(&mut bad, &format!("amount{side}"), &n.amount, 64);
        under(&mut bad, &format!("owed{side}"), &n.owed, 64);
        under(&mut bad, &format!("city{side}"), &n.city, 16);
        under(&mut bad, &format!("index{side}"), &n.index, 40);
        under(&mut bad, &format!("stamp{side}"), &n.stamp, 32);
        age_k_owed(&mut bad, side, &n.stamp, &n.age, &s.epoch, &n.k, &n.amount, &n.owed);
        if n.path.len() != DEPTH || n.k_path.len() != K_TREE_DEPTH {
            bad.push(format!("a path{side} of the wrong length"));
        }
    }
    for (n, x) in [("v0", &s.v0), ("v1", &s.v1), ("fee", &s.fee)] {
        under(&mut bad, n, x, 64);
    }
    under(&mut bad, "epoch", &s.epoch, 32);
    if s.n[A].index == s.n[B].index {
        bad.push("the two inputs are at one leaf".into());
    }
    if &s.n[A].amount + &s.n[B].amount != &s.v0 + &s.v1 + &s.n[A].owed + &s.n[B].owed + &s.fee {
        bad.push("amount_a + amount_b != v0 + v1 + owed_a + owed_b + fee over the integers".into());
    }
    if s.c0.len() != CT || s.c1.len() != CT || s.t0.len() != VTAG || s.t1.len() != VTAG {
        bad.push("a ciphertext or tag of the wrong length".into());
    }
    bad
}

fn hashes_two(s: &Two) -> Vec<String> {
    let mut bad = vec![];
    for (i, side) in [(A, "_a"), (B, "_b")] {
        let n = &s.n[i];
        let c = s.c(i);
        if s.root != up(&c, &n.index, &n.path) {
            bad.push(format!("root != the walk of note{side} up its path"));
        }
        if s.nf[i] != h_null_r(&s.sk, &c, &n.r) {
            bad.push(format!("nf{side} != H(TAG_NULLIFIER, sk, commitment{side}, r_in{side})"));
        }
        if n.age < u(K_LEAVES as u128) && n.k_path != k_path(&n.age) {
            bad.push(format!("k_path{side} is not the table's path of the age"));
        }
    }
    if s.nf[A] == s.nf[B] {
        bad.push("the two nullifiers are equal".into());
    }
    if s.out0 != h_note(&s.pk0, &s.v0, &s.r0, &s.epoch) {
        bad.push("out0 is not the note of slot 0".into());
    }
    if s.out1 != h_note(&s.pk1, &s.v1, &s.r1, &s.epoch) {
        bad.push("out1 is not the note of slot 1".into());
    }
    if s.d0 != h_digest(&s.c0, &s.t0, Some(&s.th)) {
        bad.push("ct0 is not slot 0's digest".into());
    }
    if s.d1 != h_digest(&s.c1, &s.t1, None) {
        bad.push("ct1 is not slot 1's digest".into());
    }
    let mut xs =
        vec![("sk", &s.sk), ("r_in_a", &s.n[A].r), ("r_in_b", &s.n[B].r), ("pk0", &s.pk0), ("r0", &s.r0), ("pk1", &s.pk1), ("r1", &s.r1), ("trailer_hash", &s.th)];
    for i in [A, B] {
        xs.extend(s.n[i].path.iter().map(|x| ("path", x)));
    }
    field_values(&mut bad, &xs);
    bad
}

// ---- the two circuits behind one interface ----------------------------------------------------------------------------------------------

pub(crate) trait Stmt: Sized + 'static {
    const CIRCUIT: &'static str;
    const EDGE_COUNT: usize;
    fn edges() -> Vec<Edge<Self>>;
    fn random(seed: u64, i: u64) -> Self;
    fn witness(&self) -> String;
    /// The integer half of the statement (no hash): run on every statement written.
    fn int_problems(&self) -> Vec<String>;
    /// The hash half: run by the self-check and the test.
    fn hash_problems(&self) -> Vec<String>;
}

impl Stmt for One {
    const CIRCUIT: &'static str = "one";
    const EDGE_COUNT: usize = EDGES_ONE;
    fn edges() -> Vec<Edge<Self>> {
        edges_one()
    }
    fn random(seed: u64, i: u64) -> Self {
        random_one(seed, i)
    }
    fn witness(&self) -> String {
        witness_one(self)
    }
    fn int_problems(&self) -> Vec<String> {
        ints_one(self)
    }
    fn hash_problems(&self) -> Vec<String> {
        hashes_one(self)
    }
}

impl Stmt for Two {
    const CIRCUIT: &'static str = "two";
    const EDGE_COUNT: usize = EDGES_TWO;
    fn edges() -> Vec<Edge<Self>> {
        edges_two()
    }
    fn random(seed: u64, i: u64) -> Self {
        random_two(seed, i)
    }
    fn witness(&self) -> String {
        witness_two(self)
    }
    fn int_problems(&self) -> Vec<String> {
        ints_two(self)
    }
    fn hash_problems(&self) -> Vec<String> {
        hashes_two(self)
    }
}

fn line<S: Stmt>(name: &str, s: &S) -> String {
    format!("{{\"name\":\"{}\",\"w\":{{{}}}}}", esc(name), s.witness())
}

// ---- the self-check (shared with the test) -----------------------------------------------------------------------------------------------

fn check<S: Stmt>(report: &mut Vec<String>) -> Result<usize, String> {
    let c = S::CIRCUIT;
    let edges = S::edges();
    if edges.len() != S::EDGE_COUNT {
        return Err(format!("{c}: {} edges listed, {} pinned", edges.len(), S::EDGE_COUNT));
    }
    let mut names: Vec<&str> = edges.iter().map(|e| e.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    if names.len() != edges.len() {
        return Err(format!("{c}: an edge name is listed twice"));
    }
    if let Some(e) = edges.iter().find(|e| e.name.is_empty() || e.what.is_empty() || e.name.contains(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))) {
        return Err(format!("{c}: the edge {:?} has an empty description or a name that is not [A-Za-z0-9_]", e.name));
    }
    report.push(format!("{c}: {} edges listed, names unique", edges.len()));

    let built: Vec<S> = edges.iter().map(|e| (e.build)(&e.name)).collect();
    for (e, s) in edges.iter().zip(&built) {
        let mut bad = s.int_problems();
        bad.extend(s.hash_problems());
        if !bad.is_empty() {
            return Err(format!("{c}: edge:{} is not a valid statement: {}", e.name, bad.join("; ")));
        }
    }
    report.push(format!("{c}: {} edge statements hold the statement", built.len()));

    for (e, s) in edges.iter().zip(&built) {
        if !(e.hit)(s) {
            return Err(format!("{c}: the edge {} ({}) is not hit by its own statement", e.name, e.what));
        }
    }
    report.push(format!("{c}: {} of {} listed edges hit", edges.len(), edges.len()));

    let randoms: Vec<S> = (0..SELF_CHECK_RANDOM).map(|i| S::random(SELF_CHECK_SEED, i)).collect();
    for (i, s) in randoms.iter().enumerate() {
        let mut bad = s.int_problems();
        bad.extend(s.hash_problems());
        if !bad.is_empty() {
            return Err(format!("{c}: rand:{SELF_CHECK_SEED}:{i} is not a valid statement: {}", bad.join("; ")));
        }
    }
    report.push(format!("{c}: {} random statements (seed {SELF_CHECK_SEED}) hold the statement", randoms.len()));

    for e in &edges {
        if built.iter().chain(&randoms).all(|s| (e.hit)(s)) {
            return Err(format!("{c}: the edge {} is true of every statement: its predicate says nothing", e.name));
        }
    }
    report.push(format!("{c}: no edge predicate is true of every statement"));

    for (i, s) in randoms.iter().enumerate().take(3) {
        if S::random(SELF_CHECK_SEED, i as u64).witness() != s.witness() {
            return Err(format!("{c}: rand:{SELF_CHECK_SEED}:{i} is not the same twice"));
        }
    }
    if (edges[0].build)(&edges[0].name).witness() != built[0].witness() {
        return Err(format!("{c}: edge:{} is not the same twice", edges[0].name));
    }
    if S::random(SELF_CHECK_SEED + 1, 0).witness() == randoms[0].witness() || randoms[1].witness() == randoms[0].witness() {
        return Err(format!("{c}: two seeds or two statements of one seed wrote the same witness"));
    }
    report.push(format!("{c}: one seed writes the same bytes twice, another seed others"));

    let l = line(&format!("edge:{}", edges[0].name), &built[0]);
    if l.contains('\n') || !l.starts_with("{\"name\":\"edge:") || !l.ends_with("}}") || !l.contains(",\"w\":{\"root\":") {
        return Err(format!("{c}: a written line is not one JSON object of name and witness"));
    }
    report.push(format!("{c}: a line is one object, {{\"name\",\"w\"}}"));
    Ok(built.len() + randoms.len())
}

/// Every check of both circuits; the report lines, and the number of statements checked.
pub(crate) fn self_check() -> Result<(Vec<String>, usize), String> {
    let mut report = vec![];
    let n = check::<One>(&mut report)? + check::<Two>(&mut report)?;
    Ok((report, n))
}

// ---- the command -------------------------------------------------------------------------------------------------------------------------

fn usage(why: &str) -> i32 {
    if why.is_empty() {
        eprintln!("{USAGE}");
    } else {
        eprintln!("{USAGE} ({why})");
    }
    2
}

fn list_edges<S: Stmt>() -> i32 {
    let edges = S::edges();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for e in &edges {
        if let Err(err) = writeln!(out, "{}", e.name) {
            eprintln!("gen: cannot write stdout: {err}");
            return 1;
        }
    }
    if let Err(err) = out.flush() {
        eprintln!("gen: cannot write stdout: {err}");
        return 1;
    }
    eprintln!("edges: {}", edges.len());
    0
}

fn stream<S: Stmt>(args: &[String]) -> i32 {
    let (mut seed, mut count, mut edges_only) = (None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--seed" if seed.is_none() => match it.next().and_then(|x| x.parse::<u64>().ok()) {
                Some(n) => seed = Some(n),
                None => return usage("--seed takes a number below 2^64"),
            },
            "--count" if count.is_none() => match it.next().and_then(|x| x.parse::<u64>().ok()) {
                Some(n) => count = Some(n),
                None => return usage("--count takes a number below 2^64"),
            },
            "--edges-only" if !edges_only => edges_only = true,
            other => return usage(&format!("unknown or repeated argument {other:?}")),
        }
    }
    let edges = S::edges();
    let e = edges.len() as u64;
    let (seed, random) = if edges_only {
        (seed.unwrap_or(0), 0)
    } else {
        let (Some(seed), Some(count)) = (seed, count) else {
            return usage("--seed and --count are needed unless --edges-only");
        };
        if count < e {
            return usage(&format!("--count {count} is below the {e} edge statements"));
        }
        (seed, count - e)
    };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut written = 0u64;
    for edge in &edges {
        let name = format!("edge:{}", edge.name);
        let s = (edge.build)(&name);
        sound(&name, &s);
        if let Err(err) = writeln!(out, "{}", line(&name, &s)) {
            eprintln!("gen: cannot write stdout: {err}");
            return 1;
        }
        written += 1;
    }
    for i in 0..random {
        let name = format!("rand:{seed}:{i}");
        let s = S::random(seed, i);
        sound(&name, &s);
        if let Err(err) = writeln!(out, "{}", line(&name, &s)) {
            eprintln!("gen: cannot write stdout: {err}");
            return 1;
        }
        written += 1;
    }
    if let Err(err) = out.flush() {
        eprintln!("gen: cannot write stdout: {err}");
        return 1;
    }
    eprintln!("gen: circuit={} seed={seed} count={written} edges={e} random={random}", S::CIRCUIT);
    0
}

fn self_check_main() -> i32 {
    match std::panic::catch_unwind(self_check) {
        Ok(Ok((report, n))) => {
            for l in report {
                println!("{l}");
            }
            println!("gen self-check: ok ({n} statements)");
            0
        }
        Ok(Err(why)) => {
            eprintln!("gen self-check: FAILED: {why}");
            1
        }
        Err(_) => {
            eprintln!("gen self-check: FAILED: a builder panicked (the message is above)");
            1
        }
    }
}

/// `agc-plonk-vectors gen ...`: the exit code.
pub(crate) fn run(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("--self-check") if args.len() == 1 => self_check_main(),
        Some("edges") if args.len() == 2 => match args[1].as_str() {
            "one" => list_edges::<One>(),
            "two" => list_edges::<Two>(),
            other => usage(&format!("unknown circuit {other:?}")),
        },
        Some("one") => stream::<One>(&args[1..]),
        Some("two") => stream::<Two>(&args[1..]),
        _ => usage(""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|x| x.to_string()).collect()
    }

    /// Story 18.20 criterion 5: every edge statement and 50 random ones per circuit are valid statements (written out again, not the
    /// builders' bookkeeping), every listed edge is hit by its own `--edges-only` statement, no predicate is vacuous, the output is
    /// deterministic, and every family the criterion names is in the list.
    #[test]
    fn story_18_20_the_generator_hits_every_listed_edge() {
        let (report, n) = self_check().unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(n, EDGES_ONE + EDGES_TWO + 2 * SELF_CHECK_RANDOM as usize);
        assert!(report.len() >= 14, "{report:?}");

        let one: Vec<String> = edges_one().into_iter().map(|e| e.name).collect();
        let two: Vec<String> = edges_two().into_iter().map(|e| e.name).collect();
        fn has(list: &[String], name: String) {
            assert!(list.contains(&name), "the edge {name} is not listed");
        }
        for age in AGES {
            has(&one, format!("age_{age}"));
            for p in ["a", "b"] {
                has(&two, format!("{p}_age_{age}"));
            }
        }
        for i in 0..K_TREE_DEPTH {
            has(&one, format!("age_bit_{i}"));
            has(&two, format!("a_age_bit_{i}"));
            has(&two, format!("b_age_bit_{i}"));
        }
        for i in 0..DEPTH {
            has(&one, format!("index_bit_{i}"));
            has(&two, format!("a_index_bit_{i}"));
            has(&two, format!("b_index_bit_{i}"));
        }
        for name in ["owed_rem_0", "owed_rem_0_amount_minus_1", "owed_rem_0_amount_plus_1", "owed_rem_max", "owed_rem_max_amount_minus_1", "owed_rem_max_amount_plus_1"] {
            has(&one, name.to_string());
            has(&two, format!("a_{name}"));
            has(&two, format!("b_{name}"));
        }
        for city in CITIES {
            has(&one, format!("city_{city}"));
            has(&two, format!("a_city_{city}"));
            has(&two, format!("b_city_{city}"));
        }
        for name in ["k_scale", "k_smallest", "amount_1", "amount_2", "amount_2_pow_63", "amount_2_pow_64_minus_1", "fee_0", "fee_1", "epoch_u32_max",
            "stamp_0", "stamp_u32_max", "index_0", "index_2_pow_40_minus_1", "v0_zero_v1_whole", "v0_whole_v1_zero", "v0_v1_both_zero", "out0_key_own",
            "out0_key_foreign", "out1_key_own", "out1_key_foreign", "trailer_flag_0", "trailer_flag_1"]
        {
            has(&one, name.to_string());
        }
        for name in ["order_ab", "order_ba_mirror", "equal_amounts", "equal_stamps", "adjacent_leaves_siblings", "adjacent_leaves_across_the_root",
            "different_ages_and_cities", "trailer_flag_0", "trailer_flag_1", "v0_zero_v1_whole", "v0_whole_v1_zero", "v0_v1_both_zero", "fee_0", "fee_1",
            "a_index_0", "b_index_2_pow_40_minus_1", "a_stamp_0", "b_stamp_u32_max", "a_k_scale", "b_k_smallest"]
        {
            has(&two, name.to_string());
        }

        // the rounding edges are what they claim, from the table: an odd deficit with its inverse, an even one with its power of two
        let r = rounding();
        let d_odd = SCALE - k_of(r.odd_age as u32);
        let d_even = SCALE - k_of(r.even_age as u32);
        assert!(r.odd_age > 0 && r.even_age > 0 && d_odd % 2 == 1 && d_even % 2 == 0);
        assert_eq!((r.inv * d_odd) % SCALE, 1);
        assert_eq!((r.pow * d_even) % SCALE, 0);

        // the usage errors write nothing and exit 2
        assert_eq!(run(&args(&["one", "--seed", "1"])), 2, "no --count");
        assert_eq!(run(&args(&["two", "--seed", "1", "--count", "3"])), 2, "--count below the edges");
        assert_eq!(run(&args(&["three"])), 2);
        assert_eq!(run(&args(&["one", "--seed", "x", "--count", "100"])), 2);
        assert_eq!(run(&args(&["one", "--edges-only", "--edges-only"])), 2);
    }
}
