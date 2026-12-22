// Copyright 2026. The AggoraCoin Project
//
// Story 2.6e (D-87 §6, Jean; D-55 §4 "make the check a type, not a rule"): **the reachability guard.**
//
// Opening (or repairing) an `AgcChainState` is the act that puts AGC's consensus store under a process. The permitted callers
// are ENUMERATED BY NAME below, in non-test code; a third one fails this test and forces a decision rather than an edit.
use std::path::{Path, PathBuf};

/// The callees that open an `AgcChainState` over a store.
const OPENERS: &[&str] = &[
    "AgcChainState::open(",
    "AgcChainState::open_with(",
    "AgcChainState::repair_store(",
    "AgcChainState::repair_store_plan(",
    "AgcChainState::repair_rewind(",
    "AgcChainState::repair_plan(",
    // The adapter's entry point: whoever calls it puts the AGC store under a process, so it is guarded the same way.
    "ChainModel::select(",
    // The thread-owning wrapper `agc_node` actually calls (the model is not `Send`; see `ChainModelHost`).
    "ChainModelHost::start(",
    // Story 6.4 gave the host a second entry that takes the operator's local policy; the node's start-up calls THIS one, so the
    // old needle alone left the start-up call unscanned (6.4 renamed the callee and the guard went quiet, then red).
    "ChainModelHost::start_with_options(",
    // Hand-run review, pass 2: the two in-impl spellings. A new fn in `agc_selector.rs` calling `Self::open_agc(` or
    // `Self::select(` reached the store unguarded. (An unrelated type's `Self::select(` elsewhere would also trip this; if one
    // ever does, name it below rather than drop the needle.) Aliases (`use AgcChainState as X`) remain a line scanner's limit.
    "Self::open_agc(",
    "ChainModel::open_agc(",
    "Self::select(",
    // Story 2.6p: the operator's repair flow moved beside the engine (`agc_state/operator.rs`) so it can be tested; whoever calls
    // it opens the store the way the two repair openers do, so it is guarded the same way.
    "operator::run_repair(",
];

/// `(file suffix, enclosing fn, callee)`: exactly the permitted callers.
const PERMITTED: &[(&str, &str, &str)] = &[
    // The offline repair command (Story 2.6d). Story 2.6p MOVED its body, unchanged in reach, from `agc_node`'s
    // `run_repair_command` into `agc_state/operator.rs::run_repair` (so the whole flow is tested against on-disk stores), and
    // `run_repair_command` is now its ONE caller. The process entry point is the same single function it was; the two openers
    // it reaches are named at their new home, and the flow itself is a needle above so a second caller of it fails here.
    ("core/src/chain_storage/agc_state/operator.rs", "run_repair", "AgcChainState::repair_plan("),
    ("core/src/chain_storage/agc_state/operator.rs", "run_repair", "AgcChainState::repair_rewind("),
    ("agc_node/src/agc_state_ops.rs", "run_repair_command", "operator::run_repair("),
    // Story 2.6e's own adapter: `ChainModel::select`, which opens AGC's state unconditionally (Story 2.6u removed the `agc_note_model` flag it branched on).
    // Story 12.2 (O-8): `open_agc` now reaches the state through `open_with`, handing it the node's own RandomX factory (the one
    // `max_randomx_vms` sizes) instead of the default two-VM factory `open` builds. Same function, same single caller, same store.
    ("core/src/chain_storage/agc_selector.rs", "open_agc", "AgcChainState::open_with("),
    // ...and `select` is the only fn that reaches `open_agc`: the unconditional open itself.
    ("core/src/chain_storage/agc_selector.rs", "select", "Self::open_agc("),
    // `ChainModelHost::start_with_options` runs `select` on the model's own thread. Story 6.4 moved the call here from `start`
    // (which now only passes `HostOptions::default()`); same call, same thread, same single caller, and 6.4 left this entry behind.
    ("core/src/chain_storage/agc_selector.rs", "start_with_options", "ChainModel::select("),
    // D-118 (the room, deciding DW-323): Story 2.10's `#[cfg(test)] start_with_failpoint` is `start` with a kill point armed. It
    // runs `select` on the model's own thread exactly as `start` does, compiles into no binary (not even `--features failpoints`),
    // and was added in 2.10 without this entry. Named here, not hidden from the scanner (D-109 §2).
    ("core/src/chain_storage/agc_selector.rs", "start_with_failpoint", "ChainModel::select("),
    // Story 2.6e second pass (D-94): `select`'s FIRST live caller, the node's start-up, extracted by Story 2.6f into
    // `install_chain_model` so the builder's own tests can run it. The cutover is live, so it opens the AGC store in every running node. Story 6.4 renamed the callee to `start_with_options` (it passes the host options) and left this entry behind.
    ("agc_node/src/builder.rs", "install_chain_model", "ChainModelHost::start_with_options("),
];

