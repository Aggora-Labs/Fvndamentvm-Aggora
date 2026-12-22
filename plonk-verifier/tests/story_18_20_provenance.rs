//! Story 18.20 criterion 8 (T11, D-831) `[CANDIDATE]`: the committed corpora are TODAY's prover's, and each says so. The FIRST line of each of the four
//! committed corpora is a provenance line,
//!
//! ```text
//! # provenance: maker=<agc-plonk-oracle|agc_prover> maker_sha256=<64 hex> agc_prover_pin=<64 hex> vk_sha256=<64 hex> commit=<40 hex or unknown> zk=statistical
//! ```
//!
//! written by the generator that made the file (`agc-plonk-oracle corpus` and `corpus2` for `corpus/corpus.txt` and `corpus2/corpus2.txt`; the wallet's
//! `plonk_corpus.rs` and `plonk2_corpus.rs` regeneration for `corpus/payments.txt` and `payments2.txt`), and this test holds it to `toolchain/pins.env`:
//! `agc_prover_pin` is `AGC_PROVER_SHA256`; `vk_sha256` is `PLONK_VK_SHA256` (one-input files) or `PLONK2_VK_SHA256` (two-input files); a file made by
//! `agc_prover` names the binary whose sha256 IS the pin; the zero-knowledge mode is the statistical one. Every reader of the four files skips a line that
//! starts with `#` (`tests/common/mod.rs` `load_corpus`, `tests/differential2.rs`, the wallet's two corpus tests, the node's and the fuzz seeders', which
//! select their lines by prefix), so the line changes no verdict.
//!
//! ⚠️ OWED (Story 18.20 T11): the four files were made before the provenance line existed, so this test FAILS, naming each file's regeneration command,
//! until the main machine regenerates them after the no-test window (their `.sha256` files move with them). That is the story's one named owed failure;
//! it is never weakened to pass (R4). A file whose line names another prover or key FAILS (row C8-a). Nothing here shows a circuit sound (I-9).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)
}

/// A pin of toolchain/pins.env.
fn pin(key: &str) -> String {
    let text = std::fs::read_to_string(repo("toolchain/pins.env")).expect("toolchain/pins.env");
    text.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).unwrap_or_else(|| panic!("{key} in toolchain/pins.env")).trim().to_ascii_lowercase()
}

/// One committed corpus: where it is, which key's statements it holds, which tool makes it, and the command that regenerates it.
struct Corpus {
    file: &'static str,
    vk_pin: &'static str,
    makers: &'static [&'static str],
    regenerate: &'static str,
}

const CORPORA: [Corpus; 4] = [
    Corpus {
        file: "plonk-verifier/corpus/corpus.txt",
        vk_pin: "PLONK_VK_SHA256",
        makers: &["agc-plonk-oracle"],
        regenerate: "(cd circuits/plonk && go run -mod=vendor ./cmd/agc-plonk setup -out $SCRATCH/keys && go run -mod=vendor ./cmd/agc-plonk-oracle corpus -keys $SCRATCH/keys -out ../../plonk-verifier/corpus)  # plonk-verifier/README.md",
    },
    Corpus {
        file: "plonk-verifier/corpus2/corpus2.txt",
        vk_pin: "PLONK2_VK_SHA256",
        makers: &["agc-plonk-oracle"],
        regenerate: "(cd circuits/plonk && go run -mod=vendor ./cmd/agc-plonk setup -circuit two -out $SCRATCH/keys2 && go run -mod=vendor ./cmd/agc-plonk-oracle corpus2 -keys2 $SCRATCH/keys2 -keys1 $SCRATCH/keys -out ../../plonk-verifier/corpus2)  # plonk-verifier/README.md",
    },
    Corpus {
        file: "plonk-verifier/corpus/payments.txt",
        vk_pin: "PLONK_VK_SHA256",
        makers: &["agc_prover"],
        regenerate: "cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets AGC_PAYMENTS_REGEN=1 cargo test --release --features test-esk --test plonk_corpus -- --nocapture  # payments.txt.sha256 moves with it",
    },
    Corpus {
        file: "plonk-verifier/corpus/payments2.txt",
        vk_pin: "PLONK2_VK_SHA256",
        makers: &["agc_prover"],
        regenerate: "cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets AGC_PAYMENTS2_REGEN=1 cargo test --release --features test-esk --test plonk2_corpus -- --nocapture  # payments2.txt.sha256 moves with it",
    },
];

const KEYS: [&str; 6] = ["maker", "maker_sha256", "agc_prover_pin", "vk_sha256", "commit", "zk"];

fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// The provenance line's fields, in order, or why the line is not one.
fn provenance(line: &str) -> Result<BTreeMap<String, String>, String> {
    let rest = line.strip_prefix("# provenance: ").ok_or("the first line does not start with `# provenance: `")?;
    let mut fields = BTreeMap::new();
    let mut order = vec![];
    for part in rest.split(' ') {
        let (k, v) = part.split_once('=').ok_or_else(|| format!("`{part}` is not key=value"))?;
        if fields.insert(k.to_string(), v.to_string()).is_some() {
            return Err(format!("`{k}` twice"));
        }
        order.push(k.to_string());
    }
    if order != KEYS {
        return Err(format!("the fields are {order:?}, the format is {KEYS:?}"));
    }
    Ok(fields)
}

/// Every problem of one corpus's first line against the pins (empty when it holds).
fn problems(c: &Corpus, text: &str) -> Vec<String> {
    let first = text.lines().next().unwrap_or("");
    let f = match provenance(first) {
        Ok(f) => f,
        Err(why) => return vec![format!("{}: no provenance line ({why}); OWED until it is regenerated: {}", c.file, c.regenerate)],
    };
    let prover_pin = pin("AGC_PROVER_SHA256");
    let vk_pin = pin(c.vk_pin);
    let mut out = vec![];
    let mut say = |what: String| out.push(format!("{}: {what}; regenerate it: {}", c.file, c.regenerate));
    if !c.makers.contains(&f["maker"].as_str()) {
        say(format!("maker={}, this file is made by {}", f["maker"], c.makers.join(" or ")));
    }
    if !is_hex(&f["maker_sha256"], 64) {
        say(format!("maker_sha256={} is not 64 lowercase hex", f["maker_sha256"]));
    }
    if f["maker"] == "agc_prover" && f["maker_sha256"] != prover_pin {
        say(format!("made by an agc_prover of sha256 {}, the pin AGC_PROVER_SHA256 is {prover_pin}", f["maker_sha256"]));
    }
    if f["agc_prover_pin"] != prover_pin {
        say(format!("agc_prover_pin={}, toolchain/pins.env AGC_PROVER_SHA256 is {prover_pin}", f["agc_prover_pin"]));
    }
    if f["vk_sha256"] != vk_pin {
        say(format!("vk_sha256={}, toolchain/pins.env {} is {vk_pin}", f["vk_sha256"], c.vk_pin));
    }
    if f["commit"] != "unknown" && !is_hex(&f["commit"], 40) {
        say(format!("commit={} is neither 40 hex nor unknown", f["commit"]));
    }
    if f["zk"] != "statistical" {
        say(format!("zk={}, every prover call in the tree is statistical (Story 16.2)", f["zk"]));
    }
    out
}

#[test]
fn story_18_20_the_corpora_name_the_prover_that_made_them() {
    // The checker itself, on lines it must accept and refuse (so a pass below is the files', not a lenient parser's).
    let pinned = |vk: &str| {
        format!(
            "# provenance: maker=agc_prover maker_sha256={p} agc_prover_pin={p} vk_sha256={} commit={} zk=statistical",
            pin(vk),
            "0".repeat(40),
            p = pin("AGC_PROVER_SHA256")
        )
    };
    let probe = &CORPORA[2];
    assert!(problems(probe, &pinned("PLONK_VK_SHA256")).is_empty(), "the checker refuses a pinned line: {:?}", problems(probe, &pinned("PLONK_VK_SHA256")));
    for bad in [
        pinned("PLONK2_VK_SHA256"),                                       // the other circuit's key
        pinned("PLONK_VK_SHA256").replace("zk=statistical", "zk=default"), // gnark's default mode
        pinned("PLONK_VK_SHA256").replacen(&pin("AGC_PROVER_SHA256"), &"1".repeat(64), 1), // another prover build
        pinned("PLONK_VK_SHA256").replace("maker=agc_prover", "maker=agc-plonk-oracle"), // another maker
        "# Story 14.8 (DW-808), migrated by Story 24.7a".to_string(),     // a file of before the line
    ] {
        assert!(!problems(probe, &bad).is_empty(), "the checker accepts {bad:?}");
    }

    let mut failures = vec![];
    for c in &CORPORA {
        let text = std::fs::read_to_string(repo(c.file)).unwrap_or_else(|e| panic!("{} is committed ({e}); regenerate it: {}", c.file, c.regenerate));
        failures.extend(problems(c, &text));
    }
    assert!(failures.is_empty(), "{} corpus file(s) do not name the prover that made them (Story 18.20 T11):\n  {}", failures.len(), failures.join("\n  "));
}
