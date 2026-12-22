// Copyright 2026. The AggoraCoin Project
//
// Story 16.26 (D-817), T5: **the tool is read-only, keyless and plain-spoken, and a test shows each of the three.** Each guard is a pure function over source
// text, so each is shown able to FAIL: a planted violation in the test's own fixture is flagged by the same function that passes the real source.
//
//   1. The tool's source names no key type, no key file, no wallet crate, no submit route and no process call (a list; a new import is a new line here).
//   2. No other code under `node/` reads what the tool writes, or imports the tool.
//   3. No string literal of the tool says why anyone sent a payment (and, stricter, the words appear nowhere in its source, comments included).
//   cd node && cargo test --release -p agc_node --lib -- --test-threads=1 digest_guards
use std::path::{Path, PathBuf};

/// The tool's own source files (the bin and the library module). The tests of the tool and this file are not the tool.
const TOOL: [(&str, &str); 2] = [("src/digest.rs", include_str!("digest.rs")), ("src/bin/agc_digest.rs", include_str!("bin/agc_digest.rs"))];

/// Names the tool must not contain: a signing or key type, a key file, the wallet crate, a submit route, a process call.
const FORBIDDEN_NAMES: &[&str] = &[
    "SigningKey",
    "ed25519",
    "Signer",
    "sign_to_wire",
    "key_file",
    "parse_key_file",
    "wallet",
    "Submit",
    "submit_agc",
    "tokio::process",
    "process::Command",
    "checkpoint_tool",
    "authority_sign",
    "key_store",
    "KeyManager",
];

/// Words the tool's text must not use: it measures cost, not intent.
const FORBIDDEN_WORDS: &[&str] = &["spam", "counterfeit", "forged", "fake", "attack", "attacker", "detect"];

/// What no other code may mention: the names of the files the tool writes, and the tool's module.
const OUTPUT_NAMES: &[&str] = &["digest-history", "digest-state", "digest-fold", "digest-weights", "NOTICE-", "crate::digest", "agc_node::digest"];

