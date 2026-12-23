//! Story 18.20 criterion 5, the real-prover leg (T10, D-831) `[CANDIDATE]`: every payment an honest wallet can make PROVES. At least 2,000 one-input and
//! 500 two-input statements of the Rust generator (`circuits/plonk/vectors`, `agc-plonk-vectors gen one|two --seed N --count M`: the edge statements
//! first, then seeded random ones) are proved by the INSTALLED `agc_prover` (`$AGC_PLONK_DIR`, default `~/.agc-plonk`; the binary held to
//! `AGC_PROVER_SHA256` and the keys to their pins BEFORE anything runs), in its statistical zero-knowledge mode, and every proof is then:
//!
//! * accepted by the Rust verifier under the COMMITTED keys (`circuits/plonk/vk/agc_payment.vk`, `agc_payment2.vk`, the two the node compiles in, held to
//!   `PLONK_VK_SHA256` and `PLONK2_VK_SHA256`), with the public inputs the prover reports equal to the witness's own public fields;
//! * accepted by gnark's own, unpatched `Verify` (`agc-plonk-oracle verify`, run through `go` from the repository's tree), line by line;
//! * and only then kept in `$AGC_HONEST_DIR/honest-one.tsv` and `honest-two.tsv` (`name<TAB>proof as 1,024 hex<TAB>words joined by commas`; the directory
//!   defaults to a fresh one under the system temp dir, outside the repository, and is printed; NEVER committed: it is the honest corpus Story 18.21 reads,
//!   so it holds only proofs BOTH verifiers accepted). Any other proof the prover made goes to `refused-one.tsv` / `refused-two.tsv` beside it, is judged
//!   by gnark too, and is a failure.
//!
//! An honest statement refused ANYWHERE (the prover, the Rust verifier, gnark) is a FAILURE that names it: it is money that cannot be spent (R6). The counts
//! are constants (R2, R4): a run below them FAILS, and the run writes its own record (`honest-one.json`, `honest-two.json` in `$AGC_RECORD_DIR`, else
//! `testnet/results/story-18-20/`: seed, count, accepted, commit, machine, seconds), never typed by hand. A missing prover, key, generator or Go FAILS naming
//! the command that makes it (R5). Because it needs those outside assets a bare `cargo test` does not run it (`#[ignore]`, DW-2239): `check.sh` and the
//! owed row run it with `--include-ignored`. Nothing here shows a circuit sound (I-9).

mod common;
use common::{hex_decode, hex_encode};

use agc_plonk_verifier::{verify, Shape, VerifyingKey};
use ark_bn254::Fr;
use ark_ff::{BigInteger, PrimeField};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// Criterion 5's counts through the real prover (R2: the run FAILS below them; R4: never lowered to make a run pass).
const MIN_ONE_INPUT: usize = 2_000;
const MIN_TWO_INPUT: usize = 500;
/// The generator's seed when `AGC_GEN_SEED` is not set.
const DEFAULT_SEED: u64 = 1_820;
/// Prover processes at a time when `AGC_HONEST_JOBS` is not set (each one is itself parallel).
const DEFAULT_JOBS: usize = 3;

const INSTALL: &str = "circuits/plonk/cmd/agc_prover/install.sh";
const GEN_BUILD: &str = "(cd circuits/plonk/vectors && cargo build --release --locked)";

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)
}

/// A pin of toolchain/pins.env.
fn pin(key: &str) -> String {
    let text = std::fs::read_to_string(repo("toolchain/pins.env")).expect("toolchain/pins.env");
    text.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).unwrap_or_else(|| panic!("{key} in toolchain/pins.env")).trim().to_ascii_lowercase()
}

fn sha_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex_encode(&Sha256::digest(b))
}

/// sha256 of an installed asset; a missing one FAILS naming the script that makes it (R5).
fn sum_of(path: &Path) -> String {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("prerequisite missing: {} ({e}); make it with {INSTALL} (AGC_PLONK_DIR, default ~/.agc-plonk)", path.display()));
    sha_hex(&b)
}

// ---- a small JSON reader (this crate has no JSON dependency, and adds none): enough for one generator line ---------------------------------------------

