//! Story 18.21 (D-831): what the story's test files share. Test-only code (a `tests/` module): the honest corpus, the live gnark oracle (`agc-plonk-oracle
//! serve`), the generator of criterion 1 (its classes as DATA), the comparison rule, the Python reference verifier as a child process, the per-element forger
//! of criterion 2 under a KNOWN trapdoor (a TEST key: a function of a seed anyone can read, never Ignition's, never committed as a key file), and the records.
//! `[CANDIDATE]`: agreement between three verifiers is evidence about the build, not a soundness proof (I-9).
#![allow(dead_code)]

use crate::common::{hex_decode, hex_encode, Rng};

use agc_plonk_verifier::{seam, Error, Proof, Shape, VerifyingKey, POINT_OFFSETS, POINT_SLOTS, SCALAR_OFFSETS, SCALAR_SLOTS};
use ark_bn254::{Fq, Fr, G1Affine, G2Affine};
use ark_ec::{AffineRepr, CurveGroup};
use ark_ff::{BigInteger, FftField, Field, One, PrimeField, Zero};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::OnceLock;

// ---- places -----------------------------------------------------------------------------------------------------------------------------------------------

/// The repository. `AGC_REPO_ROOT` overrides it (mutants.py sets it: a mutant copy of the crate lives outside the repository, and the oracle's Go source,
/// the committed keys and `git` are the repository's).
pub fn repo_root() -> PathBuf {
    match std::env::var_os("AGC_REPO_ROOT") {
        Some(p) => PathBuf::from(p),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join(".."),
    }
}

/// The crate's own directory (README.md, reference/, mutants.py are read from here, so a mutant copy reads its own, mutated, copy).
pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Where a run writes its record. `AGC_RECORD_DIR` overrides it (mutants.py points it at its scratch, so a mutant never writes into the repository).
pub fn record_dir() -> PathBuf {
    match std::env::var_os("AGC_RECORD_DIR") {
        Some(p) => PathBuf::from(p),
        None => repo_root().join("testnet/results/story-18-21"),
    }
}

pub fn machine() -> String {
    std::env::var("AGC_SPEED_MACHINE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
        .unwrap_or_else(|| "unknown".into())
        .trim()
        .to_string()
}

/// The commit the run was made at, and whether the tree had changes (a record of a dirty tree says so).
pub fn commit() -> String {
    let rev = Command::new("git").arg("-C").arg(repo_root()).args(["rev-parse", "HEAD"]).output();
    let dirty = Command::new("git").arg("-C").arg(repo_root()).args(["status", "--porcelain", "--untracked-files=no"]).output();
    match (rev, dirty) {
        (Ok(r), Ok(d)) if r.status.success() => {
            let h = String::from_utf8_lossy(&r.stdout).trim().to_string();
            if d.stdout.is_empty() {
                h
            } else {
                format!("{h}+dirty")
            }
        }
        _ => "unknown".into(),
    }
}

/// Today's UTC date as `YYYY-MM-DD` (days-from-civil inverted; no dependency).
pub fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// A record (the run's own output, never typed by hand: R2). Always printed; WRITTEN under `record_dir()` when `AGC_WRITE_RECORDS=1` or `AGC_RECORD_DIR` is set
/// (so an ordinary CI run does not dirty the tree; the owed commands of the story set it). Returns the path when written.
pub fn write_record(name: &str, body: &str) -> Option<PathBuf> {
    println!("---- record {name} ----\n{body}\n---- end of record {name} ----");
    if std::env::var_os("AGC_WRITE_RECORDS").is_none() && std::env::var_os("AGC_RECORD_DIR").is_none() {
        println!("(not written: set AGC_WRITE_RECORDS=1 to write it under {})", record_dir().display());
        return None;
    }
    let dir = record_dir();
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    println!("record written: {}", p.display());
    Some(p)
}

/// A JSON string literal (the records are written by hand-rolled JSON: the crate takes no dependency, `tests/static_checks.rs`).
pub fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

// ---- the keys and the honest corpus ------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sh {
    One,
    Two,
}

impl Sh {
    pub fn n(self) -> usize {
        match self {
            Sh::One => 10,
            Sh::Two => 13,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Sh::One => "one",
            Sh::Two => "two",
        }
    }
    pub fn other(self) -> Sh {
        match self {
            Sh::One => Sh::Two,
            Sh::Two => Sh::One,
        }
    }
}

pub fn key_path(sh: Sh) -> PathBuf {
    repo_root().join(match sh {
        Sh::One => "circuits/plonk/vk/agc_payment.vk",
        Sh::Two => "circuits/plonk/vk/agc_payment2.vk",
    })
}

/// The two COMMITTED keys (the ones the node compiles in), each read for its shape.
pub fn committed_keys() -> (VerifyingKey, VerifyingKey) {
    let read = |sh: Sh| std::fs::read(key_path(sh)).unwrap_or_else(|e| panic!("{}: {e}", key_path(sh).display()));
    (
        VerifyingKey::from_bytes_for(Shape::OneInput, &read(Sh::One)).expect("the committed one-input key"),
        VerifyingKey::from_bytes_for(Shape::TwoInput, &read(Sh::Two)).expect("the committed two-input key"),
    )
}

#[derive(Clone, Debug)]
pub struct Material {
    pub shape: Sh,
    pub name: String,
    pub proof: Vec<u8>,
    pub inputs: Vec<[u8; 32]>,
}

