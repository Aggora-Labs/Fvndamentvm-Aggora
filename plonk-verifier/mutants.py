#!/usr/bin/env python3
"""The mutation suite of plonk-verifier (Story 14.5), in the style of circuits/payment/mutants.py and circuits/plonk/mutants.py.

Each mutant breaks ONE thing in a scratch copy of the crate (never the crate itself) and the crate's whole test suite is run on the copy.
A mutant is KILLED when a test goes red, and it must be killed by (at least) the test the mutant names: a mutant killed only by some other
test means the named test does not cover what it says. A mutant that survives must be an EXPECTED survivor, with its explanation below; any
other survivor, or an expected survivor that gets killed, fails the run.

    python3 mutants.py              run everything (about 64 minutes one at a time on the server, 2026-11-28; --jobs divides that)
    python3 mutants.py --list       list the mutants
    python3 mutants.py --dry-run    check that every mutation applies exactly once
    python3 mutants.py ID [ID ...]  run only these
    python3 mutants.py --part K/N   run the K-th of N equal shares (each on its own machine in CI)
    python3 mutants.py --jobs N     run N mutants at a time (default: MUTANT_JOBS, else one per three CPUs, at most 4; --jobs 1 is the old serial run)

Needs the corpora (README): AGC_PLONK_CORPUS or plonk-verifier/corpus, and (Story 14.7) AGC_PLONK_CORPUS2 or plonk-verifier/corpus2. Scratch: $MUTANT_SCRATCH or ~/scratch/plonk-verifier-mutants.
`[CANDIDATE]`: a passing mutation suite is evidence about the TESTS, not about the verifier's soundness.
"""
import os, re, shutil, subprocess, sys, time, threading
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
SCRATCH = os.environ.get("MUTANT_SCRATCH", os.path.expanduser("~/scratch/plonk-verifier-mutants"))
CORPUS = os.environ.get("AGC_PLONK_CORPUS", os.path.join(HERE, "corpus"))
CORPUS2 = os.environ.get("AGC_PLONK_CORPUS2", os.path.join(HERE, "corpus2"))  # Story 14.7: the two-input key's corpus
ORACLE_BIN = os.path.join(SCRATCH, "agc-plonk-oracle")  # Story 18.21: the live oracle, built once per run (build_oracle) and shared by every mutant

def build_oracle():
    """Story 18.21: build `agc-plonk-oracle` once from the vendored tree, so no mutant builds it again. A missing Go is printed; the control then fails naming it."""
    go = os.environ.get("AGC_GO") or os.path.expanduser("~/toolchains/go/bin/go")
    if not os.path.exists(go): go = "go"
    env = dict(os.environ, GOFLAGS="-mod=vendor", GOTOOLCHAIN="local", GOPROXY="off")
    if os.path.exists(ORACLE_BIN): os.remove(ORACLE_BIN)   # a stale binary of an earlier run must not stand in for a build that fails now
    try:
        r = subprocess.run([go, "build", "-o", ORACLE_BIN, "./cmd/agc-plonk-oracle"], cwd=os.path.join(os.path.dirname(HERE), "circuits", "plonk"), env=env, capture_output=True, text=True, timeout=1800)
        print("oracle: %s" % ("built " + ORACLE_BIN if r.returncode == 0 else "NOT built: " + (r.stderr or r.stdout)[-500:]), flush=True)
    except (OSError, subprocess.TimeoutExpired) as e:
        print("oracle: NOT built (%s): the Story 18.21 differential tests will fail in the control" % e, flush=True)

# (id, file, old, new, [tests any of which must go red], what was deleted)
M = []
def m(id, file, old, new, tests, what):
    M.append((id, file, old, new, tests, what))

C, V, K, T, B = "src/codec.rs", "src/verify.rs", "src/vk.rs", "src/transcript.rs", "src/bytes.rs"