#[derive(Debug)]
enum J {
    Str(String),
    Num(String),
    /// An array; its items are read (and checked to be JSON) and not kept: the prover reads them from the witness's own bytes.
    Arr,
    /// Members with the byte range of each value in the line (the witness is handed to the prover as its own bytes).
    Obj(Vec<(String, J, std::ops::Range<usize>)>),
    Lit,
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\r' | b'\n') {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' at byte {}", c as char, self.i))
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.eat(b'"')?;
        let mut out = String::new();
        loop {
            let c = *self.b.get(self.i).ok_or("an unterminated string")?;
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or("an unterminated escape")?;
                    self.i += 1;
                    match e {
                        b'"' | b'\\' | b'/' => out.push(e as char),
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'u' => {
                            let h = std::str::from_utf8(self.b.get(self.i..self.i + 4).ok_or("a short \\u escape")?).map_err(|e| e.to_string())?;
                            out.push(char::from_u32(u32::from_str_radix(h, 16).map_err(|e| e.to_string())?).unwrap_or('?'));
                            self.i += 4;
                        }
                        _ => return Err(format!("an unknown escape at byte {}", self.i)),
                    }
                }
                _ => {
                    // multi-byte UTF-8 is copied byte for byte
                    let start = self.i - 1;
                    let mut end = self.i;
                    while end < self.b.len() && (self.b[end] & 0xC0) == 0x80 {
                        end += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.b[start..end]).map_err(|e| e.to_string())?);
                    self.i = end;
                }
            }
        }
    }
    fn value(&mut self) -> Result<(J, std::ops::Range<usize>), String> {
        self.ws();
        let start = self.i;
        let v = match self.b.get(self.i).ok_or("an unexpected end")? {
            b'"' => J::Str(self.string()?),
            b'[' => {
                self.i += 1;
                let mut items = vec![];
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                } else {
                    loop {
                        items.push(self.value()?.0);
                        self.ws();
                        match self.b.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err(format!("expected ',' or ']' at byte {}", self.i)),
                        }
                    }
                }
                drop(items);
                J::Arr
            }
            b'{' => {
                self.i += 1;
                let mut members = vec![];
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                } else {
                    loop {
                        let k = self.string()?;
                        self.eat(b':')?;
                        let (v, r) = self.value()?;
                        members.push((k, v, r));
                        self.ws();
                        match self.b.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err(format!("expected ',' or '}}' at byte {}", self.i)),
                        }
                    }
                }
                J::Obj(members)
            }
            c if c.is_ascii_digit() || *c == b'-' => {
                while self.i < self.b.len() && (self.b[self.i].is_ascii_alphanumeric() || matches!(self.b[self.i], b'-' | b'+' | b'.')) {
                    self.i += 1;
                }
                J::Num(String::from_utf8_lossy(&self.b[start..self.i]).into_owned())
            }
            _ => {
                for lit in ["true", "false", "null"] {
                    if self.b[self.i..].starts_with(lit.as_bytes()) {
                        self.i += lit.len();
                        return Ok((J::Lit, start..self.i));
                    }
                }
                return Err(format!("an unexpected byte at {}", self.i));
            }
        };
        Ok((v, start..self.i))
    }
}

fn parse_line(line: &str) -> Result<J, String> {
    let mut r = Reader { b: line.as_bytes(), i: 0 };
    let (v, _) = r.value()?;
    r.ws();
    if r.i != r.b.len() {
        return Err(format!("trailing bytes at {}", r.i));
    }
    Ok(v)
}

fn member<'a>(o: &'a J, key: &str) -> Option<(&'a J, std::ops::Range<usize>)> {
    match o {
        J::Obj(m) => m.iter().find(|(k, _, _)| k == key).map(|(_, v, r)| (v, r.clone())),
        _ => None,
    }
}

/// A number of the witness (decimal, or 0x-hex, as the vector files write them) as the 32-byte big-endian word gnark puts in the statement: reduced mod r,
/// as `frontend.NewWitness` reduces it.
fn word_of(s: &str) -> Result<[u8; 32], String> {
    let mut be = [0u8; 32];
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if h.is_empty() || h.len() > 64 || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("{s:?} is not a 32-byte hex number"));
        }
        let padded = format!("{h:0>64}");
        be.copy_from_slice(&hex_decode(&padded));
    } else {
        if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
            return Err(format!("{s:?} is not a decimal number"));
        }
        for d in s.bytes() {
            // be = be * 10 + d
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
    let reduced = Fr::from_be_bytes_mod_order(&be).into_bigint().to_bytes_be();
    let mut out = [0u8; 32];
    out.copy_from_slice(&reduced);
    Ok(out)
}

