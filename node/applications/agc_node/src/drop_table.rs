// Copyright 2026. The AggoraCoin Project
//
// ⭐ **Story 16.30 (D-823): the inventory of every place the node's relay, block push, peer sync, relay queue and junk-proof defence does not send, or stops
// trying to send, something it has** - one row per site, in one table, each naming its reason, its kind (a drop, a deferral or a supersession) and the test that
// drives it. A test module only: the table is the guard, not a runtime object.
//
// Three guards stand on it:
//  1. every reason has exactly one row, its kind agrees with the enum's, and the named test exists;
//  2. every DROP reason is wired in its own module (the module's code names the reason);
//  3. no log line in the five modules says a thing is unsent, dropped, skipped, given up, not pushed or boxed: such a line is a drop at a log level with no
//     counter, so it must go through `drop_counters::note`. The scan is shown FAILING once, on a planted line in its own fixture.
use std::path::{Path, PathBuf};

use tari_core::agc_service::junk_defence::JunkDrop;

use crate::drop_counters::{DropReason, Kind};

/// One site.
struct Row {
    /// `file::symbol` where the drop happens.
    site: &'static str,
    /// The reason's stable name (`DropReason::name` or `JunkDrop::name`).
    reason: &'static str,
    kind: Kind,
    /// The test that drives the site and asserts its counter moved.
    test: &'static str,
}

const TABLE: &[Row] = &[
    Row { site: "agc_relay.rs::run (connectivity.get_active_connections fails)", reason: "relay.no_connection_list", kind: Kind::Drop, test: "story_16_30_no_connection_list_is_counted" },
    Row { site: "agc_relay.rs::run (RelayQueue::dropped, item_relay.rs BoundedQueue::push drops its oldest)", reason: "relay.queue_full", kind: Kind::Drop, test: "story_16_30_the_relay_queue_dropping_its_oldest_is_counted" },
    Row { site: "agc_relay.rs::Dispatcher::on_failed -> give_up (MAX_ATTEMPTS spent)", reason: "relay.attempts_spent", kind: Kind::Drop, test: "story_16_30_a_send_given_up_after_max_attempts_is_counted_as_attempts_spent" },
    Row { site: "agc_relay.rs::Dispatcher::pump -> give_up (RETRY_WINDOW ended)", reason: "relay.retry_window", kind: Kind::Drop, test: "story_16_30_a_retry_that_outlives_its_window_is_counted_as_retry_window" },
    Row { site: "agc_relay.rs::Dispatcher::enqueue -> give_up (RETRY_CAP passed, the oldest evicted)", reason: "relay.retry_queue_full", kind: Kind::Drop, test: "story_16_30_the_retry_queue_past_its_cap_counts_one_per_evicted_retry" },
    Row { site: "agc_relay.rs::Dispatcher::offer (no send slot; retried)", reason: "relay.deferred", kind: Kind::Deferral, test: "story_16_30_a_send_with_no_permit_is_a_deferral_and_no_drop_counter_moves" },
    Row { site: "agc_block_relay.rs::run (BlockRelayQueue::dropped)", reason: "block_relay.queue_full", kind: Kind::Drop, test: "story_16_30_the_block_queue_dropping_its_oldest_is_counted" },
    Row { site: "agc_block_relay.rs::tip_allows_push (the tip could not be read)", reason: "block_relay.tip_unreadable", kind: Kind::Drop, test: "story_16_30_a_tip_that_could_not_be_read_is_a_counted_drop" },
    Row { site: "agc_block_relay.rs::tip_allows_push (no longer the tip)", reason: "block_relay.superseded", kind: Kind::Supersession, test: "story_16_30_a_block_that_is_no_longer_the_tip_is_a_supersession" },
    Row { site: "agc_block_relay.rs::next_turn (a running sync has more blocks behind this one)", reason: "block_relay.catching_up", kind: Kind::Deferral, test: "block_relay_a_sync_of_many_blocks_announces_only_its_last" },
    Row { site: "agc_block_relay.rs::run (connectivity.get_active_connections fails)", reason: "block_relay.no_connection_list", kind: Kind::Drop, test: "story_16_30_no_connection_list_is_counted" },
    Row { site: "agc_block_relay.rs::dispatch_block (MAX_CONCURRENT_SENDS, or the peer's MAX_IN_FLIGHT_PER_PEER; skipped: the poll recovers)", reason: "block_relay.no_permit", kind: Kind::Drop, test: "story_16_30_a_push_skipped_at_the_permit_cap_is_counted" },
    Row { site: "agc_block_relay.rs::settle_round (the push timed out or failed)", reason: "block_relay.send_failed", kind: Kind::Drop, test: "story_16_30_a_push_that_timed_out_or_failed_is_counted" },
    Row { site: "agc_block_relay.rs::over_frame (more than one RPC frame; the poll's sync carries it)", reason: "block_relay.over_frame", kind: Kind::Deferral, test: "story_16_30_a_block_over_one_frame_is_a_deferral" },
    Row { site: "agc_peer_sync.rs::run (connectivity.get_active_connections fails)", reason: "sync.no_connection_list", kind: Kind::Drop, test: "story_16_30_a_poll_round_with_no_connection_list_is_counted" },
    Row { site: "agc_peer_sync.rs::sync_and_report (End::NoWork, the peer is boxed)", reason: "sync.no_work_box", kind: Kind::Drop, test: "story_16_30_a_zero_work_box_is_counted" },
    Row { site: "agc_peer_sync.rs::sync_and_report (a branch that cannot be taken: the peer is asked again after the short period)", reason: "sync.set_aside", kind: Kind::Deferral, test: "a_branch_past_the_rewind_cap_costs_no_body_and_sets_the_peer_aside" },
    Row { site: "agc_peer_sync.rs::sync_and_report (End::Ceiling)", reason: "sync.ceiling", kind: Kind::Drop, test: "story_16_30_a_sync_that_reaches_its_ceiling_is_counted" },
    Row { site: "agc_peer_sync.rs::poll_one (Decision::GateBusy: another sync holds the gate; the next poll asks again)", reason: "sync.gate_busy", kind: Kind::Deferral, test: "story_20_25_a_poll_turned_away_by_the_gate_is_counted" },
    Row { site: "junk_defence.rs::admit_verification_for (the peer over its quota)", reason: "junk.peer_over_quota", kind: Kind::Drop, test: "story_16_30_junk_peer_over_quota_counts" },
    Row { site: "junk_defence.rs::admit_verification_for (the node's budget spent)", reason: "junk.node_budget", kind: Kind::Drop, test: "story_16_30_junk_node_budget_counts" },
    Row { site: "junk_defence.rs::admit_verification_for (the contended per-peer share)", reason: "junk.contended_share", kind: Kind::Drop, test: "story_16_30_junk_contended_share_counts" },
];

