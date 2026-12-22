//! Story 20.20 (D-834, AGC-09, AGC-24): the sync gate as a state machine, the sync wire messages and the gossip handlers are fuzzed.
//!
//! These tests are what makes a green fuzz run MEAN something: each gate invariant is shown FAILING on a hand-made bad state, the bound check is shown able to fail on the real
//! gate, honest scripts are shown to pass with the events they claim to exercise, and the two cargo features that export node code to this crate are shown off by default.
mod common;
use agc_fuzz_targets::{
    alloc_guard::guard_installed,
    checks::*,
    install_guard_allocator,
    sync_gate::{run_script, run_script_with_bound, stated_bound, violations, waiter_ttl, Observed, DIALLED, PEERS},
};
use common::*;
use std::time::Duration;

install_guard_allocator!();

fn seed(target: &str, name: &str) -> Vec<u8> {
    std::fs::read(crate_dir().join("seeds").join(target).join(name)).unwrap_or_else(|e| panic!("seeds/{target}/{name}: {e}"))
}

fn ask(p: u8) -> Vec<u8> {
    vec![0, p]
}
fn adv(secs: u8, shift: u8) -> Vec<u8> {
    vec![1, secs, shift]
}
const PROGRESS: u8 = 2;
const TIP: u8 = 3;
const FINISH: u8 = 4;

fn good() -> Observed {
    Observed { is_held: true, live_unpreempted: 1, waiting: 3, peers: PEERS, ..Observed::default() }
}

#[test]
fn story_20_20_each_gate_invariant_fails_on_a_hand_made_bad_state() {
    assert!(violations(&good()).is_empty(), "the control state must hold every invariant");
    assert!(violations(&Observed { peers: PEERS, ..Observed::default() }).is_empty(), "a free gate with nobody waiting holds every invariant");
    let bad: Vec<(&str, Observed)> = vec![
        ("two holders", Observed { live_unpreempted: 2, ..good() }),
        ("a grant over a holder that was not pre-empted", Observed { double_grants: 1, ..good() }),
        ("held and nobody holds", Observed { live_unpreempted: 0, is_held: true, ..good() }),
        ("free and somebody holds", Observed { is_held: false, ..good() }),
        ("a dialed peer waits past the bound", Observed { overdue: vec![(2, stated_bound() + Duration::from_secs(1), stated_bound())], ..good() }),
        ("standing with no finished sync", Observed { standing_without_sync: vec![7], ..good() }),
        ("a lease with verified work was pre-empted", Observed { preempted_after_progress: 1, ..good() }),
        ("a pre-empted lease reads verified work", Observed { preempted_reads_work: 1, ..good() }),
        ("more waiters than peers", Observed { waiting: PEERS + 1, ..good() }),
        ("more waiters than the gate's own cap", Observed { waiting: 5_000, peers: 10_000, ..good() }),
    ];
    for (what, o) in &bad {
        assert!(!violations(o).is_empty(), "{what}: no invariant fired, so a green run would say nothing about it");
    }
}

#[test]
fn story_20_20_the_stated_bound_is_the_gates_own_and_the_ttl_is_derived_from_it() {
    assert!(DIALLED as u32 <= agc_node::fuzz_entry::MAX_DIALLED_WAITERS);
    assert_eq!(waiter_ttl(), Duration::from_secs(32), "WAITER_TTL is 3 x TIP_TIMEOUT + POLL_INTERVAL (agc_sync_gate.rs)");
    assert_eq!(stated_bound(), agc_node::fuzz_entry::dialled_grant_bound(DIALLED as u32, agc_node::fuzz_entry::MAX_TURN));
    assert!(stated_bound() <= agc_node::fuzz_entry::DIALLED_GRANT_BOUND, "six dialed peers wait no longer than the sixteen the constant is stated for");
}

