//! The one check no honest-proof differential can exercise: the algebraic relation (the linearisation's constant term equals the claimed
//! opening of the linearised polynomial). A prover who does NOT know tau cannot make the pairing equation hold without it, so every proof an
//! honest prover or a bit flip produces dies at the pairing even if the relation were not checked. To test the relation itself this file
//! builds a key from a tau it KNOWS (a test key, nothing like a real setup) and forges a proof that satisfies the pairing equation and fails
//! the relation only. The same forger, with the relation satisfied, is accepted: the harness really does build pairing-valid proofs.

mod common;
use common::*;

use agc_plonk_verifier::{seam, verify, verify_parsed, Error, Proof, VerifyingKey};
use ark_bn254::{Fq, Fr, G1Affine, G2Affine};
use ark_ec::{AffineRepr, CurveGroup};
use ark_ff::{BigInteger, FftField, Field, One, PrimeField, Zero};

fn fr_bytes(x: &Fr) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&x.into_bigint().to_bytes_be());
    out
}

fn fq_bytes(x: &Fq) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&x.into_bigint().to_bytes_be());
    out
}

fn largest(y: &Fq) -> bool {
    y.into_bigint() > Fq::MODULUS_MINUS_ONE_DIV_TWO
}

fn g1_bytes(p: &G1Affine) -> [u8; 32] {
    let (x, y) = p.xy().unwrap();
    let mut b = fq_bytes(&x);
    b[0] |= if largest(&y) { 0xc0 } else { 0x80 };
    b
}

fn g2_bytes(p: &G2Affine) -> [u8; 64] {
    let (x, y) = p.xy().unwrap();
    let big = if y.c1.is_zero() { largest(&y.c0) } else { largest(&y.c1) };
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&fq_bytes(&x.c1));
    out[32..].copy_from_slice(&fq_bytes(&x.c0));
    out[0] |= if big { 0xc0 } else { 0x80 };
    out
}

struct Known {
    tau: Fr,
    omega: Fr,
    /// every point whose discrete logarithm the forger knows
    dlogs: Vec<(G1Affine, Fr)>,
}

impl Known {
    fn pt(&mut self, d: Fr) -> G1Affine {
        let p = (G1Affine::generator() * d).into_affine();
        self.dlogs.push((p, d));
        p
    }
    fn dlog(&self, p: &G1Affine) -> Fr {
        self.dlogs.iter().find(|(q, _)| q == p).map(|(_, d)| *d).expect("a point the forger does not know")
    }
}

fn test_key(rng: &mut Rng, k: &mut Known) -> Vec<u8> {
    let n: u64 = 32;
    let omega = Fr::get_root_of_unity(n).unwrap();
    k.omega = omega;
    let rand = |rng: &mut Rng| Fr::from(rng.next()) * Fr::from(rng.next()) + Fr::from(1u64);
    let mut b = vec![];
    b.extend_from_slice(&0u64.to_be_bytes());
    b.extend_from_slice(&1u64.to_be_bytes());
    b.extend_from_slice(&n.to_be_bytes());
    b.extend_from_slice(&fr_bytes(&Fr::from(n).inverse().unwrap()));
    b.extend_from_slice(&fr_bytes(&omega));
    b.extend_from_slice(&10u64.to_be_bytes());
    b.extend_from_slice(&fr_bytes(&Fr::from(5u64)));
    for _ in 0..8 {
        let p = k.pt(rand(rng)); // S0 S1 S2 Ql Qr Qm Qo Qk
        b.extend_from_slice(&g1_bytes(&p));
    }
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(&g1_bytes(&G1Affine::generator()));
    b.extend_from_slice(&g2_bytes(&G2Affine::generator()));
    b.extend_from_slice(&g2_bytes(&(G2Affine::generator() * k.tau).into_affine()));
    b.extend_from_slice(&vec![0u8; 2 * 2 * 66 * 128]);
    b.extend_from_slice(&0u32.to_be_bytes());
    b
}

