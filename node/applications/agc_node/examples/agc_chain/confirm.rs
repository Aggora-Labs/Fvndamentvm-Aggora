// Copyright 2026. The AggoraCoin Project
//
// ⭐ **Story 16.30 (D-823, principle 1: a tool must not report a success it did not see): the ONE confirm function the tools use, with distinct exit codes.**
// DW-1038: `agc_pay confirm` exited 0 and recorded a spend for a payment that was never mined (a relay fault, DW-1037), which silently locked the note. A caller
// that read only the exit code was told "paid". Here every answer of `wallet::submit::confirm`, and every transport error, maps to ONE outcome and ONE code, and
// ONLY `included` exits 0.
//
// Story 21.19 and 21.9: the wallet records no spend and moves no payment on a node's word. `included` and `conflict` rest on the record the wallet's own
// SCAN made of the payment (`agc_pay confirm` scans first), `--depth` blocks below the wallet's tip; a deep answer of a node with no such record is
// `unknown` (`held`).
//
// | outcome         | code | what it says                                                                                                   | the note        |
// |-----------------|------|----------------------------------------------------------------------------------------------------------------|-----------------|
// | `included`      | 0    | THIS payment is in a block, deep enough                                                                        | recorded spent  |
// | `not_included`  | 10   | nothing the wallet holds decides it: never mined, not that deep yet, reorged out, or in a block read without    | as the scan     |
// |                 |      | the payment's file (no record is not "not included": rescan before paying again)                              | left it         |
// | `unknown`       | 11   | the node was unreachable, answered an error, or two nodes did not agree (`held`): nothing was learned           | spendable       |
// | `no_evidence`   | 12   | the node says "final" and shows no block evidence for it (Story 16.6's stub)                                     | spendable       |
// | `evidence_fails`| 13   | the node's evidence does not hold                                                                                | spendable       |
// | `conflict`      | 14   | a DIFFERENT payment spent the note (`superseded`): this one was never paid                                       | recorded spent (it IS spent, by the other payment) |
// | `usage`         | 64   | not a payment file, or the wallet or node address could not be opened                                           | untouched       |
//
// Test tooling, never shipped. The wallet's own `confirm` decides what is recorded; this module only names what it decided.
#![allow(dead_code)]
use std::path::Path;

use wallet::{
    store::Store,
    submit::{self, Confirmation, SubmitError, Transport},
};

/// What a confirm came to. The codes are fixed here and a test pins each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Included,
    NotIncluded,
    Unknown,
    NoEvidence,
    EvidenceFails,
    Conflict,
    Usage,
}

impl Outcome {
    pub const ALL: [Outcome; 7] = [
        Outcome::Included,
        Outcome::NotIncluded,
        Outcome::Unknown,
        Outcome::NoEvidence,
        Outcome::EvidenceFails,
        Outcome::Conflict,
        Outcome::Usage,
    ];

    /// The process exit code. Only `Included` is 0; each other outcome has its own.
    pub const fn code(self) -> u8 {
        match self {
            Outcome::Included => 0,
            Outcome::NotIncluded => 10,
            Outcome::Unknown => 11,
            Outcome::NoEvidence => 12,
            Outcome::EvidenceFails => 13,
            Outcome::Conflict => 14,
            Outcome::Usage => 64,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Outcome::Included => "included",
            Outcome::NotIncluded => "not_included",
            Outcome::Unknown => "unknown",
            Outcome::NoEvidence => "no_evidence",
            Outcome::EvidenceFails => "evidence_fails",
            Outcome::Conflict => "conflict",
            Outcome::Usage => "usage",
        }
    }

    /// An outcome in which the node GAVE an answer about the payment (it is, is not yet, or lost to another): the ten-node harness reads these as results
    /// with `--report-only`. A tool that learned nothing, or was shown evidence that does not hold, is never one.
    pub const fn is_an_answer(self) -> bool {
        matches!(self, Outcome::Included | Outcome::NotIncluded | Outcome::Conflict)
    }

    /// The process exit code: the outcome's own code, except that `--report-only` turns an ANSWER of the node into 0. The one place that decision is made.
    pub const fn exit_code(self, report_only: bool) -> u8 {
        if report_only && self.is_an_answer() {
            0
        } else {
            self.code()
        }
    }
}