pub fn words(s: &str) -> Vec<[u8; 32]> {
    if s == "-" {
        return vec![];
    }
    s.split(',').map(|h| hex_decode(h).try_into().expect("an input word is 32 bytes")).collect()
}

pub fn words_hex(w: &[[u8; 32]]) -> String {
    if w.is_empty() {
        return "-".into();
    }
    w.iter().map(|x| hex_encode(x)).collect::<Vec<_>>().join(",")
}

/// The honest proofs of the COMMITTED corpora (`corpus/corpus.txt`, `corpus2/corpus2.txt`: 8 per shape, made by gnark's prover under the pinned keys).
pub fn committed_honest() -> Vec<Material> {
    let mut out = vec![];
    for (sh, path) in [(Sh::One, crate::common::corpus_dir().join("corpus.txt")), (Sh::Two, corpus2_dir().join("corpus2.txt"))] {
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!("prerequisite missing: {} ({e}). Make it: (cd circuits/plonk && go run ./cmd/agc-plonk-oracle corpus ... / corpus2 ...); see plonk-verifier/README.md", path.display())
        });
        for l in text.lines().filter(|l| l.starts_with("honest ")) {
            let f: Vec<&str> = l.split_whitespace().collect();
            out.push(Material { shape: sh, name: format!("committed:{}", f[1]), proof: hex_decode(f[2]), inputs: words(f[3]) });
        }
    }
    out
}

pub fn corpus2_dir() -> PathBuf {
    match std::env::var_os("AGC_PLONK_CORPUS2") {
        Some(p) => PathBuf::from(p),
        None => crate_dir().join("corpus2"),
    }
}

/// The command that makes Story 18.20's honest corpus (R5: a test that needs it and does not find it names it).
pub const HONEST_COMMAND: &str = "Story 18.20's real-prover leg: AGC_HONEST_DIR=<dir> (cd circuits/plonk && go test ./... -run 'Story1820' -count=1) and \
     (cd plonk-verifier && AGC_HONEST_DIR=<dir> cargo test --release --locked --offline story_18_20_honest_proofs_of_the_domain_verify_under_the_pinned_keys) \
     (spec-18-20 T10: it writes $AGC_HONEST_DIR/honest-one.tsv and honest-two.tsv)";

/// Story 18.20's honest corpus (`$AGC_HONEST_DIR/honest-one.tsv`, `honest-two.tsv`: `name <TAB> proof hex <TAB> inputs hex,comma`), if the variable is set.
/// `Err` names what is missing. A malformed line is a panic (it is a corpus, not an input under test).
pub fn generated_honest() -> Result<(PathBuf, Vec<Material>), String> {
    let dir = std::env::var_os("AGC_HONEST_DIR").ok_or_else(|| format!("AGC_HONEST_DIR is not set. Make the corpus with {HONEST_COMMAND}"))?;
    let dir = PathBuf::from(dir);
    let mut out = vec![];
    for (sh, f) in [(Sh::One, "honest-one.tsv"), (Sh::Two, "honest-two.tsv")] {
        let p = dir.join(f);
        let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}. Make it with {HONEST_COMMAND}", p.display()))?;
        for (i, l) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#')) {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 3, "{}:{}: want name, proof, inputs separated by tabs", p.display(), i + 1);
            let m = Material { shape: sh, name: f[0].to_string(), proof: hex_decode(f[1].trim()), inputs: words(f[2].trim()) };
            assert_eq!(m.proof.len(), 512, "{}:{}: a proof is 512 B", p.display(), i + 1);
            assert_eq!(m.inputs.len(), sh.n(), "{}:{}: {} inputs", p.display(), i + 1, sh.n());
            out.push(m);
        }
    }
    Ok((dir, out))
}

// ---- the live gnark oracle ---------------------------------------------------------------------------------------------------------------------------------

/// The command that builds the oracle (R5).
pub const ORACLE_COMMAND: &str = "(cd circuits/plonk && GOFLAGS=-mod=vendor GOTOOLCHAIN=local GOPROXY=off go build -o <dir>/agc-plonk-oracle ./cmd/agc-plonk-oracle), \
     then AGC_PLONK_ORACLE=<dir>/agc-plonk-oracle; Go is ~/toolchains/go/bin/go (toolchain/pins.env)";

fn go_binary() -> PathBuf {
    if let Some(g) = std::env::var_os("AGC_GO") {
        return PathBuf::from(g);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let pinned = home.join("toolchains/go/bin/go");
    if pinned.exists() {
        pinned
    } else {
        PathBuf::from("go")
    }
}

/// `AGC_PLONK_ORACLE`, else the oracle built once per test binary from the repository's vendored tree.
pub fn oracle_binary() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        if let Some(p) = std::env::var_os("AGC_PLONK_ORACLE") {
            let p = PathBuf::from(p);
            assert!(p.exists(), "AGC_PLONK_ORACLE={} does not exist. Build it: {ORACLE_COMMAND}", p.display());
            return p;
        }
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("agc-plonk-oracle");
        let st = Command::new(go_binary())
            .current_dir(repo_root().join("circuits/plonk"))
            .env("GOFLAGS", "-mod=vendor")
            .env("GOTOOLCHAIN", "local")
            .env("GOPROXY", "off")
            .args(["build", "-o"])
            .arg(&out)
            .arg("./cmd/agc-plonk-oracle")
            .status()
            .unwrap_or_else(|e| panic!("cannot run Go ({e}): the live oracle is a prerequisite of this test. Build it: {ORACLE_COMMAND}"));
        assert!(st.success(), "building the live oracle failed. Build it by hand: {ORACLE_COMMAND}");
        out
    })
    .clone()
}

