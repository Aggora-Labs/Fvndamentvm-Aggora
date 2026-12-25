//! The verifier: gnark v0.16.4 `plonk/bn254/verify.go` `Verify`, specialised to a key with no commitments, followed by gnark-crypto
//! v0.22.0's `kzg.FoldProof` and `kzg.BatchVerifyMultiPoints`, with the one deliberate difference described at `batching_challenge`.
//!
//! Order of work, and where each gnark step lives:
//!
//! 1. parse the proof (codec: `IsInSubGroup` of every point) and the public inputs;
//! 2. the four transcript challenges `gamma, beta, alpha, zeta` (`bindPublicData`, `deriveRandomness`);
//! 3. `PI(zeta)`, `L1(zeta)`, `Z_H(zeta)` and the algebraic relation: the linearisation's constant term equals the claimed opening;
//! 4. the linearised polynomial's digest (one multi-exponentiation of ten points);
//! 5. `FoldProof`: the folding challenge over `(zeta, digests, claimed values, Z(w zeta))` and the folded digest and value;
//! 6. `BatchVerifyMultiPoints` for `(folded, zeta)` and `(Z, w zeta)`: one pairing equation.

use ark_bn254::{Bn254, Fr, G1Affine, G1Projective};
use ark_ec::pairing::Pairing;
use ark_ec::{CurveGroup, VariableBaseMSM};
use ark_ff::{Field, One, Zero};
use sha2::{Digest, Sha256};

use crate::bytes::{fr_reduce_be, fr_to_be, g1_raw};
use crate::codec::{parse_public_inputs, Proof};
use crate::error::Error;
use crate::transcript::Challenge;
use crate::vk::VerifyingKey;

/// Verify a 512-byte proof against a key and its shape's public inputs (10 or 13; each 32 big-endian bytes, `< r`). `Ok(())` is accept.
pub fn verify(vk: &VerifyingKey, proof: &[u8], public_inputs: &[[u8; 32]]) -> Result<(), Error> {
    let proof = Proof::from_bytes(proof)?;
    verify_parsed(vk, &proof, public_inputs)
}

/// As `verify`, for a proof already parsed.
pub fn verify_parsed(vk: &VerifyingKey, proof: &Proof, public_inputs: &[[u8; 32]]) -> Result<(), Error> {
    // The count is the key's SHAPE's: a one-input proof's inputs under the two-input key (or the reverse) are refused here, by name.
    let want = vk.public_inputs();
    if public_inputs.len() != want {
        return Err(Error::PublicInputCount { got: public_inputs.len(), want });
    }
    let w = parse_public_inputs(public_inputs)?;
    let s1 = stage1(vk, proof, &w)?;
    // the linearisation's constant term must equal the claimed opening of the linearised polynomial
    if s1.const_lin != proof.claimed[0] {
        return Err(Error::AlgebraicRelation);
    }
    let s2 = stage2(vk, proof, &s1)?;
    pairing_check(vk, proof, &s2)
}

/// Story 26.9: `gamma, beta, alpha, zeta`, the folding challenge's bytes and the batching challenge, from the same two stages a
/// verification runs. `None` if the inputs or the proof do not parse. No check reads it.
#[doc(hidden)]
pub fn transcript_values(vk: &VerifyingKey, proof: &[u8], public_inputs: &[[u8; 32]]) -> Option<[[u8; 32]; 6]> {
    let proof = Proof::from_bytes(proof).ok()?;
    let w = parse_public_inputs(public_inputs).ok()?;
    let s1 = stage1(vk, &proof, &w).ok()?;
    let s2 = stage2(vk, &proof, &s1).ok()?;
    Some([fr_to_be(&s1.gamma), fr_to_be(&s1.beta), fr_to_be(&s1.alpha), fr_to_be(&s1.zeta), s2.fold_raw, fr_to_be(&s2.lambda)])
}

/// Everything up to and including the constant term of the linearisation: the transcript, `PI(zeta)`, `L1(zeta)`.
struct Stage1 {
    alpha: Fr,
    beta: Fr,
    gamma: Fr,
    zeta: Fr,
    alpha_sq_l1: Fr,
    zh_zeta: Fr,
    const_lin: Fr,
}

