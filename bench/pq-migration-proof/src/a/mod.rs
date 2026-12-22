//! [RESEARCH-GRADE] Story 24.2, candidate A: a small-field STARK (Plonky3 over Goldilocks) that proves AGC's BN254-field
//! Poseidon2 by emulating the 254-bit arithmetic. With the hiding PCS (`zk = true`) the proof is zero-knowledge as far as
//! Plonky3's `HidingFriPcs` claims; nothing about that claim is audited here (I-9).

pub mod air;
pub mod program;

use std::sync::Arc;
use std::time::Instant;

use p3_batch_stark::security::num_batched_openings;
use p3_batch_stark::{prove_batch, verify_batch, BatchProof, ProverData, StarkInstance};
use p3_challenger::{HashChallenger, SerializingChallenger64};
use p3_commit::ExtensionMmcs;
use p3_dft::Radix2DitParallel;
use p3_field::extension::BinomialExtensionField;
use p3_field::{Field as _, PrimeCharacteristicRing};
use p3_fri::{FriParameters, HidingFriPcs, TwoAdicFriPcs};
use p3_goldilocks::Goldilocks;
use p3_keccak::{Keccak256Hash, KeccakF, VECTOR_LEN};
use p3_matrix::dense::RowMajorMatrix;
use p3_merkle_tree::{MerkleTreeHidingMmcs, MerkleTreeMmcs};
use p3_security::logup::{self, LogUpAir};
use p3_security::shape::{InstanceShape, StarkAirParams};
use p3_security::stark::{conjectured_security_report, proven_security_report};
use p3_symmetric::{CompressionFunctionFromHasher, PaddingFreeSponge, SerializingHasher};
use p3_uni_stark::{OpeningShape, StarkConfig};
use rand::rngs::StdRng;

use self::air::PqAir;
use self::program::{limbs_of, Trace, PROGRAM_WIDTH, WIDTH};
use crate::statement::{Public, Witness};

pub type Val = Goldilocks;
pub type Challenge = BinomialExtensionField<Val, 2>;

pub const LOG_BLOWUP: usize = 3;
pub const NUM_QUERIES: usize = 33;
pub const GRINDING: usize = 16;
/// Without it the opening-batching round, not the queries, bounds the estimate (below 100 bits here).
pub const BATCH_GRINDING: usize = 16;
pub const LOG_ARITY: usize = 3;
const SALT_ELEMS: usize = 4;
const RANDOM_CODEWORDS: usize = 4;

type U64Hash = PaddingFreeSponge<KeccakF, 25, 17, 4>;
type FieldHash = SerializingHasher<U64Hash>;
type Compress = CompressionFunctionFromHasher<U64Hash, 2, 4>;
type Challenger = SerializingChallenger64<Val, HashChallenger<u8, Keccak256Hash, 32>>;
type Dft = Radix2DitParallel<Val>;

type PlainMmcs = MerkleTreeMmcs<[Val; VECTOR_LEN], [u64; VECTOR_LEN], FieldHash, Compress, 2, 4>;
type PlainConfig = StarkConfig<TwoAdicFriPcs<Val, Dft, PlainMmcs, ExtensionMmcs<Val, Challenge, PlainMmcs>>, Challenge, Challenger>;

type HidingMmcs =
    MerkleTreeHidingMmcs<[Val; VECTOR_LEN], [u64; VECTOR_LEN], FieldHash, Compress, StdRng, 2, 4, SALT_ELEMS>;
type HidingConfig = StarkConfig<
    HidingFriPcs<Val, Dft, HidingMmcs, ExtensionMmcs<Val, Challenge, HidingMmcs>, StdRng>,
    Challenge,
    Challenger,
>;

fn fri<M>(mmcs: M) -> FriParameters<M> {
    FriParameters {
        log_blowup: LOG_BLOWUP,
        log_final_poly_len: 0,
        max_log_arity: LOG_ARITY,
        num_queries: NUM_QUERIES,
        batch_proof_of_work_bits: BATCH_GRINDING,
        commit_proof_of_work_bits: 0,
        query_proof_of_work_bits: GRINDING,
        mmcs,
    }
}

fn hashers() -> (FieldHash, Compress) {
    let h = U64Hash::new(KeccakF {});
    (FieldHash::new(h), Compress::new(h))
}

fn challenger() -> Challenger {
    // The domain separator of this prototype; the public values are observed by the prover and verifier themselves.
    Challenger::from_hasher(b"agc/pq-migration-proof/a".to_vec(), Keccak256Hash {})
}

fn plain_config() -> PlainConfig {
    let (h, c) = hashers();
    let mmcs = PlainMmcs::new(h, c, 0);
    let pcs = TwoAdicFriPcs::new(Dft::default(), mmcs.clone(), fri(ExtensionMmcs::new(mmcs)));
    StarkConfig::new(pcs, challenger())
}