/// A forged proof for random public inputs. `claimed0_delta` is added to the one claimed value the relation pins; the KZG quotients are then
/// computed with tau so that the pairing equation holds whatever it is.
fn forge(seed: u64, claimed0_delta: Fr) -> (VerifyingKey, Proof, Vec<[u8; 32]>) {
    let mut rng = Rng(seed);
    let mut k = Known { tau: Fr::from(rng.next()) * Fr::from(0x1234_5678_9abcu64) + Fr::from(7u64), omega: Fr::one(), dlogs: vec![] };
    let vkb = test_key(&mut rng, &mut k);
    let vk = VerifyingKey::from_bytes(&vkb).expect("the forger's key parses");
    let rand = |rng: &mut Rng| Fr::from(rng.next()) * Fr::from(rng.next()) + Fr::from(1u64);
    let inputs: Vec<[u8; 32]> = (0..10).map(|_| fr_bytes(&rand(&mut rng))).collect();

    // the proof's points, with known logarithms; the two KZG quotients are placeholders for now
    let pt = |rng: &mut Rng, k: &mut Known| k.pt(rand(rng));
    let lro = [pt(&mut rng, &mut k), pt(&mut rng, &mut k), pt(&mut rng, &mut k)];
    let z = pt(&mut rng, &mut k);
    let h = [pt(&mut rng, &mut k), pt(&mut rng, &mut k), pt(&mut rng, &mut k)];
    let mut proof = Proof {
        lro,
        z,
        h,
        batched_h: G1Affine::generator(),
        claimed: [rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng)],
        shifted_h: G1Affine::generator(),
        shifted_claimed: rand(&mut rng),
    };
    // the relation's constant term does not depend on claimed[0] nor on the KZG quotients: set claimed[0] to it (plus the delta)
    let d = seam::derive(&vk, &proof, &inputs).unwrap();
    proof.claimed[0] = d.const_lin + claimed0_delta;
    let d = seam::derive(&vk, &proof, &inputs).unwrap();

    // dlog of the linearised polynomial's digest and of the folded digest
    let lin_d: Fr = d.lin_bases.iter().zip(&d.lin_scalars).map(|(b, s)| k.dlog(b) * *s).sum();
    let digest_dlogs = [lin_d, k.dlog(&proof.lro[0]), k.dlog(&proof.lro[1]), k.dlog(&proof.lro[2]), k.dlog(&vk_s(&vkb, 0)), k.dlog(&vk_s(&vkb, 1))];
    let folded_d: Fr = digest_dlogs.iter().zip(&d.fold_powers).map(|(a, p)| *a * *p).sum();
    // A1 = D - v G + zeta H1 must equal tau H1:  h1 = (D - v) / (tau - zeta);  likewise h2 = (Z - zu) / (tau - omega zeta)
    let h1 = (folded_d - d.folded_value) / (k.tau - d.zeta);
    let h2 = (k.dlog(&proof.z) - proof.shifted_claimed) / (k.tau - d.shifted_zeta);
    proof.batched_h = (G1Affine::generator() * h1).into_affine();
    proof.shifted_h = (G1Affine::generator() * h2).into_affine();
    (vk, proof, inputs)
}

/// S[i] of the forger's key, read back from its bytes (header 128 B, then 32 B per commitment).
fn vk_s(vkb: &[u8], i: usize) -> G1Affine {
    let mut b = [0u8; 32];
    b.copy_from_slice(&vkb[128 + 32 * i..160 + 32 * i]);
    let flag = b[0] & 0xc0;
    b[0] &= 0x3f;
    let x = Fq::from_be_bytes_mod_order(&b);
    let y = (x.square() * x + Fq::from(3u64)).sqrt().unwrap();
    let y = if largest(&y) == (flag == 0xc0) { y } else { -y };
    G1Affine::new(x, y)
}

