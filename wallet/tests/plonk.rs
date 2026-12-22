//! Story 14.6: the wallet proves with a pinned prover (ADDITIVE; the running path is untouched and PLONK is not live). `[CANDIDATE]`: nothing clears I-9.
//!
//! The REAL `agc_prover` (built by `circuits/plonk/cmd/agc_prover/install.sh` into `target/plonk-assets/`, about 15 s the first time) proves the vector
//! cases; stand-in scripts, each hashed and pinned, play the prover that fails in each named way.
mod common;

use common::*;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use wallet::plonk::prover::{PinnedProver, PlonkProve, Pins};
use wallet::send::SendError;

fn tmp(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("agc-plonk-test-{label}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(&d).unwrap();
    // A temp directory made under a 002 umask is group-writable, which the wallet now refuses (Story 16.10): make it what `install.sh` makes under 022.
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
    d
}

/// A directory with the real keys (symlinked) and `script` as `agc_prover`, pinned by its own hash.
fn standin(label: &str, script: &str) -> (PinnedProver, PathBuf) {
    let d = tmp(label);
    std::fs::write(d.join("agc_prover"), script).unwrap();
    std::fs::set_permissions(d.join("agc_prover"), std::fs::Permissions::from_mode(0o755)).unwrap();
    for f in ["agc_payment.pk", "agc_payment.vk"] {
        std::os::unix::fs::symlink(assets().join(f), d.join(f)).unwrap();
    }
    let pins = Pins { prover: sha_hex(script.as_bytes()), ..pins() };
    (PinnedProver::at(d.clone(), pins), d)
}

fn valid() -> serde_json::Value {
    case_w("valid")
}

/// The ten public inputs of a case, in the circuit's order (`circuits/plonk/README.md`): `root, nullifier, out0, out1, epoch, city, fee, owed, ct0, ct1`, as 32-byte
/// big-endian. (The age is no longer one of them: it is a private witness, Story 24.7a.)
fn case_public_inputs(w: &serde_json::Value) -> Vec<[u8; 32]> {
    let order = ["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"];
    order
        .iter()
        .map(|k| {
            let s = w[k].as_str().unwrap_or_else(|| panic!("{k}"));
            let mut out = [0u8; 32];
            if let Some(h) = s.strip_prefix("0x") {
                for i in 0..32 {
                    out[i] = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap();
                }
            } else {
                let n: u128 = s.parse().unwrap();
                out[16..].copy_from_slice(&n.to_be_bytes());
            }
            out
        })
        .collect()
}

// ---- the real prover -------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_pinned_prover_proves_and_the_verifier_accepts_its_512_bytes_for_the_10_inputs() {
    let w = valid();
    let p = prover().prove(&witness_of(&w)).expect("the pinned prover proves a valid witness");
    assert_eq!(p.proof.len(), 512);
    assert_eq!(p.public_inputs, case_public_inputs(&w), "the 10 public inputs, in the order of circuits/plonk/README.md");
    // And once more by hand under the pinned key, so the check does not rest on the prover implementor alone.
    let vk = agc_plonk_verifier::VerifyingKey::from_bytes(&std::fs::read(assets().join("agc_payment.vk")).unwrap()).unwrap();
    assert_eq!(vk.fingerprint().iter().map(|b| format!("{b:02x}")).collect::<String>(), pins().vk, "the verifying key is pinned by its fingerprint (DW-813)");
    agc_plonk_verifier::verify(&vk, &p.proof, &p.public_inputs).expect("accepted");
}

/// Zero knowledge is on: the prover blinds, so two proofs of ONE witness are different bytes, and both verify (the property the old
/// `proofs_are_randomised_so_zero_knowledge_is_on` pinned for UltraHonk, Story 14.8).
#[test]
fn the_prover_randomises_so_two_proofs_of_one_witness_differ_and_both_verify() {
    let w = valid();
    let a = prover().prove(&witness_of(&w)).expect("first proof");
    let b = prover().prove(&witness_of(&w)).expect("second proof");
    assert_eq!(a.public_inputs, b.public_inputs, "one statement");
    assert_ne!(a.proof, b.proof, "a deterministic prover would leak that two payments are one spend");
    let vk = agc_plonk_verifier::VerifyingKey::from_bytes(&std::fs::read(assets().join("agc_payment.vk")).unwrap()).unwrap();
    for p in [&a, &b] {
        agc_plonk_verifier::verify(&vk, &p.proof, &p.public_inputs).expect("accepted");
    }
}

#[test]
fn the_pins_in_toolchain_match_the_assets_that_were_made() {
    let p = pins();
    assert_eq!(sha_hex(&std::fs::read(assets().join("agc_prover")).unwrap()), p.prover);
    assert_eq!(sha_hex(&std::fs::read(assets().join("agc_payment.pk")).unwrap()), p.pk);
    assert_eq!(sha_hex(&std::fs::read(assets().join("agc_payment.vk")).unwrap()), p.vk);
    // The Story 24.7a record the pins were taken from (`circuits/plonk/results/setup-24-7a.txt`): the new one-input circuit's keys.
    assert!(p.pk.starts_with("9649f53f") && p.pk.ends_with("fd6d") && p.vk.starts_with("f23f200e") && p.vk.ends_with("ae2f"));
}

/// Runs the REAL binary by hand and returns (status, stdout, stderr).
fn run_real(args_pk_hash: &str, stdin: &[u8]) -> (std::process::ExitStatus, Vec<u8>, Vec<u8>) {
    let a = assets();
    let mut c = Command::new(a.join("agc_prover"))
        .args(["-circuit", "one", "-pk"])
        .arg(a.join("agc_payment.pk"))
        .arg("-vk")
        .arg(a.join("agc_payment.vk"))
        .args(["-pk-sha256", args_pk_hash, "-vk-sha256", &pins().vk])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status, o.stdout, o.stderr)
}