/// Every `(enclosing fn, callee)` in the NON-test, non-comment part of `src`.
fn callers(src: &str) -> Vec<(String, &'static str)> {
    let mut found = vec![];
    let mut current_fn = String::from("<module>");
    let lines: Vec<&str> = src.lines().collect();
    for (n, line) in lines.iter().enumerate() {
        // A test MODULE with a BODY ends the scan (everything after it is test code); a `#[cfg(test)]` on any other item
        // (a `use`, a fn) does not, or a real caller below it would hide. Nor does an OUT-OF-LINE `#[cfg(test)] mod
        // tests;` declaration, which sits near the TOP of a file (`chain_storage/mod.rs`, `agc_block/mod.rs`): breaking
        // on it would leave everything below unscanned (hand-run review of Story 2.6e).
        // A visibility (`pub mod`, `pub(crate) mod`, Story 3.3c's shared test fixture) does not make a test module any less one.
        if line.starts_with("#[cfg(test)]") &&
            lines.get(n + 1).is_some_and(|l| {
                let l = l.trim();
                let l = l.strip_prefix("pub").map_or(l, |rest| {
                    let rest = rest.trim_start();
                    rest.strip_prefix('(').and_then(|r| r.split_once(')')).map_or(rest, |(_, after)| after).trim_start()
                });
                l.starts_with("mod ") && !l.ends_with(';')
            })
        {
            break;
        }
        let t = line.trim_start();
        if t.starts_with("//") {
            continue;
        }
        if let Some(i) = t.find("fn ") {
            if t[..i].chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '(' || c == ')' || c == '_') {
                let name: String = t[i + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if !name.is_empty() {
                    current_fn = name;
                }
            }
        }
        let flat = without_turbofish(line);
        for o in OPENERS {
            if flat.contains(o) {
                found.push((current_fn.clone(), *o));
            }
        }
    }
    found
}