/// One `agc-plonk-oracle serve -vk FILE` child: gnark's `Verify` on demand.
pub struct Oracle {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    pub asked: u64,
}

impl Oracle {
    pub fn spawn(vk: &Path) -> Oracle {
        let mut child = Command::new(oracle_binary())
            .arg("serve")
            .arg("-vk")
            .arg(vk)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start the live oracle ({e}). Build it: {ORACLE_COMMAND}"));
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Oracle { child, stdin, stdout, asked: 0 }
    }

    /// gnark's verdict. A proof of 512 B is framed into gnark's 520 B form by the oracle; any other length goes to gnark's reader unchanged.
    pub fn accepts(&mut self, proof: &[u8], inputs: &[[u8; 32]]) -> bool {
        let p = if proof.is_empty() { "00".to_string() } else { hex_encode(proof) }; // an empty proof as one zero byte: gnark's reader refuses both
        writeln!(self.stdin, "{p} {}", words_hex(inputs)).expect("the oracle's stdin");
        self.stdin.flush().expect("flush");
        let mut line = String::new();
        self.stdout.read_line(&mut line).expect("the oracle's reply");
        self.asked += 1;
        match line.trim() {
            "1" => true,
            "0" => false,
            other => panic!("the oracle answered {other:?} (it exits on a malformed request: see its stderr)"),
        }
    }
}

impl Drop for Oracle {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---- the generator of criterion 1: its classes as DATA ----------------------------------------------------------------------------------------------------

/// The named asymmetries: Rust may refuse where gnark accepts ONLY for these (README, "What differs from gnark, on purpose", item 2, the line the doors test
/// compares with this list). `input_k_plus_r` stands for every `input_<k>_plus_r`.
pub const ASYMMETRIES: [&str; 4] = ["gnark_native_520", "input_k_plus_r", "DegenerateChallenge", "DegenerateBatch"];

/// The classes of criterion 1, in order: name, and whether a class keeps the encoding LEGAL (the codec parses it) by construction.
pub const CLASSES: [(&str, bool); 12] = [
    ("honest", true),
    ("scalar_replaced", true),
    ("point_replaced", true),
    ("point_negated", true),
    ("slots_swapped", true),
    ("slot_from_same_statement", true),
    ("slot_from_other_statement", true),
    ("input_replaced", true),
    ("other_shape_key", true),
    ("bit_flip", false),
    ("illegal_encoding", false),
    ("input_alias_and_native_form", false),
];

#[derive(Clone, Debug)]
pub struct GenCase {
    pub class: &'static str,
    /// The key the case is verified under.
    pub key: Sh,
    pub proof: Vec<u8>,
    pub inputs: Vec<[u8; 32]>,
    /// The asymmetry this case is built to reach, if gnark accepts and Rust refuses (`gnark_native_520`, `input_<k>_plus_r`).
    pub tag: Option<String>,
    pub what: String,
}

pub fn r_be() -> [u8; 32] {
    Fr::MODULUS.to_bytes_be().try_into().expect("32")
}

pub fn p_be() -> [u8; 32] {
    Fq::MODULUS.to_bytes_be().try_into().expect("32")
}

/// a + b as 256-bit big-endian; `None` on overflow.
pub fn add_be(a: &[u8; 32], b: &[u8; 32]) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    let mut carry = 0u16;
    for i in (0..32).rev() {
        let s = u16::from(a[i]) + u16::from(b[i]) + carry;
        out[i] = s as u8;
        carry = s >> 8;
    }
    (carry == 0).then_some(out)
}

pub fn fr_be(x: &Fr) -> [u8; 32] {
    x.into_bigint().to_bytes_be().try_into().expect("32")
}

pub fn fq_be(x: &Fq) -> [u8; 32] {
    x.into_bigint().to_bytes_be().try_into().expect("32")
}

fn largest(y: &Fq) -> bool {
    y.into_bigint() > Fq::MODULUS_MINUS_ONE_DIV_TWO
}

/// gnark-crypto's compressed G1 (flags 10 smaller root, 11 larger). Not for the identity.
pub fn g1_compressed(p: &G1Affine) -> [u8; 32] {
    let (x, y) = p.xy().expect("not the identity");
    let mut b = fq_be(&x);
    b[0] |= if largest(&y) { 0xc0 } else { 0x80 };
    b
}

pub fn g2_compressed(p: &G2Affine) -> [u8; 64] {
    let (x, y) = p.xy().expect("not the identity");
    let big = if y.c1.is_zero() { largest(&y.c0) } else { largest(&y.c1) };
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&fq_be(&x.c1));
    out[32..].copy_from_slice(&fq_be(&x.c0));
    out[0] |= if big { 0xc0 } else { 0x80 };
    out
}

/// A canonical scalar (< r): 32 random bytes with the top three bits cleared (< 2^253 < r).
pub fn rand_scalar_be(rng: &mut Rng) -> [u8; 32] {
    let mut b = [0u8; 32];
    rng.fill(&mut b);
    b[0] &= 0x1f;
    b
}