/// Sites that look like a drop and are not one, and why. Not counted, on purpose.
const NOT_A_DROP: &[(&str, &str)] = &[
    ("agc_relay.rs::send_one", "an answered send, accepted, refused or banned, is the peer's decision, not a drop (a busy answer is a failed send: retried, and counted if given up)"),
    ("agc_block_relay.rs::settle_round (an answered push)", "an answered push, even \"needs sync\", is the peer's decision; the poll syncs it"),
    ("agc_peer_sync.rs::report_error", "a ban is the ban policy's own accounting (`FaultClass`); the peer was refused for a named fault, nothing admitted was lost"),
    ("agc_peer_sync.rs::sync_and_report (End::Preempted)", "a proven peer took the gate before this sync verified anything; ours is unchanged and nothing is lost"),
];

/// The words a log line uses when it says a thing was not sent. A log MACRO that says one of them is a drop at a log level with no counter.
const DROP_WORDS: &[&str] = &["unsent", "unpushed", "dropped", "skipped", "given up", "not pushed", "not sent", "boxed", "goes unsent"];

/// A log macro that says a drop word and is on this list (by a fragment of its text) is a deliberate exception. Empty: every drop goes through `drop_counters`.
const ALLOWED_LOG_LINES: &[&str] = &[];

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The five modules of the ruling: the three tasks of this crate, the relay queue and the junk-proof defence of `tari_core`.
fn modules() -> Vec<(&'static str, PathBuf)> {
    let core = manifest().join("../../base_layer/core/src/agc_service");
    vec![
        ("agc_relay.rs", manifest().join("src/agc_relay.rs")),
        ("agc_block_relay.rs", manifest().join("src/agc_block_relay.rs")),
        ("agc_peer_sync.rs", manifest().join("src/agc_peer_sync.rs")),
        ("item_relay.rs", core.join("item_relay.rs")),
        ("junk_defence.rs", core.join("junk_defence.rs")),
    ]
}

/// The code of a source file: everything before its first test MODULE (a `#[cfg(test)]` on one item inside the code does not end it).
fn code_of(src: &str) -> &str {
    src.split("#[cfg(test)]\nmod ").next().unwrap_or(src)
}

/// The text of the macro call that starts at `at` (balanced parentheses, strings skipped).
fn call_at(s: &str, at: usize) -> &str {
    let bytes = s.as_bytes();
    let (mut depth, mut in_str, mut k) = (0usize, false, s[at..].find('(').map_or(at, |o| at + o));
    while k < bytes.len() {
        match bytes[k] {
            b'"' if k == 0 || bytes[k - 1] != b'\\' => in_str = !in_str,
            b'(' if !in_str => depth += 1,
            b')' if !in_str => {
                depth -= 1;
                if depth == 0 {
                    return &s[at..=k];
                }
            },
            _ => {},
        }
        k += 1;
    }
    &s[at..]
}

