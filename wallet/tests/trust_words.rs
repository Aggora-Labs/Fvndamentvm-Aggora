//! Story 16.6 (D-803 2b, 2d): the plaintext rule and the vocabulary, held against the crate's own source and its own library.
use wallet::grpc::{is_loopback_host, GrpcTransport};

/// Every address the story names, with and without the flag. A refusal is before any connection: `new` and `new_with` open nothing.
#[test]
fn a_node_beyond_this_machine_is_refused_without_the_flag_and_loopback_never_is() {
    let loopback = ["127.0.0.1:18142", "127.8.8.8:18142", "[::1]:18142", "localhost:18142", "LOCALHOST:1", "http://127.0.0.1:1", "http://[::1]:1", "http://localhost:1"];
    for a in loopback {
        assert!(GrpcTransport::new(a).is_ok(), "{a} is loopback");
        assert!(GrpcTransport::new_with(a, true).is_ok(), "{a} with the flag");
    }
    let beyond = ["10.0.0.5:18142", "example.org:18142", "http://10.0.0.5:1", "192.168.1.9:1", "128.0.0.1:1", "localhost.example.org:1", "[::2]:1", "0.0.0.0:1", "[::ffff:127.0.0.1]:1"];
    for a in beyond {
        let e = GrpcTransport::new(a).err().unwrap_or_else(|| panic!("{a} must be refused without --allow-plaintext"));
        let wallet::submit::TransportError::Unreachable(why) = e else { panic!("{e:?}") };
        assert!(why.contains("unencrypted beyond this machine") && why.contains("--allow-plaintext"), "{a}: {why}");
        assert!(GrpcTransport::new_with(a, true).is_ok(), "{a} is accepted when the user says so");
        assert!(GrpcTransport::new_with(a, true).unwrap().plaintext_allowed());
    }
    // No name is resolved to decide: a name that merely STARTS like loopback, or that a resolver could map there, is not loopback.
    assert!(!is_loopback_host("localhost.evil.org") && !is_loopback_host("127.0.0.1.evil.org") && !is_loopback_host("::ffff:127.0.0.1"));
    // A malformed address is still refused as malformed, before the plaintext question.
    assert!(GrpcTransport::new("not an address").is_err());
    // The scan's chain source is held to the same rule.
    assert!(wallet::grpc::GrpcChainSource::new("10.0.0.5:1").is_err());
    assert!(wallet::grpc::GrpcChainSource::new_with("10.0.0.5:1", true).is_ok());
}

/// The same address given twice is the one sameness the wallet can see.
#[test]
fn the_same_node_twice_is_recognised_however_it_is_spelled() {
    use wallet::grpc::same_address;
    assert!(same_address("127.0.0.1:1", "http://127.0.0.1:1/") && same_address("Node.Example:1", "node.example:1"));
    assert!(!same_address("127.0.0.1:1", "127.0.0.1:2") && !same_address("a:1", "b:1"));
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The string literals of one line of Rust, roughly: each `"..."` with `\"` skipped. Good enough to find words in what a user is shown.
fn literals(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut inside, mut esc) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        if inside {
            if esc {
                esc = false;
                cur.push(c);
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                inside = false;
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            inside = true;
        }
    }
    out
}