// ---- the two circuits ------------------------------------------------------------------------------------------------------------------------------------

struct Circuit {
    name: &'static str,
    stem: &'static str,
    pk_pin: &'static str,
    vk_pin: &'static str,
    shape: Shape,
    public: &'static [&'static str],
    min: usize,
}

const ONE: Circuit = Circuit {
    name: "one",
    stem: "agc_payment",
    pk_pin: "PLONK_PK_SHA256",
    vk_pin: "PLONK_VK_SHA256",
    shape: Shape::OneInput,
    public: &["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"],
    min: MIN_ONE_INPUT,
};

const TWO: Circuit = Circuit {
    name: "two",
    stem: "agc_payment2",
    pk_pin: "PLONK2_PK_SHA256",
    vk_pin: "PLONK2_VK_SHA256",
    shape: Shape::TwoInput,
    public: &["root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"],
    min: MIN_TWO_INPUT,
};

/// One generated statement: its name, the witness object's own bytes (what the prover reads), and the public words the witness states.
struct Statement {
    name: String,
    witness: String,
    words: Vec<[u8; 32]>,
}

fn generator() -> PathBuf {
    let bin = match std::env::var_os("AGC_GEN_BIN") {
        // The Go command sets AGC_GEN_BIN relative to circuits/plonk (e.g. vectors/target/release/agc-plonk-vectors); this test runs in plonk-verifier/.
        Some(p) => {
            let p = PathBuf::from(p);
            if p.is_relative() && !p.is_file() { repo("circuits/plonk").join(&p) } else { p }
        }
        None => repo("circuits/plonk/vectors/target/release/agc-plonk-vectors"),
    };
    assert!(bin.is_file(), "the generator {} is missing: build it with {GEN_BUILD} (or set AGC_GEN_BIN)", bin.display());
    bin
}

/// `agc-plonk-vectors gen <circuit> --seed S --count N`: one `{"name": ..., "w": {...}}` per line, the edges first.
fn generate(c: &Circuit, seed: u64, count: usize) -> Vec<Statement> {
    let bin = generator();
    let command = format!("{} gen {} --seed {seed} --count {count}", bin.display(), c.name);
    let out = Command::new(&bin)
        .args(["gen", c.name, "--seed", &seed.to_string(), "--count", &count.to_string()])
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("could not start the generator ({e}): {command}; build it with {GEN_BUILD}"));
    assert!(out.status.success(), "{command} exited {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).expect("the generator writes UTF-8");
    let mut seen = BTreeSet::new();
    let mut statements = vec![];
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let at = || format!("{command}, line {}", n + 1);
        let v = parse_line(line).unwrap_or_else(|e| panic!("{}: not one JSON object: {e}", at()));
        let name = match member(&v, "name") {
            Some((J::Str(s), _)) => s.clone(),
            _ => panic!("{}: no \"name\" string", at()),
        };
        assert!(!name.is_empty() && !name.chars().any(char::is_whitespace), "{}: the name {name:?} is empty or has a space (the TSV's first field)", at());
        assert!(seen.insert(name.clone()), "{}: the name {name} twice", at());
        let (w, range) = member(&v, "w").unwrap_or_else(|| panic!("{}: no \"w\" object", at()));
        assert!(matches!(w, J::Obj(_)), "{}: \"w\" is not an object", at());
        let words = c
            .public
            .iter()
            .map(|k| match member(w, k) {
                Some((J::Str(s), _)) | Some((J::Num(s), _)) => word_of(s).unwrap_or_else(|e| panic!("{} ({name}): {k}: {e}", at())),
                _ => panic!("{} ({name}): the witness has no public field {k}", at()),
            })
            .collect();
        statements.push(Statement { name, witness: line[range].to_string(), words });
    }
    statements
}

/// What one prove gave: the proof and the public words the prover reports, or the refusal (the exit status and the prover's one line of stderr).
type Proved = Result<(Vec<u8>, Vec<[u8; 32]>), String>;