/// Every file under `dir` (to `depth`) that contains `needle`.
fn files_containing(dir: &Path, needle: &[u8], depth: usize, hits: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(md) = std::fs::symlink_metadata(e.path()) else { continue };
        if md.is_dir() && depth > 0 {
            files_containing(&e.path(), needle, depth - 1, hits);
        } else if md.is_file() && md.len() < 64 << 20 {
            if let Ok(b) = std::fs::read(e.path()) {
                if b.windows(needle.len()).any(|w| w == needle) {
                    hits.push(e.path());
                }
            }
        }
    }
}

#[test]
fn the_prover_reads_the_witness_from_stdin_only_and_its_stderr_carries_names_never_values() {
    // DW-2285 / DW-2286: a 64-digit sentinel BELOW p (0x2a2a... < 0x3064...). Story 18.22's strict reader refuses a value at or above p as malformed (exit 22),
    // so the old 0x5a5a... no longer reached the solver; this one still parses, still does not satisfy the circuit, and is still unmistakable in a byte search.
    let sentinel = "2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a";
    // (1) a witness that parses but does not satisfy the circuit: its `sk` is the sentinel.
    let mut w = valid();
    w["sk"] = serde_json::json!(format!("0x{sentinel}"));
    let (st, out, err) = run_real(&pins().pk, &serde_json::to_vec(&w).unwrap());
    assert_eq!(st.code(), Some(23));
    assert!(out.is_empty(), "stdout is empty on failure");
    assert_eq!(String::from_utf8(err).unwrap(), "agc_prover: error: witness_unsatisfied\n");
    // (2) malformed JSON, and a malformed number, both carrying the sentinel in the offending place.
    for bad in [format!("{{\"root\":\"{sentinel}\""), format!("{{\"root\":\"0x{sentinel}zz\"}}"), {
        let mut w = valid();
        w["fee"] = serde_json::json!(format!("0xZZ{sentinel}"));
        serde_json::to_string(&w).unwrap()
    }] {
        let (st, out, err) = run_real(&pins().pk, bad.as_bytes());
        assert_eq!(st.code(), Some(22), "{bad}");
        assert!(out.is_empty());
        let err = String::from_utf8(err).unwrap();
        assert_eq!(err, "agc_prover: error: witness_malformed\n");
        assert!(!err.contains(sentinel));
    }
    // (3) an oversized witness is refused by name.
    let (st, _, err) = run_real(&pins().pk, &vec![b' '; (1 << 20) + 1]);
    assert_eq!(st.code(), Some(21));
    assert_eq!(String::from_utf8(err).unwrap(), "agc_prover: error: witness_too_large\n");
    // (4) the key is checked before the witness is read: a wrong hash needs no stdin at all.
    let (st, _, err) = run_real(&"0".repeat(64), b"");
    assert_eq!(st.code(), Some(12));
    assert_eq!(String::from_utf8(err).unwrap(), "agc_prover: error: pk_hash_mismatch\n");
}

/// A one-note world: Alice (random keys) holds one note at leaf 0 of a tree whose other leaves are empty; Bob is the payee.
struct Mini {
    h: wallet::hash::Hasher,
    alice: wallet::keys::Keys,
    bob: wallet::keys::Keys,
    note: wallet::note::Note,
    membership: wallet::send::Membership,
}

fn mini_world(amount: u64) -> Mini {
    use wallet::hash::{tag, Hasher};
    let mut h = Hasher::new().unwrap();
    let (_, alice) = wallet::keys::Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let (_, bob) = wallet::keys::Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let mut r = [0u8; 32];
    r[31] = 77;
    let note = wallet::note::Note::new(&mut h, alice.address().pk, amount, r, 3).unwrap();
    let mut zero = vec![[0u8; 32]];
    for l in 0..wallet::send::TREE_DEPTH {
        let z = zero[l];
        zero.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
    }
    let mut cur = note.commitment;
    for l in 0..wallet::send::TREE_DEPTH {
        cur = h.sponge(&[tag("AGC/v1/node"), cur, zero[l]]).unwrap();
    }
    let membership = wallet::send::Membership { root: cur, index: 0, path: zero[..wallet::send::TREE_DEPTH].to_vec() };
    let mut note = note;
    note.leaf_index = Some(0);
    Mini { h, alice, bob, note, membership }
}

#[test]
fn a_real_payment_build_leaves_no_trace_of_sk_in_any_file_and_the_payment_verifies() {
    use wallet::pair_state::Payer;
    use wallet::plonk::pay::{verify_wire, WIRE_LEN_FIRST};
    let mut w = mini_world(1_000 * 1_000_000_000);
    let sk = *w.alice.spend_key();
    let sk_hex: String = sk.iter().map(|b| format!("{b:02x}")).collect();
    assert!(sk[1..8].iter().any(|b| *b != 0), "a distinctive secret, not a small number");
    let assets_ready = assets().clone();
    let m = w.membership.clone();
    let look = move |_: &wallet::note::Note| Some(m.clone());
    let req = wallet::send::PaymentRequest { recipient: w.bob.pair_address().clone(), amount: 400 * 1_000_000_000, city: 12345, epoch: 15 };
    // A fresh payer holds no pair with Bob, so this is a FIRST payment: 751 B and the 800 B handshake trailer (D-848).
    let built = wallet::send::build_payment(&mut w.h, &w.alice, &mut Payer::new(), &[w.note.clone()], &[], &look, &req, &prover()).expect("a 1,551 B first payment is built");
    assert_eq!(built.wire.len(), WIRE_LEN_FIRST);
    let vk = agc_plonk_verifier::VerifyingKey::from_bytes(&std::fs::read(assets_ready.join("agc_payment.vk")).unwrap()).unwrap();
    verify_wire(&vk, &built.wire).expect("the node-side check accepts it");
    // The places a private witness could land: the temp directory (where the running path's scratch is), /dev/shm, /var/tmp, the working directory and the
    // assets directory. The secret is 248 random bits, as hex and as raw bytes; neither is in any file there.
    let mut hits = Vec::new();
    for d in [std::env::temp_dir(), PathBuf::from("/dev/shm"), PathBuf::from("/var/tmp"), std::env::current_dir().unwrap(), assets_ready.clone()] {
        for needle in [sk_hex.as_bytes(), &sk[1..]] {
            files_containing(&d, needle, 4, &mut hits);
        }
    }
    assert!(hits.is_empty(), "sk was found on disk: {hits:?}");
}