pub fn rand_fr(rng: &mut Rng) -> Fr {
    Fr::from(rng.next()) * Fr::from(rng.next()) + Fr::from(rng.next()) + Fr::one()
}

/// gnark's native 520 B form of a 512 B proof (a u32 6 after the batched opening's point, a u32 0 at the end).
pub fn native_520(p: &[u8]) -> Vec<u8> {
    let mut n = p[..256].to_vec();
    n.extend_from_slice(&6u32.to_be_bytes());
    n.extend_from_slice(&p[256..512]);
    n.extend_from_slice(&0u32.to_be_bytes());
    n
}

fn pick<'a>(rng: &mut Rng, v: &'a [Material]) -> &'a Material {
    &v[rng.below(v.len() as u64) as usize]
}

/// One case of `class` (an index into `CLASSES`), built from the honest set. `None` when the class cannot be built from this set (the record counts it:
/// `slot_from_same_statement` needs two honest proofs of one statement, which the committed corpora do not hold).
pub fn generate(class: usize, honest: &[Material], rng: &mut Rng) -> Option<GenCase> {
    let name = CLASSES[class].0;
    let h = pick(rng, honest).clone();
    let mut proof = h.proof.clone();
    let mut inputs = h.inputs.clone();
    let mut key = h.shape;
    let mut tag = None;
    let what: String;
    match name {
        "honest" => what = format!("{} as made", h.name),
        "scalar_replaced" => {
            let s = rng.below(7) as usize;
            let off = SCALAR_OFFSETS[s];
            proof[off..off + 32].copy_from_slice(&rand_scalar_be(rng));
            what = format!("{}: {} replaced by another canonical scalar", h.name, SCALAR_SLOTS[s]);
        }
        "point_replaced" => {
            let s = rng.below(9) as usize;
            let off = POINT_OFFSETS[s];
            let q = (G1Affine::generator() * rand_fr(rng)).into_affine();
            proof[off..off + 32].copy_from_slice(&g1_compressed(&q));
            what = format!("{}: {} replaced by another curve point", h.name, POINT_SLOTS[s]);
        }
        "point_negated" => {
            let s = rng.below(9) as usize;
            proof[POINT_OFFSETS[s]] ^= 0x40; // flags 10 <-> 11: the same x, the other root: -P
            what = format!("{}: {} negated", h.name, POINT_SLOTS[s]);
        }
        "slots_swapped" => {
            if rng.below(2) == 0 {
                let a = rng.below(9) as usize;
                let b = (a + 1 + rng.below(8) as usize) % 9;
                let (oa, ob) = (POINT_OFFSETS[a], POINT_OFFSETS[b]);
                let (x, y) = (proof[oa..oa + 32].to_vec(), proof[ob..ob + 32].to_vec());
                proof[oa..oa + 32].copy_from_slice(&y);
                proof[ob..ob + 32].copy_from_slice(&x);
                what = format!("{}: {} and {} swapped", h.name, POINT_SLOTS[a], POINT_SLOTS[b]);
            } else {
                let a = rng.below(7) as usize;
                let b = (a + 1 + rng.below(6) as usize) % 7;
                let (oa, ob) = (SCALAR_OFFSETS[a], SCALAR_OFFSETS[b]);
                let (x, y) = (proof[oa..oa + 32].to_vec(), proof[ob..ob + 32].to_vec());
                proof[oa..oa + 32].copy_from_slice(&y);
                proof[ob..ob + 32].copy_from_slice(&x);
                what = format!("{}: {} and {} swapped", h.name, SCALAR_SLOTS[a], SCALAR_SLOTS[b]);
            }
        }
        "slot_from_same_statement" | "slot_from_other_statement" => {
            let same = name == "slot_from_same_statement";
            let donors: Vec<&Material> =
                honest.iter().filter(|d| d.shape == h.shape && d.proof != h.proof && (d.inputs == h.inputs) == same).collect();
            if donors.is_empty() {
                return None;
            }
            let d = donors[rng.below(donors.len() as u64) as usize];
            let (slot, off) = if rng.below(16) < 9 {
                let s = rng.below(9) as usize;
                (POINT_SLOTS[s], POINT_OFFSETS[s])
            } else {
                let s = rng.below(7) as usize;
                (SCALAR_SLOTS[s], SCALAR_OFFSETS[s])
            };
            proof[off..off + 32].copy_from_slice(&d.proof[off..off + 32]);
            what = format!("{}: {slot} copied from {}", h.name, d.name);
        }
        "input_replaced" => {
            let k = rng.below(inputs.len() as u64) as usize;
            inputs[k] = rand_scalar_be(rng);
            what = format!("{}: input {k} replaced by another canonical value", h.name);
        }
        "other_shape_key" => {
            key = h.shape.other();
            let want = key.n();
            match rng.below(3) {
                0 => what = format!("{}: under the {} key, its own {} inputs", h.name, key.name(), inputs.len()),
                1 => {
                    inputs.resize(want, [0u8; 32]);
                    what = format!("{}: under the {} key, inputs cut or zero-padded to {want}", h.name, key.name());
                }
                _ => {
                    let src = inputs.clone();
                    inputs = (0..want).map(|i| if i < src.len() { src[i] } else { rand_scalar_be(rng) }).collect();
                    inputs.truncate(want);
                    what = format!("{}: under the {} key, inputs cut or padded with random words to {want}", h.name, key.name());
                }
            }
        }
        "bit_flip" => {
            let n = 1 + rng.below(3) as usize;
            for _ in 0..n {
                let i = rng.below(512 * 8) as usize;
                proof[i / 8] ^= 0x80 >> (i % 8);
            }
            what = format!("{}: {n} random bit(s) of the proof flipped", h.name);
        }
        "illegal_encoding" => {
            let s = rng.below(9) as usize;
            let off = POINT_OFFSETS[s];
            match rng.below(7) {
                0 => {
                    proof[off..off + 32].copy_from_slice(&[0u8; 32]);
                    proof[off] = 0x40;
                    what = format!("{}: {} the identity", h.name, POINT_SLOTS[s]);
                }
                1 => {
                    proof[off] &= 0x3f;
                    what = format!("{}: {} flags 00", h.name, POINT_SLOTS[s]);
                }
                2 => {
                    let flags = proof[off] & 0xc0;
                    let mut x: [u8; 32] = proof[off..off + 32].try_into().unwrap();
                    x[0] &= 0x3f;
                    let y = add_be(&x, &p_be()).filter(|y| y[0] & 0xc0 == 0).unwrap_or_else(p_be);
                    proof[off..off + 32].copy_from_slice(&y);
                    proof[off] |= flags;
                    what = format!("{}: {} x + p (or p)", h.name, POINT_SLOTS[s]);
                }
                3 => {
                    let t = rng.below(7) as usize;
                    let o = SCALAR_OFFSETS[t];
                    let v: [u8; 32] = proof[o..o + 32].try_into().unwrap();
                    let w = add_be(&v, &r_be()).unwrap_or_else(r_be);
                    proof[o..o + 32].copy_from_slice(&w);
                    what = format!("{}: {} + r (or r)", h.name, SCALAR_SLOTS[t]);
                }
                4 => {
                    // 0..=599 without 512: a length of exactly 512 would leave the honest proof unchanged and count it as illegal
                    let mut len = rng.below(599) as usize;
                    if len >= 512 {
                        len += 1;
                    }
                    proof.resize(len, 0);
                    what = format!("{}: cut or zero-extended to {len} B", h.name);
                }
                5 => {
                    // x with no square root of x^3 + 3, the flags kept
                    let flags = proof[off] & 0xc0;
                    let mut k = 1u64 + rng.below(1000);
                    let x = loop {
                        let x = Fq::from(k);
                        if (x.square() * x + Fq::from(3u64)).sqrt().is_none() {
                            break x;
                        }
                        k += 1;
                    };
                    proof[off..off + 32].copy_from_slice(&fq_be(&x));
                    proof[off] |= flags;
                    what = format!("{}: {} off the curve", h.name, POINT_SLOTS[s]);
                }
                _ => {
                    let k = rng.below(inputs.len() as u64) as usize;
                    inputs[k] = add_be(&inputs[k], &r_be()).unwrap_or_else(r_be);
                    inputs.truncate(inputs.len() - usize::from(rng.below(4) == 0)); // sometimes also one input short: gnark refuses, Rust refuses
                    what = format!("{}: input {k} >= r", h.name);
                    if inputs.len() == h.inputs.len() {
                        tag = Some(format!("input_{k}_plus_r"));
                    }
                }
            }
        }
        "input_alias_and_native_form" => {
            if rng.below(2) == 0 {
                proof = native_520(&h.proof);
                tag = Some("gnark_native_520".into());
                what = format!("{}: gnark's native 520 B form", h.name);
            } else {
                let k = rng.below(inputs.len() as u64) as usize;
                match add_be(&inputs[k], &r_be()) {
                    Some(v) => {
                        inputs[k] = v;
                        tag = Some(format!("input_{k}_plus_r"));
                        what = format!("{}: input {k} written as v + r", h.name);
                    }
                    None => {
                        proof = native_520(&h.proof);
                        tag = Some("gnark_native_520".into());
                        what = format!("{}: gnark's native 520 B form (v + r of input {k} does not fit)", h.name);
                    }
                }
            }
        }
        other => panic!("class {other} has no generator"),
    }
    Some(GenCase { class: name, key, proof, inputs, tag, what })
}