# ---- the codec: each row of the legal-encoding table ---------------------------------------------------------------------------------------
m("codec-length", C, "if bytes.len() != PROOF_LEN {", "if false {", ["row_length_is_exactly_512"], "the length check")
m("codec-flags-00", C, "    if flags == FLAG_UNCOMPRESSED {\n        return Err(Error::PointUncompressed { slot });\n    }\n", "", ["row_flags_00_uncompressed_is_refused_in_each_slot"], "the uncompressed-flag refusal")
m("codec-identity-in-a-proof", C, "        if !allow_identity {\n            return Err(Error::PointIdentity { slot });\n        }\n", "", ["row_flags_01_identity_is_refused_in_each_slot"], "the identity refusal")
m("codec-identity-allowed-everywhere", C, "if !allow_identity {", "if false {", ["row_flags_01_identity_is_refused_in_each_slot"], "the identity refusal (made unconditional-off)")
m("codec-identity-other-bits", C, "if rest.iter().any(|&v| v != 0) {", "if false {", ["key_row_points"], "the zero-rest rule of the identity's one encoding")
m("codec-x-canonical", C, "let x = fq_from_be(&xb).ok_or(Error::PointXNotCanonical { slot })?;", "let x = <Fq as ark_ff::PrimeField>::from_be_bytes_mod_order(&xb);", ["row_point_x_at_or_above_p_in_each_slot"], "the x < p bound (x is reduced instead)")
m("codec-sqrt-and-oncurve", C, "let y = y2.sqrt().ok_or(Error::PointNotOnCurve { slot })?;", "let y = y2.sqrt().unwrap_or(Fq::from(0u64));", ["row_point_off_the_curve_in_each_slot"], "the square-root-exists check (the later on-curve check still stands)")
m("codec-oncurve", C, "    if !p.is_on_curve() {\n        return Err(Error::PointNotOnCurve { slot });\n    }\n", "", ["row_point_off_the_curve_in_each_slot"], "the explicit on-curve check (the square-root check still stands)")
m("codec-off-curve-both", C, [("let y = y2.sqrt().ok_or(Error::PointNotOnCurve { slot })?;", "let y = y2.sqrt().unwrap_or(Fq::from(0u64));"), ("    if !p.is_on_curve() {\n        return Err(Error::PointNotOnCurve { slot });\n    }\n", "")], None, ["row_point_off_the_curve_in_each_slot"], "BOTH on-curve checks")
m("vk-g2-off-curve-both", K, [("let y = rhs.sqrt().ok_or(Error::Key(slot))?;", "let y = rhs.sqrt().unwrap_or(Fq2::zero());"), ("if !p.is_on_curve() || !p.is_in_correct_subgroup_assuming_on_curve() {", "if false {")], None, ["key_row_kzg_points", "key_row_g2_point_off_the_prime_order_subgroup"], "the G2 square-root, on-curve and subgroup checks together")
m("codec-sign-select", C, "let y = if fq_is_largest(&y) == want_largest { y } else { -y };", "let y = y;", ["row_flags_10_and_11_are_the_two_legal_sign_forms_and_each_is_one_point"], "the choice of the root named by the sign flag")
m("codec-sign-verify", C, "    if fq_is_largest(&y) != want_largest {\n        return Err(Error::PointSignFlag { slot });\n    }\n", "", [], "the post-check that the root is the one the flag names")
m("codec-subgroup", C, "if !p.is_in_correct_subgroup_assuming_on_curve() {", "if false {", [], "the G1 subgroup check")
m("codec-reencode", C, "if proof.to_bytes().as_slice() != bytes {", "if false {", [], "the parse-then-encode equality check")
m("codec-encode-sign", C, "if fq_is_largest(&y) { FLAG_LARGEST } else { FLAG_SMALLEST }", "FLAG_SMALLEST", ["the_parsed_honest_proofs_round_trip", "row_flags_10_and_11_are_the_two_legal_sign_forms_and_each_is_one_point"], "the encoder's sign flag")
m("codec-scalar-canonical", C, "fr_from_be(b).ok_or(Error::ScalarNotCanonical { slot })", "Ok(<Fr as ark_ff::PrimeField>::from_be_bytes_mod_order(b))", ["row_scalar_at_or_above_r_in_each_slot"], "the scalar < r bound")
m("codec-public-input-canonical", C, "out.push(fr_from_be(b).ok_or(Error::PublicInputNotCanonical { index })?);", "out.push(<Fr as ark_ff::PrimeField>::from_be_bytes_mod_order(b)); let _ = index;", ["row_public_input_at_or_above_r_for_each_input"], "the public input < r bound")
m("codec-offset-swap", C, "pub const POINT_OFFSETS: [usize; 9] = [0, 32, 64, 96, 128, 160, 192, 224, 448];", "pub const POINT_OFFSETS: [usize; 9] = [0, 32, 64, 96, 160, 128, 192, 224, 448];", ["honest_proofs_are_accepted_and_no_honest_proof_carries_the_identity"], "the layout (two quotient slots swapped)")
m("codec-slot-reuse", C, "h: [pt(4)?, pt(5)?, pt(6)?],", "h: [pt(4)?, pt(4)?, pt(6)?],", ["honest_proofs_are_accepted_and_no_honest_proof_carries_the_identity"], "the parse of H[1]")
m("codec-claimed-reuse", C, "claimed: [sc(0)?, sc(1)?, sc(2)?, sc(3)?, sc(4)?, sc(5)?],", "claimed: [sc(0)?, sc(1)?, sc(2)?, sc(3)?, sc(5)?, sc(5)?],", ["honest_proofs_are_accepted_and_no_honest_proof_carries_the_identity"], "the parse of claimed[4]")

