//! [RESEARCH-GRADE] Story 24.2, candidate A: the fixed program of the emulation machine, and the honest trace.
//!
//! BN254 scalar arithmetic is emulated in Goldilocks with 16 limbs of 16 bits. The machine has seven registers (`m0..m3` the
//! permutation lanes, `t` scratch, `K` = `sk`, `N`) and one fixed program of rows, the same for every proof; the program is
//! the preprocessed trace the verifier commits to. A row is one of:
//!
//! * MUL: `x*y + z = q*p + r` over the integers, `x, y, z` chosen from registers and a constant, `r` written to a register;
//! * LIN: `m := M_E(in)`, limb by limb, with no reduction (the limbs grow by at most 16x and the next MUL reduces them);
//! * SUM: `t := m0 + m1 + m2 + m3`, limb by limb;
//! * WIT: a free witness value (range checked, so below 2^256) written to a register.
//!
//! Every `r`, `q` and carry limb of every row is range checked in `[0, 2^16)` by a LogUp lookup.

use num_bigint::BigUint;
use num_traits::Zero;

use crate::params::{self, Field, Round, M_E};
use crate::statement::{self, tag, Witness, DEPTH};

pub const LIMBS: usize = 16;
pub const Q_LIMBS: usize = 17;
pub const CARRIES: usize = 31;
pub const CARRY_OFFSET: i128 = 1 << 31;
pub const REGS: usize = 7;
pub const M: [usize; 4] = [0, 1, 2, 3];
pub const T: usize = 4;
pub const K: usize = 5;
pub const N: usize = 6;

// Main trace columns.
pub const COL_R: usize = REGS * LIMBS;
pub const COL_Q: usize = COL_R + LIMBS;
pub const COL_CLO: usize = COL_Q + Q_LIMBS;
pub const COL_CHI: usize = COL_CLO + CARRIES;
pub const COL_BIT: usize = COL_CHI + CARRIES;
pub const WIDTH: usize = COL_BIT + 1;

// Preprocessed (program) columns.
pub const F_MUL: usize = 0;
pub const F_LIN: usize = 1;
pub const F_SUM: usize = 2;
pub const F_ROOT: usize = 3;
pub const F_NF: usize = 4;
/// `x = XT*t + sum XM_i*m_i + XC*C`, and the same for `y`; `z = ZT*t + sum ZM_i*m_i`.
pub const XT: usize = 5;
pub const XM: usize = 6;
pub const XC: usize = 10;
pub const YT: usize = 11;
pub const YM: usize = 12;
pub const YC: usize = 16;
pub const ZT: usize = 17;
pub const ZM: usize = 18;
/// Destinations of `r`: `m0..m3`, `t`, `K`, `N`.
pub const DST: usize = 22;
// The inputs of a LIN row.
pub const L0_M0: usize = 29;
pub const L0_T: usize = 30;
pub const L1_M1: usize = 31;
pub const L1_M0: usize = 32;
pub const L1_K: usize = 33;
pub const L1_N: usize = 34;
pub const L2_M2: usize = 35;
pub const L2_T: usize = 36;
pub const L2_N: usize = 37;
pub const L3_M3: usize = 38;
/// Lane 1 += `bit*(t - m0)` and lane 2 += `bit*(m0 - t)`: the order of a node's children.
pub const SWAP: usize = 39;
/// Lane 3 += `IV * 2^64`.
pub const IV: usize = 40;
/// 16 constant limbs: a round constant, a diagonal entry, or lane 0's tag.
pub const C: usize = 41;
pub const PROGRAM_WIDTH: usize = C + LIMBS;

#[derive(Clone, Copy, Debug)]
pub enum Source {
    Sk,
    Amount,
    R,
    Stamp,
    Sibling(usize),
}

#[derive(Clone)]
pub struct Row {
    pub p: [u64; PROGRAM_WIDTH],
    /// For a WIT row, the witness it loads.
    pub wit: Option<Source>,
    /// For a node load, the tree level whose index bit orders the children.
    pub level: Option<usize>,
}