/// The result of [`confirm_payment`]: the outcome, the wallet's own verdict word (the names `agc_live.py` reads), and the words that say why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmed {
    pub outcome: Outcome,
    /// `included`, `superseded`, `not_yet`, `no_evidence`, `evidence_fails`, `held`, or `error`.
    pub verdict: &'static str,
    pub why: String,
}

/// ⭐ **The one function.** Ask the chain, through `transport`, whether it holds the payment at `path`, and name the answer. The wallet's `confirm` does the recording;
/// a refused confirm (everything but `included` and `conflict`) leaves the note spendable and the file where it is.
pub fn confirm_payment(path: &Path, transport: &dyn Transport, store: &mut Store, depth: u64) -> Confirmed {
    outcome_of(submit::confirm(path, transport, store), depth)
}

/// The mapping alone, from what `submit::confirm` returned. Every arm is listed: a new `Confirmation` is a compile error here, never a silent success.
pub fn outcome_of(r: Result<Confirmation, SubmitError>, depth: u64) -> Confirmed {
    let c = |outcome, verdict, why: String| Confirmed { outcome, verdict, why };
    match r {
        Ok(Confirmation::Included) => c(Outcome::Included, "included", format!("the chain holds this payment at depth {depth}")),
        Ok(Confirmation::NotYet) => c(
            Outcome::NotIncluded,
            "not_yet",
            format!("the wallet's scan has no record of this payment {depth} blocks deep (never mined, not that deep yet, mined and then reorged out, or in a block read without this file); nothing was moved"),
        ),
        Ok(Confirmation::Superseded) => c(
            Outcome::Conflict,
            "superseded",
            format!("the chain spent that note at depth {depth} by a DIFFERENT payment; this payment was never paid (the note is recorded spent, it is)"),
        ),
        Ok(Confirmation::NoEvidence) => c(Outcome::NoEvidence, "no_evidence", "the node says the payment is final and shows no evidence for it; nothing is recorded".to_string()),
        Ok(Confirmation::EvidenceFails(w)) => c(Outcome::EvidenceFails, "evidence_fails", format!("the node's inclusion evidence does not hold: {w}; nothing is recorded")),
        Ok(Confirmation::Held(w)) => c(Outcome::Unknown, "held", format!("the answer was not acted on: {w}; nothing is recorded")),
        Err(e @ SubmitError::NotAPayment(..)) => c(Outcome::Usage, "error", e.to_string()),
        Err(e) => c(Outcome::Unknown, "error", format!("nothing was learned: {e}; nothing is recorded")),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use wallet::{
        inclusion::PaymentWatch,
        keys::Address,
        store::{Kdf, Store, TreeBlock},
        submit::{EvidenceState, Inclusion, NodeClaim, TransportError},
    };

    use super::*;

    /// A node that says what it is told to: an inclusion, evidence, or a failure.
    struct Node {
        claim: Result<NodeClaim, TransportErrorKind>,
        asked: Cell<u32>,
    }

    #[derive(Clone)]
    enum TransportErrorKind {
        Down,
        Rejected(&'static str),
    }

    impl Transport for Node {
        fn submit(&self, _: &[u8]) -> Result<(), TransportError> {
            unreachable!("confirm never submits")
        }
        fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
            unreachable!("the report is asked for")
        }
        fn inclusion_report(&self, _: &[u8]) -> Result<NodeClaim, TransportError> {
            self.asked.set(self.asked.get() + 1);
            match &self.claim {
                Ok(c) => Ok(c.clone()),
                Err(TransportErrorKind::Down) => Err(TransportError::Unreachable("connection refused".into())),
                Err(TransportErrorKind::Rejected(r)) => Err(TransportError::Rejected((*r).into())),
            }
        }
    }

    fn says(inclusion: Inclusion, evidence: EvidenceState) -> Node {
        Node { claim: Ok(NodeClaim { evidence, ..NodeClaim::bare(inclusion) }), asked: Cell::new(0) }
    }

    /// A wallet store and one synthetic payment file (`root | nullifier | ...`, exactly `wire_size()` long; the layout is pinned in the wallet's `tests/send.rs`).
    fn setup(name: &str) -> (std::path::PathBuf, Store, [u8; 32]) {
        let d = std::env::temp_dir().join(format!("agc-confirm-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let addr = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let store = Store::create(&d.join("w.agcw"), "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::LocalNet, &addr, true).unwrap();
        let nf = [0x5Cu8; 32];
        let mut wire = vec![0xAAu8; 32];
        wire.extend_from_slice(&nf);
        wire.resize(wallet::send::wire_size(), 9);
        wire[64..96].copy_from_slice(&OUTPUTS[0]);
        wire[96..128].copy_from_slice(&OUTPUTS[1]);
        std::fs::write(d.join("pay.bin"), &wire).unwrap();
        (d.join("pay.bin"), store, nf)
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// What a checked scan records of the payment at `pay` when block `height` holds `leaves` and lists `nf`: blocks 1..=`height` with their leaves
    /// (the ones below empty, block `height` with hash `hash`), then the wallet stands, checked, at block `tip`.
    fn scan_block_of(store: &mut Store, pay: &std::path::Path, nf: [u8; 32], height: u64, hash: [u8; 32], leaves: &[[u8; 32]], tip: u64) {
        let mut hasher = wallet::hash::Hasher::new().unwrap();
        let mut watch = PaymentWatch::default();
        assert!(watch.add(&std::fs::read(pay).unwrap(), pay));
        for h in 1..height {
            let tree = TreeBlock { hasher: &mut hasher, first_index: 0, leaves: &[], genesis_leaf: None };
            store.apply_scanned_block_spending(h, &[h as u8; 32], &[], Some(tree), &[]).unwrap();
        }
        let spend = wallet::store::Spend { commitment: [0x3C; 32], nullifier: nf };
        let matches = watch.match_block(0, leaves, &[nf]);
        let tree = TreeBlock { hasher: &mut hasher, first_index: 0, leaves, genesis_leaf: None };
        store.apply_scanned_block_matching(height, &hash, &[], Some(tree), &[spend], &matches, "").unwrap();
        store.set_last_scanned_height(tip).unwrap();
        store.mark_tree_verified().unwrap();
    }

    /// The two output commitments of `setup`'s payment (bytes 64..128 of the synthetic file).
    const OUTPUTS: [[u8; 32]; 2] = [[0x09; 32], [0x0A; 32]];

    /// The codes are pinned, distinct, and only `included` is 0.
    #[test]
    fn confirm_exit_codes_are_distinct_and_only_included_is_zero() {
        let codes: Vec<(u8, &str)> = Outcome::ALL.iter().map(|o| (o.code(), o.name())).collect();
        assert_eq!(codes, vec![(0, "included"), (10, "not_included"), (11, "unknown"), (12, "no_evidence"), (13, "evidence_fails"), (14, "conflict"), (64, "usage")]);
        let mut seen: Vec<u8> = codes.iter().map(|c| c.0).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), Outcome::ALL.len());
        assert_eq!(Outcome::ALL.iter().filter(|o| o.code() == 0).count(), 1);
    }

    /// ⭐ DW-1038's case, first: the payment was NEVER MINED (the node says not yet). Not a success; the note stays spendable and the file stays.
    #[test]
    fn confirm_a_payment_that_was_never_mined_is_not_included_and_the_note_stays_spendable() {
        let (pay, mut store, _) = setup("never");
        let r = confirm_payment(&pay, &says(Inclusion::NotYet, EvidenceState::NotOffered), &mut store, 1);
        assert_eq!((r.outcome, r.verdict), (Outcome::NotIncluded, "not_yet"));
        assert_ne!(r.outcome.code(), 0, "a payment the chain does not hold is never a success");
        assert!(r.why.contains("1 blocks deep"), "the reason names the depth: {}", r.why);
        assert!(store.spent_nullifiers().is_empty(), "nothing recorded: the note is still spendable");
        assert!(pay.exists(), "the payment file stays");
    }

    /// Mined and then reorged out: the node's answer is "not yet" again, and the earlier success is not remembered: not included, nothing recorded.
    #[test]
    fn confirm_a_payment_mined_and_then_reorged_out_is_not_included() {
        let (pay, mut store, nf) = setup("reorg");
        // Shallow: the node saw it in a block that is not deep enough, so it says not yet; the block then leaves the chain and the answer is the same.
        for _ in 0..2 {
            let r = confirm_payment(&pay, &says(Inclusion::NotYet, EvidenceState::NotOffered), &mut store, 6);
            assert_eq!(r.outcome, Outcome::NotIncluded);
            assert!(!store.spent_nullifiers().contains(&hex(&nf)));
        }
        assert!(pay.exists());
    }

    /// The node is unreachable, or answers an error: `unknown`, nothing recorded.
    #[test]
    fn confirm_a_node_that_is_unreachable_or_answers_an_error_is_unknown() {
        let (pay, mut store, _) = setup("down");
        for claim in [TransportErrorKind::Down, TransportErrorKind::Rejected("busy: too many status calls")] {
            let r = confirm_payment(&pay, &Node { claim: Err(claim), asked: Cell::new(0) }, &mut store, 1);
            assert_eq!((r.outcome, r.verdict), (Outcome::Unknown, "error"));
            assert_ne!(r.outcome.code(), 0);
            assert!(store.spent_nullifiers().is_empty() && pay.exists());
        }
    }

    /// The node says "final" and shows no evidence (Story 16.6's stub), or evidence that does not hold: each its own code, nothing recorded.
    #[test]
    fn confirm_a_node_that_claims_final_with_no_evidence_is_refused_by_name() {
        let (pay, mut store, _) = setup("noevidence");
        let r = confirm_payment(&pay, &says(Inclusion::Included, EvidenceState::Missing), &mut store, 1);
        assert_eq!((r.outcome, r.verdict, r.outcome.code()), (Outcome::NoEvidence, "no_evidence", 12));
        let r = confirm_payment(&pay, &says(Inclusion::Included, EvidenceState::Failed("the hash chain does not reach the tip".into())), &mut store, 1);
        assert_eq!((r.outcome, r.verdict, r.outcome.code()), (Outcome::EvidenceFails, "evidence_fails", 13));
        assert!(r.why.contains("the hash chain"), "{}", r.why);
        assert!(store.spent_nullifiers().is_empty(), "nothing recorded on a claim without evidence");
        assert!(pay.exists());
    }

    /// Story 18.4's evidence for "a different payment of this coin was mined": a header for block 7 that does not place `wire`, and the wallet's own copy of block 7
    /// being that very block (`scanned`) or another. The store scans empty blocks 1..=7.
    fn superseded_evidence(store: &mut Store, pay: &std::path::Path, scanned: bool, seen: &[[u8; 32]]) -> EvidenceState {
        use wallet::evidence::{check, forge_for_test, Listed};
        let wire = std::fs::read(pay).unwrap();
        let mut e = forge_for_test(0x29, &wire, 2, 4);
        e.listed = Listed::NotInBlock;
        let checked = check(&e, &wire, 0x29).expect("the evidence holds together");
        for h in 1..=checked.height {
            let hash = if h == checked.height && scanned { e.block_hash } else if h == checked.height { [0xEE; 32] } else { [h as u8; 32] };
            let spends: Vec<_> = seen.iter().filter(|_| h == checked.height).map(|nf| wallet::store::Spend { commitment: [0x3C; 32], nullifier: *nf }).collect();
            store.apply_scanned_block_spending(h, &hash, &[], None, &spends).unwrap();
        }
        EvidenceState::Consistent(e, checked)
    }

    /// Another payment spent the note: `conflict`. Story 21.9: it rests on the wallet's own record, a scanned block that lists the nullifier and holds
    /// neither output, `--depth` below the wallet's tip. The note IS spent (by the other payment), and the words say this payment was never paid.
    #[test]
    fn confirm_a_note_spent_by_another_payment_is_a_conflict() {
        let (pay, mut store, nf) = setup("conflict");
        scan_block_of(&mut store, &pay, nf, 7, [7; 32], &[[0x0B; 32], [0x0C; 32]], 8);
        let claim = NodeClaim { needed_depth: Some(1), ..NodeClaim::bare(Inclusion::Superseded) };
        let r = confirm_payment(&pay, &Node { claim: Ok(claim), asked: Cell::new(0) }, &mut store, 1);
        assert_eq!((r.outcome, r.verdict, r.outcome.code()), (Outcome::Conflict, "superseded", 14));
        assert!(r.why.contains("never paid"), "{}", r.why);
        assert!(store.spent_nullifiers().contains(&hex(&nf)), "the note is spent on the chain, so it is recorded");
    }

    /// The refusal case of the same gate: a bare "superseded" (no evidence), and evidence for a block the wallet did not scan, are each held as `evidence_fails`, nothing recorded.
    #[test]
    fn confirm_a_bare_superseded_claim_or_one_for_a_block_the_wallet_did_not_scan_is_held() {
        let (pay, mut store, nf) = setup("bare-superseded");
        let r = confirm_payment(&pay, &says(Inclusion::Superseded, EvidenceState::NotOffered), &mut store, 1);
        assert_eq!((r.outcome, r.verdict, r.outcome.code()), (Outcome::EvidenceFails, "evidence_fails", 13));
        let (pay, mut store2, _) = setup("other-block");
        let evidence = superseded_evidence(&mut store2, &pay, false, &[]);
        let r = confirm_payment(&pay, &says(Inclusion::Superseded, evidence), &mut store2, 1);
        assert_eq!((r.outcome, r.outcome.code()), (Outcome::EvidenceFails, 13));
        assert!(store.spent_nullifiers().is_empty() && store2.spent_nullifiers().is_empty() && !store.spent_nullifiers().contains(&hex(&nf)));
        assert!(pay.exists(), "the payment stays in the outbox");
    }

    /// The one success: mined at the asked depth. Recorded, archived.
    #[test]
    fn confirm_a_mined_payment_at_the_asked_depth_is_included() {
        let (pay, mut store, nf) = setup("included");
        let says_included = || Node { claim: Ok(NodeClaim { needed_depth: Some(1), ..NodeClaim::bare(Inclusion::Included) }), asked: Cell::new(0) };
        // Story 21.9: a deep "included" over a payment the wallet's scan has no record of moves nothing.
        let r = confirm_payment(&pay, &says_included(), &mut store, 1);
        assert_eq!((r.outcome, r.verdict), (Outcome::Unknown, "held"));
        assert!(store.spent_nullifiers().is_empty() && pay.exists());
        scan_block_of(&mut store, &pay, nf, 1, [1; 32], &OUTPUTS, 2);
        let r = confirm_payment(&pay, &says_included(), &mut store, 1);
        assert_eq!((r.outcome, r.verdict, r.outcome.code()), (Outcome::Included, "included", 0));
        assert!(store.spent_nullifiers().contains(&hex(&nf)));
        assert!(!pay.exists(), "archived, never deleted");
    }

    /// A file that is not a payment is a usage error and touches nothing; two nodes that disagree are `unknown`.
    #[test]
    fn confirm_a_file_that_is_not_a_payment_is_usage_and_a_held_answer_is_unknown() {
        let (pay, mut store, _) = setup("usage");
        std::fs::write(&pay, b"not a payment").unwrap();
        let r = confirm_payment(&pay, &says(Inclusion::Included, EvidenceState::NotOffered), &mut store, 1);
        assert_eq!((r.outcome, r.outcome.code()), (Outcome::Usage, 64));
        assert!(store.spent_nullifiers().is_empty());
        let held = outcome_of(Ok(Confirmation::Held("the second node has not caught up".into())), 1);
        assert_eq!((held.outcome, held.verdict), (Outcome::Unknown, "held"));
    }

    /// `--report-only` is for a harness that reads `not_included` and `conflict` as results: only an ANSWER of the node may exit 0 there.
    #[test]
    fn confirm_report_only_lets_only_an_answer_exit_zero() {
        let answers: Vec<&str> = Outcome::ALL.iter().filter(|o| o.is_an_answer()).map(|o| o.name()).collect();
        assert_eq!(answers, vec!["included", "not_included", "conflict"]);
    }

    /// The exit decision `agc_pay confirm` takes, as a truth table: strict, only `included` is 0; `--report-only` adds the other two answers and nothing else.
    #[test]
    fn confirm_exit_code_truth_table() {
        for o in Outcome::ALL {
            assert_eq!(o.exit_code(false) == 0, o == Outcome::Included, "strict: {}", o.name());
            assert_eq!(o.exit_code(true) == 0, o.is_an_answer(), "report-only: {}", o.name());
            if o.exit_code(true) != 0 {
                assert_eq!(o.exit_code(true), o.code(), "{}", o.name());
            }
        }
    }
}
