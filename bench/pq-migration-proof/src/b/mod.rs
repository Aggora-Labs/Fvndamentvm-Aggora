//! [RESEARCH-GRADE] Story 24.2, candidate B: a FRI STARK (Winterfell) whose trace field IS the BN254 scalar field.
//!
//! Poseidon2 is native: one trace row a round. NOT ZERO-KNOWLEDGE: Winterfell 0.13.1 has no hiding mode. THE PROOF
//! PUBLISHES `sk` AND THE NOTE: columns `K` and `N` are constant, so their polynomials are constants and every opening of
//! them is the secret itself. It measures size and cost; it must never prove a real key.
//!
//! **Layout.** 7 columns, 8,192 rows = 64 slots of 128 rows. A slot is one permutation: row 0 the input state, row 1 after
//! the first `M_E`, rows 2..=65 after each of the 64 rounds, then held to row 127, whose transition loads the next input.
//! Columns: `s0..s3` the state, `K` = `sk` (constant), `N` = the note (constant), `b` = the path bit.

pub mod field;

use winterfell::crypto::{hashers::Blake3_256, DefaultRandomCoin, MerkleTree};
use winterfell::{
    AcceptableOptions, Air, AirContext, Assertion, AuxRandElements, BatchingMethod, CompositionPoly, CompositionPolyTrace,
    ConstraintCompositionCoefficients, DefaultConstraintCommitment, DefaultConstraintEvaluator, DefaultTraceLde,
    EvaluationFrame, FieldExtension, PartitionOptions, Proof, ProofOptions, Prover, StarkDomain, Trace, TraceInfo,
    TracePolyTable, TraceTable, TransitionConstraintDegree,
};
use winter_math::{FieldElement, ToElements};

use self::field::F254;
use crate::params::{self, Round, M_E};
use crate::statement::{self, tag, Public, Witness, DEPTH, PERMUTATIONS};

pub const SLOT: usize = 128;
pub const TRACE_LEN: usize = 64 * SLOT;
pub const WIDTH: usize = 7;
const K: usize = 4;
const N: usize = 5;
const BIT: usize = 6;
/// The row of a slot at which the permutation's output stands.
const OUT_ROW: usize = 65;
/// The slot of the first tree node, and of the nullifier.
const FIRST_NODE: usize = 3;
const NULLIFIER_SLOT: usize = FIRST_NODE + DEPTH;
const _: () = assert!(NULLIFIER_SLOT + 1 == PERMUTATIONS);

type Hasher = Blake3_256<F254>;
type Coin = DefaultRandomCoin<Hasher>;
type Vc = MerkleTree<Hasher>;

pub const NUM_QUERIES: usize = 33;
pub const BLOWUP: usize = 8;
pub const GRINDING: u32 = 16;

pub fn options() -> ProofOptions {
    ProofOptions::new(NUM_QUERIES, BLOWUP, GRINDING, FieldExtension::None, 8, 127, BatchingMethod::Linear, BatchingMethod::Linear)
}

fn tag_f(name: &str) -> F254 {
    F254::from_be32(&tag(name))
}

/// The sponge's starting capacity lane for `n` inputs: `n * 2^64`.
fn iv(n: u64) -> F254 {
    F254::try_from(u128::from(n) << 64).expect("small")
}

fn matrix_e<E: FieldElement + From<F254>>(s: &[E; 4]) -> [E; 4] {
    core::array::from_fn(|i| (0..4).fold(E::ZERO, |acc, j| acc + E::from(F254::from(M_E[i][j] as u32)) * s[j]))
}

fn pow5<E: FieldElement>(x: E) -> E {
    x.square().square() * x
}

// PERIODIC COLUMNS
// ================================================================================================
const P_INIT: usize = 0;
const P_FULL: usize = 1;
const P_PART: usize = 2;
const P_HOLD: usize = 3;
const P_RC: usize = 4; // 4 columns
const P_NOTE1: usize = 8;
const P_NOTE2: usize = 9;
const P_NODE: usize = 10;
const P_NULL: usize = 11;
const P_CAPTURE: usize = 12;
const P_FIRST: usize = 13;
const NUM_PERIODIC: usize = 14;

