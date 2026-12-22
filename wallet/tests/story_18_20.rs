//! Story 18.20 criterion 5, the wallet leg (T10, D-831) `[CANDIDATE]`: the WALLET's own prover path proves the edge statements of the domain. At least 200
//! one-input and 50 two-input statements of the Rust generator (`circuits/plonk/vectors`, `agc-plonk-vectors gen one|two --seed N --count M`: the edge
//! statements first, then seeded random ones) go through `wallet::plonk::prover::PlonkProve::prove` of the pinned prover (`PinnedProver`: the binary and
//! keys hashed against `toolchain/pins.env`, the sealed copy executed, and every proof checked by the Rust verifier before it is returned), and then:
//!
//! * the public inputs the prover reports are the witness's own public fields;
//! * the payment's bytes are written by the wallet's own writer (`PairStatement::wire`, `PairStatement2::wire`) and checked as a node checks them
//!   (`wallet::plonk::pay::verify_wire`, `verify_wire2`) under the COMMITTED key the node compiles in (`circuits/plonk/vk/`), with the wallet's statement
//!   from the bytes equal to the proof's words. A statement the circuit proves and the NODE refuses before any proof (a city off the 28,414-city roster,
//!   two-input nullifiers not strictly ascending, a trailer hash whose preimage no wire can carry) is checked on its own terms (the proof under the
//!   committed key with its words) and its node refusal is checked BY NAME; each such kind is counted in the record;
//! * INCLUDING a payment whose fee is EXACTLY the per-byte floor (`wallet::send::fee_for_size` of its own length: 751 or 1,551 B with one input, 793 or
//!   1,593 B with two). The generator's witness carries any fee, but not the wallet's: so the first generated statement of each flag (no trailer, and the
//!   handshake) that can pay the floor is re-based to it the way the wallet builds a payment: the fee is set to `fee_for_size(len)`, the change `v1` takes
//!   the difference (the circuit's conservation rule), and the change commitment is recomputed by the wallet's own `Hasher::note` (the
//!   `plonk_corpus.rs` `at_floor` rule). If no generated statement of a flag can pay it, the committed vector case of that flag (`valid`,
//!   `handshake_trailer`) is re-based instead, and the record says which.
//!
//! The minimums (200, 50) count ONLY the statements through `PlonkProve` AND the node's wire check (`verify_wire`, `verify_wire2`); a statement checked
//! on its own terms is recorded (`kinds`, `checked`) but never counted toward them. The generator is asked for every edge statement (their number read
//! from `gen edges one|two`) and then enough seeded random ones for the minimum to be reached with a margin (`statements_to_prove` states the estimate).
//!
//! An honest statement the wallet cannot prove or that its own check refuses is a FAILURE that names it (R6: money that cannot be spent). The counts are
//! constants (R2, R4), the run writes `wallet-one.json` and `wallet-two.json` (`$AGC_RECORD_DIR`, else `testnet/results/story-18-20/`), never by hand;
//! their `accepted` is the wire-verified count. The test is `#[ignore]`d (DW-2239: it needs the built generator and the installed prover assets); a
//! missing prover, key or generator FAILS naming the command that makes it (R5). Run with `--features test-esk -- --include-ignored --test-threads=1`.
//! Nothing here is audited (I-9).
mod common;

use common::{case_w, pins, witness_of};
use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use wallet::pair::{PairOutput, TRAILER_LEN};
use wallet::plonk::pay::{one_input_len, statement_of_wire, statement_of_wire2, two_input_len, verify_wire, verify_wire2, PairStatement, PairStatement2, WireRefusal};
use wallet::plonk::prover::{Circuit, PinnedProver, PlonkProof, PlonkProve};
use wallet::send::{fee_for_size, ROSTER_SIZE};

/// Criterion 5's counts through the wallet (R2: the run FAILS below them; R4: never lowered to make a run pass).
const MIN_ONE_INPUT: usize = 200;
const MIN_TWO_INPUT: usize = 50;
/// The generator's seed when `AGC_GEN_SEED` is not set.
const DEFAULT_SEED: u64 = 1_820;
/// Proofs at a time when `AGC_WALLET_JOBS` is not set.
const DEFAULT_JOBS: usize = 2;
/// The most statements asked of the generator for one circuit while looking for enough wire-buildable ones (`statements_to_prove`); the test FAILS at it.
const GEN_CAP: usize = 20_000;
/// Wire-buildable statements wanted are the minimum plus this share (1/10), so a statement expected to be wire-buildable that the wallet's writer still
/// refuses for another named reason (checked on its own terms, `Kind::NoWire`) does not by itself drop the run below the minimum.
const WIRE_MARGIN_DIVISOR: usize = 10;