/// The linearised polynomial's digest, the folding and the batching challenge.
#[cfg_attr(not(feature = "internals"), allow(dead_code))] // read only by `seam`
struct Stage2 {
    lin_bases: [G1Affine; 10],
    lin_scalars: [Fr; 10],
    digests: [G1Affine; 6],
    fold_powers: [Fr; 6],
    folded_value: Fr,
    zeta: Fr,
    shifted_zeta: Fr,
    lambda: Fr,
    /// The folding challenge's 32 raw bytes (what the batching challenge binds first). Test plumbing for `seam`; no check reads it.
    fold_raw: [u8; 32],
}

fn stage1(vk: &VerifyingKey, proof: &Proof, w: &[Fr]) -> Result<Stage1, Error> {
    // -- the transcript: gamma, beta, alpha, zeta -------------------------------------------------------------------------------------
    // gamma: the key's commitments (S, then Ql Qr Qm Qo Qk), every public input, then the three wire commitments.
    let mut c = Challenge::new("gamma", None);
    for p in [&vk.s[0], &vk.s[1], &vk.s[2], &vk.ql, &vk.qr, &vk.qm, &vk.qo, &vk.qk] {
        c.bind_point(p);
    }
    for x in w {
        c.bind_scalar(x);
    }
    for p in &proof.lro {
        c.bind_point(p);
    }
    let (gamma_raw, gamma) = c.finish();
    // beta: only the previous challenge.
    let (beta_raw, beta) = Challenge::new("beta", Some(&gamma_raw)).finish();
    // alpha: Z (there are no Bsb22 commitments to bind first).
    let mut c = Challenge::new("alpha", Some(&beta_raw));
    c.bind_point(&proof.z);
    let (alpha_raw, alpha) = c.finish();
    // zeta: the three parts of the quotient.
    let mut c = Challenge::new("zeta", Some(&alpha_raw));
    for p in &proof.h {
        c.bind_point(p);
    }
    let (_, zeta) = c.finish();

    // -- zeta^n - 1, L1(zeta), PI(zeta) -------------------------------------------------------------------------------------------------
    let one = Fr::one();
    let zeta_n = zeta.pow([vk.size]);
    let zh_zeta = zeta_n - one;
    let inv_zeta_minus_one = (zeta - one).inverse().ok_or(Error::DegenerateChallenge)?;
    let lagrange_zero = inv_zeta_minus_one * zh_zeta * vk.size_inv;

    // PI(zeta) = sum_i w_i * (omega^i / n) * (zeta^n - 1) / (zeta - omega^i)
    let mut dens = Vec::with_capacity(w.len());
    let mut acc = one;
    for _ in 0..w.len() {
        dens.push(zeta - acc);
        acc *= vk.generator;
    }
    if dens.iter().any(|d| d.is_zero()) {
        return Err(Error::DegenerateChallenge);
    }
    ark_ff::batch_inversion(&mut dens);
    let mut pi = Fr::zero();
    let mut acc = one;
    for (inv_den, wi) in dens.iter().zip(w) {
        pi += zh_zeta * *inv_den * vk.size_inv * acc * *wi;
        acc *= vk.generator;
    }

    // -- the constant term of the linearisation -----------------------------------------------------------------------------------------
    let [_, l, r, o, s1, s2] = proof.claimed;
    let zu = proof.shifted_claimed;
    let alpha_sq_l1 = lagrange_zero * alpha * alpha;
    // -( PI - alpha^2 L1 + alpha (l + beta s1 + gamma)(r + beta s2 + gamma)(o + gamma) Z(w zeta) )
    let t1 = beta * s1 + gamma + l;
    let t2 = s2 * beta + gamma + r;
    let t3 = o + gamma;
    let const_lin = -(t3 * t1 * t2 * alpha * zu - alpha_sq_l1 + pi);
    Ok(Stage1 { alpha, beta, gamma, zeta, alpha_sq_l1, zh_zeta, const_lin })
}

