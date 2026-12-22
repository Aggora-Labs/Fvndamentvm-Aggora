//! Story 18.20 criterion 4 (D-831) `[CANDIDATE]`: a prover that CHEATS, per rule. The forced proofs are made by gnark's prover with its solver check
//! skipped and its quotient's remainder dropped (`circuits/plonk/results/cheating-prover.sh`, a patched SCRATCH copy of the vendored gnark: the vendored
//! tree is never touched), one FALSE witness per `why:` class of each circuit (per input A and B in the two-input one), plus a control: the honest `valid`
//! case through the same patched prover. Here the Rust verifier, under the COMMITTED verification keys (the two the node compiles in, held to their pins),
//! must REFUSE every forced proof by the EXACT `Error` variant recorded for its row in `circuits/plonk/testdata/cheat_expect.json` (R1: a named refusal,
//! never "an error") and ACCEPT the control; and gnark's own, UNPATCHED `Verify` (the oracle's `verify` subcommand, run through `go` from the
//! repository's tree) must say refuse for every forced row and accept for the control. So each rule is shown to be in the KEY, not only in the solver.
//!
//! The names are fixed by the first run: `AGC_CHEAT_RECORD=1` writes the observed variant names into `cheat_expect.json` (one row per line; this file
//! rewrites only the `"rust"` value of the forced rows) instead of comparing. Afterwards a row whose `rust` is null FAILS, naming what was observed.
//!
//! Needs `AGC_CHEAT_DIR` (printed by the script), so a bare `cargo test` does not run it (`#[ignore]`, DW-2239): `check.sh` and the owed row run it with
//! `--include-ignored`, and there an unset or missing `AGC_CHEAT_DIR` FAILS naming the script (R5), never skips. A forced row refused by any variant but
//! `AlgebraicRelation` or `OpeningCheck` FAILS and is never recorded. Nothing here shows a circuit sound (I-9).

mod common;
use common::*;

use agc_plonk_verifier::{verify, Shape, VerifyingKey};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SCRIPT: &str = "circuits/plonk/results/cheating-prover.sh";

/// The only refusals a forced proof may get (spec criterion 4, `plonk-verifier/src/error.rs`): the proof is well formed, so it must fail in the KEY's
/// algebra (the linearisation's constant, or the batched KZG pairing). Any other variant (a codec or public-input refusal) means the forced proof is
/// malformed and shows nothing about the rule: it FAILS and is never recorded.
const KEY_REFUSALS: [&str; 2] = ["AlgebraicRelation", "OpeningCheck"];

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)
}

/// One row of `cheat_expect.json`, and the line it sits on.
#[derive(Clone, Debug)]
struct Row {
    line: usize,
    circuit: String,
    tag: String,
    input: String,
    case: String,
    expect: String,
    rust: Option<String>,
}

/// The value of `"key": "..."` or `"key": null` in a one-row line (the table's values are plain identifiers: no escapes).
fn field(line: &str, key: &str) -> Option<String> {
    let at = line.find(&format!("\"{key}\": ")).unwrap_or_else(|| panic!("cheat_expect.json: no \"{key}\" in the row {line}"));
    let rest = &line[at + key.len() + 4..];
    if rest.starts_with("null") {
        return None;
    }
    let rest = rest.strip_prefix('"').unwrap_or_else(|| panic!("cheat_expect.json: \"{key}\" is neither a string nor null in {line}"));
    let end = rest.find('"').expect("a closing quote");
    let v = &rest[..end];
    assert!(!v.contains('\\'), "cheat_expect.json: an escape in \"{key}\": {line}");
    Some(v.to_string())
}

fn rows(text: &str) -> Vec<Row> {
    let mut out = vec![];
    for (n, l) in text.lines().enumerate() {
        if !l.trim_start().starts_with("{\"circuit\"") {
            continue;
        }
        let get = |k: &str| field(l, k).unwrap_or_else(|| panic!("cheat_expect.json:{}: \"{k}\" is null", n + 1));
        out.push(Row { line: n, circuit: get("circuit"), tag: get("tag"), input: get("input"), case: get("case"), expect: get("expect"), rust: field(l, "rust") });
    }
    out
}