#[test]
fn the_forger_builds_a_proof_the_verifier_accepts_when_the_relation_holds() {
    for seed in 1..4u64 {
        let (vk, proof, inputs) = forge(seed, Fr::zero());
        verify_parsed(&vk, &proof, &inputs).unwrap_or_else(|e| panic!("the positive control is refused: {e}"));
        verify(&vk, &proof.to_bytes(), &inputs).unwrap();
        // and an input bit flip is refused (the forged proof is bound to its statement)
        let mut other = inputs.clone();
        other[3][31] ^= 1;
        assert!(verify(&vk, &proof.to_bytes(), &other).is_err());
    }
}

#[test]
fn relation_check_a_proof_that_passes_the_pairing_but_fails_the_algebraic_relation_is_refused() {
    for seed in 1..4u64 {
        for delta in [1u64, 2, 12345] {
            let (vk, proof, inputs) = forge(seed, Fr::from(delta));
            assert_eq!(verify_parsed(&vk, &proof, &inputs).unwrap_err(), Error::AlgebraicRelation, "seed {seed}, delta {delta}");
        }
    }
}

/// The batching challenge lambda must depend on the two KZG quotients. If it did not, a prover who does NOT know tau could forge any proof:
/// pick the quotients H2 = -(D + lambda Z - (v + lambda zu) G) / (lambda zeta (omega - 1)) and H1 = -lambda H2, which make both sides of the
/// pairing equation the identity. With lambda hashed over H1 and H2 the guess of lambda is wrong the moment H1, H2 are set.
/// (gnark draws lambda at random AFTER the proof is fixed; this port derives it, and this test is why the derivation covers the quotients.)
#[test]
fn lambda_must_bind_the_kzg_quotients_or_a_proof_is_forgeable_without_tau() {
    for seed in 1..4u64 {
        let mut rng = Rng(seed * 7919);
        let mut k = Known { tau: Fr::from(rng.next()) + Fr::from(3u64), omega: Fr::one(), dlogs: vec![] };
        let vkb = test_key(&mut rng, &mut k);
        let vk = VerifyingKey::from_bytes(&vkb).unwrap();
        let rand = |rng: &mut Rng| Fr::from(rng.next()) * Fr::from(rng.next()) + Fr::from(1u64);
        let inputs: Vec<[u8; 32]> = (0..10).map(|_| fr_bytes(&rand(&mut rng))).collect();
        let pt = |rng: &mut Rng| (G1Affine::generator() * rand(rng)).into_affine(); // the attacker never uses these logarithms
        let mut proof = Proof {
            lro: [pt(&mut rng), pt(&mut rng), pt(&mut rng)],
            z: pt(&mut rng),
            h: [pt(&mut rng), pt(&mut rng), pt(&mut rng)],
            batched_h: G1Affine::generator(),
            claimed: [rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng)],
            shifted_h: G1Affine::generator(),
            shifted_claimed: rand(&mut rng),
        };
        let d = seam::derive(&vk, &proof, &inputs).unwrap();
        proof.claimed[0] = d.const_lin; // the relation holds: only the opening is forged
        let d = seam::derive(&vk, &proof, &inputs).unwrap();
        // D as a point: sum of weight_i * digest_i
        let lin: G1Affine = d.lin_bases.iter().zip(&d.lin_scalars).fold(ark_bn254::G1Projective::zero(), |a, (b, s)| a + *b * *s).into_affine();
        let digests = [lin, proof.lro[0], proof.lro[1], proof.lro[2], vk_s(&vkb, 0), vk_s(&vkb, 1)];
        let big_d = digests.iter().zip(&d.fold_powers).fold(ark_bn254::G1Projective::zero(), |a, (b, w)| a + *b * *w);
        let lam = d.lambda; // a guess that is right only if lambda ignores H1 and H2
        let g = G1Affine::generator();
        let q = big_d + proof.z * lam - g * (d.folded_value + lam * proof.shifted_claimed);
        let h2 = (-q) * (lam * d.zeta * (k.omega - Fr::one())).inverse().unwrap();
        let h1 = -(h2 * lam);
        proof.batched_h = h1.into_affine();
        proof.shifted_h = h2.into_affine();
        let r = verify_parsed(&vk, &proof, &inputs);
        assert!(r.is_err(), "seed {seed}: a proof forged WITHOUT tau was accepted: lambda does not bind the KZG quotients");
        assert_eq!(r.unwrap_err(), Error::OpeningCheck);
    }
}