fn stage2(vk: &VerifyingKey, proof: &Proof, s: &Stage1) -> Result<Stage2, Error> {
    let one = Fr::one();
    let (alpha, beta, gamma, zeta) = (s.alpha, s.beta, s.gamma, s.zeta);
    let [lin_at_zeta, l, r, o, s1, s2] = proof.claimed;
    let zu = proof.shifted_claimed;

    // -- the linearised polynomial's digest --------------------------------------------------------------------------------------------
    // _s1 = alpha (l + beta s1 + gamma)(r + beta s2 + gamma) beta Z(w zeta)
    let s1_coeff = (beta * s1 + l + gamma) * (beta * s2 + r + gamma) * beta * alpha * zu;
    // _s2 = -alpha (l + beta zeta + gamma)(r + beta u zeta + gamma)(o + beta u^2 zeta + gamma)
    let u = vk.coset_shift;
    let s2_coeff = -(alpha * (beta * zeta + gamma + l) * (beta * u * zeta + gamma + r) * (beta * u * u * zeta + o + gamma));
    let coeff_z = s.alpha_sq_l1 + s2_coeff;
    let rl = l * r;
    // -zeta^(n+2) (zeta^n - 1), -zeta^(2(n+2)) (zeta^n - 1), -(zeta^n - 1)
    let zeta_n2 = zeta.pow([vk.size.saturating_add(2)]);
    let h1_coeff = -(zeta_n2 * s.zh_zeta);
    let h2_coeff = -(zeta_n2 * zeta_n2 * s.zh_zeta);
    let h0_coeff = -s.zh_zeta;
    let lin_bases = [vk.ql, vk.qr, vk.qm, vk.qo, vk.qk, vk.s[2], proof.z, proof.h[0], proof.h[1], proof.h[2]];
    let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];
    let lin_digest: G1Affine = msm(&lin_bases, &lin_scalars)?.into_affine();

    // -- FoldProof: the folding challenge and the folded digest and value -----------------------------------------------------------------
    let digests = [lin_digest, proof.lro[0], proof.lro[1], proof.lro[2], vk.s[0], vk.s[1]];
    let values = [lin_at_zeta, l, r, o, s1, s2];
    let mut c = Challenge::new("gamma", None);
    c.bind_scalar(&zeta);
    for d in &digests {
        c.bind_point(d);
    }
    for v in &values {
        c.bind_scalar(v);
    }
    c.bind_scalar(&zu); // the dataTranscript of FoldProof: zu.Marshal()
    let (fold_raw, fold_gamma) = c.finish();
    let mut fold_powers = [one; 6];
    let mut p = one;
    for slot in fold_powers.iter_mut() {
        *slot = p;
        p *= fold_gamma;
    }
    let mut folded_value = Fr::zero();
    for (v, g) in values.iter().zip(&fold_powers) {
        folded_value += *v * *g;
    }
    let shifted_zeta = zeta * vk.generator;
    let lambda = batching_challenge(&fold_raw, &zeta, &proof.batched_h, &proof.shifted_h, &proof.z);
    Ok(Stage2 { lin_bases, lin_scalars, digests, fold_powers, folded_value, zeta, shifted_zeta, lambda, fold_raw })
}

/// BatchVerifyMultiPoints for `(folded, zeta)` and `(Z, omega zeta)`.
fn pairing_check(vk: &VerifyingKey, proof: &Proof, s: &Stage2) -> Result<(), Error> {
    let one = Fr::one();
    let zu = proof.shifted_claimed;
    let lambda = s.lambda;
    if lambda.is_zero() {
        return Err(Error::DegenerateBatch);
    }
    // left = folded_digest + lambda Z - (folded_value + lambda zu) G + zeta H1 + lambda omega zeta H2 ;  right = H1 + lambda H2
    // e(left, G2) * e(-right, [tau]G2) == 1
    let [d0, d1, d2, d3, d4, d5] = s.digests;
    let [p0, p1, p2, p3, p4, p5] = s.fold_powers;
    let left_bases = [d0, d1, d2, d3, d4, d5, proof.z, vk.g1, proof.batched_h, proof.shifted_h];
    let left_scalars = [p0, p1, p2, p3, p4, p5, lambda, -(s.folded_value + lambda * zu), s.zeta, lambda * s.shifted_zeta];
    let left: G1Affine = msm(&left_bases, &left_scalars)?.into_affine();
    let right: G1Affine = msm(&[proof.batched_h, proof.shifted_h], &[one, lambda])?.into_affine();
    let neg_right = -right;
    let [g2, tau_g2] = &vk.g2_prepared;
    let out = Bn254::multi_miller_loop([left, neg_right], [g2.clone(), tau_g2.clone()]);
    match Bn254::final_exponentiation(out) {
        Some(res) if res.0.is_one() => Ok(()),
        _ => Err(Error::OpeningCheck),
    }
}