#[test]
fn story_20_20_honest_scripts_hold_every_invariant_and_exercise_what_they_claim() {
    assert!(guard_installed());
    // a stranger is seasoned, granted, verifies a step, moves the tip and finishes: it is the one peer that earned standing
    let earn = [ask(10), adv(3, 0), ask(10), vec![PROGRESS, TIP, FINISH]].concat();
    let out = run_script(&earn).expect("an honest sync holds every invariant");
    assert_eq!((out.grants, out.credited), (1, 1), "{out:?}");
    // the same sync without a moved tip, then one that is cancelled, earn nothing
    let no_tip = [ask(10), adv(3, 0), ask(10), vec![PROGRESS, FINISH]].concat();
    assert_eq!(run_script(&no_tip).unwrap().credited, 0);
    let cancelled = [ask(10), adv(3, 0), ask(10), vec![PROGRESS, TIP, 5]].concat();
    assert_eq!(run_script(&cancelled).unwrap().credited, 0);
    // a proven peer takes the gate from a dialed holder that verified nothing
    let preempt = [earn.clone(), ask(0), ask(10)].concat();
    let out = run_script(&preempt).expect("a pre-emption holds every invariant");
    assert_eq!(out.preemptions, 1, "{out:?}");
    // ... and never from one that verified a step
    let kept = [earn, ask(0), vec![PROGRESS], ask(10)].concat();
    assert_eq!(run_script(&kept).unwrap().preemptions, 0);
    // every seed of the gate target runs clean
    for p in read_dir_sorted(&crate_dir().join("seeds").join("sync_gate")) {
        run_script(&std::fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    }
}

#[test]
fn story_20_20_a_dialed_peer_behind_a_long_holder_is_granted_when_the_holder_ends() {
    // peer 0 holds; peer 1 (dialed) asks every 10 s while 0 verifies one step and keeps the gate to the ceiling; the longest wait is the holder's turn, inside the stated bound
    let mut s = [ask(0), vec![0, 1, PROGRESS]].concat();
    // 270 rounds of 30 s (8,100 s, as 800 rounds of 10 s meant to cover) inside the harness's MAX_EVENTS (600 events: 800 rounds made 1,602 and were cut near
    // 3,000 s, before the holder's turn could end; the owed run of 2026-12-10). 30 s stays under the gate's WAITER_TTL, so the dialed peer is never forgotten
    for _ in 0..270 {
        s.extend(adv(30, 0));
        s.extend(ask(1));
    }
    let out = run_script(&s).expect("the wait of a dialed peer is inside the stated bound");
    assert!(out.grants >= 2 && out.longest_dialled_wait > Duration::from_secs(1000) && out.longest_dialled_wait <= stated_bound(), "{out:?}");
}

#[test]
fn story_20_20_the_bound_check_can_fail_on_the_real_gate() {
    // the same wait, held to a bound of one second: the check must fire, or a green run proves nothing about the bound
    let s = [ask(0), ask(1), adv(5, 0), ask(1)].concat();
    assert!(run_script(&s).is_ok());
    let err = run_script_with_bound(&s, Duration::from_secs(1)).expect_err("a wait of 5 s is over a bound of 1 s");
    assert!(err.contains("the bound"), "{err}");
}

#[test]
fn story_20_20_the_check_functions_take_every_seed_and_report_a_broken_invariant_as_a_panic() {
    assert!(guard_installed());
    for target in ["sync_gate", "sync_pieces", "sync_tip", "sync_requests", "sync_replies", "sync_text", "dht_envelope", "dht_envelope_body", "dht_peer_claim", "domain_header", "ping_pong"] {
        let check = agc_fuzz_targets::registry::check_of(target).unwrap_or_else(|| panic!("{target} has no check"));
        let inputs = inputs_of(target);
        assert!(!inputs.is_empty(), "{target} has no seed");
        for p in inputs {
            run(check, &std::fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{target}: {}: {e}", p.display()));
        }
    }
    // a script that cannot be a gate script is just bytes: no panic, whatever they are
    for len in [0usize, 1, 2, 3, 7, 64, 513] {
        must_pass(check_sync_gate, &vec![0xFF; len], "all-ff");
        must_pass(check_sync_gate, &vec![0x00; len], "all-zero");
        must_pass(check_sync_pieces, &vec![0xFF; len], "all-ff");
    }
}

fn must_pass(check: fn(&[u8]), data: &[u8], what: &str) {
    if let Err(why) = run(check, data) {
        panic!("{what} ({} bytes): {why}", data.len());
    }
}

#[test]
fn story_20_20_the_pieces_seeds_reach_the_accept_and_the_refusal_branches() {
    use tari_core::base_node::sync::agc_sync::{BlockReassembly, PieceReservations, Step};
    // the honest seed is the reassembly's own fixture: two pieces make one block of 64 B
    let table = std::sync::Arc::new(PieceReservations::with_limits(PIECE_LIMITS.ceiling, PIECE_NODE_BUDGET));
    let mut r = BlockReassembly::new(PIECE_LIMITS, table.clone(), b"peer-a", 3, 1, None);
    let now = std::time::Instant::now();
    assert_eq!(r.push(tari_core::base_node::sync::agc_sync::start_piece(3, 64), now), Ok(Step::More));
    assert_eq!(table.reserved(), 64);
    assert_eq!(r.push(tari_core::base_node::sync::agc_sync::chunk_piece(0, vec![1; 32]), now), Ok(Step::More));
    match r.push(tari_core::base_node::sync::agc_sync::chunk_piece(1, vec![2; 32]), now) {
        Ok(Step::Block { height: 3, bytes }) => assert_eq!(bytes.len(), 64),
        other => panic!("{other:?}"),
    }
    assert!(table.is_empty());
    for name in ["py-one-block-two-pieces", "py-two-peers-interleaved", "py-full-block-of-1024", "py-node-budget-full", "py-idle-timeout", "py-over-our-own-cap"] {
        must_pass(check_sync_pieces, &seed("sync_pieces", name), name);
    }
}

#[test]
fn story_20_20_the_dht_seeds_decode_where_they_are_honest() {
    use tari_comms_dht::fuzz_entry::{discovery, discovery_response, envelope, envelope_body, join};
    let env = envelope(&seed("dht_envelope", "py-join")).expect("an honest envelope decodes");
    assert!(env.canonical, "the honest envelope seed is the canonical encoding");
    assert!(!envelope(&seed("dht_envelope", "py-non-canonical-field-order")).expect("decodes").canonical, "a body before a header is a second spelling and is not canonical");
    assert!(envelope(&seed("dht_envelope", "py-repeated-body")).is_some_and(|d| !d.canonical));
    assert!(envelope_body(&seed("dht_envelope_body", "py-sixteen-parts")).is_some());
    assert!(envelope_body(&seed("dht_envelope_body", "py-seventeen-parts")).is_none(), "more than sixteen parts is refused");
    assert!(envelope_body(&seed("dht_envelope_body", "py-empty-parts-flood-1025")).is_none(), "1,025 empty parts are over the decode budget");
    for (f, name) in [(join as fn(&[u8]) -> _, "join"), (discovery, "discovery"), (discovery_response, "discovery-response")] {
        assert!(f(&seed("dht_peer_claim", &format!("py-{name}"))[1..]).is_some(), "{name}: an honest message decodes");
        assert!(f(&seed("dht_peer_claim", &format!("py-{name}-1025-addresses"))[1..]).is_none(), "{name}: 1,025 addresses are over the decode budget");
    }
}

fn manifests_outside_fuzz(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let kind = e.file_type().unwrap();
        if kind.is_dir() {
            let skipped = name.starts_with('.') || ["target", "vendor", "node_modules", "ci-local"].contains(&name.as_str()) || (dir == root && name == "fuzz");
            if !skipped {
                manifests_outside_fuzz(&p, root, out);
            }
        } else if name == "Cargo.toml" {
            out.push(p);
        }
    }
}

#[test]
fn story_20_20_the_fuzzing_features_that_export_node_code_are_off_by_default() {
    let root = crate_dir().join("..");
    let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    for (manifest, lib, doorway) in [
        ("node/applications/agc_node/Cargo.toml", "node/applications/agc_node/src/lib.rs", "#[cfg(feature = \"fuzzing\")]\n#[doc(hidden)]\npub mod fuzz_entry"),
        ("node/comms/dht/Cargo.toml", "node/comms/dht/src/lib.rs", "#[cfg(feature = \"fuzzing\")]\n#[doc(hidden)]\npub mod fuzz_entry;"),
        ("node/base_layer/p2p/Cargo.toml", "node/base_layer/p2p/src/lib.rs", "#[cfg(feature = \"fuzzing\")]\n#[doc(hidden)]\npub mod fuzz_entry;"),
    ] {
        let m = read(&root.join(manifest));
        let features = m.split("[features]").nth(1).expect("[features]").split("\n[").next().unwrap();
        assert!(features.lines().any(|l| l.trim() == "fuzzing = []"), "{manifest}: the feature is declared empty");
        let default = features.lines().find(|l| l.trim_start().starts_with("default")).unwrap_or("default = []");
        assert!(!default.contains("fuzzing"), "{manifest}: no default set may switch the doorway on");
        assert!(!features.lines().any(|l| !l.trim_start().starts_with('#') && !l.trim_start().starts_with("fuzzing") && l.contains("\"fuzzing\"")), "{manifest}: no other feature turns it on");
        assert!(read(&root.join(lib)).contains(doorway), "{lib}: the module exists only under the feature");
    }
    let mut manifests = Vec::new();
    manifests_outside_fuzz(&root, &root, &mut manifests);
    assert!(manifests.len() > 10, "the scan found {} manifests", manifests.len());
    for p in manifests {
        for line in read(&p).lines().filter(|l| !l.trim_start().starts_with('#')) {
            let names_it = line.contains("agc_node") || line.contains("tari_comms_dht") || line.contains("tari_p2p");
            assert!(!(names_it && line.contains("fuzzing")), "{}: turns a doorway to node code on outside fuzz/: {line}", p.display());
        }
    }
}
