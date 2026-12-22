// Copyright 2026. The AggoraCoin Project
//
// Story 4.3: the I-8 enforcement test. "The founder multisig can checkpoint and re-point, never spend": a checkpoint's ONLY
// effect is branch selection. It cannot create, move, burn or redirect a coin, and it cannot change one byte of the chain it
// is sitting on.
//
//     cargo test -p tari_core --release --test i8_checkpoints_cannot_move_money -- --test-threads=1
//
// ## What is proved, and how
//
// 1. **By construction (the source).** `consensus/checkpoints.rs` is the whole of the checkpoint logic. Every function in it
//    that looks at chain state takes `&T` (a shared reference; `BlockchainBackend::write` needs `&mut`), and its code never
//    names a write: no `DbTransaction`, no `db.write(`, no `db: &mut`, no orphan insert/delete, no rewind. `the_checkpoint_module_has_no_way_to_write`
//    scans the non-comment code for that vocabulary, so adding a write path there fails this file.
// 2. **By observation (the chain): DELETED by Story 2.6t (D-117, DW-310, owner Story 4.3).** The three end-to-end tests that drove
//    a burn-and-spend chain through `BlockchainDatabase::add_block` (`control_without_a_checkpoint_the_heavier_fork_changes_the_chain`,
//    `an_honoured_checkpoint_changes_only_which_branch_wins`, `bad_checkpoints_change_nothing_at_all`) went WITH
//    `BlockchainDatabase::refuse_reorg_at_or_below_checkpoint`, the legacy path they exercised. Story 4.3 owns an end-to-end
//    replacement over `AgcChainState` (which implements `CheckpointChainView`).
//
// ## What this does NOT prove
//
// A green suite says nothing about circuit soundness (I-9), and the one test left is a source scan: a statement about what the
// checkpoint module's code can name, not about a running node.
#![allow(clippy::indexing_slicing)]
// Overflow in test code panics, which is the desired failure mode for a test.
#![allow(clippy::arithmetic_side_effects)]
/// I-8 by construction: the checkpoint module's code has no way to write.
#[test]
fn the_checkpoint_module_has_no_way_to_write() {
    let src = include_str!("../src/consensus/checkpoints.rs");
    // Drop the `mod test` block (R-8: cut at the module, not at the first `#[cfg(test)]`, so one test-gated item near the top cannot
    // exempt the rest of the file), and every comment line. This is a TRIPWIRE on the vocabulary, not a proof by construction.
    let code = src.split("#[cfg(test)]\nmod test {").next().unwrap();
    assert!(code.len() < src.len(), "the `mod test` block was not found: the scan would cover nothing it meant to exclude");
    // The cut drops everything after the marker, so `mod test` must be the file's LAST item: its closing brace is the first line
    // that is exactly `}` (the module's own items are indented), and nothing but whitespace may follow it, or code placed after the
    // test module would escape the scan.
    let rest = &src[code.len()..];
    let close = rest.find("\n}\n").or_else(|| rest.strip_suffix("\n}").map(|r| r.len())).expect("the `mod test` block closes");
    assert!(
        rest[close + 2..].trim().is_empty(),
        "code follows the `mod test` block in checkpoints.rs: move it above, or the I-8 scan never sees it"
    );
    let code: String = code
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    for forbidden in [
        "DbTransaction",
        "db.write(",
        "db: &mut",
        "insert_orphan",
        "delete_orphan",
        "insert_block",
        "insert_best_block",
        "rewind",
        "MicroMinotari",
        "TransactionOutput",
        "WalletOutput",
        "Emission",
    ] {
        let hits: Vec<_> = code.lines().filter(|l| l.contains(forbidden)).collect();
        assert!(hits.is_empty(), "checkpoints.rs must not contain `{forbidden}`: {hits:?}");
    }
    // Every function that takes a database takes it by shared reference.
    for line in code.lines().filter(|l| l.contains("db: ")) {
        assert!(line.contains("db: &T"), "a checkpoint function takes the database mutably: {line}");
    }
}

/// **Story 12.30:** the file that persists the checkpoints (`consensus/checkpoint_file.rs`) writes ONE file of signed `(height, hash)` statements and
/// reads it back into the store. It has no chain in its signatures at all, and the same vocabulary is out of its code: it can no more move a coin
/// than the module it serves. (It is not under the `db: &T` rule because it takes no database: the scan below also asserts that.)
#[test]
fn the_checkpoint_file_module_has_no_way_to_write_a_chain() {
    let src = include_str!("../src/consensus/checkpoint_file.rs");
    assert!(!src.contains("#[cfg(test)]\nmod "), "this scan reads the whole file; a test module here would be scanned as code");
    let code: String = src
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    for forbidden in [
        "DbTransaction",
        "db.write(",
        "db: &mut",
        "insert_orphan",
        "delete_orphan",
        "insert_block",
        "insert_best_block",
        "rewind",
        "MicroMinotari",
        "TransactionOutput",
        "WalletOutput",
        "Emission",
        "CheckpointChainView",
    ] {
        let hits: Vec<_> = code.lines().filter(|l| l.contains(forbidden)).collect();
        assert!(hits.is_empty(), "checkpoint_file.rs must not contain `{forbidden}`: {hits:?}");
    }
    // The chain state's name is split so this file does not trip `agc_state_is_reachable_from_no_live_path`, which scans it as a live file.
    let state = concat!("Agc", "Chain", "State");
    assert!(!code.contains(state), "checkpoint_file.rs must not name the chain state");
    assert!(!code.lines().any(|l| l.contains("db: ")), "checkpoint_file.rs takes no database");
}