/// **DW-812, Heiko's finding H-1, the half that is a real forgery.** The batching challenge lambda combines the two KZG openings. If it binds the first quotient H1 but
/// NOT the second (H2), a prover who does not know tau forges any statement from the public data alone, by polynomial identity: with `Z = zu G` (so the lambda-dependent
/// part of `q = D + lambda Z - (v + lambda zu) G` vanishes) it fixes `H1 = q / (zeta (omega - 1))` FIRST, learns `lambda` (which does not depend on H2), and sets
/// `H2 = -H1 / lambda`; then both sides of the pairing equation are the identity (`A = q + zeta H1 + lambda omega zeta H2 = q + zeta (1 - omega) H1 = 0`, `B = H1 + lambda H2 = 0`).
/// This test builds that forgery against the lambda a verifier binding only H1 would compute, shows it satisfies the equation (the control), and shows the REAL verifier,
/// whose lambda binds both quotients, refuses it. Under the mutant `batch-lambda-no-h2-only` (`mutants.py`) the real verifier IS that verifier: this test goes red.
#[test]
fn lambda_must_bind_the_second_quotient_too_or_a_proof_is_forgeable_without_tau() {
    use sha2::{Digest, Sha256};
    let g = G1Affine::generator();
    let raw = |p: &G1Affine| -> [u8; 64] {
        let (x, y) = p.xy().unwrap();
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&fq_bytes(&x));
        out[32..].copy_from_slice(&fq_bytes(&y));
        out
    };
    for seed in 1..4u64 {
        let mut rng = Rng(seed * 104_729);
        let mut k = Known { tau: Fr::from(rng.next()) + Fr::from(3u64), omega: Fr::one(), dlogs: vec![] };
        let vkb = test_key(&mut rng, &mut k);
        let vk = VerifyingKey::from_bytes(&vkb).unwrap();
        let rand = |rng: &mut Rng| Fr::from(rng.next()) * Fr::from(rng.next()) + Fr::from(1u64);
        let inputs: Vec<[u8; 32]> = (0..10).map(|_| fr_bytes(&rand(&mut rng))).collect();
        let pt = |rng: &mut Rng| (g * rand(rng)).into_affine(); // the attacker never uses these logarithms
        let zu = rand(&mut rng);
        let mut proof = Proof {
            lro: [pt(&mut rng), pt(&mut rng), pt(&mut rng)],
            z: (g * zu).into_affine(), // Z = zu G: the lambda-dependent part of q is zero
            h: [pt(&mut rng), pt(&mut rng), pt(&mut rng)],
            batched_h: g,
            claimed: [rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng)],
            shifted_h: g,
            shifted_claimed: zu,
        };
        let d = seam::derive(&vk, &proof, &inputs).unwrap();
        proof.claimed[0] = d.const_lin; // the relation holds: only the opening is forged
        let d = seam::derive(&vk, &proof, &inputs).unwrap();
        let lin: G1Affine = d.lin_bases.iter().zip(&d.lin_scalars).fold(ark_bn254::G1Projective::zero(), |a, (b, s)| a + *b * *s).into_affine();
        let digests = [lin, proof.lro[0], proof.lro[1], proof.lro[2], vk_s(&vkb, 0), vk_s(&vkb, 1)];
        let big_d = digests.iter().zip(&d.fold_powers).fold(ark_bn254::G1Projective::zero(), |a, (b, w)| a + *b * *w);
        let q = big_d - g * d.folded_value; // + lambda (Z - zu G) = 0
        let h1 = q * (d.zeta * (k.omega - Fr::one())).inverse().unwrap();
        proof.batched_h = h1.into_affine();
        // The lambda a verifier that binds only H1 and Z would compute (the real one also binds H2, so it computes another).
        let d = seam::derive(&vk, &proof, &inputs).unwrap();
        let mut h = Sha256::new();
        h.update(b"AGC-PLONK-BATCH-V1");
        h.update(d.fold_raw);
        h.update(fr_bytes(&d.zeta));
        h.update(raw(&proof.batched_h));
        h.update(raw(&proof.z));
        let lam = Fr::from_be_bytes_mod_order(&h.finalize());
        let h2 = -(h1 * lam.inverse().unwrap());
        proof.shifted_h = h2.into_affine();

        // The control: under THAT lambda both sides of the pairing equation are the identity, so the forgery passes the equation without tau.
        let left = big_d + proof.z * lam - g * (d.folded_value + lam * zu) + proof.batched_h * d.zeta + proof.shifted_h * (lam * d.shifted_zeta);
        let right = proof.batched_h + proof.shifted_h * lam;
        assert!(left.is_zero() && right.is_zero(), "seed {seed}: the forger is wrong: it does not satisfy the equation under the H1-only lambda");
        assert_ne!(lam, d.lambda, "the real lambda binds H2 too, so it differs from the one the forgery was made for");

        // The real verifier refuses it.
        let r = verify_parsed(&vk, &proof, &inputs);
        assert_eq!(r, Err(Error::OpeningCheck), "seed {seed}: a proof forged WITHOUT tau for an H1-only lambda was accepted: lambda does not bind H2");
    }
}