# ---- the verifying-key parser ------------------------------------------------------------------------------------------------------------
m("vk-marker", K, "if c.u64()? != 0 {\n            return Err(Error::Key(\"KeyVersion: unversioned (legacy) key\"));", "if c.u64()? != 0 && false {\n            return Err(Error::Key(\"KeyVersion: unversioned (legacy) key\"));", ["key_row_marker_and_version"], "the legacy-key refusal")
m("vk-version", K, "if c.u64()? != KEY_VERSION {", "if c.u64()? != KEY_VERSION && false {", ["key_row_marker_and_version"], "the version check")
m("vk-qcp", K, "if c.u32()? != 0 {\n            return Err(Error::Key(\"Commitments: Qcp is not empty\"));", "if c.u32()? != 0 && false {\n            return Err(Error::Key(\"Commitments: Qcp is not empty\"));", ["key_row_commitments_are_refused"], "the no-commitments rule (Qcp)")
m("vk-cci", K, "if c.u32()? != 0 {\n            return Err(Error::Key(\"Commitments: CommitmentConstraintIndexes is not empty\"));", "if c.u32()? != 0 && false {\n            return Err(Error::Key(\"Commitments: CommitmentConstraintIndexes is not empty\"));", ["key_row_commitments_are_refused"], "the no-commitments rule (indexes)")
m("vk-trailing", K, "if c.off != bytes.len() {", "if false {", ["key_row_the_real_key_parses_and_every_length_change_is_refused"], "the trailing-bytes refusal")
m("vk-nb-public", K, "if nb_public != shape.public_inputs() as u64 {", "if false {", ["key_row_shape_of_the_domain", "a_key_is_read_for_the_shape_the_caller_names_and_for_no_other"], "NbPublicVariables == the shape's count")
# Story 14.7: the second shape
m("shape-two-count", K, "Shape::TwoInput => PUBLIC_INPUTS_TWO,", "Shape::TwoInput => PUBLIC_INPUTS,", ["a_key_is_read_for_the_shape_the_caller_names_and_for_no_other"], "the two-input shape's count (17 made 12)")
m("shape-one-count", K, "Shape::OneInput => PUBLIC_INPUTS,", "Shape::OneInput => PUBLIC_INPUTS_TWO,", ["a_key_is_read_for_the_shape_the_caller_names_and_for_no_other"], "the one-input shape's count (12 made 17)")
m("verify-count-fixed", V, "let want = vk.public_inputs();", "let want = 12usize;", ["honest_two_input_proofs_are_accepted_and_no_honest_proof_carries_the_identity", "a_proof_under_the_other_circuits_key_is_refused_by_name_in_both_directions"], "the input count taken from the key's shape (fixed at 12)")
m("verify-count-unchecked", V, "if public_inputs.len() != want {", "if false {", ["a_proof_under_the_other_circuits_key_is_refused_by_name_in_both_directions", "a_wrong_number_of_public_inputs_is_refused_by_name"], "the public-input count check")
m("shape-key-ignores-caller", K, "Self::from_bytes_for(Shape::OneInput, bytes)", "Self::from_bytes_for(Shape::TwoInput, bytes)", ["a_key_is_read_for_the_shape_the_caller_names_and_for_no_other"], "from_bytes reads the one-input shape")
m("vk-size-small", K, "if size < 2 * nb_public || !size.is_power_of_two() || size.trailing_zeros() > MAX_LOG_SIZE {", "if !size.is_power_of_two() || size.trailing_zeros() > MAX_LOG_SIZE {", ["key_row_shape_of_the_domain"], "the size >= 2 * public inputs bound")
m("vk-size-pow2", K, "if size < 2 * nb_public || !size.is_power_of_two() || size.trailing_zeros() > MAX_LOG_SIZE {", "if size < 2 * nb_public || size.trailing_zeros() > MAX_LOG_SIZE {", ["key_row_shape_of_the_domain"], "the power-of-two rule")
m("vk-size-max", K, "if size < 2 * nb_public || !size.is_power_of_two() || size.trailing_zeros() > MAX_LOG_SIZE {", "if size < 2 * nb_public || !size.is_power_of_two() {", ["key_row_shape_of_the_domain"], "the 2^28 ceiling")
m("vk-size-inv", K, "if size_inv * Fr::from(size) != Fr::one() {", "if false {", ["key_row_shape_of_the_domain"], "SizeInv == 1/Size")
m("vk-generator-root", K, "if generator.pow([size]) != Fr::one() || generator.pow([size / 2]) != -Fr::one() {", "if generator.pow([size / 2]) != -Fr::one() {", [], "generator^n == 1")
m("vk-generator-primitive", K, "if generator.pow([size]) != Fr::one() || generator.pow([size / 2]) != -Fr::one() {", "if generator.pow([size]) != Fr::one() {", ["key_row_shape_of_the_domain"], "generator^(n/2) == -1 (primitive)")
m("vk-coset-one", K, "if un == Fr::one() || un == -Fr::one() {", "if un == -Fr::one() {", ["key_row_shape_of_the_domain"], "CosetShift^n != 1")
m("vk-coset-minus-one", K, "if un == Fr::one() || un == -Fr::one() {", "if un == Fr::one() {", ["key_row_shape_of_the_domain"], "CosetShift^n != -1")
m("vk-g1-generator", K, "if g1 != G1Affine::generator() {", "if false {", ["key_row_kzg_points"], "Kzg.G1 is the generator")
m("vk-g2-generator", K, "if g2_0 != G2Affine::generator() {", "if false {", ["key_row_kzg_points"], "Kzg.G2[0] is the generator")
m("vk-g2-identity", K, "if g2_1.is_zero() {", "if false {", [], "Kzg.G2[1] is not the identity")
m("vk-g2-flags", K, "if flags != FLAG_SMALLEST && flags != FLAG_LARGEST {", "if false {", ["key_row_kzg_points"], "the G2 flag rule")
m("vk-g2-canonical", K, "let a1 = fq_from_be(&hi).ok_or(Error::Key(slot))?;\n    let a0 = fq_from_be(&lo).ok_or(Error::Key(slot))?;", "let a1 = <ark_bn254::Fq as ark_ff::PrimeField>::from_be_bytes_mod_order(&hi);\n    let a0 = <ark_bn254::Fq as ark_ff::PrimeField>::from_be_bytes_mod_order(&lo);", ["key_row_kzg_points"], "the G2 coordinate < p bounds")
m("vk-g2-subgroup", K, "if !p.is_on_curve() || !p.is_in_correct_subgroup_assuming_on_curve() {", "if !p.is_on_curve() {", ["key_row_g2_point_off_the_prime_order_subgroup"], "the G2 subgroup check")
m("vk-g2-oncurve", K, "if !p.is_on_curve() || !p.is_in_correct_subgroup_assuming_on_curve() {", "if !p.is_in_correct_subgroup_assuming_on_curve() {", [], "the G2 explicit on-curve check (the square root still stands)")
m("vk-g2-sign", K, "let y = if largest(&y) == want_largest { y } else { -y };", "let y = y;", ["key_row_kzg_points", "honest_proofs_are_accepted_and_no_honest_proof_carries_the_identity"], "the G2 root named by the sign flag")
m("vk-fingerprint", K, "fingerprint.copy_from_slice(&Sha256::digest(bytes));", "fingerprint.copy_from_slice(&Sha256::digest(&bytes[..1]));", ["story_18_21_the_test_key_is_not_the_pinned_key", "key_row_the_pairing_line_cache_is_ignored_by_the_verifier_but_not_by_the_fingerprint"], "the key fingerprint covering every byte")
m("vk-pairing-line-skip", K, "const LINES_LEN: usize = 2 * 2 * 66 * 128;", "const LINES_LEN: usize = 2 * 2 * 65 * 128;", ["key_row_the_real_key_parses_and_every_length_change_is_refused"], "the length of the skipped pairing-line cache")

# ---- the transcript: every value bound into a challenge ---------------------------------------------------------------------------------------
H = ["honest_proofs_are_accepted_and_no_honest_proof_carries_the_identity"]
gam = "for p in [&vk.s[0], &vk.s[1], &vk.s[2], &vk.ql, &vk.qr, &vk.qm, &vk.qo, &vk.qk] {"
for i, nm in enumerate(["S[0]", "S[1]", "S[2]", "Ql", "Qr", "Qm", "Qo", "Qk"]):
    items = ["&vk.s[0]", "&vk.s[1]", "&vk.s[2]", "&vk.ql", "&vk.qr", "&vk.qm", "&vk.qo", "&vk.qk"]
    del items[i]
    m("transcript-gamma-no-" + nm.lower().replace("[", "").replace("]", ""), V, gam, "for p in [" + ", ".join(items) + "] {", H, "the binding of " + nm + " in gamma")