/// Blinding randomness comes from the operating system.
fn hiding_config() -> HidingConfig {
    let (h, c) = hashers();
    let mmcs = HidingMmcs::new(h, c, 0, rand::make_rng::<StdRng>());
    let pcs = HidingFriPcs::new(
        Dft::default(),
        mmcs.clone(),
        fri(ExtensionMmcs::new(mmcs)),
        RANDOM_CODEWORDS,
        rand::make_rng::<StdRng>(),
    );
    StarkConfig::new(pcs, challenger())
}

/// The only way a public input reaches the prover or the verifier. The constraints hold a result to the public limbs and to
/// its residue mod `p`, not below `p`; refusing a non-canonical public value here is what makes it unique.
pub fn public_values(public: &Public) -> Result<Vec<Val>, String> {
    if !public.is_canonical() {
        return Err("public input: not a canonical BN254 scalar".into());
    }
    Ok(limbs_of(&public.root).iter().chain(limbs_of(&public.nullifier).iter()).map(|&l| Val::from_u64(l)).collect())
}

fn airs() -> (Vec<PqAir>, program::Program) {
    let prog = program::program();
    let height = prog.rows.len().next_power_of_two();
    let flat: Vec<u64> = prog.rows.iter().flat_map(|r| r.p).collect();
    (vec![PqAir::Machine { program: Arc::new(flat), height }, PqAir::Range], prog)
}

fn matrices(t: &Trace) -> [RowMajorMatrix<Val>; 2] {
    let col = |v: &[u64]| v.iter().map(|&x| Val::from_u64(x)).collect::<Vec<_>>();
    [RowMajorMatrix::new(col(&t.main), WIDTH), RowMajorMatrix::new(col(&t.multiplicity), 1)]
}

/// What one prove-and-verify run measured.
pub struct Report {
    pub setup_ms: f64,
    pub trace_ms: f64,
    pub prove_ms: f64,
    pub proof: Vec<u8>,
    pub verify_ms: Vec<f64>,
    pub security: String,
    pub shape: String,
    /// The proof carries the hiding PCS's randomization commitment.
    pub hiding: bool,
}