/// The comparison rule (tests/differential.rs:1-2, :92-114): Rust LOOSER than gnark never passes; Rust stricter only for a named asymmetry. `Ok(Some(tag))`
/// is an asymmetry reached, `Ok(None)` the same verdict.
pub fn judge(case: &GenCase, rust: &Result<(), Error>, gnark: bool) -> Result<Option<String>, String> {
    match (rust, gnark) {
        (Ok(()), true) | (Err(_), false) => Ok(None),
        (Ok(()), false) => Err("Rust ACCEPTS what gnark refuses (Rust looser: never allowed)".into()),
        (Err(e), true) => {
            if matches!(e, Error::DegenerateChallenge) {
                return Ok(Some("DegenerateChallenge".into()));
            }
            if matches!(e, Error::DegenerateBatch) {
                return Ok(Some("DegenerateBatch".into()));
            }
            match &case.tag {
                Some(t) if t == "gnark_native_520" && matches!(e, Error::ProofLength { got: 520 }) => Ok(Some(t.clone())),
                Some(t) if t.starts_with("input_") && t.ends_with("_plus_r") && matches!(e, Error::PublicInputNotCanonical { .. }) => Ok(Some("input_k_plus_r".into())),
                _ => Err(format!("gnark accepts, Rust refuses ({e}), and the case is not a named asymmetry (tag {:?})", case.tag)),
            }
        }
    }
}