m("transcript-gamma-no-public-inputs", V, "    for x in w {\n        c.bind_scalar(x);\n    }\n", "", H + ["every_bit_flip_of_every_public_input_gets_gnarks_verdict"], "the binding of the public inputs in gamma")
m("transcript-gamma-no-lro", V, "    for p in &proof.lro {\n        c.bind_point(p);\n    }\n    let (gamma_raw, gamma) = c.finish();", "    let (gamma_raw, gamma) = c.finish();", H, "the binding of LRO in gamma")
m("transcript-beta-no-previous", V, "Challenge::new(\"beta\", Some(&gamma_raw))", "Challenge::new(\"beta\", None)", H, "gamma bound into beta")
m("transcript-alpha-no-previous", V, "Challenge::new(\"alpha\", Some(&beta_raw))", "Challenge::new(\"alpha\", None)", H, "beta bound into alpha")
m("transcript-alpha-no-z", V, "    c.bind_point(&proof.z);\n    let (alpha_raw, alpha) = c.finish();", "    let (alpha_raw, alpha) = c.finish();", H, "the binding of Z in alpha")
m("transcript-zeta-no-previous", V, "Challenge::new(\"zeta\", Some(&alpha_raw))", "Challenge::new(\"zeta\", None)", H, "alpha bound into zeta")
m("transcript-zeta-no-h", V, "    for p in &proof.h {\n        c.bind_point(p);\n    }\n    let (_, zeta) = c.finish();", "    let (_, zeta) = c.finish();", H, "the binding of H in zeta")
m("transcript-fold-no-zeta", V, "    c.bind_scalar(&zeta);\n    for d in &digests {", "    for d in &digests {", H, "the binding of zeta in the folding challenge")
m("transcript-fold-no-digests", V, "    for d in &digests {\n        c.bind_point(d);\n    }\n", "", H, "the binding of the digests in the folding challenge")
m("transcript-fold-no-values", V, "    for v in &values {\n        c.bind_scalar(v);\n    }\n", "", H, "the binding of the claimed values in the folding challenge")
m("transcript-fold-no-zu", V, "    c.bind_scalar(&zu); // the dataTranscript of FoldProof: zu.Marshal()\n", "", H, "the binding of Z(w zeta) in the folding challenge")
m("transcript-point-raw-identity", B, "    if p.is_zero() {\n        return out;\n    }\n", "", [], "the identity's raw bytes (no identity reaches the transcript: both the parser and the honest corpus exclude it)")
m("transcript-hash-name", T, "h.update(name.as_bytes());", "h.update(&name.as_bytes()[..1]);", H, "the challenge name in the hash")
m("transcript-reduce", B, "Fr::from_be_bytes_mod_order(b)\n}\n\npub fn fr_to_be", "Fr::from_be_bytes_mod_order(&[b[0], 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, b[31]])\n}\n\npub fn fr_to_be", H, "the full-width reduction of a challenge")
m("batch-lambda-no-z", V, "h.update(g1_raw(z));", "", [], "Z in the batching challenge")
m("batch-lambda-no-h", V, "h.update(g1_raw(h1));\n    h.update(g1_raw(h2));", "", ["lambda_must_bind_the_kzg_quotients_or_a_proof_is_forgeable_without_tau"], "the KZG quotients in the batching challenge")
m("batch-lambda-no-h1-only", V, "h.update(g1_raw(h1));\n    h.update(g1_raw(h2));", "h.update(g1_raw(h2));", ["lambda_must_bind_the_first_quotient_too_or_a_proof_is_forgeable_without_tau"], "the batched opening's quotient in the batching challenge")
m("batch-lambda-no-h2-only", V, "h.update(g1_raw(h1));\n    h.update(g1_raw(h2));", "h.update(g1_raw(h1));", ["lambda_must_bind_the_second_quotient_too_or_a_proof_is_forgeable_without_tau"], "the shifted opening's quotient in the batching challenge")
m("batch-lambda-constant", V, "    h.update(b\"AGC-PLONK-BATCH-V1\");\n    h.update(fold_raw);\n    h.update(fr_to_be(zeta));\n    h.update(g1_raw(h1));\n    h.update(g1_raw(h2));\n    h.update(g1_raw(z));", "    h.update(b\"AGC-PLONK-BATCH-V1\");", ["lambda_must_bind_the_kzg_quotients_or_a_proof_is_forgeable_without_tau"], "everything in the batching challenge (a constant lambda)")
m("batch-lambda-zero", V, "    if lambda.is_zero() {\n        return Err(Error::DegenerateBatch);\n    }\n", "", [], "the lambda != 0 refusal")