#[test]
fn the_witness_arrives_on_a_pipe_never_in_an_argument_or_the_environment() {
    let sentinel = "SENTINEL-9f3a7c11-witness-value";
    let obs = tmp("obs");
    let script = format!(
        "#!/bin/bash\nobs='{}'\ntr '\\0' '\\n' < /proc/$$/cmdline > \"$obs/cmdline\"\ntr '\\0' '\\n' < /proc/$$/environ > \"$obs/environ\"\nreadlink /proc/$$/fd/0 > \"$obs/fd0\"\nwc -c > \"$obs/stdin_len\"\npwd > \"$obs/cwd\"\necho \"$sentinel-leak-check\" >&2\necho 'agc_prover: error: prove_failed' >&2\nexit 24\n",
        obs.display()
    );
    let (p, dir) = standin("pipe", &script);
    let json = format!("{{\"sk\":\"{sentinel}\"}}");
    let w = wallet::plonk::prover::Witness::from_json(zeroize::Zeroizing::new(json.clone().into_bytes()));
    let e = p.prove(&w).unwrap_err();
    // The witness reached the child by stdin: byte for byte the length, and fd 0 is a pipe, not a file.
    assert_eq!(std::fs::read_to_string(obs.join("stdin_len")).unwrap().trim(), json.len().to_string());
    assert!(std::fs::read_to_string(obs.join("fd0")).unwrap().starts_with("pipe:"), "stdin is a pipe");
    // And nowhere the child could see besides it.
    for f in ["cmdline", "environ"] {
        let t = std::fs::read_to_string(obs.join(f)).unwrap();
        assert!(!t.contains(sentinel), "{f}: {t}");
    }
    let env = std::fs::read_to_string(obs.join("environ")).unwrap();
    assert!(!env.contains("HOME") && !env.contains("PATH="), "the child's environment is cleared: {env}");
    assert_eq!(std::fs::read_to_string(obs.join("cwd")).unwrap().trim(), "/");
    let args = std::fs::read_to_string(obs.join("cmdline")).unwrap();
    assert!(args.contains("-pk-sha256") && args.contains(&pins().pk), "the arguments are the keys and their hashes: {args}");
    // The prover's own stderr line, which here DOES carry the sentinel, never reaches an error the wallet shows or logs; only a name does.
    let shown = format!("{e} | {e:?}");
    assert!(!shown.contains(sentinel), "{shown}");
    assert!(matches!(e, SendError::ProverExit { ref name, code: 24 } if name == "prove_failed"), "{shown}");
    // The witness type itself never prints.
    assert!(!format!("{w:?}").contains(sentinel));
    for d in [obs, dir] {
        std::fs::remove_dir_all(d).ok();
    }
}

// ---- refusal by name -----------------------------------------------------------------------------------------------------------------------

/// A stand-in that, if it is ever started, writes a marker: the proof that a refusal came BEFORE a witness was sent.
fn marker_script(marker: &Path) -> String {
    format!("#!/bin/bash\ntouch '{}'\ncat > /dev/null\nexit 1\n", marker.display())
}

#[test]
fn a_missing_prover_is_refused_by_name() {
    let d = tmp("noprover");
    let p = PinnedProver::at(d.clone(), pins());
    let e = p.prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::ProverMissing(ref m) if m.contains("agc_prover")), "{e}");
    assert!(e.to_string().starts_with("agc_prover is missing"));
    std::fs::remove_dir_all(d).ok();
}

#[test]
fn a_prover_whose_sha256_is_not_the_pin_is_refused_by_name_and_never_started() {
    let marker = tmp("m1").join("started");
    let (_, d) = standin("badbin", &marker_script(&marker));
    let wrong = Pins { prover: "0".repeat(64), ..pins() };
    let p = PinnedProver::at(d.clone(), wrong);
    let e = p.prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::ProverHashMismatch(ref m) if m.contains("AGC_PROVER_SHA256")), "{e}");
    assert!(!marker.exists(), "the prover was started");
}

#[test]
fn a_key_that_is_missing_or_whose_hash_is_not_its_pin_is_refused_by_name_before_the_witness_is_sent() {
    for (file, which) in [("agc_payment.pk", "proving"), ("agc_payment.vk", "verifying")] {
        // missing
        let marker = tmp("m2").join("started");
        let (p, d) = standin("nokey", &marker_script(&marker));
        std::fs::remove_file(d.join(file)).unwrap();
        let e = p.prove(&witness_of(&valid())).unwrap_err();
        assert!(matches!(e, SendError::KeyMissing { which: w, .. } if w == which), "{file}: {e}");
        assert!(!marker.exists(), "the prover was started with a missing {which} key");
        // wrong bytes (a copy with one bit changed), real pins
        let marker = tmp("m3").join("started");
        let (p, d) = standin("badkey", &marker_script(&marker));
        let mut b = std::fs::read(assets().join(file)).unwrap();
        b[100] ^= 1;
        std::fs::remove_file(d.join(file)).unwrap();
        std::fs::write(d.join(file), b).unwrap();
        let e = p.prove(&witness_of(&valid())).unwrap_err();
        assert!(matches!(e, SendError::KeyHashMismatch { which: w, .. } if w == which), "{file}: {e}");
        assert!(!marker.exists(), "the prover was started with a wrong {which} key");
    }
}