/// The report of an unlisted difference (row C1-b): everything needed to replay it.
pub fn describe(seed: u64, i: u64, case: &GenCase) -> String {
    format!(
        "seed {seed} case {i} class {} key {} ({}):\n  proof {}\n  inputs {}",
        case.class,
        case.key.name(),
        case.what,
        if case.proof.is_empty() { "-".into() } else { hex_encode(&case.proof) },
        words_hex(&case.inputs)
    )
}

/// A deterministic sample of `n` built cases from the COMMITTED corpora at `seed`, every class in turn (criterion 3's 1,000 at seed 1).
pub fn sample(seed: u64, n: usize) -> Vec<GenCase> {
    let honest = committed_honest();
    let mut rng = Rng(seed.max(1));
    let mut out = vec![];
    let mut c = 0usize;
    while out.len() < n {
        if let Some(g) = generate(c % CLASSES.len(), &honest, &mut rng) {
            out.push(g);
        }
        c += 1;
        assert!(c < 100 * n + 100, "the generator builds almost nothing");
    }
    out
}

// ---- the reference verifier (criterion 3), a child process --------------------------------------------------------------------------------------------------

pub fn reference_script() -> PathBuf {
    crate_dir().join("reference/verify_ref.py")
}

pub fn python() -> String {
    std::env::var("AGC_PYTHON").unwrap_or_else(|_| "python3".into())
}

/// The reference's verdict vocabulary, applied to a Rust result: `accept`, `reject:AlgebraicRelation`, `reject:OpeningCheck`, else `reject`.
pub fn rust_verdict(r: &Result<(), Error>) -> &'static str {
    match r {
        Ok(()) => "accept",
        Err(Error::AlgebraicRelation) => "reject:AlgebraicRelation",
        Err(Error::OpeningCheck) => "reject:OpeningCheck",
        Err(_) => "reject",
    }
}

/// The same reduction of the reference's reply (its structural refusals compare as `reject` only).
pub fn normalise(reply: &str) -> String {
    match reply {
        "accept" | "reject:AlgebraicRelation" | "reject:OpeningCheck" => reply.to_string(),
        r if r == "reject" || r.starts_with("reject:") => "reject".into(),
        other => panic!("the reference answered {other:?}"),
    }
}

pub struct Reference {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    pub asked: u64,
}

impl Reference {
    pub fn spawn() -> Reference {
        let script = reference_script();
        let mut child = Command::new(python())
            .arg("-I")
            .arg(&script)
            .arg("--serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start the reference ({e}): python3 {} --serve", script.display()));
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Reference { child, stdin, stdout, asked: 0 }
    }

    fn ask(&mut self, line: &str) -> String {
        writeln!(self.stdin, "{line}").expect("the reference's stdin");
        self.stdin.flush().expect("flush");
        let mut r = String::new();
        self.stdout.read_line(&mut r).expect("the reference's reply");
        let r = r.trim().to_string();
        assert!(!r.is_empty(), "the reference died (see its stderr) on: {}", &line[..line.len().min(120)]);
        r
    }

    /// Load a key under a name, for `shape` (10 or 13 inputs). `Ok` or the reference's refusal.
    pub fn key(&mut self, id: &str, path: &Path, n_inputs: usize) -> Result<(), String> {
        let r = self.ask(&format!("key {id} {n_inputs} {}", path.display()));
        if r == "ok" {
            Ok(())
        } else {
            Err(r)
        }
    }

    pub fn verify(&mut self, id: &str, proof: &[u8], inputs: &[[u8; 32]]) -> String {
        self.asked += 1;
        let p = if proof.is_empty() { "-".to_string() } else { hex_encode(proof) };
        self.ask(&format!("verify {id} {p} {}", words_hex(inputs)))
    }
}