/// `forced-<circuit>.tsv`: name -> (the 512 B proof, the public-input words).
fn forced(dir: &Path, circuit: &str, public: usize) -> BTreeMap<String, (Vec<u8>, Vec<[u8; 32]>)> {
    let path = dir.join(format!("forced-{circuit}.tsv"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}. Make the forced proofs with {SCRIPT} and set AGC_CHEAT_DIR to the directory it prints", path.display()));
    let mut out = BTreeMap::new();
    for (n, l) in text.lines().enumerate() {
        let f: Vec<&str> = l.split('\t').collect();
        assert!(f.len() == 3 && f[1].len() == 1024, "{}:{}: not `name<TAB>1,024 hex<TAB>words`", path.display(), n + 1);
        let words: Vec<[u8; 32]> = f[2].split(',').map(|w| hex_decode(w).try_into().expect("a 32-byte word")).collect();
        assert_eq!(words.len(), public, "{}:{}: the public-input count", path.display(), n + 1);
        assert!(out.insert(f[0].to_string(), (hex_decode(f[1]), words)).is_none(), "{}: {} twice", path.display(), f[0]);
    }
    out
}

/// The variant's name: `AlgebraicRelation`, `OpeningCheck`, `PointNotOnCurve { .. }` -> `PointNotOnCurve`; `Ok` for an accepted proof.
fn verdict_name(r: Result<(), agc_plonk_verifier::Error>) -> String {
    match r {
        Ok(()) => "Ok".to_string(),
        Err(e) => format!("{e:?}").chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect(),
    }
}

/// A pin of toolchain/pins.env.
fn pin(key: &str) -> String {
    let text = std::fs::read_to_string(repo("toolchain/pins.env")).expect("toolchain/pins.env");
    text.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).unwrap_or_else(|| panic!("{key} in toolchain/pins.env")).trim().to_string()
}