fn periodic_columns() -> Vec<Vec<F254>> {
    let rounds = params::rounds();
    let mut cycle = vec![vec![F254::ZERO; SLOT]; 8];
    cycle[P_INIT][0] = F254::ONE;
    for (k, round) in rounds.iter().enumerate() {
        let row = k + 1;
        match round {
            Round::Full(rc) => {
                cycle[P_FULL][row] = F254::ONE;
                for i in 0..4 {
                    cycle[P_RC + i][row] = F254::from_be32(&rc[i]);
                }
            },
            Round::Partial(rc) => {
                cycle[P_PART][row] = F254::ONE;
                cycle[P_RC][row] = F254::from_be32(rc);
            },
        }
    }
    for row in OUT_ROW..SLOT - 1 {
        cycle[P_HOLD][row] = F254::ONE;
    }
    // The statement's wiring happens once each: these columns are as long as the trace.
    let mut once = vec![vec![F254::ZERO; TRACE_LEN]; NUM_PERIODIC - 8];
    let into = |slot: usize| slot * SLOT - 1;
    once[P_NOTE1 - 8][into(1)] = F254::ONE;
    once[P_NOTE2 - 8][into(2)] = F254::ONE;
    for slot in FIRST_NODE..NULLIFIER_SLOT {
        once[P_NODE - 8][into(slot)] = F254::ONE;
    }
    once[P_NULL - 8][into(NULLIFIER_SLOT)] = F254::ONE;
    once[P_CAPTURE - 8][into(FIRST_NODE)] = F254::ONE;
    once[P_FIRST - 8][0] = F254::ONE;
    cycle.extend(once);
    cycle
}

// AIR
// ================================================================================================
#[derive(Clone, Copy)]
pub struct Inputs {
    pub root: F254,
    pub nullifier: F254,
}

impl Inputs {
    pub fn new(p: &Public) -> Inputs {
        Inputs { root: F254::from_be32(&p.root), nullifier: F254::from_be32(&p.nullifier) }
    }
}

impl ToElements<F254> for Inputs {
    fn to_elements(&self) -> Vec<F254> {
        vec![self.root, self.nullifier]
    }
}

pub struct MigrationAir {
    context: AirContext<F254>,
    inputs: Inputs,
    diag: [F254; 4],
}

impl Air for MigrationAir {
    type BaseField = F254;
    type PublicInputs = Inputs;

    fn new(trace_info: TraceInfo, inputs: Inputs, options: ProofOptions) -> Self {
        assert_eq!(trace_info.width(), WIDTH);
        assert_eq!(trace_info.length(), TRACE_LEN);
        let round = TransitionConstraintDegree::with_cycles(5, vec![SLOT]);
        let once = |d: usize| TransitionConstraintDegree::with_cycles(d, vec![TRACE_LEN]);
        let mut degrees = vec![round.clone(), round.clone(), round.clone(), round]; // 0..4 rounds
        degrees.extend([once(1), once(1), once(1), once(1)]); // 4..8 loads, per lane
        degrees.push(once(2)); // 8 path bit order
        degrees.push(once(1)); // 9 capture the note
        degrees.push(once(1)); // 10 sk enters the first permutation
        degrees.push(TransitionConstraintDegree::new(2)); // 11 bit is a bit
        degrees.push(TransitionConstraintDegree::new(1)); // 12 K constant
        degrees.push(TransitionConstraintDegree::new(1)); // 13 N constant
        let diag = params::internal_diag().map(|d| F254::from_be32(&d));
        MigrationAir { context: AirContext::new(trace_info, degrees, 5, options), inputs, diag }
    }

    fn context(&self) -> &AirContext<F254> {
        &self.context
    }