fn has_word(text: &str, word: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.match_indices(word).any(|(i, _)| {
        let before = t[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let after = t[i + word.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_');
        before && after
    })
}

/// ⭐ No user-facing string of the wallet says "final" or "irreversible" (D-803 2d): the wallet does not verify proof of work, so it cannot say that.
#[test]
fn no_string_in_the_wallet_says_final_or_irreversible() {
    let mut files = Vec::new();
    rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    assert!(files.len() > 10, "found the source");
    let mut offenders = Vec::new();
    for f in &files {
        for (n, line) in std::fs::read_to_string(f).unwrap().lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for lit in literals(line) {
                if has_word(&lit, "final") || has_word(&lit, "irreversible") {
                    offenders.push(format!("{}:{}: {lit}", f.display(), n + 1));
                }
            }
        }
    }
    assert!(offenders.is_empty(), "{offenders:#?}");
    // Negative control: the scanner does find the words it looks for.
    assert!(literals(r#"println!("this is final");"#).iter().any(|l| has_word(l, "final")));
    assert!(has_word("It is IRREVERSIBLE.", "irreversible") && !has_word("finalize", "final") && !has_word("is_final", "final"));
}

/// ⭐ Story 21.4 (D-835): the shorter depth is a TEST depth. No shipped line of the wallet calls `with_final_depth`: only its unit tests do (and, outside this
/// crate, the node's end-to-end test and local test tool).
#[test]
fn no_shipped_code_of_the_wallet_sets_a_test_depth() {
    let mut files = Vec::new();
    rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let calls = |code: &str| code.lines().filter(|l| !l.trim_start().starts_with("//")).any(|l| l.contains(".with_final_depth(") || l.contains("::with_final_depth"));
    let mut seen_in_tests = false;
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        // Each file's unit tests are its last item.
        let (shipped, tests) = src.split_once("#[cfg(test)]\nmod tests {").unwrap_or((&src, ""));
        assert!(!calls(shipped), "{} sets a test depth outside its unit tests", f.display());
        seen_in_tests |= calls(tests);
    }
    // Negative control: the scan does find the calls the unit tests make.
    assert!(seen_in_tests);
}

/// ⭐ Story 16.22 (D-805 section 6): the phrases of the "seen" state (`words::seen` and what it is built from) never say "confirmed", "paid", "final" or
/// "received": the state is a node's word that a payment is in its pool, and a conflicting payment can be handed straight to a pool.
#[test]
fn the_seen_state_never_uses_a_word_of_confirmation() {
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/words.rs")).unwrap();
    let from = src.find("pub const CONFLICT_SEEN").expect("the seen state's vocabulary");
    let to = src.find("/// What the claims say of a payment that is not yet decided").expect("its end");
    let mut checked = 0;
    for line in src[from..to].lines() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        for lit in literals(line) {
            checked += 1;
            for w in ["confirmed", "paid", "final", "received"] {
                assert!(!has_word(&lit, w), "{w:?} in the seen state's phrase {lit:?}");
            }
        }
    }
    assert!(checked >= 10, "the scan found the seen state's phrases ({checked})");
    // Negative control: the scan would find a word of confirmation.
    assert!(has_word("Seen, and confirmed.", "confirmed") && has_word("Paid:", "paid"));
}

// ---- Story 21.21 (D-835, T5, T22): one place for payment sentences; the forbidden words; settled and arriving ----------------------------------------------

/// ⭐ Story 21.21: one string literal of a Rust source, as the text a user could be shown, and where it starts.
#[derive(Debug)]
struct Lit {
    /// 1-based line the opening quote is on.
    line: usize,
    /// The enclosing top-level item (`fn`, `const`, `static`, `struct`, `enum`, `impl`, `mod`, `type`), by the name that follows its keyword; `?` before the first.
    item: String,
    text: String,
}

/// The source with the body of every `#[cfg(test)]\nmod tests {` blanked (newlines kept), so a test's own strings are not the user's.
fn without_test_modules(src: &str) -> Vec<char> {
    let mut b: Vec<char> = src.chars().collect();
    let marker: Vec<char> = "#[cfg(test)]\nmod tests {".chars().collect();
    let close: Vec<char> = "\n}\n".chars().collect();
    let find = |b: &[char], pat: &[char], from: usize| -> Option<usize> { (from..b.len().saturating_sub(pat.len() - 1)).find(|&i| b[i..i + pat.len()] == *pat) };
    let mut from = 0;
    while let Some(k) = find(&b, &marker, from) {
        let end = find(&b, &close, k).map_or(b.len(), |e| e + 2);
        for c in &mut b[k..end] {
            if *c != '\n' {
                *c = ' ';
            }
        }
        from = end;
    }
    b
}

/// ⭐ Story 21.21 (Part 2): EVERY string literal of `src` outside its test modules, line comments and block comments skipped, and **a string that continues is read whole**:
/// a `\` at the end of a line (the next line's leading space is dropped, as Rust drops it), a string that runs over several lines, a raw string, and the literals of one
/// `concat!(...)` joined. So `"Pa\` newline `id"` and `concat!("Pa", "id")` both read `Paid`. Rough on purpose (no macros are expanded); it errs toward finding more.
fn source_literals(src: &str) -> Vec<Lit> {
    let b = without_test_modules(src);
    let n = b.len();
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let mut raw: Vec<(usize, usize, String)> = Vec::new(); // (start, end, text)
    let mut i = 0;
    while i < n {
        let c = b[i];
        if c == '/' && i + 1 < n && b[i + 1] == '/' {
            while i < n && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < n && b[i + 1] == '*' {
            let mut j = i + 2;
            while j + 1 < n && !(b[j] == '*' && b[j + 1] == '/') {
                j += 1;
            }
            i = j + 2;
            continue;
        }
        if c == 'r' && (i == 0 || !ident(b[i - 1])) && i + 1 < n && (b[i + 1] == '"' || b[i + 1] == '#') {
            let (mut j, mut hashes) = (i + 1, 0);
            while j < n && b[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if j < n && b[j] == '"' {
                let mut k = j + 1;
                while k < n && !(b[k] == '"' && (0..hashes).all(|t| k + 1 + t < n && b[k + 1 + t] == '#')) {
                    k += 1;
                }
                raw.push((i, (k + 1 + hashes).min(n), b[j + 1..k.min(n)].iter().collect()));
                i = k + 1 + hashes;
                continue;
            }
        }
        if c == '\'' {
            // A character literal ('a', '\n', '\'', '\u{..}') is skipped whole; anything else is a lifetime.
            if i + 1 < n && b[i + 1] == '\\' {
                let mut j = i + 3;
                while j < n && b[j] != '\'' {
                    j += 1;
                }
                i = j + 1;
            } else if i + 2 < n && b[i + 2] == '\'' {
                i += 3;
            } else {
                i += 1;
            }
            continue;
        }
        if c == '"' {
            let (mut j, mut t) = (i + 1, String::new());
            while j < n && b[j] != '"' {
                if b[j] == '\\' && j + 1 < n {
                    match b[j + 1] {
                        '\n' => {
                            j += 2;
                            while j < n && b[j].is_whitespace() {
                                j += 1;
                            }
                            continue;
                        },
                        'n' => t.push('\n'),
                        't' => t.push('\t'),
                        'u' => {
                            while j < n && b[j] != '}' {
                                j += 1;
                            }
                            t.push('?');
                            j += 1;
                            continue;
                        },
                        'x' => {
                            t.push('?');
                            j += 4;
                            continue;
                        },
                        other => t.push(other),
                    }
                    j += 2;
                    continue;
                }
                t.push(b[j]);
                j += 1;
            }
            raw.push((i, (j + 1).min(n), t));
            i = j + 1;
            continue;
        }
        i += 1;
    }
    // Join the literals of one `concat!(...)`.
    let text: String = b.iter().collect();
    let char_at = |from: usize, to: usize| -> String { b[from.min(n)..to.min(n)].iter().collect() };
    let mut joined: Vec<(usize, usize, String, bool)> = Vec::new();
    for (st, en, tx) in raw {
        if let Some((pst, pen, ptx, group)) = joined.last().cloned() {
            if char_at(pen, st).trim() == "," && (group || char_at(0, pst).trim_end().ends_with("concat!(")) {
                *joined.last_mut().unwrap() = (pst, en, ptx + &tx, true);
                continue;
            }
        }
        joined.push((st, en, tx, false));
    }
    let line_starts: Vec<usize> = std::iter::once(0).chain(b.iter().enumerate().filter(|(_, c)| **c == '\n').map(|(i, _)| i + 1)).collect();
    let lines: Vec<&str> = text.split('\n').collect();
    let item_at_line = |line: usize| -> String {
        const KEYWORDS: [&str; 8] = ["const ", "fn ", "static ", "struct ", "enum ", "impl ", "mod ", "type "];
        for l in lines[..line].iter().rev() {
            let rest = l.strip_prefix("pub ").or_else(|| l.strip_prefix("pub(crate) ")).unwrap_or(l);
            if let Some(k) = KEYWORDS.iter().find(|k| rest.starts_with(**k)) {
                return rest[k.len()..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            }
        }
        "?".into()
    };
    joined
        .into_iter()
        .map(|(st, _, tx, _)| {
            let line = line_starts.partition_point(|&s| s <= st);
            Lit { line, item: item_at_line(line), text: tx }
        })
        .collect()
}

/// The words of the story, found in `text`: "Paid" and "Confirmed" as whole capitalised words (the labels of a status line; "paid" is a verb), and "Nothing was spent"
/// and "the network" in any case.
fn forbidden_in(text: &str) -> Vec<&'static str> {
    let mut found = Vec::new();
    for w in ["Paid", "Confirmed"] {
        for (at, _) in text.match_indices(w) {
            let glued_before = text[..at].chars().next_back().is_some_and(char::is_alphanumeric);
            let glued_after = text[at + w.len()..].chars().next().is_some_and(char::is_alphanumeric);
            if !glued_before && !glued_after {
                found.push(w);
            }
        }
    }
    let lower = text.to_ascii_lowercase();
    for p in ["Nothing was spent", "the network"] {
        if lower.contains(&p.to_ascii_lowercase()) {
            found.push(p);
        }
    }
    found
}

/// Where a forbidden word may stand in `words.rs`: the item that carries its source, the word, and why. A hit anywhere else in `words.rs` fails the test, and so does an entry
/// no hit uses (the list must not outlive its sentence).
const CARRIERS: [(&str, &str, &str); 7] = [
    ("no_answer", "the network", "\"may already be in the network\": a hedge said after a node did not answer, naming the file kept"),
    ("paid_with", "Paid", "the status line of a payment the wallet's OWN scan recorded, built from `in_scanned_block` and the trust phrase that names whose word the depth is"),
    ("offer_unsettled", "the network", "\"it may be in the network\": a hedge about bytes that were sent to a node whose answer settled nothing"),
    ("unresolved", "the network", "\"so it may be in the network\": a hedge about an offer no node answered"),
    ("city_error_removed", "Nothing was spent", "the wallet's own refusal, before anything was built, after a sentence naming the node whose claim it is"),
    ("send_city_refused", "Nothing was spent", "the wallet's own refusal, before anything was built, after a sentence naming the node whose claim it is"),
    ("nothing_after_scan", "Nothing was spent", "the wallet's own refusal after a scan that did not reach the tip, before anything was built"),
];

/// Outside `words.rs`, the files whose one hit is not a sentence about a payment or a balance, or is a refusal the wallet makes before it builds anything, in a file this
/// story may not edit (`keys.rs`) or a typed error whose text its own tests pin.
const OTHER_FILES: [(&str, &str, &str); 4] = [
    ("receipt.rs", "the network", "a name for an unknown byte code in a receipt, not a sentence about money"),
    ("keys.rs", "Nothing was spent", "the wallet's refusal of an address of another network, before anything is built; `keys.rs` is not edited by this story"),
    ("city.rs", "Nothing was spent", "the wallet's refusal when no city is chosen, before anything is built"),
    ("send.rs", "Nothing was spent", "the wallet's refusal when every city is removed, before anything is built"),
];

/// Every offender in `files` (`(name relative to src/, source)`): a literal with a forbidden word that no entry of [`CARRIERS`] or [`OTHER_FILES`] covers; and the entries nothing used.
fn forbidden_offenders(files: &[(String, String)]) -> Vec<String> {
    let mut bad = Vec::new();
    let (mut used_carrier, mut used_other) = (vec![false; CARRIERS.len()], vec![false; OTHER_FILES.len()]);
    for (name, src) in files {
        for lit in source_literals(src) {
            for w in forbidden_in(&lit.text) {
                let covered = if name == "words.rs" {
                    CARRIERS.iter().position(|(item, word, _)| *item == lit.item && *word == w).inspect(|&k| used_carrier[k] = true)
                } else {
                    OTHER_FILES.iter().position(|(file, word, _)| name == file && *word == w).inspect(|&k| used_other[k] = true)
                };
                if covered.is_none() {
                    bad.push(format!("{name}:{} ({}): {w:?} in {:?}", lit.line, lit.item, lit.text.chars().take(80).collect::<String>()));
                }
            }
        }
    }
    for (k, (item, word, _)) in CARRIERS.iter().enumerate() {
        if !used_carrier[k] {
            bad.push(format!("words.rs: the carrier {item} no longer holds {word:?}: remove it from CARRIERS"));
        }
    }
    for (k, (file, word, _)) in OTHER_FILES.iter().enumerate() {
        if !used_other[k] {
            bad.push(format!("{file}: no longer holds {word:?}: remove it from OTHER_FILES"));
        }
    }
    bad
}

fn source_files() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    files.sort();
    files
        .into_iter()
        .filter(|f| !f.file_name().is_some_and(|n| n.to_string_lossy().ends_with("_tests.rs")))
        .map(|f| (f.strip_prefix(&root).unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&f).unwrap()))
        .collect()
}

/// ⭐ Story 21.21 (Part 2): the reader joins what a string continues into, and a forbidden word split three ways is still found. This is the control that keeps the test below
/// from being green because the reader could not see.
#[test]
fn story_21_21_the_wording_reader_catches_a_continued_forbidden_word() {
    let read = |src: &str| -> Vec<String> { source_literals(src).into_iter().flat_map(|l| forbidden_in(&l.text).into_iter().map(String::from)).collect() };
    // A `\` continuation: Rust drops the next line's leading space, so these read "Paid:" and "Nothing was spent".
    assert_eq!(read("let a = \"Pa\\\n        id: 5\";"), ["Paid"]);
    assert_eq!(read("let a = format!(\n    \"Nothing was \\\n     spent {}\",\n    x\n);"), ["Nothing was spent"]);
    // A `concat!` of pieces.
    assert_eq!(read("const A: &str = concat!(\"Con\", \"firmed\", \" by a node\");"), ["Confirmed"]);
    assert_eq!(read("const A: &str = concat!(\n    \"say the net\",\n    \"work did it\"\n);"), ["the network"]);
    // A string that runs over lines on its own, and a raw string.
    assert_eq!(read("let a = \"Nothing was\n spent\";"), Vec::<String>::new(), "a real newline is not a space: the words are not adjacent");
    assert_eq!(read("let a = r#\"It was \"Paid\" at last\"#;"), ["Paid"]);
    // What is NOT a sentence: a comment, a test module, the verb, a longer word, a lifetime.
    assert!(read("// Paid in full, the network\n/* Confirmed */\nlet a = 1;").is_empty());
    assert!(read("#[cfg(test)]\nmod tests {\n    const A: &str = \"Paid\";\n}\nconst B: &str = \"fine\";\n").is_empty());
    assert!(read("let a = \"they paid you\"; let b = \"Paidup Confirmedly\"; fn f<'a>(x: &'a str) -> &'a str { \"ok\" }").is_empty());
    // A character literal does not open a string.
    assert_eq!(read("let q = '\"'; let a = \"Paid\"; let c = '\\'';"), ["Paid"]);
    // And a literal is tied to its item.
    let lits = source_literals("pub fn one() -> &'static str {\n    \"a\"\n}\n\npub const TWO: &str = \"b\";\n");
    assert_eq!((lits[0].item.as_str(), lits[0].line, lits[1].item.as_str(), lits[1].line), ("one", 2, "TWO", 5));
}

/// ⭐ Story 21.21 (Part 2): across the wallet's own source, "Paid", "Confirmed", "Nothing was spent" and "the network" stand only in the sentences that carry their source
/// ([`CARRIERS`]) or in the files [`OTHER_FILES`] names, and NEVER in `route.rs` or `main.rs`, which build no payment sentence of their own now.
#[test]
fn story_21_21_the_forbidden_words_stand_only_in_the_sentences_that_carry_their_source() {
    let files = source_files();
    assert!(files.len() > 10 && files.iter().any(|(n, _)| n == "words.rs"), "found the source");
    let bad = forbidden_offenders(&files);
    assert!(bad.is_empty(), "{bad:#?}");
    for must_be_clean in ["route.rs", "main.rs"] {
        let (_, src) = files.iter().find(|(n, _)| n == must_be_clean).unwrap();
        assert!(source_literals(src).iter().all(|l| forbidden_in(&l.text).is_empty()), "{must_be_clean} says a forbidden word");
    }
    // The sentences that used to be built here are words.rs's now: their old text stands in neither file.
    for (name, src) in files.iter().filter(|(n, _)| n == "route.rs" || n == "main.rs") {
        for lit in source_literals(src) {
            for old in ["routed to the city", "Not counted above", "Dust, not counted above", "No single note covers this payment", "Payments waiting in the outbox:"] {
                assert!(!lit.text.contains(old), "{name}:{} still builds {old:?} itself", lit.line);
            }
        }
    }
    // Negative control: a source that adds a bad sentence to a file of no exemption is an offender, and one that adds it to a carrier is not.
    let mut with_bad = files.clone();
    with_bad.iter_mut().find(|(n, _)| n == "route.rs").unwrap().1.push_str("\nfn said() -> &'static str {\n    concat!(\"Nothing was \", \"spent\")\n}\n");
    assert_eq!(forbidden_offenders(&with_bad).len(), 1, "{:#?}", forbidden_offenders(&with_bad));
}

fn a_note(h: &mut wallet::hash::Hasher, amount: u64, seed: u64) -> wallet::note::Note {
    wallet::note::Note::new(h, wallet::hash::from_u64(7), amount * 1_000_000_000, wallet::hash::from_u64(seed), 0).unwrap()
}

/// ⭐ Story 21.21 (Part 1): each sentence made for `send` and `list` says whose word it rests on, where it states a fact about money.
#[test]
fn story_21_21_the_sentences_carry_their_source() {
    use wallet::words;
    let sent = words::fee_and_owed("127.0.0.1:18142", "0.000751 AGC", "3.5 AGC", 1551);
    assert!(sent.contains("your node (127.0.0.1:18142)") && sent.contains("only said it holds the bytes") && sent.contains("only when a block holds the payment"), "{sent}");
    assert!(!sent.contains("routed to the city"), "{sent}");
    let rests = words::list_rests_on(Some("127.0.0.1:18142"), 2100);
    assert!(rests.contains("this wallet's own scan") && rests.contains("block 2100") && rests.contains("your node (127.0.0.1:18142)") && rests.contains("does not check proof of work"), "{rests}");
    let unknown = words::list_rests_on(None, 2100);
    assert!(unknown.contains("this wallet's own scan") && unknown.contains("block 2100") && unknown.contains("does not record which node"), "{unknown}");
    assert!(words::list_rests_on(None, 0).contains("no block yet"));
    let classes = words::class_totals("1.0 AGC", 1, "2.0 AGC", 2);
    assert!(classes.contains("Settled (found 1440 or more blocks") && classes.contains("Arriving (found fewer than 1440 blocks") && classes.contains("spendable") && classes.contains("can still undo it"), "{classes}");
    let row = words::arriving_row(11);
    assert!(row.contains("11 blocks deep") && row.contains("1440 blocks deep") && row.contains("Spendable") && !row.contains("onfirmed"), "{row}");
    assert!(words::OWN_CHANGE_ROW.contains("Your own change"));
    assert!(words::outbox_not_counted("1.0 AGC", 2).contains("Not counted above: 1.0 AGC in 2 note(s)"));
    assert!(words::dust_apart("0.1 AGC", 3, "0.0007 AGC").contains("Dust, not counted above: 0.1 AGC in 3 note(s)"));
    assert_eq!(words::payment_files_beside(1, 2), "Payments waiting in the outbox: 1. Archived payments: 2.");
    assert!(words::two_notes_together(1593).contains("1593 bytes"));
    assert_eq!(words::nothing_after_scan(true), "Nothing was spent.");
    assert_eq!(words::nothing_after_scan(false), "This command built and sent nothing.");
}

/// ⭐ Story 21.21 (Part 3): the line between settled and arriving is the rewind cap, 1,440 blocks below the last block scanned, quoted from `grpc::SAFE_DEPTH_FLOOR` (defined in
/// `docs/mechanisms.md` section 2): 1,439 blocks deep is arriving, 1,440 is settled, and a note whose block was not recorded is never arriving.
#[test]
fn story_21_21_arriving_means_received_less_than_the_rewind_cap_ago() {
    use wallet::view::is_arriving;
    assert_eq!(wallet::words::RECEIVE_DEPTH, 1_440);
    assert!(is_arriving(100, 100) && is_arriving(100, 1_539) && !is_arriving(100, 1_540) && !is_arriving(100, 9_999));
    assert!(!is_arriving(0, 5), "a note from before the wallet recorded blocks is never called arriving");
    assert!(is_arriving(10, 5), "a note above the tip (a rollback not yet applied) is not older than the cap");
}

/// ⭐ Story 21.21 (Part 3): `list` shows settled and arriving notes apart, with each class's total and the total of both, names the block and the node, labels a change note as
/// the user's own, and a plain listing (no tip) is as it was.
#[test]
fn story_21_21_list_shows_settled_and_arriving_apart_with_the_node_and_height() {
    use wallet::view::{listing, listing_marked, Mark, Rests};
    let mut h = wallet::hash::Hasher::new().unwrap();
    let notes = [a_note(&mut h, 10, 1), a_note(&mut h, 20, 2), a_note(&mut h, 30, 3)];
    let marks = [Mark { received: Some(5), own_change: false }, Mark { received: Some(2_050), own_change: false }, Mark { received: Some(2_100), own_change: true }];
    let rests = Rests { tip: 2_100, node: Some("127.0.0.1:18142".into()) };
    let text = listing_marked(&notes, 0, &marks, Some(rests)).unwrap().render(false);
    // two arriving rows (depth 50 and 0), one settled
    assert_eq!(text.matches("Arriving (").count(), 2 + 1, "two rows and the class line: {text}"); // the class line says "Arriving (found fewer"
    assert!(text.contains("50 blocks deep") && text.contains("0 blocks deep"), "{text}");
    assert!(text.contains("Settled (found 1440 or more blocks below the last block scanned): 10.000000000 AGC in 1 note(s)."), "{text}");
    assert!(text.contains("spendable, and a reorganisation can still undo it): 50.000000000 AGC in 2 note(s)."), "{text}");
    assert!(text.contains("Total: 60.000000000 AGC"), "{text}");
    assert_eq!(text.matches("Your own change").count(), 1, "only the change note is labelled: {text}");
    assert!(text.lines().find(|l| l.starts_with("30.")).is_some_and(|l| l.contains("Your own change") && l.contains("Arriving")), "{text}");
    assert!(text.contains("block 2100") && text.contains("your node (127.0.0.1:18142)") && text.contains("this wallet's own scan"), "{text}");
    // A note with no recorded block is settled; a plain listing has no classes and no source.
    let unmarked = listing_marked(&notes, 0, &[], Some(Rests { tip: 9_999, node: None })).unwrap().render(false);
    assert!(unmarked.contains("Settled (") && unmarked.contains(": 0.000000000 AGC in 0 note(s).") && unmarked.contains("does not record which node"), "{unmarked}");
    let plain = listing(&notes, 0).unwrap().render(false);
    assert!(plain.contains("Total: 60.000000000 AGC") && !plain.contains("Settled") && !plain.contains("Arriving") && !plain.contains("rest on"), "{plain}");
    // No coins: said, with what that rests on.
    let none = listing_marked(&[], 0, &[], Some(Rests { tip: 0, node: None })).unwrap().render(false);
    assert!(none.starts_with("No coins yet.\n") && none.contains("no block yet") && !none.contains("Total:"), "{none}");
}

/// ⭐ Story 21.21 (Part 3): an arriving note stays spendable, and a settled one is preferred. Here the arriving note is the smaller covering one, which the plain rule would
/// pick; the preference takes the settled one. Where only the arriving note can pay (here: only it covers), it pays; nothing is excluded.
#[test]
fn story_21_21_an_arriving_note_is_spendable_and_a_settled_one_is_preferred() {
    use wallet::route::{prefer_settled, Spendable};
    use wallet::send::{fee_for_size, select_note_excluding, wire_size, SendError};
    let mut h = wallet::hash::Hasher::new().unwrap();
    let (settled, arriving) = (a_note(&mut h, 1_000, 1), a_note(&mut h, 500, 2));
    let fee = fee_for_size(wire_size());
    let view = Spendable { notes: vec![settled.clone(), arriving.clone()], award_pks: vec![], arriving: vec![arriving.commitment] };
    let pick = |view: &Spendable, amount: u64| -> Result<wallet::note::Note, SendError> {
        prefer_settled(view, |notes| select_note_excluding(notes, 0, amount * 1_000_000_000, fee, &view.award_pks).map(|s| notes[s.index].clone()))
    };
    // Control: with nothing arriving, the smallest covering note is the 500.
    let plain = Spendable { arriving: vec![], ..view.clone() };
    assert_eq!(pick(&plain, 100).unwrap(), arriving);
    // The preference: the settled 1,000 is taken though the 500 would do.
    assert_eq!(pick(&view, 100).unwrap(), settled);
    // Prefer, never exclude: when the settled note cannot pay, the arriving one does.
    let small_settled = Spendable { notes: vec![a_note(&mut h, 50, 3), arriving.clone()], award_pks: vec![], arriving: vec![arriving.commitment] };
    assert_eq!(pick(&small_settled, 100).unwrap(), arriving);
    // And when nothing can pay, the refusal is the ordinary one.
    assert!(matches!(pick(&view, 5_000), Err(SendError::Insufficient { .. })));
    // The preview names the same note and counts every note's value.
    let preview = wallet::route::preview_send(&view, 0, 100 * 1_000_000_000, 6).unwrap();
    assert_eq!(preview.note_index, 0, "the settled note, by its index among all the notes");
    assert_eq!(preview.you_own, wallet::route::preview_send(&plain, 0, 100 * 1_000_000_000, 6).unwrap().you_own);
}

/// Story 21.33: the first-run sentence names D-803, says the four things in order (what the wallet checks, the node's word, the second node, what neither shows), is 3 to 5
/// lines and points to the README section that holds the full text.
#[test]
fn story_21_33_the_first_run_sentence_says_the_four_things_and_points_to_the_readme() {
    let t = wallet::words::FIRST_RUN_TRUST;
    assert!((3..=5).contains(&t.lines().count()), "{t}");
    let at = |needle: &str| t.find(needle).unwrap_or_else(|| panic!("missing {needle:?}"));
    assert!(at("D-803") < at("checks for itself") && at("checks for itself") < at("that node's word") && at("that node's word") < at("--second-node") && at("--second-node") < at("Neither can show"));
    assert!(t.contains("no proof of work") && t.contains("not proof") && t.contains("wallet/README.md"));
    assert!(forbidden_in(t).is_empty() && !has_word(t, "final") && !has_word(t, "irreversible"));
    let readme = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md")).unwrap();
    assert!(readme.contains("## What this wallet trusts, and what it checks itself"));
}