impl Row {
    fn empty() -> Row {
        Row { p: [0; PROGRAM_WIDTH], wit: None, level: None }
    }
}

pub fn limbs_of(f: &Field) -> [u64; LIMBS] {
    core::array::from_fn(|i| u64::from(u16::from_be_bytes([f[30 - 2 * i], f[31 - 2 * i]])))
}

pub fn modulus() -> BigUint {
    BigUint::from_bytes_be(&agc_poseidon2::BN254_FR_MODULUS_BE)
}

fn set_const(row: &mut Row, f: &Field) {
    row.p[C..C + LIMBS].copy_from_slice(&limbs_of(f));
}

struct Builder {
    rows: Vec<Row>,
    outputs: Vec<usize>,
}

impl Builder {
    fn push(&mut self, f: impl FnOnce(&mut Row)) {
        let mut row = Row::empty();
        f(&mut row);
        self.rows.push(row);
    }

    fn witness(&mut self, dst: usize, source: Source) {
        self.push(|r| {
            r.p[DST + dst] = 1;
            r.wit = Some(source);
        });
    }

    /// `m_i := m_i mod p`, optionally copied into a second register, optionally checked against a public value.
    fn reduce(&mut self, i: usize, also: Option<usize>, public: Option<usize>) {
        self.push(|r| {
            r.p[F_MUL] = 1;
            r.p[ZM + i] = 1;
            r.p[DST + M[i]] = 1;
            if let Some(d) = also {
                r.p[DST + d] = 1;
            }
            if let Some(f) = public {
                r.p[f] = 1;
            }
        });
    }

    fn m_e(&mut self) {
        self.push(|r| {
            r.p[F_LIN] = 1;
            for c in [L0_M0, L1_M1, L2_M2, L3_M3] {
                r.p[c] = 1;
            }
        });
    }

    /// `m_i := (m_i + rc)^5 mod p`, in three rows.
    fn sbox(&mut self, i: usize, rc: &Field) {
        self.push(|r| {
            r.p[F_MUL] = 1;
            r.p[XM + i] = 1;
            r.p[XC] = 1;
            r.p[YM + i] = 1;
            r.p[YC] = 1;
            r.p[DST + T] = 1;
            set_const(r, rc);
        });
        self.push(|r| {
            r.p[F_MUL] = 1;
            r.p[XT] = 1;
            r.p[YT] = 1;
            r.p[DST + T] = 1;
        });
        self.push(|r| {
            r.p[F_MUL] = 1;
            r.p[XT] = 1;
            r.p[YM + i] = 1;
            r.p[YC] = 1;
            r.p[DST + M[i]] = 1;
            set_const(r, rc);
        });
    }

    /// The 64 rounds, on lanes that already hold `M_E(input)`.
    fn rounds(&mut self) {
        let diag = params::internal_diag();
        for round in params::rounds() {
            match round {
                Round::Full(rc) => {
                    for (i, c) in rc.iter().enumerate() {
                        self.sbox(i, c);
                    }
                    self.m_e();
                },
                Round::Partial(rc) => {
                    self.sbox(0, &rc);
                    self.push(|r| r.p[F_SUM] = 1);
                    for (i, d) in diag.iter().enumerate() {
                        self.push(|r| {
                            r.p[F_MUL] = 1;
                            r.p[XC] = 1;
                            r.p[YM + i] = 1;
                            r.p[ZT] = 1;
                            r.p[DST + M[i]] = 1;
                            set_const(r, d);
                        });
                    }
                },
            }
        }
        self.outputs.push(self.rows.len());
    }

    /// A load row: `m := M_E(in)`, with lane 0's tag and lane 3's `n * 2^64` constant, then the rounds.
    fn permutation(&mut self, tag_name: Option<&str>, iv: u64, level: Option<usize>, cols: &[usize]) {
        self.push(|r| {
            r.p[F_LIN] = 1;
            for &c in cols {
                r.p[c] = 1;
            }
            if let Some(t) = tag_name {
                set_const(r, &tag(t));
            }
            r.p[IV] = iv;
            r.level = level;
        });
        self.rounds();
    }
}