    fn evaluate_transition<E: FieldElement<BaseField = F254>>(&self, frame: &EvaluationFrame<E>, p: &[E], out: &mut [E]) {
        let c = frame.current();
        let n = frame.next();
        let s: [E; 4] = [c[0], c[1], c[2], c[3]];

        let init = matrix_e(&s);
        let full = matrix_e(&core::array::from_fn(|i| pow5(s[i] + p[P_RC + i])));
        let first = pow5(s[0] + p[P_RC]);
        let sum = first + s[1] + s[2] + s[3];
        let partial: [E; 4] = core::array::from_fn(|i| E::from(self.diag[i]) * if i == 0 { first } else { s[i] } + sum);
        for i in 0..4 {
            out[i] = p[P_INIT] * (n[i] - init[i])
                + p[P_FULL] * (n[i] - full[i])
                + p[P_PART] * (n[i] - partial[i])
                + p[P_HOLD] * (n[i] - s[i]);
        }

        let (note1, note2, node, null) = (p[P_NOTE1], p[P_NOTE2], p[P_NODE], p[P_NULL]);
        // [TAG_NOTE, pk, amount*, IV5], then + [r*, stamp*, 0, 0] (* = free witness), [TAG_NODE, ., ., IV3], [TAG_NULL, sk, note, IV3].
        out[4] = note1 * (n[0] - E::from(tag_f(statement::TAG_NOTE)))
            + node * (n[0] - E::from(tag_f(statement::TAG_NODE)))
            + null * (n[0] - E::from(tag_f(statement::TAG_NULLIFIER)));
        out[5] = note1 * (n[1] - s[0]) + null * (n[1] - c[K]);
        out[6] = note2 * (n[2] - s[2]) + null * (n[2] - c[N]);
        out[7] = note1 * (n[3] - E::from(iv(5))) + note2 * (n[3] - s[3]) + (node + null) * (n[3] - E::from(iv(3)));
        // The running value is the child on the side the bit names; the other lane is the sibling, free.
        out[8] = node * ((E::ONE - c[BIT]) * n[1] + c[BIT] * n[2] - s[0]);
        out[9] = p[P_CAPTURE] * (c[N] - s[0]);
        out[10] = p[P_FIRST] * (s[1] - c[K]);
        out[11] = c[BIT] * (c[BIT] - E::ONE);
        out[12] = n[K] - c[K];
        out[13] = n[N] - c[N];
    }

    fn get_assertions(&self) -> Vec<Assertion<F254>> {
        vec![
            Assertion::single(0, 0, tag_f(statement::TAG_PK)),
            Assertion::single(2, 0, F254::ZERO),
            Assertion::single(3, 0, iv(2)),
            Assertion::single(0, (NULLIFIER_SLOT - 1) * SLOT + OUT_ROW, self.inputs.root),
            Assertion::single(0, NULLIFIER_SLOT * SLOT + OUT_ROW, self.inputs.nullifier),
        ]
    }

    fn get_periodic_column_values(&self) -> Vec<Vec<F254>> {
        periodic_columns()
    }
}

// TRACE
// ================================================================================================
/// The honest trace, and the output of each permutation slot of the statement (for the known-answer tests).
pub fn build_trace(w: &Witness) -> (Vec<[F254; WIDTH]>, Vec<F254>) {
    build_with(w, Cheat::default())
}

/// What a dishonest prover changes, one link at a time (the refusal tests). The default is the honest trace.
#[derive(Clone, Copy, Default)]
struct Cheat {
    /// Another key in column `K` and in the nullifier.
    nullifier_key: Option<F254>,
    /// Another note in column `N` and in the nullifier.
    nullifier_note: Option<F254>,
    /// At this level the running value is on neither side of the node.
    orphan_level: Option<usize>,
    /// At this level the path bit is 2, with children that still satisfy the order constraint.
    bit_two_level: Option<usize>,
    /// One lane of one slot's loaded input is off by one; columns `K` and `N` stay honest.
    load: Option<(usize, usize)>,
    /// Lane 0 of the state written on this trace row is off by one, and everything after follows from it.
    skew_row: Option<usize>,
}