const INSTALL: &str = "circuits/plonk/cmd/agc_prover/install.sh";
const GEN_BUILD: &str = "(cd circuits/plonk/vectors && cargo build --release --locked)";

/// `circuits/plonk/REGISTRY.md` section 9's known answers of `h = H(flag || trailer)`: flag 0, and flag 1 with the vector files' 800 B handshake
/// (`(7 i + 7) mod 256`), as in `tests/plonk_corpus.rs`.
const H_FLAG_0: &str = "0x035d39663f7cbb3a470afd2d838bd2b02493b6f25157fd208cbd00463ca59592";
const H_HANDSHAKE: &str = "0x0d12d0b1db8738bfa72fdc7bd330689c0dd30686fc06e0e82362601d5516104e";

fn pattern_trailer() -> [u8; TRAILER_LEN] {
    std::array::from_fn(|i| ((i * 7 + 7) % 256) as u8)
}

// ---- the witness's fields ---------------------------------------------------------------------------------------------------------------------------

fn text_of<'a>(w: &'a Value, key: &str) -> Result<&'a str, String> {
    w[key].as_str().ok_or_else(|| format!("{key}: not a string"))
}

/// A number of the witness as the 32-byte big-endian word (decimal or 0x-hex, as the vector files write them; not reduced: an honest witness is canonical).
fn word_of(s: &str) -> Result<[u8; 32], String> {
    let mut be = [0u8; 32];
    if let Some(h) = s.strip_prefix("0x") {
        if h.is_empty() || h.len() > 64 || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("{s:?} is not a 32-byte hex number"));
        }
        let p = format!("{h:0>64}");
        for i in 0..32 {
            be[i] = u8::from_str_radix(&p[2 * i..2 * i + 2], 16).unwrap();
        }
    } else {
        if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
            return Err(format!("{s:?} is not a decimal number"));
        }
        for d in s.bytes() {
            let mut carry = u32::from(d - b'0');
            for x in be.iter_mut().rev() {
                let v = u32::from(*x) * 10 + carry;
                *x = v as u8;
                carry = v >> 8;
            }
            if carry != 0 {
                return Err(format!("{s:?} does not fit in 256 bits"));
            }
        }
    }
    Ok(be)
}

fn f32_of(w: &Value, key: &str) -> Result<[u8; 32], String> {
    word_of(text_of(w, key)?).map_err(|e| format!("{key}: {e}"))
}

fn u128_of(w: &Value, key: &str) -> Result<u128, String> {
    match &w[key] {
        Value::Number(n) => n.as_u64().map(u128::from).ok_or_else(|| format!("{key}: not an unsigned number")),
        v => v.as_str().ok_or_else(|| format!("{key}: not a number"))?.parse().map_err(|e| format!("{key}: {e}")),
    }
}

fn int_of<T: TryFrom<u128>>(w: &Value, key: &str) -> Result<T, String> {
    T::try_from(u128_of(w, key)?).map_err(|_| format!("{key}: out of the wire field's range"))
}

fn bytes_of(w: &Value, key: &str) -> Result<Vec<u8>, String> {
    let s = text_of(w, key)?;
    let h = s.strip_prefix("0x").unwrap_or(s);
    (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).map_err(|e| format!("{key}: {e}"))).collect()
}

fn set_num(w: &mut Value, key: &str, v: u128) {
    w[key] = Value::String(v.to_string());
}

fn set_field(w: &mut Value, key: &str, f: &[u8; 32]) {
    w[key] = Value::String(format!("0x{}", f.iter().map(|b| format!("{b:02x}")).collect::<String>()));
}

/// The public words a witness states, in the circuit's order.
fn public_words(w: &Value, c: Circuit) -> Result<Vec<[u8; 32]>, String> {
    let order: &[&str] = match c {
        Circuit::One => &["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"],
        Circuit::Two => &["root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"],
    };
    order.iter().map(|k| f32_of(w, k)).collect()
}