macro_rules! run_with {
    ($config:expr, $zk:expr, $witness:expr, $public:expr, $verifies:expr, $tamper:expr) => {{
        let config = $config;
        let (airs, prog) = airs();
        let pvs = vec![public_values($public)?, vec![]];

        let t = Instant::now();
        let trace = program::trace(&prog, $witness);
        #[allow(unused_mut)]
        let mut mats = matrices(&trace);
        let trace_ms = t.elapsed().as_secs_f64() * 1e3;
        let tamper: Option<fn(&mut [RowMajorMatrix<Val>; 2])> = $tamper;
        if let Some(f) = tamper {
            f(&mut mats);
        }

        let log_degrees: Vec<usize> =
            mats.iter().map(|m| (m.values.len() / p3_matrix::Matrix::width(m)).ilog2() as usize + usize::from($zk)).collect();
        let t = Instant::now();
        let data = ProverData::from_airs_and_degrees(&config, &airs, &log_degrees).map_err(|e| format!("setup: {e:?}"))?;
        let setup_ms = t.elapsed().as_secs_f64() * 1e3;

        let instances: Vec<StarkInstance<'_, _, PqAir>> = airs
            .iter()
            .zip(mats.iter())
            .zip(pvs.iter())
            .map(|((air, trace), pv)| StarkInstance { air, trace, public_values: pv.clone() })
            .collect();
        let t = Instant::now();
        let proof = prove_batch(&config, &instances, &data).map_err(|e| format!("prove: {e:?}"))?;
        let prove_ms = t.elapsed().as_secs_f64() * 1e3;
        let bytes = bincode::serialize(&proof).map_err(|e| e.to_string())?;

        let mut verify_ms = Vec::new();
        let decode = || bincode::deserialize(&bytes).map_err(|e| e.to_string());
        let decoded: BatchProof<_> = decode()?;
        for _ in 0..$verifies {
            // Timed from the bytes, as candidate B's verification is.
            let t = Instant::now();
            let decoded: BatchProof<_> = decode()?;
            verify_batch(&config, &airs, &decoded, &pvs, &data.common).map_err(|e| format!("verify: {e:?}"))?;
            verify_ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
        // Another public input must be refused.
        for lane in [0, program::LIMBS] {
            let mut other = pvs.clone();
            other[0][lane] += Val::ONE;
            if verify_batch(&config, &airs, &decoded, &other, &data.common).is_ok() {
                return Err("the verifier accepted another public input".into());
            }
        }

        let lookup_columns = data.common.lookups[0].len();
        let shape = format!(
            "machine {} rows x {} columns (+{} program, {} lookup columns over the degree-2 extension); range table 65536 rows x 1",
            mats[0].values.len() / WIDTH,
            WIDTH,
            PROGRAM_WIDTH,
            lookup_columns
        );
        Ok(Report {
            setup_ms,
            trace_ms,
            prove_ms,
            proof: bytes,
            verify_ms,
            security: security(usize::from($zk), lookup_columns, mats[0].values.len() / WIDTH),
            shape,
            hiding: decoded.commitments.random.is_some(),
        })
    }};
}

/// Plonky3's own soundness estimate (`p3-security`) for this shape. The shape fed to it (constraint count, maximum degree,
/// `max_combo`, quotient chunks, openings) is stated here by hand and nothing checks it against the AIR.
fn security(is_zk: usize, lookup_columns: usize, rows: usize) -> String {
    let constraints = 32 + 32 + 1 + program::REGS * program::LIMBS + 2 * (lookup_columns + 1);
    let chunks = 4 << is_zk;
    let openings = num_batched_openings(WIDTH, true, PROGRAM_WIDTH, false, chunks, lookup_columns, 2, OpeningShape::new())
        + num_batched_openings(1, false, 1, false, chunks, 1, 2, OpeningShape::new());
    let regime = fri(()).security_regime();
    let air = StarkAirParams { num_constraints: constraints, max_constraint_degree: 5, num_quotient_chunks: chunks, max_combo: 2 };
    let shape = InstanceShape {
        log_trace_length: (rows.max(1 << 16)).ilog2() as usize + is_zk,
        modulus_bits: Challenge::bits(),
        collision_resistance: 128,
        num_batched_functions: openings,
    };
    let lookups = LogUpAir { num_interactions: (program::COL_BIT - program::COL_R) + 1, max_message_width: 1 };
    let grinding = fri(()).grinding_sites();
    let extra = logup::security_term(&lookups, &shape, &grinding).expect("there is a lookup bus");
    let proven = proven_security_report(&regime, &air, &shape, &[extra], &grinding);
    let conjectured = conjectured_security_report(&regime, &air, &shape, &[extra], &grinding);
    format!(
        "p3-security: conjectured {:.1} bits (binds: {}); proven {:.1} bits (binds: {}); challenge field {} bits",
        conjectured.security_bits(),
        conjectured.binding().label,
        proven.security_bits(),
        proven.binding().1.label,
        Challenge::bits()
    )
}

fn run_tampered(
    zk: bool,
    w: &Witness,
    public: &Public,
    verifies: usize,
    tamper: Option<fn(&mut [RowMajorMatrix<Val>; 2])>,
) -> Result<Report, String> {
    if zk {
        run_with!(hiding_config(), true, w, public, verifies, tamper)
    } else {
        run_with!(plain_config(), false, w, public, verifies, tamper)
    }
}

/// Setup, trace, prove, serialize, verify `verifies` times from the bytes, and check two wrong public inputs are refused.
pub fn run(zk: bool, w: &Witness, public: &Public, verifies: usize) -> Result<Report, String> {
    run_tampered(zk, w, public, verifies, None)
}

#[cfg(test)]
mod tests {
    // [RESEARCH-GRADE]
    use super::*;
    use crate::statement::{evaluate, from_u64, node_of, note_of, pk_of, plus_modulus, sample, DEPTH};
    use p3_field::PrimeField64;
    use num_bigint::BigUint;

    fn big(f: &[u8; 32]) -> BigUint {
        BigUint::from_bytes_be(f)
    }

    /// The first multiplication row from row 100 on.
    fn mul_row() -> usize {
        let rows = program::program().rows;
        (100..rows.len()).find(|&i| rows[i].p[program::F_MUL] == 1).expect("there is one")
    }

    /// Rewrite one range-checked cell of the machine and move its lookup count with it.
    fn recount(m: &mut [RowMajorMatrix<Val>; 2], at: usize, new: Val) {
        let old = m[0].values[at].as_canonical_u64() as usize;
        m[1].values[old] -= Val::ONE;
        m[1].values[new.as_canonical_u64() as usize] += Val::ONE;
        m[0].values[at] = new;
    }

    #[test]
    fn story_24_2_candidate_a_emulated_hashes_are_poseidon2s() {
        let (w, public) = sample();
        let out = program::trace(&program::program(), &w).outputs;
        assert_eq!(out.len(), crate::statement::PERMUTATIONS);
        let pk = pk_of(&w.sk);
        assert_eq!(out[0], big(&pk));
        let mut cur = note_of(&pk, &w.amount, &w.r, &w.stamp);
        assert_eq!(out[2], big(&cur));
        for level in 0..DEPTH {
            cur = if (w.index >> level) & 1 == 1 { node_of(&w.path[level], &cur) } else { node_of(&cur, &w.path[level]) };
            assert_eq!(out[3 + level], big(&cur), "level {level}");
        }
        assert_eq!(cur, public.root);
        assert_eq!(out[43], big(&public.nullifier));
    }

    #[test]
    fn story_24_2_candidate_a_proves_in_zero_knowledge_and_refuses_what_is_false() {
        let (w, public) = sample();
        // `run` verifies the honest proof and checks another root and another nullifier are refused.
        let honest = run(true, &w, &public, 1).expect("an honest proof verifies");
        assert!(honest.hiding, "the zero-knowledge run must use the hiding configuration");
        // A refusal must be the VERIFIER's: a prover that merely failed or panicked would show nothing about the constraints.
        let by_the_verifier = |r: Result<Report, String>, what: &str| match r {
            Err(e) => assert!(e.starts_with("verify: "), "{what}: refused before the verifier: {e}"),
            Ok(_) => panic!("{what}: accepted"),
        };
        // A note that is not a leaf: the machine computes another root than the public one.
        let mut bad = w.clone();
        bad.amount = from_u64(2);
        by_the_verifier(run(true, &bad, &public, 1), "a note that is not a leaf");
        // Only the root is false: another sibling leaves the nullifier right.
        let mut bad = w.clone();
        bad.path[5] = from_u64(7);
        assert_eq!(evaluate(&bad).nullifier, public.nullifier);
        by_the_verifier(run(true, &bad, &public, 1), "only the root is false");
        // Only the nullifier is false: an honest witness, proved against another nullifier.
        let mut other = public;
        other.nullifier[31] ^= 1;
        by_the_verifier(run(true, &w, &other, 1), "only the nullifier is false");
        // The same field element written as `x + p` is another nullifier to a ledger: refused before anything is verified.
        for other in [
            Public { nullifier: plus_modulus(&public.nullifier), ..public },
            Public { root: plus_modulus(&public.root), ..public },
        ] {
            assert!(public_values(&other).is_err(), "a non-canonical public input");
        }
        // One result limb changed: the emulation identity must catch it.
        let tamper: fn(&mut [RowMajorMatrix<Val>; 2]) = |m| m[0].values[100 * WIDTH + program::COL_R] += Val::ONE;
        by_the_verifier(run_tampered(true, &w, &public, 1, Some(tamper)), "a wrong limb");
        // A quotient limb changed, still in 16 bits, with its lookup counts moved too. `q` is read by nothing but the
        // identity and the range lookup, and the lookup still balances: only the emulation identity can refuse this.
        let identity_only: fn(&mut [RowMajorMatrix<Val>; 2]) = |m| {
            let at = mul_row() * WIDTH + program::COL_Q;
            let old = m[0].values[at];
            let new = if old == Val::ZERO { Val::ONE } else { old - Val::ONE };
            recount(m, at, new);
        };
        by_the_verifier(run_tampered(true, &w, &public, 1, Some(identity_only)), "a wrong quotient");
        // The same carry written with a limb of 65536 or more: every identity still holds, only the range lookup can refuse it.
        let out_of_range: fn(&mut [RowMajorMatrix<Val>; 2]) = |m| {
            let row = mul_row() * WIDTH;
            // Every count that CAN be moved is moved: no table row exists for the value of 2^16 or more.
            let (lo, hi) = (row + program::COL_CLO, row + program::COL_CHI);
            let low = m[0].values[lo];
            let count = low.as_canonical_u64() as usize;
            m[1].values[count] -= Val::ONE;
            m[0].values[lo] = low + Val::from_u64(1 << 16);
            let high = m[0].values[hi];
            recount(m, hi, high - Val::ONE);
        };
        by_the_verifier(run_tampered(true, &w, &public, 1, Some(out_of_range)), "a limb outside 16 bits");
        // Register `t` on row 0, which no row reads before it is written: only the register transition can refuse it.
        let register: fn(&mut [RowMajorMatrix<Val>; 2]) = |m| m[0].values[program::T * program::LIMBS] += Val::ONE;
        by_the_verifier(run_tampered(true, &w, &public, 1, Some(register)), "a register that does not hold");
        // A bit of 2 on row 0, which swaps nothing: only the boolean constraint can refuse it.
        let bit_two: fn(&mut [RowMajorMatrix<Val>; 2]) = |m| m[0].values[program::COL_BIT] = Val::from_u64(2);
        by_the_verifier(run_tampered(true, &w, &public, 1, Some(bit_two)), "a path bit of 2");
    }
}