#[test]
fn a_key_of_the_right_hash_but_the_wrong_circuit_is_refused_by_name() {
    // (a) A verifying key that is not the payment circuit's, pinned by its own hash: the verifier's shape checks refuse it, before the prover starts.
    let marker = tmp("m4").join("started");
    let (_, d) = standin("wrongvk", &marker_script(&marker));
    let mut vk = std::fs::read(assets().join("agc_payment.vk")).unwrap();
    vk[12] ^= 0xff; // the version / marker words: not a payment key
    std::fs::remove_file(d.join("agc_payment.vk")).unwrap();
    std::fs::write(d.join("agc_payment.vk"), &vk).unwrap();
    let wrong = Pins { vk: sha_hex(&vk), prover: sha_hex(marker_script(&marker).as_bytes()), ..pins() };
    let e = PinnedProver::at(d, wrong).prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::KeyWrongCircuit(ref m) if m.contains("verifier")), "{e}");
    assert!(!marker.exists());
    // (b) The key of a small UNRELATED circuit with its own public inputs (the oracle's toy key), pinned by its own hash,
    //     beside the real proving key: the wallet cannot tell by shape, the REAL prover can (the proving key embeds the key it was made with) and refuses
    //     by name BEFORE it reads a byte of the witness.
    let toy = repo().join("plonk-verifier/corpus/vk_toy.bin");
    let toy = std::fs::read(&toy).unwrap_or_else(|_| panic!("{} is absent: make it with the command in plonk-verifier/README.md (agc-plonk-oracle corpus)", toy.display()));
    let d2 = tmp("toyvk");
    for f in ["agc_prover", "agc_payment.pk"] {
        std::os::unix::fs::symlink(assets().join(f), d2.join(f)).unwrap();
    }
    std::fs::write(d2.join("agc_payment.vk"), &toy).unwrap();
    let e = PinnedProver::at(d2, Pins { vk: sha_hex(&toy), ..pins() }).prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::KeyWrongCircuit(ref m) if m.contains("pk_vk_mismatch")), "{e}");
    // (c) A proving key that is not a key at all, pinned by its own hash: refused by name by the prover.
    let d3 = tmp("garbagepk");
    for f in ["agc_prover", "agc_payment.vk"] {
        std::os::unix::fs::symlink(assets().join(f), d3.join(f)).unwrap();
    }
    std::fs::write(d3.join("agc_payment.pk"), vec![7u8; 4096]).unwrap();
    let e = PinnedProver::at(d3, Pins { pk: sha_hex(&[7u8; 4096]), ..pins() }).prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::KeyWrongCircuit(ref m) if m.contains("pk_unreadable")), "{e}");
}

#[test]
fn a_prover_that_exits_non_zero_is_refused_by_name_with_its_status() {
    let (p, _) = standin("exit", "#!/bin/bash\ncat > /dev/null\necho 'agc_prover: error: prove_failed' >&2\nexit 24\n");
    let e = p.prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::ProverExit { ref name, code: 24 } if name == "prove_failed"), "{e}");
    assert_eq!(e.to_string(), "agc_prover failed: prove_failed (exit status 24)");
    // Free text is not a name: it is `unnamed`, never echoed.
    let (p, _) = standin("exit2", "#!/bin/bash\ncat > /dev/null\necho 'panic: the value is 12345678' >&2\nexit 1\n");
    let e = p.prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::ProverExit { ref name, code: 1 } if name == "unnamed") && !e.to_string().contains("12345678"), "{e}");
}

#[test]
fn a_key_the_prover_reads_with_other_bytes_than_the_wallet_hashed_is_refused_as_a_hash_mismatch_naming_the_key() {
    for (name, which) in [("pk_hash_mismatch", "proving"), ("vk_hash_mismatch", "verifying")] {
        let (p, _) = standin(name, &format!("#!/bin/bash\ncat > /dev/null\necho 'agc_prover: error: {name}' >&2\nexit 12\n"));
        let e = p.prove(&witness_of(&valid())).unwrap_err();
        assert!(matches!(e, SendError::KeyHashMismatch { which: w, .. } if w == which), "{name}: {e}");
    }
}

fn reply_script(len: usize, with_inputs: usize, body_zero_bytes: usize) -> String {
    // u32 LE length, `body_zero_bytes` zero bytes, u32 LE count 10, `with_inputs` zero bytes.
    let le = |n: usize| format!("\\{:03o}\\{:03o}\\{:03o}\\{:03o}", n & 255, (n >> 8) & 255, (n >> 16) & 255, (n >> 24) & 255);
    format!(
        "#!/bin/bash\ncat > /dev/null\nprintf '{}'\nhead -c {} /dev/zero\nprintf '{}'\nhead -c {} /dev/zero\n",
        le(len),
        body_zero_bytes,
        le(10),
        with_inputs
    )
}

#[test]
fn a_prover_that_returns_a_proof_of_the_wrong_length_is_refused_by_name() {
    for n in [0usize, 511, 513, 520, 1000] {
        let (p, _) = standin("len", &reply_script(n, 320, n));
        let e = p.prove(&witness_of(&valid())).unwrap_err();
        assert!(matches!(e, SendError::ProofWrongLength { got } if got == n), "{n}: {e}");
    }
    // A short frame after a right-length proof is a malformed reply, named as such.
    let (p, _) = standin("short", &reply_script(512, 319, 512));
    assert!(matches!(p.prove(&witness_of(&valid())).unwrap_err(), SendError::ProverReplyMalformed(_)));
}