/// The prover's reply: u32 LE proof length, the 512 B proof, u32 LE count, the 32-byte words.
fn unframe(reply: &[u8], public: usize) -> Proved {
    let u32_at = |at: usize| -> Option<usize> { reply.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize) };
    let plen = u32_at(0).ok_or("a reply shorter than its frame")?;
    if plen != 512 {
        return Err(format!("a proof of {plen} B, not 512"));
    }
    let proof = reply.get(4..4 + plen).ok_or("a reply shorter than its proof")?.to_vec();
    let n = u32_at(4 + plen).ok_or("a reply with no word count")?;
    if n != public {
        return Err(format!("{n} public inputs, the circuit has {public}"));
    }
    let start = 8 + plen;
    if reply.len() != start + 32 * n {
        return Err(format!("a reply of {} B, its frame says {}", reply.len(), start + 32 * n));
    }
    let words = (0..n).map(|i| reply[start + 32 * i..start + 32 * (i + 1)].try_into().unwrap()).collect();
    Ok((proof, words))
}

fn prove_one(prover: &Path, c: &Circuit, pk: &Path, vk: &Path, pk_sum: &str, vk_sum: &str, witness: &str) -> Proved {
    let mut child = Command::new(prover)
        .args(["-circuit", c.name])
        .arg("-pk")
        .arg(pk)
        .arg("-vk")
        .arg(vk)
        .args(["-pk-sha256", pk_sum, "-vk-sha256", vk_sum])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("agc_prover did not start: {e}"))?;
    {
        let mut stdin = child.stdin.take().expect("the prover's stdin");
        stdin.write_all(witness.as_bytes()).map_err(|e| format!("the witness was not written: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("agc_prover: {e}"))?;
    if !out.status.success() {
        return Err(format!("agc_prover exited {}: {}", out.status, String::from_utf8_lossy(&out.stderr).trim()));
    }
    unframe(&out.stdout, c.public.len())
}

/// The proofs of every statement, `jobs` prover processes at a time, in the statements' order.
fn prove_all(c: &Circuit, dir: &Path, statements: &[Statement], jobs: usize) -> Vec<Proved> {
    let prover = dir.join("agc_prover");
    let (pk, vk) = (dir.join(format!("{}.pk", c.stem)), dir.join(format!("{}.vk", c.stem)));
    let (pk_sum, vk_sum) = (pin(c.pk_pin), pin(c.vk_pin));
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Proved>>> = Mutex::new((0..statements.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= statements.len() {
                    break;
                }
                let r = prove_one(&prover, c, &pk, &vk, &pk_sum, &vk_sum, &statements[i].witness);
                results.lock().unwrap()[i] = Some(r);
                if (i + 1) % 250 == 0 {
                    eprintln!("{}: {} of {} proved", c.name, i + 1, statements.len());
                }
            });
        }
    });
    results.into_inner().unwrap().into_iter().map(|r| r.expect("every statement was proved or refused")).collect()
}

/// gnark's verdict (UNPATCHED, the repository's tree) on every line of a TSV: `agc-plonk-oracle verify`, through `go`.
fn gnark(tsv: &Path, c: &Circuit) -> BTreeMap<String, String> {
    // Relative to the oracle's working directory, circuits/plonk: the committed keys are circuits/plonk/vk/.
    let vk = format!("vk/{}.vk", c.stem);
    let home = std::env::var("HOME").unwrap_or_default();
    let path = format!("{home}/toolchains/go/bin:{}", std::env::var("PATH").unwrap_or_default());
    let command = format!("(cd circuits/plonk && go run ./cmd/agc-plonk-oracle verify -circuit {} -vk {vk} < {})", c.name, tsv.display());
    let out = Command::new("go")
        .args(["run", "./cmd/agc-plonk-oracle", "verify", "-circuit", c.name, "-vk", &vk])
        .current_dir(repo("circuits/plonk"))
        .env("PATH", path)
        .env("GOTOOLCHAIN", "local")
        .env("GOFLAGS", "-mod=vendor")
        .env("GOPROXY", "off")
        .stdin(Stdio::from(std::fs::File::open(tsv).unwrap_or_else(|e| panic!("{}: {e}", tsv.display()))))
        .output()
        .unwrap_or_else(|e| panic!("could not start `go` ({e}): it is needed for gnark's verdict, {command} (Go at ~/toolchains/go/bin)"));
    assert!(out.status.success(), "{command} exited {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    let mut verdicts = BTreeMap::new();
    for l in String::from_utf8(out.stdout).expect("utf-8").lines() {
        let (n, v) = l.split_once('\t').unwrap_or_else(|| panic!("the oracle printed {l:?}"));
        assert!(v == "accept" || v == "refuse", "the oracle printed {l:?}");
        assert!(verdicts.insert(n.to_string(), v.to_string()).is_none(), "the oracle judged {n} twice");
    }
    verdicts
}

fn honest_dir() -> PathBuf {
    let dir = match std::env::var_os("AGC_HONEST_DIR") {
        Some(p) => PathBuf::from(p),
        None => {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            std::env::temp_dir().join(format!("agc-honest-18-20-{}-{nanos}", std::process::id()))
        }
    };
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("AGC_HONEST_DIR {}: {e}", dir.display()));
    let repo_root = repo("").canonicalize().expect("the repository");
    let canon = dir.canonicalize().expect("the honest directory");
    assert!(!canon.starts_with(&repo_root), "AGC_HONEST_DIR {} is inside the repository: the honest corpus is never committed", canon.display());
    println!("the honest corpus (never committed): AGC_HONEST_DIR={}", canon.display());
    canon
}