pub struct Program {
    pub rows: Vec<Row>,
    /// For each of the statement's permutations, the row index just after its last round: lane 0 of the registers there is
    /// the hash output (still unreduced).
    pub outputs: Vec<usize>,
}

/// The program of the migration statement. It depends on no witness.
pub fn program() -> Program {
    let mut b = Builder { rows: Vec::new(), outputs: Vec::new() };
    b.witness(K, Source::Sk);
    // pk = H(TAG_PK, sk)
    b.permutation(Some(statement::TAG_PK), 2, None, &[L1_K]);
    b.reduce(0, None, None);
    // note = H(TAG_NOTE, pk, amount, r, stamp), two blocks
    b.witness(T, Source::Amount);
    b.permutation(Some(statement::TAG_NOTE), 5, None, &[L1_M0, L2_T]);
    for i in 0..4 {
        b.reduce(i, None, None);
    }
    b.witness(T, Source::R);
    b.witness(N, Source::Stamp);
    b.permutation(None, 0, None, &[L0_M0, L0_T, L1_M1, L1_N, L2_M2, L3_M3]);
    b.reduce(0, Some(N), None);
    // 40 nodes
    for level in 0..DEPTH {
        b.witness(T, Source::Sibling(level));
        b.permutation(Some(statement::TAG_NODE), 3, Some(level), &[L1_M0, L2_T, SWAP]);
        b.reduce(0, None, (level == DEPTH - 1).then_some(F_ROOT));
    }
    // nullifier = H(TAG_NULLIFIER, sk, note)
    b.permutation(Some(statement::TAG_NULLIFIER), 3, None, &[L1_K, L2_N]);
    b.reduce(0, None, Some(F_NF));
    Program { rows: b.rows, outputs: b.outputs }
}

pub struct Trace {
    /// `WIDTH` values a row, as integers below 2^32.
    pub main: Vec<u64>,
    /// How often each 16-bit value is looked up.
    pub multiplicity: Vec<u64>,
    /// The hash output of each permutation, as the machine computed it (reduced here for comparison).
    pub outputs: Vec<BigUint>,
}

pub fn value(limbs: &[u64]) -> BigUint {
    limbs.iter().rev().fold(BigUint::zero(), |acc, &l| (acc << 16u32) + BigUint::from(l))
}

fn to_limbs<const L: usize>(v: &BigUint) -> [u64; L] {
    assert!(v.bits() <= 16 * L as u64, "a value does not fit its limbs");
    let mut digits = v.iter_u32_digits().flat_map(|d| [u64::from(d & 0xffff), u64::from(d >> 16)]);
    core::array::from_fn(|_| digits.next().unwrap_or(0))
}