fn build_with(w: &Witness, cheat: Cheat) -> (Vec<[F254; WIDTH]>, Vec<F254>) {
    let f = |x: &[u8; 32]| F254::from_be32(x);
    let rounds = params::rounds();
    let diag = params::internal_diag().map(|d| F254::from_be32(&d));
    let sk = f(&w.sk);
    let mut rows = vec![[F254::ZERO; WIDTH]; TRACE_LEN];
    let mut outputs = Vec::with_capacity(PERMUTATIONS);
    let mut state = [tag_f(statement::TAG_PK), sk, F254::ZERO, iv(2)];
    if let Some((0, lane)) = cheat.load {
        state[lane] += F254::ONE;
    }
    let skew = |s: &mut [F254; 4], row: usize| {
        if cheat.skew_row == Some(row) {
            s[0] += F254::ONE;
        }
    };
    for slot in 0..TRACE_LEN / SLOT {
        let base = slot * SLOT;
        rows[base][..4].copy_from_slice(&state);
        let mut s = matrix_e(&state);
        skew(&mut s, base + 1);
        rows[base + 1][..4].copy_from_slice(&s);
        for (k, round) in rounds.iter().enumerate() {
            match round {
                Round::Full(rc) => s = matrix_e(&core::array::from_fn(|i| pow5(s[i] + f(&rc[i])))),
                Round::Partial(rc) => {
                    s[0] = pow5(s[0] + f(rc));
                    let sum = s[0] + s[1] + s[2] + s[3];
                    s = core::array::from_fn(|i| diag[i] * s[i] + sum);
                },
            }
            skew(&mut s, base + 2 + k);
            rows[base + 2 + k][..4].copy_from_slice(&s);
        }
        for row in OUT_ROW + 1..SLOT {
            skew(&mut s, base + row);
            rows[base + row][..4].copy_from_slice(&s);
        }
        if slot < PERMUTATIONS {
            outputs.push(s[0]);
        }
        let next = slot + 1;
        state = if next == 1 {
            [tag_f(statement::TAG_NOTE), s[0], f(&w.amount), iv(5)]
        } else if next == 2 {
            [s[0] + f(&w.r), s[1] + f(&w.stamp), s[2], s[3]]
        } else if (FIRST_NODE..NULLIFIER_SLOT).contains(&next) {
            let level = next - FIRST_NODE;
            let bit = (w.index >> level) & 1;
            // The bit is read on the row whose transition loads the node.
            rows[next * SLOT - 1][BIT] = F254::from(bit as u32);
            let sib = f(&w.path[level]);
            let (mut left, mut right) = if bit == 1 { (sib, s[0]) } else { (s[0], sib) };
            if cheat.orphan_level == Some(level) {
                (left, right) = (sib, sib);
            }
            if cheat.bit_two_level == Some(level) {
                // (1 - 2) * left + 2 * right = s0
                rows[next * SLOT - 1][BIT] = F254::from(2u32);
                (left, right) = (sib, (s[0] + sib) / F254::from(2u32));
            }
            [tag_f(statement::TAG_NODE), left, right, iv(3)]
        } else if next == NULLIFIER_SLOT {
            let key = cheat.nullifier_key.unwrap_or(sk);
            let note = cheat.nullifier_note.unwrap_or(outputs[2]);
            [tag_f(statement::TAG_NULLIFIER), key, note, iv(3)]
        } else {
            [F254::ZERO; 4] // padding permutations
        };
        if let Some((at, lane)) = cheat.load {
            if at == next {
                state[lane] += F254::ONE;
            }
        }
    }
    let key = cheat.nullifier_key.unwrap_or(sk);
    let note = cheat.nullifier_note.unwrap_or(outputs[2]);
    for row in &mut rows {
        row[K] = key;
        row[N] = note;
    }
    (rows, outputs)
}

pub fn trace_table(rows: &[[F254; WIDTH]]) -> TraceTable<F254> {
    TraceTable::init((0..WIDTH).map(|c| rows.iter().map(|r| r[c]).collect()).collect())
}

// PROVER
// ================================================================================================
struct MigrationProver {
    options: ProofOptions,
    inputs: Inputs,
}

impl Prover for MigrationProver {
    type BaseField = F254;
    type Air = MigrationAir;
    type Trace = TraceTable<F254>;
    type HashFn = Hasher;
    type VC = Vc;
    type RandomCoin = Coin;
    type TraceLde<E: FieldElement<BaseField = F254>> = DefaultTraceLde<E, Hasher, Vc>;
    type ConstraintCommitment<E: FieldElement<BaseField = F254>> = DefaultConstraintCommitment<E, Hasher, Vc>;
    type ConstraintEvaluator<'a, E: FieldElement<BaseField = F254>> = DefaultConstraintEvaluator<'a, MigrationAir, E>;