/// The trailer the hash `trailer_hash` is of, when a wire can carry it: `Ok(None)` flag 0, `Ok(Some(..))` the handshake, `Err` a hash with no known preimage.
fn trailer_of(w: &Value) -> Result<Option<[u8; TRAILER_LEN]>, String> {
    let th = f32_of(w, "trailer_hash")?;
    if th == word_of(H_FLAG_0).unwrap() {
        Ok(None)
    } else if th == word_of(H_HANDSHAKE).unwrap() {
        Ok(Some(pattern_trailer()))
    } else {
        Err("a trailer hash with no known preimage (no wire carries it)".to_string())
    }
}

fn output(w: &Value, slot: usize) -> Result<PairOutput, String> {
    Ok(PairOutput {
        commitment: f32_of(w, &format!("out{slot}"))?,
        ciphertext: bytes_of(w, &format!("cipher{slot}"))?.try_into().map_err(|_| format!("cipher{slot}: not 40 bytes"))?,
        tag: bytes_of(w, &format!("tag{slot}"))?.try_into().map_err(|_| format!("tag{slot}: not 4 bytes"))?,
    })
}

/// The wallet's statement of a one-input witness: the bytes the wire would carry, from the witness's own fields.
fn statement_one(w: &Value) -> Result<PairStatement, String> {
    Ok(PairStatement {
        root: f32_of(w, "root")?,
        nullifier: f32_of(w, "nullifier")?,
        epoch: int_of(w, "epoch")?,
        city: int_of(w, "city")?,
        fee: int_of(w, "fee")?,
        owed: int_of(w, "owed")?,
        out0: output(w, 0)?,
        out1: output(w, 1)?,
        trailer: trailer_of(w)?,
    })
}

fn statement_two(w: &Value) -> Result<PairStatement2, String> {
    Ok(PairStatement2 {
        root: f32_of(w, "root")?,
        nf_a: f32_of(w, "nf_a")?,
        nf_b: f32_of(w, "nf_b")?,
        epoch: int_of(w, "epoch")?,
        city_a: int_of(w, "city_a")?,
        owed_a: int_of(w, "owed_a")?,
        city_b: int_of(w, "city_b")?,
        owed_b: int_of(w, "owed_b")?,
        fee: int_of(w, "fee")?,
        out0: output(w, 0)?,
        out1: output(w, 1)?,
        trailer: trailer_of(w)?,
    })
}

// ---- the fee at the floor ------------------------------------------------------------------------------------------------------------------------

/// Re-base a witness to the wallet's per-byte fee floor for its own length (the `plonk_corpus.rs` `at_floor` rule): the fee is `fee_for_size(len)`, the change
/// `v1` takes the difference, and the change output is recommitted by the wallet's own hasher. `None` when this statement cannot pay the floor as a payment
/// the node accepts (a trailer no wire carries, a city off the roster, two-input nullifiers out of order, a change that does not fit, equal outputs).
fn at_floor(w: &Value, c: Circuit) -> Option<Value> {
    let first = trailer_of(w).ok()?.is_some();
    let (len, value_in, spent) = match c {
        Circuit::One => {
            if u128_of(w, "city").ok()? >= u128::from(ROSTER_SIZE) {
                return None;
            }
            (one_input_len(first), u128_of(w, "amount").ok()?, u128_of(w, "owed").ok()?)
        }
        Circuit::Two => {
            if u128_of(w, "city_a").ok()? >= u128::from(ROSTER_SIZE) || u128_of(w, "city_b").ok()? >= u128::from(ROSTER_SIZE) {
                return None;
            }
            if f32_of(w, "nf_a").ok()? >= f32_of(w, "nf_b").ok()? {
                return None;
            }
            (two_input_len(first), u128_of(w, "amount_a").ok()? + u128_of(w, "amount_b").ok()?, u128_of(w, "owed_a").ok()? + u128_of(w, "owed_b").ok()?)
        }
    };
    let floor = u128::from(fee_for_size(len));
    let change = value_in.checked_sub(spent + u128_of(w, "v0").ok()? + floor)?;
    let change64 = u64::try_from(change).ok()?;
    let mut out = w.clone();
    set_num(&mut out, "fee", floor);
    set_num(&mut out, "v1", change);
    let mut h = wallet::hash::Hasher::new().expect("the wallet's hasher");
    let epoch: u32 = int_of(w, "epoch").ok()?;
    let out1 = h.note(&f32_of(w, "pk1").ok()?, change64, &f32_of(w, "r1").ok()?, epoch).expect("the change commitment");
    if out1 == f32_of(w, "out0").ok()? {
        return None;
    }
    set_field(&mut out, "out1", &out1);
    Some(out)
}