fn names_in(source: &str, list: &[&'static str]) -> Vec<(usize, &'static str)> {
    let mut out = Vec::new();
    for (i, line) in source.lines().enumerate() {
        for name in list {
            if line.contains(name) {
                out.push((i + 1, *name));
            }
        }
    }
    out
}

fn words_in(text: &str, list: &[&'static str]) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    list.iter().copied().filter(|w| lower.contains(w)).collect()
}

/// Every string literal of a Rust source (escapes read, comments and character literals skipped). Enough for this tool's source, which has no raw strings.
fn string_literals(source: &str) -> Vec<String> {
    let c: Vec<char> = source.chars().collect();
    let (mut i, mut out) = (0, Vec::new());
    while i < c.len() {
        match c[i] {
            '/' if c.get(i + 1) == Some(&'/') => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            },
            '/' if c.get(i + 1) == Some(&'*') => {
                i += 2;
                while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
            },
            '\'' => {
                // A character literal (`'x'`, `'\n'`, `'"'`) or a lifetime (`'a`).
                if c.get(i + 1) == Some(&'\\') {
                    i += 2;
                    while i < c.len() && c[i] != '\'' {
                        i += 1;
                    }
                    i += 1;
                } else if c.get(i + 2) == Some(&'\'') {
                    i += 3;
                } else {
                    i += 1;
                }
            },
            '"' => {
                let mut s = String::new();
                i += 1;
                while i < c.len() && c[i] != '"' {
                    if c[i] == '\\' {
                        i += 1;
                    }
                    if let Some(ch) = c.get(i) {
                        s.push(*ch);
                    }
                    i += 1;
                }
                i += 1;
                out.push(s);
            },
            _ => i += 1,
        }
    }
    out
}

/// The `.rs` files under `dir`, skipping build output.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name();
        if p.is_dir() {
            if name != "target" && name != ".git" {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn is_the_tool(path: &Path) -> bool {
    let p = path.to_string_lossy();
    ["agc_node/src/digest.rs", "agc_node/src/digest_tests.rs", "agc_node/src/digest_guards.rs", "agc_node/src/bin/agc_digest.rs"].iter().any(|t| p.ends_with(t))
}

#[test]
fn the_tools_source_names_no_key_wallet_submit_or_process_call() {
    for (file, source) in TOOL {
        assert_eq!(names_in(source, FORBIDDEN_NAMES), vec![], "{file} names something a read-only, keyless tool must not");
    }
    // The guard can fail: each forbidden name, planted in a fixture, is found on its line.
    for name in FORBIDDEN_NAMES {
        let fixture = format!("fn fine() {{}}\nuse something::{name};\n");
        // (A name inside another, like `key_file` in `parse_key_file`, is found twice; each name is found on its line.)
        assert!(names_in(&fixture, FORBIDDEN_NAMES).contains(&(2, *name)), "{name} is not caught");
    }
}

#[test]
fn no_other_code_under_node_reads_what_the_tool_writes_or_imports_the_tool() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    assert!(files.len() > 500, "the walk found only {} files under {}", files.len(), root.display());
    for f in files.iter().filter(|f| !is_the_tool(f)) {
        let source = std::fs::read_to_string(f).unwrap_or_default();
        assert_eq!(names_in(&source, OUTPUT_NAMES), vec![], "{} reads or imports what the digest tool owns", f.display());
    }
    // The guard can fail: a planted read of the history file, and a planted import of the module.
    let planted_read = "fn x() { let _ = std::fs::read(dir.join(\"digest-history.csv\")); }";
    assert_eq!(names_in(planted_read, OUTPUT_NAMES), vec![(1, "digest-history")]);
    let planted_import = "use crate::digest::run;";
    assert_eq!(names_in(planted_import, OUTPUT_NAMES), vec![(1, "crate::digest")]);
    // And the tool's own constants really are those names (so the guard is guarding the files the tool writes).
    assert!(crate::digest::HISTORY_FILE.starts_with("digest-history"));
    assert!(crate::digest::STATE_FILE.starts_with("digest-state"));
    assert!(crate::digest::NOTICE_PREFIX.starts_with("NOTICE-"));
}

#[test]
fn no_string_literal_of_the_tool_says_why_anyone_sent_a_payment() {
    for (file, source) in TOOL {
        let literals = string_literals(source);
        assert!(literals.len() > 10, "{file}: the literal reader found only {} strings", literals.len());
        for lit in &literals {
            assert_eq!(words_in(lit, FORBIDDEN_WORDS), Vec::<&str>::new(), "{file}: the literal {lit:?} speaks of intent");
        }
        // Stricter than the literals: the words are nowhere in the source, comments included.
        assert_eq!(words_in(source, FORBIDDEN_WORDS), Vec::<&str>::new(), "{file}: a comment speaks of intent");
    }
    // The fixed sentence says what the report measures and nothing more.
    assert_eq!(crate::digest::DISCLAIMER, "This report measures what the chain costs a node. It does not say why anyone sent a payment.");
    // The guard can fail: each word, in a literal, is found by the literal reader; and a comment is not a literal but is caught by the stricter pass.
    for word in FORBIDDEN_WORDS {
        let fixture = format!("let s = \"an {word} was seen\"; // fine\nlet c = '\"';\n");
        let lits = string_literals(&fixture);
        assert_eq!(lits.len(), 1, "{lits:?}");
        assert!(words_in(&lits[0], FORBIDDEN_WORDS).contains(word), "{word} is not caught in a literal");
        let comment_only = format!("// the {word} word\nlet s = \"fine\";\n");
        assert_eq!(string_literals(&comment_only), vec!["fine".to_string()]);
        assert!(words_in(&comment_only, FORBIDDEN_WORDS).contains(word), "{word} is not caught in a comment");
    }
}