    fn get_pub_inputs(&self, _trace: &Self::Trace) -> Inputs {
        self.inputs
    }

    fn options(&self) -> &ProofOptions {
        &self.options
    }

    fn new_trace_lde<E: FieldElement<BaseField = F254>>(
        &self,
        trace_info: &TraceInfo,
        main_trace: &winterfell::matrix::ColMatrix<F254>,
        domain: &StarkDomain<F254>,
        partition_options: PartitionOptions,
    ) -> (Self::TraceLde<E>, TracePolyTable<E>) {
        DefaultTraceLde::new(trace_info, main_trace, domain, partition_options)
    }

    fn build_constraint_commitment<E: FieldElement<BaseField = F254>>(
        &self,
        composition_poly_trace: CompositionPolyTrace<E>,
        num_constraint_composition_columns: usize,
        domain: &StarkDomain<F254>,
        partition_options: PartitionOptions,
    ) -> (Self::ConstraintCommitment<E>, CompositionPoly<E>) {
        DefaultConstraintCommitment::new(composition_poly_trace, num_constraint_composition_columns, domain, partition_options)
    }

    fn new_evaluator<'a, E: FieldElement<BaseField = F254>>(
        &self,
        air: &'a MigrationAir,
        aux_rand_elements: Option<AuxRandElements<E>>,
        composition_coefficients: ConstraintCompositionCoefficients<E>,
    ) -> Self::ConstraintEvaluator<'a, E> {
        DefaultConstraintEvaluator::new(air, aux_rand_elements, composition_coefficients)
    }
}

pub fn prove(trace: TraceTable<F254>, public: &Public) -> Result<Proof, String> {
    assert_eq!(trace.length(), TRACE_LEN);
    MigrationProver { options: options(), inputs: Inputs::new(public) }.prove(trace).map_err(|e| e.to_string())
}

/// Verify from bytes. The verifier accepts only this file's own parameter set.
///
/// NOT a strict decoder: bytes after the proof are ignored, and Winterfell 0.13.1's own decoder asserts on some malformed
/// headers, so hostile bytes can panic here. A carrier on a chain would need its own exact, non-panicking decoding.
pub fn verify(bytes: &[u8], public: &Public) -> Result<(), String> {
    if !public.is_canonical() {
        return Err("public input: not a canonical BN254 scalar".into());
    }
    let proof = Proof::from_bytes(bytes).map_err(|e| e.to_string())?;
    // `MigrationAir::new` asserts the shape, so a proof of another shape would panic there instead of being refused.
    // `width()` counts auxiliary columns too, and the AIR asserts there are none.
    let info = proof.trace_info();
    if info.is_multi_segment() || info.main_trace_width() != WIDTH || info.length() != TRACE_LEN {
        return Err("not this statement's trace shape".into());
    }
    winterfell::verify::<MigrationAir, Hasher, Coin, Vc>(proof, Inputs::new(public), &AcceptableOptions::OptionSet(vec![options()]))
        .map_err(|e| e.to_string())
}

/// What Winterfell itself claims for a proof: conjectured bits, and proven bits (unique and list decoding).
pub fn security(proof: &Proof) -> String {
    let proven = proof.proven_security::<Hasher>();
    format!(
        "winterfell: conjectured {} bits; proven {} bits (unique decoding), {} bits (list decoding)",
        proof.conjectured_security::<Hasher>().bits(),
        proven.udr_bits(),
        proven.ldr_bits()
    )
}

#[cfg(test)]
mod tests {
    // [RESEARCH-GRADE]
    use super::*;
    use crate::statement::{node_of, note_of, pk_of, plus_modulus, sample};