/// The committed vector case of `circuits/plonk/testdata/cases2.json` (as `common::case_w` reads `cases.json`).
fn case2_w(name: &str) -> Value {
    let text = std::fs::read_to_string(common::repo().join("circuits/plonk/testdata/cases2.json")).expect("circuits/plonk/testdata/cases2.json");
    let v: Value = serde_json::from_str(&text).unwrap();
    v["cases"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no case {name} in cases2.json"))["w"].clone()
}

// ---- the generator, the prover, the record --------------------------------------------------------------------------------------------------------------

/// The generator binary: `AGC_GEN_BIN` when it is set, else the release build in `circuits/plonk/vectors`. The Go runners set `AGC_GEN_BIN` relative to
/// `circuits/plonk/`, so a relative path that is not a file from here is also tried under `<repo>/circuits/plonk/`.
fn gen_bin() -> PathBuf {
    let bin = match std::env::var_os("AGC_GEN_BIN").filter(|p| !p.is_empty()) {
        Some(p) => {
            let p = PathBuf::from(p);
            let under = common::repo().join("circuits/plonk").join(&p);
            if p.is_relative() && !p.is_file() && under.is_file() {
                under
            } else {
                p
            }
        }
        None => common::repo().join("circuits/plonk/vectors/target/release/agc-plonk-vectors"),
    };
    assert!(bin.is_file(), "the generator {} is missing: build it with {GEN_BUILD} (or set AGC_GEN_BIN)", bin.display());
    bin
}

fn circuit_name(c: Circuit) -> &'static str {
    match c {
        Circuit::One => "one",
        Circuit::Two => "two",
    }
}

/// The number of edge statements, read from the generator itself (`gen edges one|two`: one edge name a line on stdout, `edges: N` on stderr; both are
/// read and must agree), never a typed constant: `gen one|two` refuses a `--count` below it.
fn edge_count(c: Circuit) -> usize {
    let bin = gen_bin();
    let which = circuit_name(c);
    let command = format!("{} gen edges {which}", bin.display());
    let out = Command::new(&bin)
        .args(["gen", "edges", which])
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("could not start the generator ({e}): {command}; build it with {GEN_BUILD}"));
    assert!(out.status.success(), "{command} exited {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    let listed = String::from_utf8(out.stdout).expect("the generator writes UTF-8").lines().filter(|l| !l.trim().is_empty()).count();
    let stated = String::from_utf8_lossy(&out.stderr).lines().find_map(|l| l.trim().strip_prefix("edges: ").and_then(|n| n.trim().parse::<usize>().ok()));
    assert!(listed > 0, "{command} lists no edge statement");
    if let Some(n) = stated {
        assert_eq!(n, listed, "{command}: stderr says {n} edges, stdout lists {listed}");
    }
    listed
}

fn generate(c: Circuit, seed: u64, count: usize) -> Vec<(String, Value)> {
    let bin = gen_bin();
    let which = circuit_name(c);
    let command = format!("{} gen {which} --seed {seed} --count {count}", bin.display());
    let out = Command::new(&bin)
        .args(["gen", which, "--seed", &seed.to_string(), "--count", &count.to_string()])
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("could not start the generator ({e}): {command}; build it with {GEN_BUILD}"));
    assert!(out.status.success(), "{command} exited {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    let mut names = std::collections::BTreeSet::new();
    String::from_utf8(out.stdout)
        .expect("the generator writes UTF-8")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(n, l)| {
            let v: Value = serde_json::from_str(l).unwrap_or_else(|e| panic!("{command}, line {}: not JSON: {e}", n + 1));
            let name = v["name"].as_str().unwrap_or_else(|| panic!("{command}, line {}: no name", n + 1)).to_string();
            assert!(names.insert(name.clone()), "{command}: the name {name} twice");
            assert!(v["w"].is_object(), "{command}, line {} ({name}): no witness object", n + 1);
            (name, v["w"].clone())
        })
        .collect()
}