# ---- the algebra ----------------------------------------------------------------------------------------------------------------------
m("alg-relation", V, "if s1.const_lin != proof.claimed[0] {", "if false {", ["relation_check_a_proof_that_passes_the_pairing_but_fails_the_algebraic_relation_is_refused"], "the algebraic relation")
m("alg-pi-term", V, "pi += zh_zeta * *inv_den * vk.size_inv * acc * *wi;", "pi += zh_zeta * *inv_den * vk.size_inv * *wi;", H, "omega^i in the public-input polynomial")
m("alg-pi-missing", V, "pi += zh_zeta * *inv_den * vk.size_inv * acc * *wi;", "let _ = (inv_den, acc, wi);", H + ["every_bit_flip_of_every_public_input_gets_gnarks_verdict"], "the public-input polynomial")
m("alg-l1", V, "let alpha_sq_l1 = lagrange_zero * alpha * alpha;", "let alpha_sq_l1 = lagrange_zero * alpha;", H, "alpha^2 in alpha^2 L1")
m("alg-constlin-zu", V, "let const_lin = -(t3 * t1 * t2 * alpha * zu - alpha_sq_l1 + pi);", "let const_lin = -(t3 * t1 * t2 * alpha - alpha_sq_l1 + pi);", H, "Z(w zeta) in the constant term")
m("alg-constlin-o", V, "let t3 = o + gamma;", "let t3 = o;", H, "gamma in (o + gamma)")
m("alg-s1-beta", V, "let s1_coeff = (beta * s1 + l + gamma) * (beta * s2 + r + gamma) * beta * alpha * zu;", "let s1_coeff = (beta * s1 + l + gamma) * (beta * s2 + r + gamma) * alpha * zu;", H, "beta in the s3 coefficient")
m("alg-s2-coset", V, "(beta * u * u * zeta + o + gamma)", "(beta * u * zeta + o + gamma)", H, "u^2 in the permutation coefficient")
m("alg-coeffz", V, "let coeff_z = s.alpha_sq_l1 + s2_coeff;", "let coeff_z = s2_coeff;", H, "alpha^2 L1 in the Z coefficient")
m("alg-qm", V, "let rl = l * r;", "let rl = l;", H, "l(zeta) r(zeta) for Qm")
m("alg-qk", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [l, r, rl, o, Fr::zero(), s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", H, "the Qk term")
m("alg-ql", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [Fr::zero(), r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", H, "the Ql term")
m("alg-qr", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [l, Fr::zero(), rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", H, "the Qr term")
m("alg-qo", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [l, r, rl, Fr::zero(), one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", H, "the Qo term")
m("alg-s3-term", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [l, r, rl, o, one, Fr::zero(), coeff_z, h0_coeff, h1_coeff, h2_coeff];", H, "the S[2] term")
m("alg-z-term", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [l, r, rl, o, one, s1_coeff, Fr::zero(), h0_coeff, h1_coeff, h2_coeff];", H, "the Z term")
m("alg-h0-term", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, Fr::zero(), h1_coeff, h2_coeff];", H + ["every_bit_flip_of_every_proof_gets_gnarks_verdict"], "the H[0] term")
m("alg-h1-term", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, Fr::zero(), h2_coeff];", H, "the H[1] term")
m("alg-h2-term", V, "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, h2_coeff];", "let lin_scalars = [l, r, rl, o, one, s1_coeff, coeff_z, h0_coeff, h1_coeff, Fr::zero()];", H, "the H[2] term")
m("alg-h1-power", V, "let h1_coeff = -(zeta_n2 * s.zh_zeta);", "let h1_coeff = -(zeta_n2 * zeta * s.zh_zeta);", H, "the zeta^(n+2) of the second quotient part")
m("alg-h2-power", V, "let h2_coeff = -(zeta_n2 * zeta_n2 * s.zh_zeta);", "let h2_coeff = -(zeta_n2 * s.zh_zeta);", H, "the zeta^(2(n+2)) of the third quotient part")
m("alg-zh", V, "let zh_zeta = zeta_n - one;", "let zh_zeta = zeta_n;", H, "the -1 of zeta^n - 1")

# ---- the batched opening and the shifted opening ---------------------------------------------------------------------------------------------
m("open-fold-power-0", V, "let left_scalars = [p0, p1, p2, p3, p4, p5, lambda, -(s.folded_value + lambda * zu), s.zeta, lambda * s.shifted_zeta];", "let left_scalars = [one, p1, p2, p3, p4, p5, lambda, -(s.folded_value + lambda * zu), s.zeta, lambda * s.shifted_zeta];", [], "gamma^0 on the linearised digest (equals 1: an equivalent mutant)")
m("open-fold-power-1", V, "let left_scalars = [p0, p1, p2, p3, p4, p5, lambda, -(s.folded_value + lambda * zu), s.zeta, lambda * s.shifted_zeta];", "let left_scalars = [p0, p0, p2, p3, p4, p5, lambda, -(s.folded_value + lambda * zu), s.zeta, lambda * s.shifted_zeta];", H, "the folding weight of LRO[0]")
m("open-fold-power-4", V, "let left_scalars = [p0, p1, p2, p3, p4, p5, lambda, -(s.folded_value + lambda * zu), s.zeta, lambda * s.shifted_zeta];", "let left_scalars = [p0, p1, p2, p3, p5, p5, lambda, -(s.folded_value + lambda * zu), s.zeta, lambda * s.shifted_zeta];", H, "the folding weight of S[0]")
m("open-digest-s1", V, "let digests = [lin_digest, proof.lro[0], proof.lro[1], proof.lro[2], vk.s[0], vk.s[1]];", "let digests = [lin_digest, proof.lro[0], proof.lro[1], proof.lro[2], vk.s[0], vk.s[0]];", H, "S[1] among the folded digests")
m("open-folded-value", V, "folded_value += *v * *g;", "folded_value += *v;", H, "the weights of the folded claimed value")
m("open-z-digest", V, "let left_bases = [d0, d1, d2, d3, d4, d5, proof.z, vk.g1, proof.batched_h, proof.shifted_h];\n    let left_scalars = [p0, p1, p2, p3, p4, p5, lambda,", "let left_bases = [d0, d1, d2, d3, d4, d5, proof.z, vk.g1, proof.batched_h, proof.shifted_h];\n    let left_scalars = [p0, p1, p2, p3, p4, p5, Fr::zero(),", H + ["every_bit_flip_of_every_proof_gets_gnarks_verdict"], "lambda [Z] (the shifted opening's digest)")
m("open-zu-value", V, "-(s.folded_value + lambda * zu)", "-(s.folded_value)", H, "lambda Z(w zeta) in the opened value")
m("open-zeta-h1", V, "s.zeta, lambda * s.shifted_zeta];", "Fr::zero(), lambda * s.shifted_zeta];", H, "zeta [H1] in the batched opening")
m("open-shifted-h2", V, "s.zeta, lambda * s.shifted_zeta];", "s.zeta, Fr::zero()];", H + ["every_bit_flip_of_every_proof_gets_gnarks_verdict"], "lambda omega zeta [H2] in the shifted opening")
m("open-shifted-point", V, "let shifted_zeta = zeta * vk.generator;", "let shifted_zeta = zeta;", H, "omega in the shifted point")
m("open-quotients", V, "let right: G1Affine = msm(&[proof.batched_h, proof.shifted_h], &[one, lambda])?.into_affine();", "let right: G1Affine = msm(&[proof.batched_h, proof.shifted_h], &[one, Fr::zero()])?.into_affine();", H + ["every_bit_flip_of_every_proof_gets_gnarks_verdict"], "lambda [H2] on the pairing's right side")
m("open-neg", V, "let neg_right = -right;", "let neg_right = right;", H, "the sign of the pairing's right side")
m("open-final-exp", V, "Some(res) if res.0.is_one() => Ok(()),", "Some(_) => Ok(()),", H + ["every_bit_flip_of_every_proof_gets_gnarks_verdict"], "the pairing equation")
m("open-g2-order", V, "[g2.clone(), tau_g2.clone()]", "[tau_g2.clone(), g2.clone()]", H, "the order of the two G2 points")
m("open-g1-generator", V, "vk.g1, proof.batched_h, proof.shifted_h];\n    let left_scalars", "<G1Affine as ark_ec::AffineRepr>::generator(), proof.batched_h, proof.shifted_h];\n    let left_scalars", [], "the key's G1 in the opened value (the parser forces it to be the generator: an equivalent mutant)")

# ---- the static properties ---------------------------------------------------------------------------------------------------------------
m("static-unwrap", C, "let p = G1Affine::new_unchecked(x, y);", "let p = G1Affine::new_unchecked(x, y); let _z: Option<u8> = None; let _q = _z.unwrap();", ["no_unwrap_expect_panic_or_unchecked_index_on_the_input_paths"], "(adds an unwrap)")
m("static-index", C, "let p = G1Affine::new_unchecked(x, y);", "let p = G1Affine::new_unchecked(x, y); let _v = [1u8, 2]; let _i = _v.len(); let _w = _v[_i - 1];", ["no_unwrap_expect_panic_or_unchecked_index_on_the_input_paths"], "(adds a variable index)")
m("static-io", C, "let p = G1Affine::new_unchecked(x, y);", "let p = G1Affine::new_unchecked(x, y); let _t = std::time::Instant::now();", ["no_io_no_clock_no_process_no_randomness_in_the_crate"], "(adds a clock read)")

# ---- Story 18.21 (R3): one mutant per new test, each turning THAT test red by name ------------------------------------------------------------------
S, RD, RF = "tests/story_18_21_support/mod.rs", "README.md", "reference/verify_ref.py"
m("story-18-21-diff-flags-00", C, [("    if flags == FLAG_UNCOMPRESSED {\n        return Err(Error::PointUncompressed { slot });\n    }\n", ""), ("        if proof.to_bytes().as_slice() != bytes {\n            return Err(Error::NotTheOnlyEncoding);\n        }\n", "")], None, ["story_18_21_the_generated_differential_has_no_unlisted_difference"], "the uncompressed-flag refusal AND the re-encoding check behind it (either alone still refuses these bytes): Rust then reads flags 00 as the smaller root and ACCEPTS what gnark refuses (Rust looser), which only the generated differential sees as a difference")
m("story-18-21-forgery-no-relation", V, "if s1.const_lin != proof.claimed[0] {", "if false {", ["story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor"], "the algebraic relation: every R-form forgery (the pairing satisfied with the trapdoor) is then accepted")
m("story-18-21-forger-opening", S, "let h1 = (folded - d.folded_value) / (s.k.tau - d.zeta);", "let h1 = (folded - d.folded_value) / (s.k.tau + d.zeta);", ["story_18_21_the_forger_builds_proofs_the_verifier_accepts"], "the forger's opening at zeta: its positive control is then refused")
m("story-18-21-forgery-row-dropped", RD, "| `LRO[0]` | R |", "| `LRO[9]` | R |", ["story_18_21_the_forgery_table_covers_every_slot_of_the_codec"], "a forgery row of the README table (the slot LRO[0]'s R-form row now names no slot)")
m("story-18-21-test-key-is-pinned", S, "    let vk = VerifyingKey::from_bytes(&b).expect(\"the test key parses\");", "    let b = std::fs::read(key_path(Sh::One)).expect(\"the committed key\");\n    let vk = VerifyingKey::from_bytes(&b).expect(\"the test key parses\");", ["story_18_21_the_test_key_is_not_the_pinned_key"], "the test setup's key replaced by the committed, pinned key")
m("story-18-21-reference-pairing-sign", RF, "pairing_product_is_one([(left, k.g2[0]), (g1_neg(right), k.g2[1])])", "pairing_product_is_one([(left, k.g2[0]), (right, k.g2[1])])", ["story_18_21_the_reference_verifier_agrees_with_the_rust_verifier"], "the sign of the reference's pairing right side")
m("story-18-21-reference-in-a-build", "src/lib.rs", "#![forbid(unsafe_code)]", "#![forbid(unsafe_code)]\n// the second oracle lives in reference/verify_ref.py", ["story_18_21_the_reference_is_not_part_of_any_build"], "a source of the crate names the reference verifier")
m("story-18-21-honest-refused", V, "if s1.const_lin != proof.claimed[0] {", "if s1.const_lin == proof.claimed[0] {", ["story_18_21_no_honest_proof_is_refused_and_none_carries_the_identity"], "the relation inverted: every honest proof refused")
m("story-18-21-cost-slow", V, "    let lin_digest: G1Affine = msm(&lin_bases, &lin_scalars)?.into_affine();", "    let lin_digest: G1Affine = msm(&lin_bases, &lin_scalars)?.into_affine();\n    for _ in 0..60 {\n        let _ = msm(&lin_bases, &lin_scalars)?;\n    }", ["story_18_21_the_worst_case_inputs_verify_within_the_budget"], "sixty more multi-exponentiations per verify (over the 10 ms budget)")
m("story-18-21-mauling-no-pairing", V, "Some(res) if res.0.is_one() => Ok(()),", "Some(_) => Ok(()),", ["story_18_21_a_valid_proof_cannot_be_turned_into_another_valid_proof_without_the_witness"], "the pairing equation: a mauled quotient is then accepted")
m("story-18-21-internals-by-default", "Cargo.toml", "[features]\ninternals = []", "[features]\ndefault = [\"internals\"]\ninternals = []", ["story_18_21_the_release_builds_do_not_turn_on_internals"], "`internals` in the default feature list")
m("story-18-21-asymmetry-dropped", RD, ", `DegenerateBatch`.", ".", ["story_18_21_the_readme_asymmetries_are_the_differentials"], "DegenerateBatch dropped from the README's asymmetry line")
m("story-18-21-survivor-row-dropped", RD, "| `batch-lambda-zero` |", "| `batch-lambda-zero-x` |", ["story_18_21_the_readme_survivors_are_the_runners"], "a survivor row of the README table renamed")
m("story-18-21-class-builds-illegal", S, "            proof[POINT_OFFSETS[s]] ^= 0x40; // flags 10 <-> 11: the same x, the other root: -P", "            proof[POINT_OFFSETS[s]] ^= 0x80; // flags 10 <-> 11: the same x, the other root: -P", ["story_18_21_the_generated_differential_classes_build_what_they_say"], "the negation class builds flags 00 or 01 (illegal) instead of the other root")

# Explained survivors: a mutant here is EXPECTED to survive, for the stated reason, and fails the run if a test kills it.
EXPECTED_SURVIVORS = {
    "codec-sign-verify": "Redundant by construction: after `y` is chosen to match the sign flag, the post-check can only fire for y = 0, and no point of BN254's prime-order G1 has y = 0 (that would be a point of order 2). Defence in depth; there is no input that reaches it.",
    "codec-subgroup": "BN254's G1 has cofactor 1: every curve point is in the group, so `is_in_correct_subgroup_assuming_on_curve` is true for every point the square-root step produces. The G2 version (cofactor > 1) is killed (vk-g2-subgroup).",
    "codec-reencode": "Redundant by construction: once flags in {10, 11}, x < p, the root matches the flag and every scalar < r hold, the encoder reproduces the input exactly. The check is a second, independent guarantee of 'one encoding per proof'; `row_round_trip_and_no_two_byte_strings_parse_to_one_proof` and `the_parsed_honest_proofs_round_trip` assert the same property from outside.",
    "codec-oncurve": "Equivalent while the square-root check stands (deleting that one alone is KILLED, codec-sqrt-and-oncurve: y = 0 then reaches the sign-flag check, which names a different error): the recovered y satisfies y^2 = x^3 + 3 by construction, so the explicit check never fires. `codec-off-curve-both` (both deleted) is killed.",
    "vk-generator-root": "Equivalent: `generator^(n/2) == -1` (the check that stays) implies `generator^n == 1` by squaring, so deleting the weaker half changes no verdict.",
    "vk-g2-identity": "Unreachable: `decode_g2` refuses the identity's flag bits (01) before this line, and no other encoding decodes to the identity.",
    "vk-g2-oncurve": "Equivalent while the square-root step stands: y comes from sqrt(x^3 + b'), so the point is on the twist by construction. The subgroup check (killed: vk-g2-subgroup) is the one that carries weight.",
    "transcript-point-raw-identity": "Unreachable: no identity point reaches the transcript. A proof slot refuses it in the parser, and a key's identity commitment is never in the honest key (the identity is legal in a key slot only so a zero polynomial can be represented; the payment key has none). gnark binds the identity as 64 zero bytes; so does this line.",
    "batch-lambda-no-z": "Equivalent: Z is already bound through zeta (alpha binds Z and zeta chains from alpha), and the folding challenge binds zeta, so lambda still depends on Z.",
    "batch-lambda-zero": "Probability 2^-254 that the hashed lambda is zero: no input is known to reach it, and nothing can be searched for (it needs a preimage of 0 mod r).",
    "open-fold-power-0": "Equivalent: gamma^0 = 1 is the weight's value, so replacing the weight by `one` changes nothing.",
    "open-g1-generator": "Equivalent: the key parser refuses a key whose G1 is not the generator (killed: vk-g1-generator), so `vk.g1` IS `G1Affine::generator()`.",
}

# Mutants whose named test is a test of this file's own harness, not a crate test (none today); kept for the format.
def sh(cmd, cwd, env=None, timeout=1800, target="target"):
    e = dict(os.environ)
    e["PATH"] = os.path.expanduser("~/.cargo/bin") + ":" + e["PATH"]
    e["AGC_PLONK_CORPUS"] = CORPUS
    e["AGC_PLONK_CORPUS2"] = CORPUS2
    # Story 18.21: the tests reach the repository (the oracle's Go source, the committed keys, git) through AGC_REPO_ROOT, write their records into the
    # scratch, and run a SHORT leg of the generated differential and of the reference's sample (a mutant run claims no criterion-1 or criterion-3 record).
    # The honest-corpus test needs Story 18.20's AGC_HONEST_DIR, passed through from the caller's environment (it FAILS without it, by design: R5).
    e["AGC_REPO_ROOT"] = os.path.dirname(HERE)
    e["AGC_RECORD_DIR"] = os.path.join(SCRATCH, "records")
    # SET, not defaulted: a caller's exported night-tier value (AGC_DIFF_SECONDS=86400) must not turn every mutant into a day-long run
    e["AGC_DIFF_SECONDS"] = "20"
    e["AGC_REF_SAMPLE"] = "50"
    if os.path.exists(ORACLE_BIN): e.setdefault("AGC_PLONK_ORACLE", ORACLE_BIN)
    e["CARGO_TARGET_DIR"] = os.path.join(SCRATCH, target)   # one target directory per worker: cargo locks a target directory, and no two mutants share one at once
    if env: e.update(env)
    return subprocess.run(cmd, cwd=cwd, env=e, capture_output=True, text=True, timeout=timeout)

# Written into the copies repo_view() makes of node/ and wallet/. A node/ or wallet/ without it is not this script's, and is never deleted.
VIEW_MARK = ".agc-mutant-view"

def repo_view():
    """DW-1081: heiko_14_10 reads <manifest>/../circuits/plonk/vk and <manifest>/../plonk-verifier/corpus, and speed reads
    <manifest>/corpus2. A mutant copy lives in SCRATCH/workN, so its parent is SCRATCH: give SCRATCH the committed files it expects."""
    root = os.path.dirname(HERE)
    # before anything is removed: MUTANT_SCRATCH may name the repository, another clone or a home directory
    for rel in ("node", "wallet"):
        dst = os.path.join(SCRATCH, rel)
        if os.path.lexists(dst) and not os.path.isfile(os.path.join(dst, VIEW_MARK)):
            sys.exit("%s was not made by this script (no %s in it), so it is not deleted: point MUTANT_SCRATCH at a directory of its own" % (dst, VIEW_MARK))
    for rel in ("circuits/plonk/vk", "plonk-verifier/corpus", "plonk-verifier/corpus2", "testnet/results/story-18-17"):   # Story 18.17: tests/speed.rs includes its record
        dst = os.path.join(SCRATCH, rel)
        if os.path.exists(dst): shutil.rmtree(dst)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copytree(os.path.join(root, rel), dst)
    # single files speed.rs reads at run time (DW-802: the stated junk charge is held to the node's constants and to docs/fees.md)
    for rel in ("node/base_layer/core/src/agc_service/junk_defence.rs", "docs/fees.md", "toolchain/pins.env"):
        dst = os.path.join(SCRATCH, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy(os.path.join(root, rel), dst)
    # Story 24.7c: the guard test of the new shapes reads every Rust source and manifest of node/ and wallet/
    def not_sources(d, names):
        return [n for n in names if n == "target" or (os.path.isfile(os.path.join(d, n)) and not (n.endswith(".rs") or n == "Cargo.toml"))]
    for rel in ("node", "wallet"):
        dst = os.path.join(SCRATCH, rel)
        if os.path.exists(dst): shutil.rmtree(dst)
        os.makedirs(dst)
        open(os.path.join(dst, VIEW_MARK), "w").close()   # first, so that a copy cut short is still this script's
        shutil.copytree(os.path.join(root, rel), dst, ignore=not_sources, symlinks=True, dirs_exist_ok=True)

def prepare(workdir):
    # repo_view() runs once, before any worker starts: it rewrites files every work copy reads, so it must never run beside a test
    if os.path.exists(workdir): shutil.rmtree(workdir)
    os.makedirs(workdir)
    for d in ("src", "tests", "corpus2", "reference"):   # Story 18.21: reference/ (the second oracle the reference test spawns)
        shutil.copytree(os.path.join(HERE, d), os.path.join(workdir, d), ignore=shutil.ignore_patterns("__pycache__"))
    for f in ("Cargo.toml", "Cargo.lock", "README.md", "mutants.py"):   # Story 18.21: the README tables and the runner's own list are compared by tests
        shutil.copy(os.path.join(HERE, f), workdir)

def apply(workdir, file, old, new):
    p = os.path.join(workdir, file)
    s = open(p).read()
    edits = old if isinstance(old, list) else [(old, new)]
    for (o, n) in edits:
        if s.count(o) != 1:
            return False, "pattern occurs %d times" % s.count(o)
        s = s.replace(o, n)
    open(p, "w").write(s)
    return True, ""

# The tests that assert a wall-clock time: the two budgets of tests/speed.rs (`under_10_ms`) and Story 18.21's worst-case cost test. They are
# skipped in every run, so a busy machine cannot turn a verdict, EXCEPT in the run of a mutant that names one of them (story-18-21-cost-slow).
TIMING_TESTS = ("under_10_ms", "story_18_21_the_worst_case_inputs_verify_within_the_budget")

def run_tests(workdir, target="target", keep=()):
    skips = []
    for t in TIMING_TESTS:
        if not any(t in k for k in keep): skips += ["--skip", t]
    try:
        r = sh(["cargo", "test", "--release", "--offline", "--locked", "--no-fail-fast", "--"] + skips, workdir, target=target)
    except subprocess.TimeoutExpired as e:
        return "TIMEOUT", [], "timed out after %ss: %s" % (e.timeout, e.cmd)
    out = r.stdout + r.stderr
    if "could not compile" in out:
        return "BROKEN", [], out
    failed = sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", out, re.M)))
    return ("PASS" if r.returncode == 0 else "RED"), failed, out

def missing_tests(ms):
    """The (mutant, test) pairs whose named test is not a function of the crate: a renamed or removed test would otherwise be found only by the hour-long run."""
    have = set()
    for d in ("src", "tests"):
        for root, _, files in os.walk(os.path.join(HERE, d)):
            for x in files:
                if x.endswith(".rs"):
                    with open(os.path.join(root, x)) as fh: have |= set(re.findall(r"\bfn (\w+)", fh.read()))
    return [(x[0], t) for x in ms for t in x[4] if t not in have]

def main():
    args = sys.argv[1:]
    if "--list" in args:
        for (id, f, o, n, t, w) in M: print("%-34s %-18s %s" % (id, f, w))
        return 0
    dry = "--dry-run" in args
    jobs = int(os.environ.get("MUTANT_JOBS") or min(4, max(1, (os.cpu_count() or 1) // 3)))
    if "--jobs" in args:
        k = args.index("--jobs"); jobs = int(args[k + 1]); del args[k:k + 2]
    jobs = max(1, jobs)
    part, parts = 1, 1
    if "--part" in args:
        k = args.index("--part"); part, parts = (int(v) for v in args[k + 1].split("/")); del args[k:k + 2]
        if not 1 <= part <= parts: sys.exit("--part K/N: K is 1 to N")
    ids = [a for a in args if not a.startswith("--")]
    ms = [x for x in M if not ids or x[0] in ids][part - 1::parts]
    if not ms: sys.exit("no mutant is named by %s" % " ".join(sys.argv[1:]))
    gone = missing_tests(ms)
    if gone: sys.exit("mutants that name a test the crate does not have: %s" % "; ".join("%s: %s" % x for x in gone))
    os.makedirs(SCRATCH, exist_ok=True)
    bad = []
    seq = [0]
    lock = threading.Lock()
    def fresh():
        # a NEW path per run: cargo's fingerprints include the package path, so a mutant can never be tested with another mutant's binaries
        with lock:
            seq[0] += 1
            return os.path.join(SCRATCH, "work%d" % seq[0])
    repo_view()
    if not dry: build_oracle()
    work = fresh()
    if dry:
        for (id, f, o, n, t, w) in ms:
            work = fresh()
            prepare(work)
            ok, why = apply(work, f, o, n)
            print("%-34s %s" % (id, "ok" if ok else "DOES NOT APPLY: " + why))
            if not ok: bad.append(id)
        return 1 if bad else 0
    # the control: the unmutated copy must pass entirely
    prepare(work)
    st, failed, out = run_tests(work)
    print("control (no mutation): %s %s" % (st, failed))
    if st != "PASS":
        print(out[-3000:]); return 1
    killed = survived = 0
    t0 = time.time()
    shutil.rmtree(work, ignore_errors=True)
    # Each worker has its own target directory (target, target-w1, ...); a mutant runs in a fresh copy at a new path, as in the serial run.
    # The verdicts are judged and printed below in the list's order, whatever order the runs finish in.
    free = ["target"] + ["target-w%d" % i for i in range(1, jobs)]
    def one(row):
        (id, f, o, n, tests, what) = row
        with lock: tgt = free.pop()
        try:
            work = fresh()
            prepare(work)
            ok, why = apply(work, f, o, n)
            if not ok:
                shutil.rmtree(work, ignore_errors=True)
                return ("NOAPPLY", why, None)
            st, failed, out = run_tests(work, tgt, keep=tests)
            shutil.rmtree(work, ignore_errors=True)
            return (st, failed, out)
        finally:
            with lock: free.append(tgt)
    print("workers: %d" % jobs, flush=True)
    pool = ThreadPoolExecutor(max_workers=jobs)
    futures = [pool.submit(one, row) for row in ms]
    for (id, f, o, n, tests, what), fut in zip(ms, futures):
        st, failed, out = fut.result()
        if st == "NOAPPLY":
            print("%-34s DOES NOT APPLY: %s" % (id, failed)); bad.append(id); continue
        expected_survivor = id in EXPECTED_SURVIVORS
        if st == "TIMEOUT":
            print("%-34s TIMEOUT (the suite did not finish): %s" % (id, out)); bad.append(id); continue
        if st == "BROKEN":
            print("%-34s BROKEN (does not compile): fix the mutant" % id); bad.append(id); print(out[-1500:]); continue
        if st == "PASS":
            survived += 1
            verdict = "SURVIVED (explained)" if expected_survivor else "SURVIVED (UNEXPLAINED)"
            if not expected_survivor: bad.append(id)
        else:
            killed += 1
            named = [t for t in tests if t in failed]
            if expected_survivor:
                verdict = "KILLED but expected to survive"; bad.append(id)
            elif tests and not named:
                verdict = "KILLED by other tests only (named test(s) %s did not go red)" % tests; bad.append(id)
            else:
                verdict = "KILLED"
        print("%-34s %-22s by %s   [%s]  (%ds)" % (id, verdict, failed[:4] if failed else "-", what, time.time() - t0), flush=True)
    print("\n%d mutants: %d killed, %d survived (%d explained); %d problems" % (killed + survived, killed, survived, sum(1 for x in ms if x[0] in EXPECTED_SURVIVORS and True), len(bad)))
    for id, why in EXPECTED_SURVIVORS.items():
        print("  survivor %-30s %s" % (id, why))
    pool.shutdown()
    return 1 if bad else 0

if __name__ == "__main__":
    sys.exit(main())