#[test]
fn a_prover_whose_proof_the_verifier_refuses_is_refused_by_name_and_never_returned() {
    // 512 zero bytes and 10 zero inputs: well framed, and the Story 14.5 verifier refuses it (flag bits 00: PointUncompressed).
    let (p, _) = standin("refused", &reply_script(512, 320, 512));
    let e = p.prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::ProofRefused(ref m) if m.contains("PointUncompressed")), "{e}");
    // The REAL prover's proof, with one bit flipped in transit by a stand-in that wraps it, is refused too: the wallet verifies what it is given.
    let w = valid();
    let good = prover().prove(&witness_of(&w)).unwrap();
    let mut reply = Vec::new();
    reply.extend_from_slice(&512u32.to_le_bytes());
    let mut proof = good.proof;
    proof[300] ^= 1;
    reply.extend_from_slice(&proof);
    reply.extend_from_slice(&10u32.to_le_bytes());
    for pi in &good.public_inputs {
        reply.extend_from_slice(pi);
    }
    let d = tmp("flipreply");
    std::fs::write(d.join("reply.bin"), &reply).unwrap();
    let script = format!("#!/bin/bash\ncat > /dev/null\ncat '{}'\n", d.join("reply.bin").display());
    let (p, _) = standin("flip", &script);
    let e = p.prove(&witness_of(&w)).unwrap_err();
    assert!(matches!(e, SendError::ProofRefused(_)), "{e}");
}

// ---- reproducible build -----------------------------------------------------------------------------------------------------------------------

#[test]
fn two_clean_builds_of_agc_prover_are_byte_identical_and_equal_the_pin() {
    let script = repo().join("circuits/plonk/cmd/agc_prover/build.sh");
    let mut sums = Vec::new();
    for i in 0..2 {
        let d = tmp(&format!("build{i}"));
        let o = Command::new("bash").arg(&script).arg(&d).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let b = std::fs::read(d.join("agc_prover")).unwrap();
        sums.push(sha_hex(&b));
        std::fs::remove_dir_all(d).ok();
    }
    assert_eq!(sums[0], sums[1], "two clean builds differ");
    assert_eq!(sums[0], pins().prover, "the build is not the pin AGC_PROVER_SHA256 (toolchain/pins.env)");
}

// ---- pins and hygiene --------------------------------------------------------------------------------------------------------------------------

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(md) = std::fs::symlink_metadata(&p) else { continue };
        if md.is_dir() {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if n != "target" && n != ".git" {
                files_under(&p, out);
            }
        } else if md.is_file() {
            out.push(p);
        }
    }
}