/// `AgcChainState::<PaymentValidator>::open(` names the same opener as `AgcChainState::open(`: drop every `::<...>`.
fn without_turbofish(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find("::<") {
        out.push_str(&rest[..i]);
        let mut depth = 0i64;
        let mut end = rest.len();
        for (j, c) in rest[i + 2..].char_indices() {
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        end = i + 2 + j + 1;
                        break;
                    }
                },
                _ => {},
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() {
            if !matches!(name.as_str(), "target" | "tests" | ".git") {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.starts_with("story_") {
            out.push(p);
        }
    }
}

fn violations(files: &[(String, String)]) -> Vec<String> {
    let mut bad = vec![];
    for (path, src) in files {
        for (f, callee) in callers(src) {
            if !PERMITTED.iter().any(|(suffix, pf, pc)| path.ends_with(&format!("/{suffix}")) && *pf == f.as_str() && *pc == callee) {
                bad.push(format!("{path}: fn {f} calls {callee}"));
            }
        }
    }
    bad
}

#[test]
fn only_the_named_callers_open_an_agc_chain_state() {
    let node = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = vec![];
    for sub in ["base_layer", "applications"] {
        rust_files(&node.join(sub), &mut paths);
    }
    assert!(!paths.is_empty());
    let files: Vec<_> = paths
        .iter()
        .map(|p| (p.to_string_lossy().replace('\\', "/"), std::fs::read_to_string(p).unwrap()))
        .collect();
    let bad = violations(&files);
    assert!(bad.is_empty(), "an unlisted caller opens an AgcChainState; decide, then add it to PERMITTED by name: {bad:#?}");
    // ...and the list is not vacuous: every permitted entry is really found.
    for (suffix, f, callee) in PERMITTED {
        let hit = files.iter().any(|(p, s)| p.ends_with(&format!("/{suffix}")) && callers(s).iter().any(|(g, c)| g == f && c == callee));
        assert!(hit, "PERMITTED names {suffix}::{f} calling {callee}, which is not in the tree");
    }
}

#[test]
fn a_third_caller_fails_the_guard() {
    let third = "pub fn sneaky(b: Box<dyn AtomicStore>) {\n    let _ = AgcChainState::open(n, r, b);\n}\n".to_string();
    let bad = violations(&[("node/applications/agc_node/src/main.rs".into(), third)]);
    assert_eq!(bad.len(), 1, "{bad:?}");
    // A permitted function name in the WRONG file is still refused, and a comment or test module is not a caller.
    let wrong_file = "fn run_repair_command() { AgcChainState::repair_store(a); }".to_string();
    assert_eq!(violations(&[("core/src/elsewhere.rs".into(), wrong_file)]).len(), 1);
    let inert = "// AgcChainState::open(x)\n#[cfg(test)]\nmod t { fn x() { AgcChainState::open(a); } }\n".to_string();
    assert!(violations(&[("core/src/y.rs".into(), inert)]).is_empty());
    // An item-level `#[cfg(test)]` (not a module) must not hide a real caller below it.
    let hidden = "#[cfg(test)]\nuse x::y;\nfn sneaky() { AgcChainState::open(a); }\n".to_string();
    assert_eq!(violations(&[("core/src/z.rs".into(), hidden)]).len(), 1);
    // An out-of-line `#[cfg(test)] mod tests;` declaration is not a test body: a caller below it is still found.
    let decl = "#[cfg(test)]\nmod tests;\nfn sneaky() { AgcChainState::open(a); }\n".to_string();
    assert_eq!(violations(&[("core/src/v.rs".into(), decl)]).len(), 1);
    // Story 3.3c: a VISIBLE test module (`pub(crate) mod tests {`, shared with a sibling test) is still a test module, and a visible
    // out-of-line declaration still is not a test body.
    let visible = "#[cfg(test)]\npub(crate) mod tests { fn fixture() { ChainModelHost::start(a); } }\n".to_string();
    assert!(violations(&[("core/src/r.rs".into(), visible)]).is_empty());
    let visible_decl = "#[cfg(test)]\npub(crate) mod tests;\nfn sneaky() { ChainModelHost::start(a); }\n".to_string();
    assert_eq!(violations(&[("core/src/q.rs".into(), visible_decl)]).len(), 1);
    let pub_decl = "#[cfg(test)]\npub mod tests;\nfn sneaky() { ChainModelHost::start(a); }\n".to_string();
    assert_eq!(violations(&[("core/src/p.rs".into(), pub_decl)]).len(), 1);
    // A turbofish is still the opener, and `open_with` is its own opener.
    let fish = "fn sneaky() { AgcChainState::<PaymentValidator>::open(a); }".to_string();
    assert_eq!(violations(&[("core/src/u.rs".into(), fish)]).len(), 1);
    let with = "fn sneaky() { AgcChainState::open_with(a); }".to_string();
    assert_eq!(violations(&[("core/src/s.rs".into(), with)]).len(), 1);
    // The adapter's entry point is guarded too.
    let sel = "fn start() { ChainModel::select(n, r, d, c); }".to_string();
    assert_eq!(violations(&[("core/src/w.rs".into(), sel)]).len(), 1);
    // A new fn INSIDE the adapter's own file reaching the store through `Self::` is still a third caller.
    let inner = "fn backdoor() { Self::open_agc(n, r, d, c); }\nfn backdoor2() { Self::select(n, r, d, c); }\n".to_string();
    assert_eq!(violations(&[("node/base_layer/core/src/chain_storage/agc_selector.rs".into(), inner)]).len(), 2);
    // Story 2.6p: the relocated repair flow is a guarded entry point: a second caller of it is a third caller.
    let flow = "fn sneaky() { operator::run_repair(n, d, h, c, cfg, &v); }".to_string();
    assert_eq!(violations(&[("node/applications/agc_node/src/main.rs".into(), flow)]).len(), 1);
}