    #[test]
    fn story_24_2_candidate_b_trace_hashes_are_poseidon2s() {
        let (w, public) = sample();
        let (_, out) = build_trace(&w);
        let pk = pk_of(&w.sk);
        assert_eq!(out[0].to_be32(), pk);
        let mut cur = note_of(&pk, &w.amount, &w.r, &w.stamp);
        assert_eq!(out[2].to_be32(), cur);
        for level in 0..DEPTH {
            cur = if (w.index >> level) & 1 == 1 { node_of(&w.path[level], &cur) } else { node_of(&cur, &w.path[level]) };
            assert_eq!(out[FIRST_NODE + level].to_be32(), cur, "level {level}");
        }
        assert_eq!(cur, public.root);
        assert_eq!(out[NULLIFIER_SLOT].to_be32(), public.nullifier);
    }

    #[test]
    fn story_24_2_candidate_b_proves_and_refuses_a_wrong_public_input() {
        let (w, public) = sample();
        let bytes = prove(trace_table(&build_trace(&w).0), &public).expect("prove").to_bytes();
        verify(&bytes, &public).expect("an honest proof verifies");
        let mut wrong = public;
        wrong.nullifier[31] ^= 1;
        assert!(verify(&bytes, &wrong).is_err(), "another nullifier");
        let mut wrong = public;
        wrong.root[31] ^= 1;
        assert!(verify(&bytes, &wrong).is_err(), "another root");
        // A witness that is not in the tree, proved against the tree's root.
        let mut bad = w.clone();
        bad.amount = crate::statement::from_u64(2);
        // The refusal must be the verifier's, so the forged proof has to be produced.
        let forged = prove(trace_table(&build_trace(&bad).0), &public).expect("a release prover does not check the trace");
        assert!(verify(&forged.to_bytes(), &public).is_err(), "a note that is not a leaf");
        // Only one of the two public values is false.
        let mut other_path = w.clone();
        other_path.path[5] = crate::statement::from_u64(7);
        let forged = prove(trace_table(&build_trace(&other_path).0), &public).expect("prove");
        assert!(verify(&forged.to_bytes(), &public).is_err(), "only the root is false");
        let mut other = public;
        other.nullifier[31] ^= 1;
        let forged = prove(trace_table(&build_trace(&w).0), &other).expect("prove");
        assert!(verify(&forged.to_bytes(), &other).is_err(), "only the nullifier is false");
        // `x + p` is the same field element and another byte string: refused.
        for other in [
            Public { nullifier: plus_modulus(&public.nullifier), ..public },
            Public { root: plus_modulus(&public.root), ..public },
        ] {
            assert!(verify(&bytes, &other).is_err(), "a non-canonical public input");
        }
    }

    /// Each witness-linking constraint, broken alone: the trace is consistent everywhere else, and the public input is what
    /// that trace computes, so the one constraint is all that can refuse it.
    #[test]
    fn story_24_2_candidate_b_refuses_a_trace_with_one_link_broken() {
        let (w, honest) = sample();
        let other = F254::from(99u32);
        let note = build_trace(&w).1[2];
        let sk = F254::from_be32(&w.sk);
        let capture_row = FIRST_NODE * SLOT - 1;
        let outputs_of = |rows: &[[F254; WIDTH]]| Public {
            root: rows[(NULLIFIER_SLOT - 1) * SLOT + OUT_ROW][0].to_be32(),
            nullifier: rows[NULLIFIER_SLOT * SLOT + OUT_ROW][0].to_be32(),
        };
        assert_eq!(outputs_of(&build_trace(&w).0), honest);
        let key = Cheat { nullifier_key: Some(other), ..Cheat::default() };
        let other_note = Cheat { nullifier_note: Some(other), ..Cheat::default() };
        // `keep`: one cell of `K` or `N` put back to the honest value, which moves the fault to the column's constancy.
        let cases: [(&str, Cheat, Option<(usize, usize, F254)>); 6] = [
            ("the nullifier's key is not the one behind pk", key, None),
            ("column K is not constant", key, Some((0, K, sk))),
            ("the nullifier's note is not the captured one", other_note, None),
            ("column N is not constant", other_note, Some((capture_row, N, note))),
            ("the running value is not a child", Cheat { orphan_level: Some(5), ..Cheat::default() }, None),
            ("a path bit of 2", Cheat { bit_two_level: Some(5), ..Cheat::default() }, None),
        ];
        for (what, cheat, keep) in cases {
            let mut rows = build_with(&w, cheat).0;
            if let Some((row, col, value)) = keep {
                rows[row][col] = value;
            }
            let public = outputs_of(&rows);
            assert_ne!(public, honest, "{what}");
            let forged = prove(trace_table(&rows), &public).expect("a release prover does not check the trace");
            assert!(verify(&forged.to_bytes(), &public).is_err(), "{what}");
        }
    }