/// Whether a statement is expected to be written as a wire the node accepts, read from the witness alone (before any proof): a trailer hash a wire can
/// carry, two different output commitments, every city on the roster and, with two inputs, the nullifiers strictly ascending. Used only to size the
/// generator request; the minimum is enforced on the statements that actually passed `verify_wire` / `verify_wire2`.
fn wire_expected(c: Circuit, w: &Value) -> bool {
    let on_roster = |k: &str| u128_of(w, k).map(|x| x < u128::from(ROSTER_SIZE)).unwrap_or(false);
    let outs_differ = matches!((f32_of(w, "out0"), f32_of(w, "out1")), (Ok(a), Ok(b)) if a != b);
    trailer_of(w).is_ok()
        && outs_differ
        && match c {
            Circuit::One => on_roster("city"),
            Circuit::Two => on_roster("city_a") && on_roster("city_b") && matches!((f32_of(w, "nf_a"), f32_of(w, "nf_b")), (Ok(a), Ok(b)) if a < b),
        }
}

/// The generated statements to prove: every edge statement, then seeded random ones, the shortest prefix of the generator's stream (at least `min`
/// statements) in which `wire_target` statements are expected to be wire-buildable (`wire_expected`).
///
/// The estimate the request is sized on, from `circuits/plonk/vectors/src/gen.rs` (`random_one`, `random_two`, `random_trailer`): a random city is uniform
/// below 2^16, so on the 28,414-city roster with odds 28,414 / 65,536 = 0.434; the trailer is flag 0 at even odds, and flag 1 carries a RANDOM 800-byte
/// handshake whose hash no wire carries (`trailer_of`), so 0.5; two-input nullifiers are ascending at even odds. So about 0.5 x 0.434 = 0.217 of the
/// random one-input statements (one in 4.6) and 0.5 x 0.434^2 x 0.5 = 0.047 of the two-input ones (one in 21.3) are wire-buildable; the edge statements,
/// mostly built on the valid base (a roster city, flag 0), add more. The first request asks for 6 (one input) and 25 (two inputs) random statements per
/// wire statement wanted, about 30 % and 17 % over the estimate, plus the edges; if the stream still falls short, the request doubles, up to
/// `GEN_CAP`, where the test FAILS. The random statements are seeded by their index (`rng_for(seed, i)`), so a longer request is the same stream with
/// more at its end; the prefix is asked of the generator again with its own `--count` and must be that stream's head, so the record's `requested`
/// reproduces exactly what was proved.
fn statements_to_prove(c: Circuit, seed: u64, min: usize, wire_target: usize) -> (usize, usize, Vec<(String, Value)>) {
    let which = circuit_name(c);
    let edges = edge_count(c);
    let randoms_per_wire = if c == Circuit::One { 6 } else { 25 };
    let mut request = (edges + wire_target * randoms_per_wire).max(min).min(GEN_CAP);
    loop {
        let stream = generate(c, seed, request);
        assert_eq!(stream.len(), request, "{which}: asked the generator for {request} statements, got {}", stream.len());
        let head = stream.iter().take_while(|(n, _)| n.starts_with("edge:")).count();
        assert_eq!(head, edges, "{which}: the stream starts with {head} edge statements, `gen edges {which}` lists {edges}");
        let mut expected = 0usize;
        let mut prefix = None;
        for (i, (_, w)) in stream.iter().enumerate() {
            expected += usize::from(wire_expected(c, w));
            if i + 1 >= edges.max(min) && expected >= wire_target {
                prefix = Some(i + 1);
                break;
            }
        }
        if let Some(n) = prefix {
            let generated = generate(c, seed, n);
            let same = generated.len() == n && generated.iter().zip(&stream).all(|((a, x), (b, y))| a == b && x == y);
            assert!(same, "{which}: `gen {which} --seed {seed} --count {n}` is not the head of the `--count {request}` stream");
            return (n, edges, generated);
        }
        assert!(
            request < GEN_CAP,
            "{which}: {request} generated statements (seed {seed}) hold only {expected} expected to be wire-buildable, below the {wire_target} wanted for \
             the minimum {min}; the cap is {GEN_CAP} (check the generator's random statements against the estimate in `statements_to_prove`)"
        );
        request = (request * 2).min(GEN_CAP);
    }
}