pub fn trace(program: &Program, w: &Witness) -> Trace {
    let p = modulus();
    let p_limbs: [u64; LIMBS] = to_limbs(&p);
    let height = program.rows.len().next_power_of_two();
    let mut main = vec![0u64; height * WIDTH];
    let mut multiplicity = vec![0u64; 1 << 16];
    let mut regs = [[0u64; LIMBS]; REGS];
    let mut outputs = Vec::new();
    let idle = Row::empty();
    for (index, out) in main.chunks_exact_mut(WIDTH).enumerate() {
        let row = program.rows.get(index).unwrap_or(&idle);
        let sel = |c: usize| row.p[c];
        for (reg, limbs) in regs.iter().enumerate() {
            out[reg * LIMBS..(reg + 1) * LIMBS].copy_from_slice(limbs);
        }
        if program.outputs.contains(&index) {
            outputs.push(value(&regs[M[0]]) % &p);
        }
        let bit = row.level.map_or(0, |level| (w.index >> level) & 1);
        out[COL_BIT] = bit;
        let operand = |t: usize, m: usize, c: Option<usize>, l: usize| {
            sel(t) * regs[T][l] + (0..4).map(|i| sel(m + i) * regs[M[i]][l]).sum::<u64>() + c.map_or(0, |c| sel(c) * sel(C + l))
        };
        let mut r = [0u64; LIMBS];
        let mut q = [0u64; Q_LIMBS];
        if sel(F_MUL) == 1 {
            let x: [u64; LIMBS] = core::array::from_fn(|l| operand(XT, XM, Some(XC), l));
            let y: [u64; LIMBS] = core::array::from_fn(|l| operand(YT, YM, Some(YC), l));
            let z: [u64; LIMBS] = core::array::from_fn(|l| operand(ZT, ZM, None, l));
            let v = value(&x) * value(&y) + value(&z);
            r = to_limbs(&(&v % &p));
            q = to_limbs(&(&v / &p));
            let mut carry: i128 = 0;
            for k in 0..=CARRIES {
                let mut term: i128 = carry;
                for i in 0..LIMBS {
                    if let Some(j) = k.checked_sub(i).filter(|j| *j < LIMBS) {
                        term += i128::from(x[i]) * i128::from(y[j]);
                    }
                }
                for i in 0..Q_LIMBS {
                    if let Some(j) = k.checked_sub(i).filter(|j| *j < LIMBS) {
                        term -= i128::from(q[i]) * i128::from(p_limbs[j]);
                    }
                }
                if k < LIMBS {
                    term += i128::from(z[k]) - i128::from(r[k]);
                }
                assert_eq!(term.rem_euclid(1 << 16), 0, "row {index}: position {k} does not divide");
                carry = term >> 16;
                if k < CARRIES {
                    let shifted = u64::try_from(carry + CARRY_OFFSET).expect("carry in range");
                    assert!(shifted < 1 << 32, "carry in range");
                    out[COL_CLO + k] = shifted & 0xffff;
                    out[COL_CHI + k] = shifted >> 16;
                }
            }
            assert_eq!(carry, 0, "row {index}: the identity does not close");
        } else if let Some(source) = row.wit {
            r = limbs_of(&match source {
                Source::Sk => w.sk,
                Source::Amount => w.amount,
                Source::R => w.r,
                Source::Stamp => w.stamp,
                Source::Sibling(level) => w.path[level],
            });
        }
        out[COL_R..COL_R + LIMBS].copy_from_slice(&r);
        out[COL_Q..COL_Q + Q_LIMBS].copy_from_slice(&q);
        for &v in &out[COL_R..COL_BIT] {
            multiplicity[v as usize] += 1;
        }

        // The registers of the next row.
        let mut next = regs;
        for (reg, n) in next.iter_mut().enumerate() {
            if sel(DST + reg) == 1 {
                *n = r;
            }
        }
        if sel(F_SUM) == 1 {
            next[T] = core::array::from_fn(|l| (0..4).map(|i| regs[M[i]][l]).sum());
        }
        if sel(F_LIN) == 1 {
            let input: [[u64; LIMBS]; 4] = core::array::from_fn(|lane| {
                core::array::from_fn(|l| {
                    let (m, t) = (|i: usize| regs[M[i]][l], regs[T][l]);
                    // The swap adds `bit*(t - m0)` to lane 1 and `bit*(m0 - t)` to lane 2; the selected value is never negative.
                    let swap = sel(SWAP) * bit;
                    match lane {
                        0 => sel(L0_M0) * m(0) + sel(L0_T) * t + sel(C + l),
                        1 => {
                            let base = sel(L1_M1) * m(1) + sel(L1_M0) * m(0) + sel(L1_K) * regs[K][l] + sel(L1_N) * regs[N][l];
                            if swap == 1 { base - m(0) + t } else { base }
                        },
                        2 => {
                            let base = sel(L2_M2) * m(2) + sel(L2_T) * t + sel(L2_N) * regs[N][l];
                            if swap == 1 { base - t + m(0) } else { base }
                        },
                        _ => sel(L3_M3) * m(3) + if l == 4 { sel(IV) } else { 0 },
                    }
                })
            });
            for a in 0..4 {
                next[M[a]] = core::array::from_fn(|l| (0..4).map(|b| M_E[a][b] * input[b][l]).sum());
            }
        }
        regs = next;
    }
    Trace { main, multiplicity, outputs }
}