impl Drop for Reference {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---- the per-element forger of criterion 2, under a KNOWN trapdoor ----------------------------------------------------------------------------------------

/// What a forger who chose tau and every point knows.
pub struct Known {
    pub tau: Fr,
    pub omega: Fr,
    pub dlogs: Vec<(G1Affine, Fr)>,
}

impl Known {
    pub fn pt(&mut self, d: Fr) -> G1Affine {
        let p = (G1Affine::generator() * d).into_affine();
        self.dlogs.push((p, d));
        p
    }
    pub fn dlog(&self, p: &G1Affine) -> Fr {
        self.dlogs.iter().find(|(q, _)| q == p).map(|(_, d)| *d).expect("a point the forger does not know")
    }
}

/// A TEST setup: a key of the ONE-input shape (10 inputs) over a domain of 32, every commitment of known logarithm, `[tau]G2` from a known tau. The
/// bytes are gnark's layout (the pairing-line cache zero-filled: the verifier skips it by length). Same construction as `tests/forgery.rs:66`.
pub struct TestSetup {
    pub vkb: Vec<u8>,
    pub vk: VerifyingKey,
    pub k: Known,
    /// S0 S1 S2 Ql Qr Qm Qo Qk, in key order.
    pub key_pts: Vec<G1Affine>,
    pub inputs: Vec<[u8; 32]>,
}

pub fn test_setup(seed: u64) -> TestSetup {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let tau = Fr::from(rng.next()) * Fr::from(0x1821_0000_dead_beefu64) + Fr::from(11u64);
    let n: u64 = 32;
    let omega = Fr::get_root_of_unity(n).expect("a 32nd root");
    let mut k = Known { tau, omega, dlogs: vec![] };
    let mut b = vec![];
    b.extend_from_slice(&0u64.to_be_bytes());
    b.extend_from_slice(&1u64.to_be_bytes());
    b.extend_from_slice(&n.to_be_bytes());
    b.extend_from_slice(&fr_be(&Fr::from(n).inverse().expect("1/n")));
    b.extend_from_slice(&fr_be(&omega));
    b.extend_from_slice(&10u64.to_be_bytes());
    b.extend_from_slice(&fr_be(&Fr::from(5u64)));
    let mut key_pts = vec![];
    for _ in 0..8 {
        let d = rand_fr(&mut rng);
        let p = k.pt(d);
        key_pts.push(p);
        b.extend_from_slice(&g1_compressed(&p));
    }
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(&g1_compressed(&G1Affine::generator()));
    b.extend_from_slice(&g2_compressed(&G2Affine::generator()));
    b.extend_from_slice(&g2_compressed(&(G2Affine::generator() * tau).into_affine()));
    b.extend_from_slice(&vec![0u8; 2 * 2 * 66 * 128]);
    b.extend_from_slice(&0u32.to_be_bytes());
    let vk = VerifyingKey::from_bytes(&b).expect("the test key parses");
    let inputs = (0..10).map(|_| fr_be(&rand_fr(&mut rng))).collect();
    TestSetup { vkb: b, vk, k, key_pts, inputs }
}

/// The pairing equation evaluated on discrete logarithms: `left == tau * right` (the verifier's `pairing_check`, `verify.rs`, in the exponent).
pub fn pairing_holds(s: &TestSetup, p: &Proof) -> bool {
    let d = seam::derive(&s.vk, p, &s.inputs).expect("derive");
    let lin: Fr = d.lin_bases.iter().zip(&d.lin_scalars).map(|(b, c)| s.k.dlog(b) * *c).sum();
    let digests = [lin, s.k.dlog(&p.lro[0]), s.k.dlog(&p.lro[1]), s.k.dlog(&p.lro[2]), s.k.dlog(&s.key_pts[0]), s.k.dlog(&s.key_pts[1])];
    let folded: Fr = digests.iter().zip(&d.fold_powers).map(|(a, w)| *a * *w).sum();
    let (h1, h2) = (s.k.dlog(&p.batched_h), s.k.dlog(&p.shifted_h));
    let left = folded + d.lambda * s.k.dlog(&p.z) - (d.folded_value + d.lambda * p.shifted_claimed) + d.zeta * h1 + d.lambda * d.shifted_zeta * h2;
    let right = h1 + d.lambda * h2;
    left == s.k.tau * right
}

pub fn relation_holds(s: &TestSetup, p: &Proof) -> bool {
    seam::derive(&s.vk, p, &s.inputs).expect("derive").const_lin == p.claimed[0]
}

/// Recompute the two KZG quotients with tau, so each opening holds for ANY batching challenge: `h1 = (D - v) / (tau - zeta)`, `h2 = (Z - zu) / (tau - omega zeta)`.
pub fn open_with_tau(s: &mut TestSetup, p: &mut Proof) {
    let d = seam::derive(&s.vk, p, &s.inputs).expect("derive");
    let lin: Fr = d.lin_bases.iter().zip(&d.lin_scalars).map(|(b, c)| s.k.dlog(b) * *c).sum();
    let digests = [lin, s.k.dlog(&p.lro[0]), s.k.dlog(&p.lro[1]), s.k.dlog(&p.lro[2]), s.k.dlog(&s.key_pts[0]), s.k.dlog(&s.key_pts[1])];
    let folded: Fr = digests.iter().zip(&d.fold_powers).map(|(a, w)| *a * *w).sum();
    let h1 = (folded - d.folded_value) / (s.k.tau - d.zeta);
    let h2 = (s.k.dlog(&p.z) - p.shifted_claimed) / (s.k.tau - d.shifted_zeta);
    p.batched_h = s.k.pt(h1);
    p.shifted_h = s.k.pt(h2);
}

/// The forger's honest-looking proof: every point of known logarithm, `claimed[0]` the relation's constant term, the openings made with tau. The verifier
/// ACCEPTS it (the positive control: the harness really builds pairing-valid proofs).
pub fn forged_valid(seed: u64) -> (TestSetup, Proof) {
    let mut s = test_setup(seed);
    let mut rng = Rng(seed.wrapping_mul(31) | 1);
    let g = G1Affine::generator();
    let mut pt = |k: &mut Known| k.pt(rand_fr(&mut rng));
    let lro = [pt(&mut s.k), pt(&mut s.k), pt(&mut s.k)];
    let z = pt(&mut s.k);
    let h = [pt(&mut s.k), pt(&mut s.k), pt(&mut s.k)];
    let mut rng = Rng(seed.wrapping_mul(37) | 1);
    let mut p = Proof {
        lro,
        z,
        h,
        batched_h: g,
        claimed: [rand_fr(&mut rng), rand_fr(&mut rng), rand_fr(&mut rng), rand_fr(&mut rng), rand_fr(&mut rng), rand_fr(&mut rng)],
        shifted_h: g,
        shifted_claimed: rand_fr(&mut rng),
    };
    p.claimed[0] = seam::derive(&s.vk, &p, &s.inputs).expect("derive").const_lin;
    open_with_tau(&mut s, &mut p);
    (s, p)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// The element is made inconsistent, the openings are recomputed with tau (every pairing equation holds), the relation is NOT repaired.
    R,
    /// The relation is repaired by re-solving `claimed[0]`, the openings are left as they were.
    O,
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    /// `POINT_SLOTS` / `SCALAR_SLOTS` name.
    pub element: &'static str,
    pub point: bool,
    pub index: usize,
    pub form: Form,
    pub expect: Error,
}

/// The rows of criterion 2's table. A point slot the transcript of gamma..zeta binds (LRO, Z, H) has both forms; the two KZG quotients (`BatchedOpening.H`,
/// `ShiftedOpening.H`) have the O-form only: the relation does not read them, and with lambda hashed over both quotients a trapdoor holder cannot make a
/// changed quotient satisfy the pairing (the equation would hold for one lambda, which is a hash of the quotient itself: README, G5). `claimed[0]` has the
/// R-form only: it is the repair variable. Every other scalar has both.
pub fn rows() -> Vec<Row> {
    let mut out = vec![];
    for (i, e) in POINT_SLOTS.iter().enumerate() {
        if i < 7 {
            out.push(Row { element: e, point: true, index: i, form: Form::R, expect: Error::AlgebraicRelation });
        }
        out.push(Row { element: e, point: true, index: i, form: Form::O, expect: Error::OpeningCheck });
    }
    for (i, e) in SCALAR_SLOTS.iter().enumerate() {
        out.push(Row { element: e, point: false, index: i, form: Form::R, expect: Error::AlgebraicRelation });
        if i != 0 {
            out.push(Row { element: e, point: false, index: i, form: Form::O, expect: Error::OpeningCheck });
        }
    }
    out
}

/// One forged proof for `row`, with its two controls: (setup, proof, the pairing equation holds in the exponent, the relation holds).
pub fn forge_row(seed: u64, row: &Row) -> (TestSetup, Proof, bool, bool) {
    let (mut s, mut p) = forged_valid(seed);
    let mut rng = Rng(seed.wrapping_mul(1_000_003) ^ (row.index as u64 + 1) << 32 | 1);
    let old_claimed0 = p.claimed[0];
    // 1. the element made inconsistent with the rest
    if row.point {
        match row.index {
            0..=2 => p.lro[row.index] = s.k.pt(rand_fr(&mut rng)),
            3 => p.z = s.k.pt(rand_fr(&mut rng)),
            4..=6 => p.h[row.index - 4] = s.k.pt(rand_fr(&mut rng)),
            7 => {
                let d = s.k.dlog(&p.batched_h) + Fr::one();
                p.batched_h = s.k.pt(d);
            }
            _ => {
                let d = s.k.dlog(&p.shifted_h) + Fr::one();
                p.shifted_h = s.k.pt(d);
            }
        }
    } else {
        let delta = rand_fr(&mut rng);
        match row.index {
            0..=5 => p.claimed[row.index] += delta,
            _ => p.shifted_claimed += delta,
        }
    }
    // 2. the form
    match row.form {
        Form::R => {
            if row.point || row.index != 0 {
                p.claimed[0] = old_claimed0; // the relation is NOT repaired
            }
            open_with_tau(&mut s, &mut p);
        }
        Form::O => {
            p.claimed[0] = seam::derive(&s.vk, &p, &s.inputs).expect("derive").const_lin; // repaired; the openings stay as they were
        }
    }
    let pairing = pairing_holds(&s, &p);
    let relation = relation_holds(&s, &p);
    (s, p, pairing, relation)
}

/// The seeds every forgery row is built at.
pub const FORGERY_SEEDS: [u64; 3] = [1, 2, 3];

/// Write a test key to the test binary's scratch directory (never into the repository: it is a TEST key, not committed).
pub fn test_key_file(s: &TestSetup, seed: u64) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("story_18_21_test_key_{seed}.vk"));
    std::fs::write(&p, &s.vkb).expect("write the test key");
    p
}