/// The wallet's prover of this circuit: `AGC_PLONK_DIR` when it is set, else the test assets `install.sh` makes in `wallet/target/plonk-assets`; checked
/// (owner, mode, every hash and the key's shape) before any witness is sent.
fn prover_of(c: Circuit) -> PinnedProver {
    let p = match std::env::var_os("AGC_PLONK_DIR").filter(|d| !d.is_empty()) {
        Some(d) => PinnedProver::at(PathBuf::from(d), pins()).for_circuit(c),
        None => common::prover().for_circuit(c),
    };
    if let Err(e) = p.check() {
        panic!("the pinned prover is not usable ({e:?}): make the assets with {INSTALL} (into AGC_PLONK_DIR, or wallet/target/plonk-assets)");
    }
    p
}

fn prove_all(p: &PinnedProver, ws: &[(String, Value)], jobs: usize) -> Vec<Result<PlonkProof, String>> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Result<PlonkProof, String>>>> = Mutex::new((0..ws.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= ws.len() {
                    break;
                }
                let r = p.prove(&witness_of(&ws[i].1)).map_err(|e| format!("{e:?}"));
                results.lock().unwrap()[i] = Some(r);
            });
        }
    });
    results.into_inner().unwrap().into_iter().map(|r| r.expect("every statement was proved or refused")).collect()
}

/// How one proved statement was checked.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    /// The wallet's wire, checked as a node checks it: `verify_wire` / `verify_wire2` under the committed key.
    Wire,
    /// A city off the roster: the node's decode names it (`CityNotOnRoster`); the proof checked on its own terms.
    OffRoster,
    /// Two-input nullifiers not strictly ascending: the wallet's writer refuses it (`NullifiersNotAscending`), the node too; the proof on its own terms.
    NotAscending,
    /// A trailer hash no wire carries, or another statement the writer refuses (named): the proof on its own terms.
    NoWire,
}

fn committed_vk(c: Circuit) -> agc_plonk_verifier::VerifyingKey {
    let (file, shape, pin) = match c {
        Circuit::One => ("agc_payment.vk", agc_plonk_verifier::Shape::OneInput, pins().vk),
        Circuit::Two => ("agc_payment2.vk", agc_plonk_verifier::Shape::TwoInput, pins().vk2),
    };
    let vk = agc_plonk_verifier::VerifyingKey::from_bytes_for(shape, &std::fs::read(common::repo().join("circuits/plonk/vk").join(file)).expect("a committed key"))
        .expect("the committed key parses as its shape");
    assert_eq!(vk.fingerprint().iter().map(|b| format!("{b:02x}")).collect::<String>(), pin, "circuits/plonk/vk/{file} is not the pinned key");
    vk
}

/// Check one proof as the wallet and the node would; `Ok((kind, the wire if one was written))`, or the failure.
fn check(c: Circuit, vk: &agc_plonk_verifier::VerifyingKey, w: &Value, p: &PlonkProof) -> Result<(Kind, Option<Vec<u8>>), String> {
    let words = public_words(w, c)?;
    if p.public_inputs != words {
        return Err("the prover's public inputs are not the witness's public fields".into());
    }
    let own_terms = || agc_plonk_verifier::verify(vk, &p.proof, &words).map_err(|e| format!("its proof is refused on its own terms under the committed key: {e:?}"));
    let wire = match c {
        Circuit::One => match statement_one(w) {
            Err(why) => Err(why),
            Ok(s) => s.wire(&p.proof).map_err(|e| e.to_string()),
        },
        Circuit::Two => match statement_two(w) {
            Err(why) => Err(why),
            Ok(s) => match s.wire(&p.proof) {
                Err(wallet::plonk::pay::PairPayError::NullifiersNotAscending) => {
                    own_terms()?;
                    return Ok((Kind::NotAscending, None));
                }
                r => r.map_err(|e| e.to_string()),
            },
        },
    };
    let wire = match wire {
        Ok(wire) => wire,
        Err(why) => {
            own_terms()?;
            // Story 18.20 review (second pass): a statement the witness says is wire-buildable (a carried trailer, distinct outputs, roster cities,
            // ascending nullifiers) that the writer still refuses is an honest payment the wallet cannot send: a finding, never a NoWire.
            if wire_expected(c, w) {
                return Err(format!("a wire-buildable statement is refused by the wallet's writer: {why}"));
            }
            eprintln!("  no wire ({why}): checked on its own terms");
            return Ok((Kind::NoWire, None));
        }
    };
    let read = match c {
        Circuit::One => statement_of_wire(&wire).map(|s| s.words().map(|a| a.to_vec())),
        Circuit::Two => statement_of_wire2(&wire).map(|s| s.words().map(|a| a.to_vec())),
    };
    match read {
        Err(WireRefusal::CityNotOnRoster { .. }) => {
            own_terms()?;
            let node = match c {
                Circuit::One => verify_wire(vk, &wire).map(|_| ()),
                Circuit::Two => verify_wire2(vk, &wire).map(|_| ()),
            };
            if !matches!(node, Err(WireRefusal::CityNotOnRoster { .. })) {
                return Err(format!("a city off the roster is not refused by name by the node's check: {node:?}"));
            }
            Ok((Kind::OffRoster, Some(wire)))
        }
        Err(e) => Err(format!("the wallet's reader refuses its own wire: {e}")),
        Ok(Err(e)) => Err(format!("the wallet's statement from the bytes has no words: {e}")),
        Ok(Ok(read_words)) => {
            if read_words != words {
                return Err("the wallet's statement from the bytes is not the statement proved".into());
            }
            let node = match c {
                Circuit::One => verify_wire(vk, &wire).map(|_| ()),
                Circuit::Two => verify_wire2(vk, &wire).map(|_| ()),
            };
            node.map_err(|e| format!("FINDING (R6): the honest payment is refused as a node checks it: {e}"))?;
            Ok((Kind::Wire, Some(wire)))
        }
    }
}