fn record_dir() -> PathBuf {
    let dir = match std::env::var_os("AGC_RECORD_DIR") {
        Some(p) => PathBuf::from(p),
        None => repo("testnet/results/story-18-20"),
    };
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("the record directory {}: {e}", dir.display()));
    dir
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn commit() -> String {
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo(""))
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|c| c.len() == 40)
        .unwrap_or_else(|| "unknown".to_string())
}

fn machine() -> (String, String) {
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").map(|h| h.trim().to_string()).unwrap_or_else(|_| "unknown".to_string());
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|t| t.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().to_string()))
        .unwrap_or_else(|| "unknown".to_string());
    (host, cpu)
}

/// `AGC_HONEST_PART=k/n` (k from 1): prove only every n-th statement, starting at the k-th, so that n machines share the work. Unset: all of them.
/// `toolchain/join_honest_parts.py` puts the parts together again and fails unless they are all there; the counts of criterion 5 are then held on the whole.
fn part() -> (usize, usize) {
    let Ok(s) = std::env::var("AGC_HONEST_PART") else { return (1, 1) };
    let (k, n) = s
        .split_once('/')
        .and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?)))
        .unwrap_or_else(|| panic!("AGC_HONEST_PART={s}: not k/n"));
    assert!(1 <= k && k <= n && n <= 50, "AGC_HONEST_PART={s}: k is 1 to n, and n is at most 50");
    (k, n)
}