// ---- the README --------------------------------------------------------------------------------------------------------------------------------------------

pub fn readme() -> String {
    let p = crate_dir().join("README.md");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The rows of the markdown table that follows the heading line starting with `heading`: each row's cells, trimmed, header and rule rows left out.
pub fn readme_table(text: &str, heading: &str) -> Vec<Vec<String>> {
    let start = text.lines().position(|l| l.starts_with(heading)).unwrap_or_else(|| panic!("README has no heading {heading:?}"));
    let mut rows = vec![];
    let mut in_table = false;
    for l in text.lines().skip(start + 1) {
        if l.starts_with('|') {
            in_table = true;
            let cells: Vec<String> = l.trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect();
            if cells.iter().all(|c| c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ')) {
                continue;
            }
            rows.push(cells);
        } else if in_table {
            break;
        } else if l.starts_with('#') {
            break;
        }
    }
    assert!(rows.len() > 1, "README: no table after {heading:?}");
    rows.remove(0); // the header row
    rows
}

/// The text between backticks in `s`, in order.
pub fn backticked(s: &str) -> Vec<String> {
    s.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

pub fn unbacktick(s: &str) -> String {
    s.trim().trim_matches('`').to_string()
}

pub fn error_name(e: &Error) -> String {
    let d = format!("{e:?}");
    d.split(|c: char| c == ' ' || c == '{' || c == '(').next().unwrap_or("").to_string()
}