#[test]
fn nothing_under_the_node_workspace_imports_go_or_the_wallets_prover() {
    let node = repo().join("node");
    let mut files = Vec::new();
    files_under(&node, &mut files);
    assert!(!files.is_empty(), "no node/ to check");
    let mut bad = Vec::new();
    for f in &files {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("");
        // A Go source, a Go module or a vendored Go tree inside the node workspace.
        if ext == "go" || name == "go.mod" || name == "go.sum" {
            bad.push(format!("{}: Go in node/", f.display()));
            continue;
        }
        if !matches!(ext, "rs" | "toml" | "sh" | "py" | "proto" | "lock") {
            continue;
        }
        if let Ok(t) = std::fs::read_to_string(f) {
            // What the node MAY name (Story 14.8): the verifier crate (pure Rust, no Go), and three committed PUBLIC files read as data: the genesis verification
            // key, the vector cases and the circuit's parameter file (the genesis manifest checks the city bound against it). Text that merely says a proof
            // system's name (a manifest label) is not an import: `gnark` and `agc_plonk` are looked for as CRATES, in manifests and lockfiles.
            // Prose is not an import: a Rust file is read without its comments.
            let t = if ext == "rs" { t.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n") } else { t };
            let t = t
                .replace("agc_plonk_verifier", "")
                .replace("agc-plonk-verifier", "")
                .replace("circuits/plonk/vk/agc_payment.vk", "")
                // Story 14.8a: the second committed verification key, the two-input one, which the node compiles in and the manifest names.
                .replace("circuits/plonk/vk/agc_payment2.vk", "")
                .replace("circuits/plonk/testdata/cases.json", "")
                // Story 24.7a P7b: the two-input circuit's vector cases, a committed PUBLIC file the node's tests read as data (`include_str!`, in `wire_pair.rs`, `pair_wire_tests.rs`
                // and the story_24_7a validation tests: the same kind of read as the line above).
                .replace("circuits/plonk/testdata/cases2.json", "")
                .replace("circuits/plonk/payment/params.go", "")
                // Story 17.23 verification (DW-1209): the node's consensus register reads the two-input circuit's parameter file as data (`include_str!`, to check its constants).
                .replace("circuits/plonk/payment2/params.go", "")
                // Story 14.12: the registry of domain tags is a committed PUBLIC document the node's story_14_12 test reads as data (`include_str!`, to check the
                // tags it registers against the node's own); nothing is imported from it.
                .replace("circuits/plonk/REGISTRY.md", "");
            let manifest = matches!(ext, "toml" | "lock");
            for needle in ["agc_prover", "circuits/plonk", "wallet::plonk"] {
                if t.contains(needle) {
                    bad.push(format!("{}: names {needle}", f.display()));
                }
            }
            for needle in ["agc_plonk", "gnark"] {
                if manifest && t.contains(needle) {
                    bad.push(format!("{}: names {needle}", f.display()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "the node workspace must stay Go-free and know nothing of the wallet's prover (D-233, Story 14.6): {bad:#?}");
    // And the wallet's manifest does not name a Go bridge crate.
    let m = std::fs::read_to_string(repo().join("wallet/Cargo.toml")).unwrap();
    for bridge in ["cgo", "gnark", "go-ffi", "libloading"] {
        assert!(!m.contains(bridge), "wallet/Cargo.toml names {bridge}");
    }
}

#[test]
fn no_built_prover_key_or_srs_file_is_tracked_by_git() {
    let o = Command::new("git").args(["ls-files", "-z"]).current_dir(repo()).output().unwrap();
    assert!(o.status.success());
    let mut bad = Vec::new();
    for f in String::from_utf8(o.stdout).unwrap().split('\0').filter(|f| !f.is_empty()) {
        let name = f.rsplit('/').next().unwrap();
        let ext = name.rsplit('.').next().unwrap_or("");
        // The TWO verification keys committed (Story 14.8, DW-813; Story 14.8a, the two-input key): public data, compiled into the node and pinned by
        // their sha256. A pk, a ccs and an SRS file never are.
        let is_the_public_genesis_vk = f == "circuits/plonk/vk/agc_payment.vk" || f == "circuits/plonk/vk/agc_payment2.vk";
        let key_like = ["pk", "ccs", "srs", "dat"].contains(&ext) || (ext == "vk" && !is_the_public_genesis_vk);
        let prover_like = name == "agc_prover" || name.starts_with("agc_prover.");
        let mut elf = false;
        if prover_like || key_like {
            if let Ok(mut fh) = std::fs::File::open(repo().join(f)) {
                use std::io::Read;
                let mut m = [0u8; 4];
                elf = fh.read_exact(&mut m).is_ok() && &m == b"\x7fELF";
            }
        }
        if (prover_like && elf) || (key_like && !f.starts_with("node/") && !f.contains("testdata/") ) || name.ends_with("_g1.dat") || name.ends_with("_g2.dat") {
            bad.push(f.to_string());
        }
    }
    assert!(bad.is_empty(), "a built prover, a key or an SRS file is tracked by git: {bad:?}");
}

// ---- review patches ------------------------------------------------------------------------------------------------------------------------

struct Never;
impl PlonkProve for Never {
    fn prove(&self, _: &wallet::plonk::prover::Witness) -> Result<wallet::plonk::prover::PlonkProof, SendError> {
        panic!("the prover was called");
    }
}

fn request(w: &Mini, amount: u64) -> wallet::send::PaymentRequest {
    wallet::send::PaymentRequest { recipient: w.bob.pair_address().clone(), amount, city: 7, epoch: 15 }
}

#[test]
fn a_membership_index_with_a_bit_at_or_above_the_tree_depth_is_refused_before_the_prover_starts() {
    use wallet::pair_state::Payer;
    let mut w = mini_world(1_000 * 1_000_000_000);
    let req = request(&w, 400 * 1_000_000_000);
    // The root check folds only 40 index bits, so a set bit 40 would pass it; the circuit's 40-bit decomposition would then fail inside the prover.
    for index in [1u64 << 40, (1u64 << 40) | 5, u64::MAX] {
        let mut m = w.membership.clone();
        m.index |= index;
        let look = move |_: &wallet::note::Note| Some(m.clone());
        let e = wallet::send::build_payment(&mut w.h, &w.alice, &mut Payer::new(), &[w.note.clone()], &[], &look, &req, &Never).unwrap_err();
        assert!(matches!(e, SendError::BadMembership), "{index:#x}: {e}");
    }
}

#[test]
fn the_builder_forwards_exclude_so_an_excluded_sole_note_is_insufficient_before_proving() {
    use wallet::pair_state::Payer;
    let mut w = mini_world(1_000 * 1_000_000_000);
    let req = request(&w, 400 * 1_000_000_000);
    let m = w.membership.clone();
    let look = move |_: &wallet::note::Note| Some(m.clone());
    let e = wallet::send::build_payment(&mut w.h, &w.alice, &mut Payer::new(), &[w.note.clone()], &[w.note.pk], &look, &req, &Never).unwrap_err();
    assert!(matches!(e, SendError::Insufficient { .. }), "{e}");
}

/// A prover that returns a REAL proof with two public inputs swapped: the builder compares the proof's inputs with the statement it meant.
struct Swapper(PinnedProver);
impl PlonkProve for Swapper {
    fn prove(&self, w: &wallet::plonk::prover::Witness) -> Result<wallet::plonk::prover::PlonkProof, SendError> {
        let mut p = self.0.prove(w)?;
        p.public_inputs.swap(6, 7); // fee and owed
        Ok(p)
    }
}

#[test]
fn a_proof_whose_public_inputs_are_not_the_statement_meant_is_a_self_check_failure_and_no_wire() {
    use wallet::pair_state::Payer;
    let mut w = mini_world(1_000 * 1_000_000_000);
    let req = request(&w, 400 * 1_000_000_000);
    let m = w.membership.clone();
    let look = move |_: &wallet::note::Note| Some(m.clone());
    let e = wallet::send::build_payment(&mut w.h, &w.alice, &mut Payer::new(), &[w.note.clone()], &[], &look, &req, &Swapper(prover())).unwrap_err();
    assert!(matches!(e, SendError::SelfCheck(ref m) if m.contains("public inputs")), "{e}");
}

#[test]
fn a_child_that_never_exits_is_killed_at_the_deadline_with_a_named_error() {
    for script in ["#!/bin/bash\nexec sleep 30\n", "#!/bin/bash\nsleep 6\n"] {
        // The second form leaves a grandchild holding the pipes after the child is killed: the wallet must still return.
        let (p, _) = standin("sleeper", script);
        let p = p.with_timeout(std::time::Duration::from_millis(400));
        let t = std::time::Instant::now();
        let e = p.prove(&witness_of(&valid())).unwrap_err();
        assert!(matches!(e, SendError::ProverTimeout { secs: 0 }), "{e}");
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "took {:?}", t.elapsed());
        assert!(e.to_string().contains("killed"));
    }
}

/// The old rule put the age on the wire (two bytes between the epoch and the city) and the node derived `k` from it. Story 24.7a (D-837, D-909): the age is a PRIVATE
/// witness, so the wire carries none, and a wire's statement is a total function of its bytes alone: whatever `epoch`, `fee` and `owed` it holds are read back as they
/// are, and the one field with a bound is the city.
#[test]
fn a_wire_carries_no_age_and_its_statement_is_read_back_from_its_bytes_at_the_edges() {
    use wallet::plonk::pay::{statement_of_wire, WireRefusal, OFF_CITY, OFF_EPOCH, OFF_FEE, OFF_FLAG, OFF_OWED, WIRE_LEN};
    // The layout has no age: the city follows the epoch directly, and the wire is 751 B (it was 778 B with the age and the old note encryption).
    assert_eq!(OFF_CITY, OFF_EPOCH + 4, "no age field between the epoch and the city");
    assert_eq!(OFF_FEE, OFF_CITY + 2);
    assert_eq!(OFF_OWED, OFF_FEE + 8);
    assert_eq!(WIRE_LEN, 751);
    // A statement whose outputs are equal has no words (the wallet refuses to write it), but the READER takes bytes as they are: a zero wire parses.
    for (epoch, city, fee, owed) in [(0u32, 0u16, 0u64, 0u64), (1, 1, 1, 1), (u32::MAX, 28_413, u64::MAX, u64::MAX), (7909, 28_413, 0, u64::MAX), (7910, 0, u64::MAX, 0)] {
        let mut wire = vec![0u8; WIRE_LEN];
        wire[OFF_EPOCH..OFF_EPOCH + 4].copy_from_slice(&epoch.to_le_bytes());
        wire[OFF_CITY..OFF_CITY + 2].copy_from_slice(&city.to_le_bytes());
        wire[OFF_FEE..OFF_FEE + 8].copy_from_slice(&fee.to_le_bytes());
        wire[OFF_OWED..OFF_OWED + 8].copy_from_slice(&owed.to_le_bytes());
        assert_eq!(wire[OFF_FLAG], 0, "a repeat payment");
        let s = statement_of_wire(&wire).expect("a total function of the bytes: no panic, no refusal");
        assert_eq!((s.epoch, s.city, s.fee, s.owed), (epoch, city, fee, owed));
        assert!(s.trailer.is_none());
    }
    // The one bound is the roster: the last city is read, the first past it and the largest are refused by name.
    for city in [28_414u16, 28_415, 65_535] {
        let mut wire = vec![0u8; WIRE_LEN];
        wire[OFF_CITY..OFF_CITY + 2].copy_from_slice(&city.to_le_bytes());
        assert!(matches!(statement_of_wire(&wire), Err(WireRefusal::CityNotOnRoster { city: c, .. }) if c == u32::from(city)), "{city}");
    }
    // The table the circuit's private lookup is built from: `KTable::k` clamps past the table to its last entry, which is zero (the absorbing epoch): old notes owe everything.
    let table = wallet::view::k_table().unwrap();
    assert_eq!(table.k(65_535), 0);
    assert_eq!(table.k(0), 1u128 << 64);
}

// ---- Story 16.10: the prover that runs is the prover that was hashed; a directory another user can write is refused (DW-817, DW-823) --------------

fn script_writing(marker: &Path) -> String {
    format!("#!/bin/bash\ntouch '{}'\ncat > /dev/null\nexit 1\n", marker.display())
}

fn exec_script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// What a run of the hashed stand-in returns: its own exit (status 1), which only the original script gives.
fn assert_original_ran(r: Result<Vec<u8>, SendError>, a: &Path, b: &Path) {
    assert!(matches!(r, Err(SendError::ProverExit { code: 1, .. })), "the call returns the original's result: {r:?}");
    assert!(a.exists(), "the hashed bytes did not run (no marker A)");
    assert!(!b.exists(), "the REPLACEMENT ran (marker B)");
}

#[test]
fn story_16_10_a_binary_renamed_over_the_path_after_the_hash_does_not_run() {
    let o = tmp("swap-rename");
    let (a, b) = (o.join("marker_a"), o.join("marker_b"));
    let (p, d) = standin("swap-rename", &script_writing(&a));
    let v = p.verified().expect("the stand-in is hashed and pinned");
    exec_script(&d.join("replacement"), &script_writing(&b));
    std::fs::rename(d.join("replacement"), d.join("agc_prover")).unwrap();
    assert_eq!(std::fs::read(d.join("agc_prover")).unwrap(), script_writing(&b).into_bytes(), "the path now holds the replacement");
    assert_original_ran(v.run(&witness_of(&valid())), &a, &b);
}

#[test]
fn story_16_10_a_binary_rewritten_in_place_after_the_hash_does_not_run() {
    let o = tmp("swap-inplace");
    let (a, b) = (o.join("marker_a"), o.join("marker_b"));
    let (p, d) = standin("swap-inplace", &script_writing(&a));
    let v = p.verified().expect("hashed");
    let ino = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(d.join("agc_prover")).unwrap());
    std::fs::write(d.join("agc_prover"), script_writing(&b)).unwrap();
    assert_eq!(std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(d.join("agc_prover")).unwrap()), ino, "the same inode was rewritten");
    assert_original_ran(v.run(&witness_of(&valid())), &a, &b);
}

#[test]
fn story_16_10_a_symlink_flipped_over_the_path_after_the_hash_does_not_run() {
    let o = tmp("swap-symlink");
    let (a, b) = (o.join("marker_a"), o.join("marker_b"));
    let (p, d) = standin("swap-symlink", &script_writing(&a));
    let v = p.verified().expect("hashed");
    exec_script(&o.join("elsewhere"), &script_writing(&b));
    std::fs::remove_file(d.join("agc_prover")).unwrap();
    std::os::unix::fs::symlink(o.join("elsewhere"), d.join("agc_prover")).unwrap();
    assert_original_ran(v.run(&witness_of(&valid())), &a, &b);
}

#[test]
fn story_16_10_the_ownership_and_mode_rule_on_fabricated_owners_and_modes() {
    use wallet::plonk::prover::unsafe_reason;
    let me = 1000;
    for (owner, mode) in [(me, 0o700), (me, 0o755), (me, 0o750), (0, 0o755), (0, 0o700), (me, 0o100755)] {
        assert_eq!(unsafe_reason(owner, mode, me), None, "owner {owner} mode {mode:o} is accepted");
    }
    let why = unsafe_reason(1001, 0o755, me).expect("another non-root user's directory is refused");
    assert!(why.contains("uid 1001") && why.contains("not you") && why.contains("root"), "{why}");
    for mode in [0o777, 0o775, 0o770, 0o757, 0o707, 0o722, 0o1777, 0o40777] {
        let why = unsafe_reason(me, mode, me).unwrap_or_else(|| panic!("mode {mode:o} must be refused"));
        assert!(why.contains("group or others"), "{why}");
    }
    assert!(unsafe_reason(0, 0o777, me).is_some(), "root's own world-writable directory is refused too");
    assert!(unsafe_reason(1001, 0o777, me).unwrap().contains("uid 1001"), "the owner is named first");
    assert!(unsafe_reason(me, 0o777, me).unwrap().contains("0777"), "the mode is named");
}

#[test]
fn story_16_10_an_unsafe_directory_is_refused_by_name_before_any_key_is_read_and_the_prover_never_starts() {
    for mode in [0o777u32, 0o775, 0o757] {
        let o = tmp("unsafe");
        let marker = o.join("started");
        let (p, d) = standin("unsafe", &marker_script(&marker));
        // The key files do not exist: a refusal that came AFTER the reads would be `KeyMissing`.
        for f in ["agc_payment.pk", "agc_payment.vk"] {
            std::fs::remove_file(d.join(f)).unwrap();
        }
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(mode)).unwrap();
        let e = p.prove(&witness_of(&valid())).unwrap_err();
        assert!(matches!(e, SendError::AssetsDirUnsafe(ref m) if m.contains(&d.display().to_string()) && m.contains("group or others")), "mode {mode:o}: {e}");
        assert!(e.to_string().contains(&format!("{mode:04o}")), "{e}");
        assert!(!marker.exists(), "the prover was started from a directory others can write");
        assert!(matches!(p.check().err().unwrap(), SendError::AssetsDirUnsafe(_)), "check() applies the same rule");
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn story_16_10_a_prover_file_that_others_can_write_is_refused_by_name_and_never_started() {
    let o = tmp("unsafe-file");
    let marker = o.join("started");
    let (p, d) = standin("unsafe-file", &marker_script(&marker));
    std::fs::set_permissions(d.join("agc_prover"), std::fs::Permissions::from_mode(0o775)).unwrap();
    let e = p.prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::AssetsDirUnsafe(ref m) if m.contains("the prover file") && m.contains("agc_prover") && m.contains("0775")), "{e}");
    assert!(!marker.exists(), "the prover was started");
}

#[test]
fn story_16_10_a_0700_and_a_0755_directory_owned_by_the_user_are_accepted_and_the_stand_in_runs() {
    for mode in [0o700u32, 0o755] {
        let o = tmp("accepted");
        let marker = o.join("started");
        let (p, d) = standin("accepted", &marker_script(&marker));
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(mode)).unwrap();
        let v = p.verified().unwrap_or_else(|e| panic!("mode {mode:o}: {e}"));
        let r = v.run(&witness_of(&valid()));
        assert!(matches!(r, Err(SendError::ProverExit { code: 1, .. })), "mode {mode:o}: {r:?}");
        assert!(marker.exists(), "the stand-in did not run from a {mode:o} directory");
    }
}

#[test]
fn story_16_10_the_new_refusals_print_no_witness_byte() {
    let sentinel = "SENTINEL-16-10-d2b7e4-witness-value";
    let w = wallet::plonk::prover::Witness::from_json(zeroize::Zeroizing::new(format!("{{\"sk\":\"{sentinel}\"}}").into_bytes()));
    let o = tmp("leak");
    let marker = o.join("started");
    // an unsafe directory
    let (p, d) = standin("leak", &marker_script(&marker));
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o777)).unwrap();
    let e = p.prove(&w).unwrap_err();
    assert!(matches!(e, SendError::AssetsDirUnsafe(_)));
    let shown = format!("{e} | {e:?}");
    assert!(!shown.contains(sentinel), "{shown}");
    // no sealed copy
    let (p, _) = standin("leak2", &marker_script(&marker));
    let e = p.with_sealed_copy_fault().prove(&w).unwrap_err();
    let shown = format!("{e} | {e:?}");
    assert!(!shown.contains(sentinel), "{shown}");
    assert!(!marker.exists());
}

#[test]
fn story_16_10_when_the_sealed_copy_cannot_be_made_the_prover_is_refused_by_name_and_not_started_by_path() {
    let o = tmp("nofallback");
    let marker = o.join("started");
    let (p, _) = standin("nofallback", &marker_script(&marker));
    let p = p.with_sealed_copy_fault();
    let e = p.prove(&witness_of(&valid())).unwrap_err();
    assert!(matches!(e, SendError::SealedCopyFailed(_)), "{e}");
    assert!(e.to_string().contains("does not run a prover by path"), "{e}");
    assert!(!marker.exists(), "the prover was started by its path after the sealed copy failed");
}

#[test]
fn story_16_10_a_hash_that_is_not_the_pin_is_refused_before_a_sealed_copy_is_made() {
    // With the seam on, a mismatch must still be `ProverHashMismatch`, not `SealedCopyFailed`: the hash comes first.
    let marker = tmp("hashfirst").join("started");
    let (_, d) = standin("hashfirst", &marker_script(&marker));
    let p = PinnedProver::at(d, Pins { prover: "0".repeat(64), ..pins() }).with_sealed_copy_fault();
    assert!(matches!(p.prove(&witness_of(&valid())).unwrap_err(), SendError::ProverHashMismatch(_)));
}