/// A test seam, NOT part of the verifier's interface: the quantities a forger who KNOWS the discrete logarithms of the key's and the proof's
/// points needs, so a test can build a proof that passes the pairing equation and fails only the algebraic relation (the one check no
/// honest-proof differential can exercise). Nothing in the crate calls it.
#[doc(hidden)]
#[cfg(feature = "internals")]
pub mod seam {
    use super::*;

    pub struct Derived {
        /// The linearisation's constant term, which an honest proof's `claimed[0]` equals.
        pub const_lin: Fr,
        pub lin_bases: [G1Affine; 10],
        pub lin_scalars: [Fr; 10],
        pub fold_powers: [Fr; 6],
        pub folded_value: Fr,
        pub zeta: Fr,
        pub shifted_zeta: Fr,
        pub lambda: Fr,
        /// The folding challenge's raw bytes: what the batching challenge hashes first (DW-812's forgers need it to compute a mutated challenge).
        pub fold_raw: [u8; 32],
    }

    /// Run both stages WITHOUT the algebraic-relation check.
    pub fn derive(vk: &VerifyingKey, proof: &Proof, public_inputs: &[[u8; 32]]) -> Result<Derived, Error> {
        let w = parse_public_inputs(public_inputs)?;
        let s1 = stage1(vk, proof, &w)?;
        let s2 = stage2(vk, proof, &s1)?;
        Ok(Derived {
            const_lin: s1.const_lin,
            lin_bases: s2.lin_bases,
            lin_scalars: s2.lin_scalars,
            fold_powers: s2.fold_powers,
            folded_value: s2.folded_value,
            zeta: s2.zeta,
            shifted_zeta: s2.shifted_zeta,
            lambda: s2.lambda,
            fold_raw: s2.fold_raw,
        })
    }
}

fn msm(bases: &[G1Affine], scalars: &[Fr]) -> Result<G1Projective, Error> {
    G1Projective::msm(bases, scalars).map_err(|_| Error::Internal)
}

/// The domain of the batching challenge.
const BATCH_CHALLENGE_DOMAIN: &[u8] = b"AGC-PLONK-BATCH-V1";

/// gnark's `BatchVerifyMultiPoints` combines the two openings with a RANDOM `lambda` (`SetRandom`). A consensus rule cannot be random: this
/// port derives `lambda` by hashing everything the two openings consist of, after all of it is fixed (the folding challenge, which binds
/// zeta, the five folded digests, the claimed values and Z(w zeta), and the two KZG quotients and Z). In the random-oracle model that is as
/// unpredictable to a prover as a fresh random value, and the two versions give the same verdict except with probability about 2^-254.
fn batching_challenge(fold_raw: &[u8; 32], zeta: &Fr, h1: &G1Affine, h2: &G1Affine, z: &G1Affine) -> Fr {
    let mut h = Sha256::new();
    h.update(BATCH_CHALLENGE_DOMAIN);
    h.update(fold_raw);
    h.update(fr_to_be(zeta));
    h.update(g1_raw(h1));
    h.update(g1_raw(h2));
    h.update(g1_raw(z));
    let mut out = [0u8; 32];
    out.copy_from_slice(&h.finalize());
    fr_reduce_be(&out)
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("BATCH_CHALLENGE_DOMAIN", BATCH_CHALLENGE_DOMAIN.iter().map(|b| format!("{b:02x}")).collect::<String>()),
    ]
}