/// Every log macro in `code` whose text says a drop word and is not on `allowed`: `(line, text)`.
fn unlisted_drop_lines(code: &str, allowed: &[&str]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for level in ["debug!(", "info!(", "warn!(", "error!(", "trace!("] {
        for (at, _) in code.match_indices(level) {
            let call = call_at(code, at);
            let lower = call.to_lowercase();
            if DROP_WORDS.iter().any(|w| lower.contains(w)) && !allowed.iter().any(|a| call.contains(a)) {
                out.push((code[..at].matches('\n').count() + 1, call.replace('\n', " ")));
            }
        }
    }
    out.sort();
    out
}

fn sources_text() -> String {
    let mut all = String::new();
    let mut stack = vec![manifest().join("src"), manifest().join("../../base_layer/core/src/agc_service")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                all.push_str(&std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    all
}

#[test]
fn every_reason_has_exactly_one_row_with_its_kind_and_an_existing_test() {
    let all = sources_text();
    let mut known: Vec<(&str, Kind)> = DropReason::ALL.iter().map(|r| (r.name(), r.kind())).collect();
    known.extend(JunkDrop::ALL.iter().map(|j| (j.name(), Kind::Drop)));
    for (name, kind) in &known {
        let rows: Vec<&Row> = TABLE.iter().filter(|r| r.reason == *name).collect();
        assert_eq!(rows.len(), 1, "{name}: {} rows in the inventory, need exactly one", rows.len());
        assert_eq!(rows[0].kind, *kind, "{name}: the row's kind differs from the enum's");
        assert!(all.contains(&format!("fn {}(", rows[0].test)), "{name}: the test `{}` does not exist", rows[0].test);
        assert!(!rows[0].site.is_empty());
    }
    assert_eq!(TABLE.len(), known.len(), "a row names a reason that does not exist");
    for (site, why) in NOT_A_DROP {
        assert!(!site.is_empty() && why.len() > 20, "a not-a-drop site says why");
    }
}

#[test]
fn every_drop_reason_is_wired_in_its_own_module() {
    let module_of = |name: &str| match name.split('.').next().unwrap() {
        "relay" => "agc_relay.rs",
        "block_relay" => "agc_block_relay.rs",
        "sync" => "agc_peer_sync.rs",
        other => panic!("{name}: no module for `{other}`"),
    };
    let mods = modules();
    for r in DropReason::ALL {
        let file = module_of(r.name());
        let (_, path) = mods.iter().find(|(n, _)| *n == file).unwrap();
        let src = std::fs::read_to_string(path).unwrap();
        let variant = format!("DropReason::{r:?}");
        assert!(code_of(&src).contains(&variant), "{}: {file}'s code never names {variant}: the reason is declared and never counted", r.name());
    }
    // The junk reasons are counted in `junk_defence.rs` through one function.
    let (_, junk) = mods.iter().find(|(n, _)| *n == "junk_defence.rs").unwrap();
    let junk = std::fs::read_to_string(junk).unwrap();
    for j in JunkDrop::ALL {
        assert!(code_of(&junk).contains(&format!("JunkDrop::{j:?}")), "{}: never counted", j.name());
    }
}

#[test]
fn no_log_line_in_the_five_modules_says_a_drop_without_a_counter() {
    for (name, path) in modules() {
        let src = std::fs::read_to_string(&path).unwrap();
        let found = unlisted_drop_lines(code_of(&src), ALLOWED_LOG_LINES);
        assert!(
            found.is_empty(),
            "{name}: a log line says a thing was dropped, skipped, unsent or boxed and no counter holds it (go through `drop_counters::note`, or add its row to the inventory): {found:#?}"
        );
    }
}

/// The scan is shown FAILING: a planted `debug!` in its own fixture is found, and a counted line (through `note`) and an allowed one are not.
#[test]
fn the_guard_fails_on_a_planted_unlisted_debug_line() {
    let fixture = r#"
fn f() {
    debug!(target: LOG_TARGET, "no connection list; an admitted item goes unsent: {e}");
    drop_counters::note(DropReason::RelayNoConnectionList, "an item goes unsent");
    info!(target: LOG_TARGET, "peer {peer}: it was skipped");
    warn!(target: LOG_TARGET, "fine: nothing here");
}
"#;
    let found = unlisted_drop_lines(fixture, &[]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0].0, 3, "it names the planted line");
    assert!(found[0].1.contains("goes unsent"));
    // A line on the allow-list is let through; the real list is empty, so nothing is let through in the modules.
    assert_eq!(unlisted_drop_lines(fixture, &["it was skipped"]).len(), 1);
    assert!(ALLOWED_LOG_LINES.is_empty());
    let _ = Path::new("");
}