/// **DW-812's other half (DW-831's argument is broken; D-811, Heiko's verdict).** The batching challenge lambda must bind the FIRST quotient H1 too. A lambda that binds H2
/// and Z but not H1 is a universal forgery, by lying at the SHIFTED opening. The forger fixes `lro`, `h` with known logarithms, takes `Z` as a random point, and claims an arbitrary `zu` (so `Z != zu G`: the lie); `claimed[0] = const_lin`, so the relation holds. Then `H2 = (Z - zu G) / (zeta (1 - omega))` FIRST (no tau, no
/// lambda), then the lambda an H2-only verifier derives (it does not depend on H1), then `H1 = W - lambda H2`, where `W = (dlog D - v) / (tau - zeta) G` is the HONEST
/// zeta-quotient. (Z's logarithm is recorded because Z is one of D's bases and W needs dlog D; H2 uses Z only as a point.) Here W is computed from the known tau for brevity; a real prover gets the same point from the SRS powers because it knows every polynomial behind D. Then
/// `A = D - vG + zeta W = tau W` and `B = H1 + lambda H2 = W`, so the pairing equation holds. Heiko's argument against DW-831: q0 = d - v = 0 was the forger's choice
/// and not a 2^-254 event, because the free `zu` makes the relation solvable (the lambda-dependent part is absorbed by H2). The test shows the equation holds under THAT lambda
/// (the control) and that the REAL verifier, whose lambda binds H1 too, refuses it. Under the mutant `batch-lambda-no-h1-only` (`mutants.py`) this test goes red.
#[test]
fn lambda_must_bind_the_first_quotient_too_or_a_proof_is_forgeable_without_tau() {
    use sha2::{Digest, Sha256};
    let g = G1Affine::generator();
    let raw = |p: &G1Affine| -> [u8; 64] {
        let (x, y) = p.xy().unwrap();
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&fq_bytes(&x));
        out[32..].copy_from_slice(&fq_bytes(&y));
        out
    };
    for seed in 1..4u64 {
        let mut rng = Rng(seed * 1_299_709);
        let mut k = Known { tau: Fr::from(rng.next()) + Fr::from(3u64), omega: Fr::one(), dlogs: vec![] };
        let vkb = test_key(&mut rng, &mut k);
        let vk = VerifyingKey::from_bytes(&vkb).unwrap();
        let rand = |rng: &mut Rng| Fr::from(rng.next()) * Fr::from(rng.next()) + Fr::from(1u64);
        let inputs: Vec<[u8; 32]> = (0..10).map(|_| fr_bytes(&rand(&mut rng))).collect();
        let lro = [k.pt(rand(&mut rng)), k.pt(rand(&mut rng)), k.pt(rand(&mut rng))];
        let h = [k.pt(rand(&mut rng)), k.pt(rand(&mut rng)), k.pt(rand(&mut rng))];
        let zu = rand(&mut rng); // an arbitrary value: the lie
        let mut proof = Proof {
            lro,
            z: k.pt(rand(&mut rng)), // known only because Z is a base of D (W needs dlog D); H2 below is built from Z as a POINT, never its logarithm
            h,
            batched_h: g,
            claimed: [rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng), rand(&mut rng)],
            shifted_h: g,
            shifted_claimed: zu,
        };
        assert_ne!(proof.z, (g * zu).into_affine(), "the lie must be a lie");
        let d = seam::derive(&vk, &proof, &inputs).unwrap();
        proof.claimed[0] = d.const_lin; // the relation holds: only the opening is forged
        let d = seam::derive(&vk, &proof, &inputs).unwrap();
        let lin: G1Affine = d.lin_bases.iter().zip(&d.lin_scalars).fold(ark_bn254::G1Projective::zero(), |a, (b, s)| a + *b * *s).into_affine();
        let digests = [lin, proof.lro[0], proof.lro[1], proof.lro[2], vk_s(&vkb, 0), vk_s(&vkb, 1)];
        let big_d = digests.iter().zip(&d.fold_powers).fold(ark_bn254::G1Projective::zero(), |a, (b, w)| a + *b * *w);
        // dlog of D, from the known logarithms of its parts
        let lin_d: Fr = d.lin_bases.iter().zip(&d.lin_scalars).map(|(b, s)| k.dlog(b) * *s).sum();
        let digest_dlogs = [lin_d, k.dlog(&proof.lro[0]), k.dlog(&proof.lro[1]), k.dlog(&proof.lro[2]), k.dlog(&vk_s(&vkb, 0)), k.dlog(&vk_s(&vkb, 1))];
        let dlog_d: Fr = digest_dlogs.iter().zip(&d.fold_powers).map(|(a, p)| *a * *p).sum();
        assert_eq!(g * dlog_d, big_d, "the forger's logarithm of D is right");

        // H2 first: no tau and no lambda.
        let h2 = (proof.z.into_group() - g * zu) * (d.zeta * (Fr::one() - k.omega)).inverse().unwrap();
        proof.shifted_h = h2.into_affine();
        // The lambda a verifier that binds only H2 and Z would compute (the real one also binds H1, so it computes another).
        let mut hh = Sha256::new();
        hh.update(b"AGC-PLONK-BATCH-V1");
        hh.update(d.fold_raw);
        hh.update(fr_bytes(&d.zeta));
        hh.update(raw(&proof.shifted_h));
        hh.update(raw(&proof.z));
        let lam = Fr::from_be_bytes_mod_order(&hh.finalize());
        // H1 = W - lambda H2, W the honest zeta-quotient.
        let w = g * ((dlog_d - d.folded_value) * (k.tau - d.zeta).inverse().unwrap());
        let h1 = w - h2 * lam;
        proof.batched_h = h1.into_affine();

        // The control: under THAT lambda the pairing equation holds, left == tau * right, without the lie being caught.
        let left = big_d + proof.z * lam - g * (d.folded_value + lam * zu) + proof.batched_h * d.zeta + proof.shifted_h * (lam * d.shifted_zeta);
        let right = proof.batched_h + proof.shifted_h * lam;
        assert_eq!(left, right * k.tau, "seed {seed}: the forger is wrong: it does not satisfy the equation under the H2-only lambda");
        let d = seam::derive(&vk, &proof, &inputs).unwrap();
        assert_ne!(lam, d.lambda, "the real lambda binds H1 too, so it differs from the one the forgery was made for");

        // The real verifier refuses it.
        let r = verify_parsed(&vk, &proof, &inputs);
        assert_eq!(r, Err(Error::OpeningCheck), "seed {seed}: a proof forged for an H2-only lambda was accepted: lambda does not bind H1");
    }
}