/// gnark's verdict (UNPATCHED, the repository's tree) on every line of a forced file: `agc-plonk-oracle verify`, through `go`.
fn gnark(dir: &Path, circuit: &str) -> BTreeMap<String, String> {
    // Relative to the oracle's working directory, circuits/plonk: the committed keys are circuits/plonk/vk/.
    let vk = if circuit == "one" { "vk/agc_payment.vk" } else { "vk/agc_payment2.vk" };
    let home = std::env::var("HOME").unwrap_or_default();
    let path = format!("{home}/toolchains/go/bin:{}", std::env::var("PATH").unwrap_or_default());
    let tsv = dir.join(format!("forced-{circuit}.tsv"));
    let command = format!("(cd circuits/plonk && go run ./cmd/agc-plonk-oracle verify -circuit {circuit} -vk {vk} < {})", tsv.display());
    let out = Command::new("go")
        .args(["run", "./cmd/agc-plonk-oracle", "verify", "-circuit", circuit, "-vk", vk])
        .current_dir(repo("circuits/plonk"))
        .env("PATH", path)
        .env("GOTOOLCHAIN", "local")
        .env("GOFLAGS", "-mod=vendor")
        .env("GOPROXY", "off")
        .stdin(Stdio::from(std::fs::File::open(&tsv).unwrap_or_else(|e| panic!("{}: {e}; run {SCRIPT}", tsv.display()))))
        .output()
        .unwrap_or_else(|e| panic!("could not start `go` ({e}): it is needed for gnark's verdict, {command}"));
    assert!(out.status.success(), "{command} exited {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout)
        .expect("utf-8")
        .lines()
        .map(|l| {
            let (n, v) = l.split_once('\t').unwrap_or_else(|| panic!("the oracle printed {l:?}"));
            assert!(v == "accept" || v == "refuse", "the oracle printed {l:?}");
            (n.to_string(), v.to_string())
        })
        .collect()
}

#[test]
#[ignore = "DW-2239: needs AGC_CHEAT_DIR (the forced proofs of circuits/plonk/results/cheating-prover.sh), the ~/.agc-plonk proving keys and Go (~/toolchains/go); run with --include-ignored (check.sh, the owed row)"]
fn story_18_20_every_cheating_proof_is_refused_by_the_rust_verifier_by_name() {
    let dir = PathBuf::from(std::env::var_os("AGC_CHEAT_DIR").unwrap_or_else(|| {
        panic!("AGC_CHEAT_DIR is not set: make the forced proofs with {SCRIPT} (it prints the directory) and set AGC_CHEAT_DIR to it")
    }));
    assert!(dir.is_dir(), "AGC_CHEAT_DIR={} is not a directory: run {SCRIPT}", dir.display());
    let record = std::env::var("AGC_CHEAT_RECORD").is_ok_and(|v| v == "1");
    let table_path = repo("circuits/plonk/testdata/cheat_expect.json");
    let text = std::fs::read_to_string(&table_path).expect("circuits/plonk/testdata/cheat_expect.json");
    let rows = rows(&text);

    let mut failures: Vec<String> = vec![];
    let mut observed: BTreeMap<usize, String> = BTreeMap::new(); // line -> the name, for the record
    let mut counted: BTreeMap<&str, usize> = BTreeMap::new();
    // Each key is read for its own shape: `from_bytes` is the one-input reader and refuses the two-input key by name (owed run, 2026-12-10).
    for (circuit, file, vk_pin, public, shape) in
        [("one", "agc_payment.vk", "PLONK_VK_SHA256", 10usize, Shape::OneInput), ("two", "agc_payment2.vk", "PLONK2_VK_SHA256", 13, Shape::TwoInput)]
    {
        let bytes = std::fs::read(repo(&format!("circuits/plonk/vk/{file}"))).expect("a committed key");
        let vk = VerifyingKey::from_bytes_for(shape, &bytes).expect("the committed key parses");
        assert_eq!(hex_encode(&vk.fingerprint()), pin(vk_pin), "circuits/plonk/vk/{file} is not the pinned {vk_pin}");
        assert_eq!(vk.public_inputs(), public, "{file}");
        let proofs = forced(&dir, circuit, public);
        let mine: Vec<&Row> = rows.iter().filter(|r| r.circuit == circuit).collect();
        let want: BTreeSet<&str> = mine.iter().map(|r| r.case.as_str()).collect();
        let have: BTreeSet<&str> = proofs.keys().map(String::as_str).collect();
        assert_eq!(have, want, "{circuit}: the cases of forced-{circuit}.tsv are not the table's");
        let gnark = gnark(&dir, circuit);
        let gnark_names: BTreeSet<&str> = gnark.keys().map(String::as_str).collect();
        assert_eq!(gnark_names, want, "{circuit}: the oracle's verdicts are not one per case");

        for r in mine {
            let id = format!("{circuit} {}{} ({})", r.tag, if r.input.is_empty() { String::new() } else { format!("/{}", r.input) }, r.case);
            let (proof, words) = &proofs[&r.case];
            let name = verdict_name(verify(&vk, proof, words));
            let gv = &gnark[&r.case];
            *counted.entry(circuit).or_default() += 1;
            assert_eq!(r.tag == "control", r.expect == "accept", "{id}: only the control expects accept");
            if r.tag == "control" {
                if name != "Ok" || gv != "accept" {
                    failures.push(format!("{id}: the CONTROL (an honest witness through the patched prover): Rust {name}, gnark {gv}; both must accept, or no refusal here means anything"));
                }
                continue;
            }
            if name == "Ok" {
                failures.push(format!("{id}: FINDING (R6): the Rust verifier ACCEPTS a proof of a FALSE witness under the pinned key"));
            }
            if gv != "refuse" {
                failures.push(format!("{id}: FINDING (R6): gnark ACCEPTS a proof of a FALSE witness under the pinned key"));
            }
            if name != "Ok" && !KEY_REFUSALS.contains(&name.as_str()) {
                // Not a refusal by the key's algebra: never recorded, always a failure (R1).
                failures.push(format!("{id}: refused as {name}, not one of {KEY_REFUSALS:?}: the forced proof is malformed, so it shows nothing about the rule"));
                continue;
            }
            if record {
                // Story 18.20 review (2026-12-09, second pass): record mode fills only a null; a name already recorded is exact (R1) and is never
                // rewritten by a later recording run, so a changed verdict fails here as it does in compare mode.
                match &r.rust {
                    None => {
                        observed.insert(r.line, name);
                    }
                    Some(w) if *w != name => failures.push(format!("{id}: refused as {name}, the table says {w} (R1: exact; record mode never rewrites a recorded name)")),
                    Some(_) => {}
                }
                continue;
            }
            match &r.rust {
                None => failures.push(format!("{id}: the table's rust is null; observed {name} (the first run records it: AGC_CHEAT_RECORD=1)")),
                Some(w) if *w != name => failures.push(format!("{id}: refused as {name}, the table says {w} (R1: exact)")),
                Some(_) => {}
            }
        }
    }
    assert_eq!(
        (counted.get("one").copied(), counted.get("two").copied()),
        (Some(16), Some(27)),
        "the rows checked: 15 classes and a control (one input), 26 classes and inputs and a control (two)"
    );
    if record && failures.is_empty() {
        let lines: Vec<String> = text
            .lines()
            .enumerate()
            .map(|(n, l)| match observed.get(&n) {
                Some(name) => {
                    let at = l.rfind("\"rust\": ").expect("a rust field");
                    let tail = if l.trim_end().ends_with(',') { "}," } else { "}" };
                    format!("{}\"rust\": \"{name}\"{tail}", &l[..at])
                }
                None => l.to_string(),
            })
            .collect();
        let mut out = lines.join("\n");
        out.push('\n');
        std::fs::write(&table_path, out).expect("write cheat_expect.json");
        println!("AGC_CHEAT_RECORD=1: wrote {} refusal names into {}", observed.len(), table_path.display());
    }
    assert!(failures.is_empty(), "{} failure(s):\n  {}", failures.len(), failures.join("\n  "));
    println!("every forced proof refused by name by the Rust verifier and by gnark, each control accepted: {} one-input rows, {} two-input rows", counted["one"], counted["two"]);
}