#[test]
#[ignore = "DW-2239: needs ~/.agc-plonk (AGC_PLONK_DIR) agc_prover and its pinned keys, the built generator circuits/plonk/vectors agc-plonk-vectors, and Go (~/toolchains/go); run with --include-ignored (the owed row; check.sh does not run it)"]
fn story_18_20_honest_proofs_of_the_domain_verify_under_the_pinned_keys() {
    let seed: u64 = match std::env::var("AGC_GEN_SEED") {
        Ok(s) => s.parse().unwrap_or_else(|e| panic!("AGC_GEN_SEED={s}: {e}")),
        Err(_) => DEFAULT_SEED,
    };
    let jobs: usize = match std::env::var("AGC_HONEST_JOBS") {
        Ok(s) => s.parse::<usize>().unwrap_or_else(|e| panic!("AGC_HONEST_JOBS={s}: {e}")).max(1),
        Err(_) => DEFAULT_JOBS,
    };
    let assets = match std::env::var_os("AGC_PLONK_DIR").filter(|d| !d.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(std::env::var("HOME").expect("HOME")).join(".agc-plonk"),
    };
    // The shipped prover and the shipped keys, never a stand-in: hashed against their pins before anything runs.
    let prover_sum = sum_of(&assets.join("agc_prover"));
    assert_eq!(prover_sum, pin("AGC_PROVER_SHA256"), "{}/agc_prover is not the pinned AGC_PROVER_SHA256: run {INSTALL}", assets.display());
    for c in [&ONE, &TWO] {
        assert_eq!(sum_of(&assets.join(format!("{}.pk", c.stem))), pin(c.pk_pin), "{}/{}.pk is not {}: run {INSTALL}", assets.display(), c.stem, c.pk_pin);
        assert_eq!(sum_of(&assets.join(format!("{}.vk", c.stem))), pin(c.vk_pin), "{}/{}.vk is not {}: run {INSTALL}", assets.display(), c.stem, c.vk_pin);
    }
    let (part, parts) = part();
    let honest = honest_dir();
    let records = record_dir();
    let (host, cpu) = machine();
    let head = commit();

    let mut failures: Vec<String> = vec![];
    for c in [&ONE, &TWO] {
        let started = Instant::now();
        // The COMMITTED key, the one the node compiles in, held to its pin.
        let committed = std::fs::read(repo(&format!("circuits/plonk/vk/{}.vk", c.stem))).expect("a committed key");
        let vk = VerifyingKey::from_bytes_for(c.shape, &committed).unwrap_or_else(|e| panic!("circuits/plonk/vk/{}.vk does not parse as its shape: {e:?}", c.stem));
        assert_eq!(hex_encode(&vk.fingerprint()), pin(c.vk_pin), "circuits/plonk/vk/{}.vk is not the pinned {}", c.stem, c.vk_pin);
        assert_eq!(vk.public_inputs(), c.public.len(), "{}: the key's public-input count", c.name);

        // The generator always gives the whole set and its count is judged whole; a part is then its share of that set.
        let all = generate(c, seed, c.min);
        let generated = all.len();
        let statements: Vec<Statement> = all.into_iter().skip(part - 1).step_by(parts).collect();
        let least = (part - 1..c.min).step_by(parts).count();
        let edges = statements.iter().filter(|s| s.name.starts_with("edge:")).count();
        let proved = prove_all(c, &assets, &statements, jobs);

        // The Rust verifier first, then gnark's Verify on two files in `$AGC_HONEST_DIR`:
        // * `honest-<c>.tsv`, the honest corpus Story 18.21 reads, holds ONLY proofs the Rust verifier ACCEPTS for the statement's own public fields. gnark
        //   then judges it, and it is rewritten to keep only the lines gnark ALSO accepted, so at the end it holds exactly the proofs accepted by BOTH
        //   verifiers: its line count is the record's "accepted".
        // * `refused-<c>.tsv`, beside it, holds every other proof the prover made (the Rust verifier refused it, or its public inputs are not the witness's),
        //   judged by gnark too and its verdicts reported; after gnark's verdicts, a line of the honest file that gnark refused is moved here under a `#`
        //   comment. Never a corpus: each line in it is already a named failure, so the test FAILS whenever it is not empty.
        let tsv_path = honest.join(format!("honest-{}.tsv", c.name));
        let refused_path = honest.join(format!("refused-{}.tsv", c.name));
        let mut lines: BTreeMap<String, String> = BTreeMap::new(); // name -> its TSV line, for every proof made
        let mut tsv = String::new();
        let mut refused_tsv = String::new();
        let mut rust_ok = BTreeSet::new();
        let mut rust_refused = BTreeSet::new();
        for (s, p) in statements.iter().zip(&proved) {
            let (proof, words) = match p {
                Ok(x) => x,
                Err(e) => {
                    failures.push(format!("{} {}: FINDING (R6): an honest statement the pinned prover REFUSES: {e}", c.name, s.name));
                    continue;
                }
            };
            let ws: Vec<String> = words.iter().map(|w| hex_encode(w)).collect();
            let line = format!("{}\t{}\t{}\n", s.name, hex_encode(proof), ws.join(","));
            let accepted = if *words != s.words {
                failures.push(format!("{} {}: the prover's public inputs are not the witness's public fields (written to {})", c.name, s.name, refused_path.display()));
                false
            } else {
                match verify(&vk, proof, words) {
                    Ok(()) => true,
                    Err(e) => {
                        failures.push(format!("{} {}: FINDING (R6): an honest proof the Rust verifier REFUSES under the committed key: {e:?} (written to {})", c.name, s.name, refused_path.display()));
                        false
                    }
                }
            };
            if accepted {
                rust_ok.insert(s.name.clone());
                tsv.push_str(&line);
            } else {
                rust_refused.insert(s.name.clone());
                refused_tsv.push_str(&line);
            }
            lines.insert(s.name.clone(), line);
        }
        std::fs::write(&tsv_path, &tsv).unwrap_or_else(|e| panic!("{}: {e}", tsv_path.display()));
        std::fs::write(&refused_path, &refused_tsv).unwrap_or_else(|e| panic!("{}: {e}", refused_path.display()));

        // gnark's own Verify on both files, one verdict per line.
        let honest_verdicts = if rust_ok.is_empty() { BTreeMap::new() } else { gnark(&tsv_path, c) };
        let refused_verdicts = if rust_refused.is_empty() { BTreeMap::new() } else { gnark(&refused_path, c) };
        for (file, verdicts, want) in [(&tsv_path, &honest_verdicts, &rust_ok), (&refused_path, &refused_verdicts, &rust_refused)] {
            let judged: BTreeSet<String> = verdicts.keys().cloned().collect();
            if judged != *want {
                failures.push(format!("{}: the oracle judged {} lines of {}, the file has {}", c.name, judged.len(), file.display(), want.len()));
            }
        }
        let mut gnark_ok = BTreeSet::new();
        for (n, v) in &honest_verdicts {
            if v == "accept" {
                gnark_ok.insert(n.clone());
            } else {
                failures.push(format!("{} {n}: FINDING (R6): an honest proof gnark's Verify REFUSES under the committed key (the Rust verifier accepts it)", c.name));
            }
        }
        for (n, v) in &refused_verdicts {
            // Already a failure above; gnark's verdict on it is reported beside it (an accept here is also a disagreement between the two verifiers).
            if v == "accept" {
                gnark_ok.insert(n.clone());
            }
            failures.push(format!("{} {n}: not in the honest corpus ({}); gnark's Verify says {v}", c.name, refused_path.display()));
        }
        // The honest corpus keeps only what BOTH verifiers accepted, in the statements' order; a line gnark refused moves to the refused file.
        let both: BTreeSet<String> = rust_ok.intersection(&gnark_ok).cloned().collect();
        if both.len() != rust_ok.len() {
            let mut kept = String::new();
            let mut moved = String::from("# the Rust verifier accepted these and gnark's Verify refused them (judged in honest-*.tsv, moved here afterwards)\n");
            for s in &statements {
                match lines.get(&s.name) {
                    Some(l) if both.contains(&s.name) => kept.push_str(l),
                    Some(l) if rust_ok.contains(&s.name) => moved.push_str(l),
                    _ => {}
                }
            }
            refused_tsv.push_str(&moved);
            std::fs::write(&tsv_path, &kept).unwrap_or_else(|e| panic!("{}: {e}", tsv_path.display()));
            std::fs::write(&refused_path, &refused_tsv).unwrap_or_else(|e| panic!("{}: {e}", refused_path.display()));
        }
        let accepted = both.len();
        let seconds = started.elapsed().as_secs_f64();

        // The run's own record (R2): written whatever the verdict.
        let record = format!(
            "{{\n  \"story\": \"18.20\",\n  \"test\": \"story_18_20_honest_proofs_of_the_domain_verify_under_the_pinned_keys\",\n  \"circuit\": {},\n  \"seed\": {seed},\n  \"requested\": {},\n  \"minimum\": {},\n  \"generated\": {generated},\n  \"part\": {part},\n  \"parts\": {parts},\n  \"count\": {},\n  \"edges\": {edges},\n  \"proved\": {},\n  \"accepted_rust\": {},\n  \"accepted_gnark\": {},\n  \"accepted\": {accepted},\n  \"agc_prover_sha256\": {},\n  \"vk_sha256\": {},\n  \"zk\": \"statistical\",\n  \"jobs\": {jobs},\n  \"commit\": {},\n  \"machine\": {{\"hostname\": {}, \"cpu\": {}}},\n  \"seconds\": {seconds:.1},\n  \"honest_tsv\": {},\n  \"refused_tsv\": {}\n}}\n",
            json_str(c.name),
            c.min,
            c.min,
            statements.len(),
            lines.len(),
            rust_ok.len(),
            gnark_ok.len(),
            json_str(&prover_sum),
            json_str(&sha_hex(&committed)),
            json_str(&head),
            json_str(&host),
            json_str(&cpu),
            json_str(&tsv_path.display().to_string()),
            json_str(&refused_path.display().to_string()),
        );
        let record_path = records.join(format!("honest-{}.json", c.name));
        std::fs::write(&record_path, record).unwrap_or_else(|e| panic!("{}: {e}", record_path.display()));
        println!("{}: {} statements ({edges} edges), {accepted} accepted by the Rust verifier and by gnark, {seconds:.1} s; record {}", c.name, statements.len(), record_path.display());

        if generated < c.min {
            failures.push(format!("{}: the generator gave {generated} statements, the criterion fixes at least {} (R2)", c.name, c.min));
        }
        if accepted < least {
            failures.push(format!("{}: {accepted} accepted by both verifiers, the criterion fixes at least {least} of part {part} of {parts} (R2)", c.name));
        }
    }
    assert!(failures.is_empty(), "{} failure(s):\n  {}", failures.len(), failures.join("\n  "));
}