    /// Each load constraint and each kind of transition row, broken alone, with the public input that trace computes.
    #[test]
    fn story_24_2_candidate_b_refuses_a_broken_load_or_round() {
        let (w, honest) = sample();
        let load = |slot, lane| Cheat { load: Some((slot, lane)), ..Cheat::default() };
        let node = FIRST_NODE + 5;
        let skew = |row| Cheat { skew_row: Some(node * SLOT + row), ..Cheat::default() };
        let cases: [(&str, Cheat); 18] = [
            ("the pk tag", load(0, 0)),
            ("the pk padding lane", load(0, 2)),
            ("the pk IV", load(0, 3)),
            ("the note tag", load(1, 0)),
            ("the note's pk is not the one derived from sk", load(1, 1)),
            ("the note IV", load(1, 3)),
            ("the note's carried rate lane", load(2, 2)),
            ("the note's carried capacity", load(2, 3)),
            ("a node tag", load(node, 0)),
            ("a node IV", load(node, 3)),
            ("the nullifier tag", load(NULLIFIER_SLOT, 0)),
            ("the nullifier's loaded key is not column K", load(NULLIFIER_SLOT, 1)),
            ("the nullifier's loaded note is not column N", load(NULLIFIER_SLOT, 2)),
            ("the nullifier IV", load(NULLIFIER_SLOT, 3)),
            ("the first linear layer", skew(1)),
            ("a full round", skew(2)),
            ("a partial round", skew(12)),
            ("a held output", skew(OUT_ROW + 3)),
        ];
        for (what, cheat) in cases {
            let rows = build_with(&w, cheat).0;
            let public = Public {
                root: rows[(NULLIFIER_SLOT - 1) * SLOT + OUT_ROW][0].to_be32(),
                nullifier: rows[NULLIFIER_SLOT * SLOT + OUT_ROW][0].to_be32(),
            };
            assert_ne!(public, honest, "{what}");
            let forged = prove(trace_table(&rows), &public).expect("a release prover does not check the trace");
            assert!(verify(&forged.to_bytes(), &public).is_err(), "{what}");
        }
    }

    #[test]
    fn story_24_2_candidate_b_refuses_another_shape_or_parameter_set() {
        let (w, public) = sample();
        let proof = prove(trace_table(&build_trace(&w).0), &public).expect("prove");
        // The header opens with main width, auxiliary width, auxiliary randoms, log2 of the length.
        let shape = "not this statement's trace shape";
        // Seven columns in all, one of them auxiliary, with the second query set such a header announces.
        let mut two = proof.clone();
        two.trace_queries.push(two.trace_queries[0].clone());
        let mut bytes = two.to_bytes();
        assert_eq!(bytes[..4], [7, 0, 0, 13]);
        bytes[..3].copy_from_slice(&[6, 1, 1]);
        assert_eq!(verify(&bytes, &public), Err(shape.to_string()), "an auxiliary segment");
        let mut bytes = proof.to_bytes();
        bytes[3] = 12;
        assert_eq!(verify(&bytes, &public), Err(shape.to_string()), "another length");
        // An honest proof under fewer queries and no grinding.
        let weak = ProofOptions::new(16, BLOWUP, 0, FieldExtension::None, 8, 127, BatchingMethod::Linear, BatchingMethod::Linear);
        let weak = MigrationProver { options: weak, inputs: Inputs::new(&public) }
            .prove(trace_table(&build_trace(&w).0))
            .expect("prove");
        assert!(verify(&weak.to_bytes(), &public).is_err(), "weaker parameters");
    }
}