fn record_dir() -> PathBuf {
    let dir = match std::env::var_os("AGC_RECORD_DIR") {
        Some(p) => PathBuf::from(p),
        None => common::repo().join("testnet/results/story-18-20"),
    };
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("the record directory {}: {e}", dir.display()));
    dir
}

fn commit() -> String {
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(common::repo())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|c| c.len() == 40)
        .unwrap_or_else(|| "unknown".to_string())
}

fn machine() -> Value {
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").map(|h| h.trim().to_string()).unwrap_or_else(|_| "unknown".to_string());
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|t| t.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string()))
        .unwrap_or_else(|| "unknown".to_string());
    serde_json::json!({ "hostname": host, "cpu": cpu })
}

fn run(c: Circuit, min: usize, seed: u64, jobs: usize, failures: &mut Vec<String>) {
    let started = Instant::now();
    let which = if c == Circuit::One { "one" } else { "two" };
    let p = prover_of(c);
    let vk = committed_vk(c);
    let wire_target = min + min.div_ceil(WIRE_MARGIN_DIVISOR);
    let (requested, edges, generated) = statements_to_prove(c, seed, min, wire_target);
    let wire_expected_n = generated.iter().filter(|(_, w)| wire_expected(c, w)).count();

    // The fee at the floor, one statement per flag: the first generated statement that can pay it, else the committed vector case of that flag.
    let mut floors: Vec<(String, Value, &str)> = vec![];
    for (first, fallback) in [(false, "valid"), (true, "handshake_trailer")] {
        let of_flag = |w: &Value| trailer_of(w).map(|t| t.is_some() == first).unwrap_or(false);
        let picked = generated.iter().filter(|(_, w)| of_flag(w)).find_map(|(n, w)| at_floor(w, c).map(|f| (format!("floor:{n}"), f, "generated")));
        let picked = picked.unwrap_or_else(|| {
            let w = if c == Circuit::One { case_w(fallback) } else { case2_w(fallback) };
            let f = at_floor(&w, c).unwrap_or_else(|| panic!("{which}: the committed vector case {fallback} cannot pay the fee floor"));
            (format!("floor:case:{fallback}"), f, "committed vector case")
        });
        floors.push(picked);
    }

    let all: Vec<(String, Value)> = generated.iter().cloned().chain(floors.iter().map(|(n, w, _)| (n.clone(), w.clone()))).collect();
    let proved = prove_all(&p, &all, jobs);
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    // `checked`: generated statements proved and checked, on the wire or on their own terms; `wire_verified`: those through `PlonkProve` AND
    // `verify_wire` / `verify_wire2` (Kind::Wire), the only ones criterion 5's minimum counts (T10).
    let mut checked = 0usize;
    let mut wire_verified = 0usize;
    let mut floor_rows = vec![];
    for (i, ((name, w), r)) in all.iter().zip(&proved).enumerate() {
        let is_floor = i >= generated.len();
        let outcome = match r {
            Err(e) => Err(format!("FINDING (R6): the wallet's prover REFUSES an honest statement: {e}")),
            Ok(proof) => check(c, &vk, w, proof),
        };
        match outcome {
            Err(e) => failures.push(format!("{which} {name}: {e}")),
            Ok((kind, wire)) => {
                *kinds.entry(format!("{kind:?}")).or_default() += 1;
                if !is_floor {
                    checked += 1;
                    wire_verified += usize::from(kind == Kind::Wire);
                    continue;
                }
                // The floor statement must be a payment the node accepts, carrying exactly the floor of its own length.
                match (kind, wire) {
                    (Kind::Wire, Some(wire)) => {
                        let fee_at = if c == Circuit::One { wallet::plonk::pay::OFF_FEE } else { wallet::plonk::pay::OFF2_FEE };
                        let fee = u64::from_le_bytes(wire[fee_at..fee_at + 8].try_into().unwrap());
                        if fee != fee_for_size(wire.len()) {
                            failures.push(format!("{which} {name}: the fee {fee} is not the floor {} of a {} B payment", fee_for_size(wire.len()), wire.len()));
                        }
                        let source = floors[i - generated.len()].2;
                        floor_rows.push(serde_json::json!({ "name": name, "source": source, "length": wire.len(), "fee": fee }));
                    }
                    (k, _) => failures.push(format!("{which} {name}: the fee-at-floor payment was checked as {k:?}, not as a wire the node accepts")),
                }
            }
        }
    }
    let seconds = started.elapsed().as_secs_f64();
    let record = serde_json::json!({
        "story": "18.20",
        "test": "story_18_20_the_wallets_prover_proves_the_edge_statements",
        "circuit": which,
        "seed": seed,
        "requested": requested,
        "minimum": min,
        "count": generated.len(),
        "edges": edges,
        "accepted": wire_verified,
        "wire_verified": wire_verified,
        "wire_expected": wire_expected_n,
        "checked": checked,
        "kinds": kinds,
        "fee_at_floor": floor_rows,
        "agc_prover_pin": pins().prover,
        "zk": "statistical",
        "jobs": jobs,
        "commit": commit(),
        "machine": machine(),
        "seconds": (seconds * 10.0).round() / 10.0,
    });
    let path = record_dir().join(format!("wallet-{which}.json"));
    std::fs::write(&path, serde_json::to_string_pretty(&record).unwrap() + "\n").unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    println!(
        "{which}: {} generated ({edges} edges), {checked} checked, {wire_verified} wire-verified ({wire_expected_n} expected), the floor {}; {seconds:.1} s; record {}",
        generated.len(),
        floor_rows.len(),
        path.display()
    );
    if generated.len() < min {
        failures.push(format!("{which}: the generator gave {} statements, the criterion fixes at least {min} (R2)", generated.len()));
    }
    if wire_verified < min {
        failures.push(format!(
            "{which}: {wire_verified} statements through PlonkProve and the node's wire check (verify_wire), the criterion fixes at least {min} (R2); \
             {} more were checked only on their own terms",
            checked - wire_verified
        ));
    }
    if floor_rows.len() != 2 {
        failures.push(format!("{which}: {} fee-at-floor payments accepted, want one of each flag", floor_rows.len()));
    }
}

#[test]
#[ignore = "DW-2239: needs the built generator and the installed prover assets; run with --include-ignored (the owed row; check.sh does not run it)"]
fn story_18_20_the_wallets_prover_proves_the_edge_statements() {
    let seed: u64 = match std::env::var("AGC_GEN_SEED") {
        Ok(s) => s.parse().unwrap_or_else(|e| panic!("AGC_GEN_SEED={s}: {e}")),
        Err(_) => DEFAULT_SEED,
    };
    let jobs: usize = match std::env::var("AGC_WALLET_JOBS") {
        Ok(s) => s.parse::<usize>().unwrap_or_else(|e| panic!("AGC_WALLET_JOBS={s}: {e}")).max(1),
        Err(_) => DEFAULT_JOBS,
    };
    let mut failures = vec![];
    run(Circuit::One, MIN_ONE_INPUT, seed, jobs, &mut failures);
    run(Circuit::Two, MIN_TWO_INPUT, seed, jobs, &mut failures);
    assert!(failures.is_empty(), "{} failure(s):\n  {}", failures.len(), failures.join("\n  "));
}
