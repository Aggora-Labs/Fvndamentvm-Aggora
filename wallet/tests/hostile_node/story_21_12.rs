//! Story 21.12 (D-835, package T-1): **a scripted hostile node against the REAL `agc-wallet` binary, its real store and its words**, one entry per row of the
//! AGC-16 report's section 2 and per finding T1 to T22, in [`REGISTRY`]. A row an earlier story closed and tested is not scripted again: the registry names
//! its test. A script asserts what the wallet PRINTED, what its STORE holds, and the state after `rescan`, and runs an honest control beside the lie.
//!
//! ⛔ **An EXPECTED-RED script** (`#[ignore = "expected red: ..."]`) asserts the DEFENDED behaviour, so it FAILS today under `-- --ignored` and shows the
//! lie. The story that closes the attack removes the `ignore`; [`story_21_12_the_open_attacks_are_listed`] then asks for the registry's line to follow.
//!
//! `[CANDIDATE]`. A script is one lie told one way by a stub on loopback; it is not a real node made hostile (Story 21.13) and it clears nothing (I-9).
use super::*;
use std::collections::BTreeSet;

// ---- the registry ---------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    /// An earlier story closed the attack and tests it: the tests named.
    Covered,
    /// A script of this story, in the ordinary (green) run.
    Script,
    /// A script of this story that asserts the defended behaviour and fails today; what closes it.
    ExpectedRed(&'static str),
    /// Not an attack a script can tell against the wallet's code: why is in the entry.
    NotAScript,
    /// Not written: why is in the entry. Never counted as covered.
    NotWritten,
}

struct Entry {
    id: &'static str,
    attack: &'static str,
    status: Status,
    /// `file::function`, with `file` relative to the repository root.
    tests: &'static [&'static str],
    prints: &'static str,
    store: &'static str,
    rescan: &'static str,
}

const HERE: &str = "wallet/tests/hostile_node/story_21_12.rs";
macro_rules! here {
    ($f:literal) => {
        concat!("wallet/tests/hostile_node/story_21_12.rs::", $f)
    };
}
macro_rules! hostile {
    ($f:literal) => {
        concat!("wallet/tests/hostile_node.rs::", $f)
    };
}
macro_rules! cli_send {
    ($f:literal) => {
        concat!("wallet/tests/cli_send.rs::", $f)
    };
}

const SAME: &str = "not asserted by the named test";

const REGISTRY: &[Entry] = &[
    Entry {
        id: "row 1",
        attack: "a self-consistent fictional chain",
        status: Status::Script,
        tests: &[here!("story_21_12_row_1_a_fictional_chain_is_believed_and_the_wallet_says_what_it_did_not_check")],
        prints: "the invented payments as found, from the node named; \"a chain a node invented, consistent with itself, passes this too\"",
        store: "the invented notes (accepted by D-803)",
        rescan: "same liar: the invented notes again; honest node: only the true ones",
    },
    Entry {
        id: "row 2",
        attack: "false inclusion",
        status: Status::Covered,
        tests: &[
            hostile!("a_false_final_whose_evidence_does_not_check_is_refused_and_the_payment_stays_in_the_outbox"),
            hostile!("an_included_claim_over_a_block_the_wallet_never_scanned_is_not_archived"),
            here!("story_21_12_rescan_after_the_closed_status_lies_leaves_the_store_true"),
        ],
        prints: "the claim as the node's, no \"Paid:\"",
        store: "payment in the outbox, nothing archived, no spend mark",
        rescan: "unchanged (the third test)",
    },
    Entry {
        id: "row 3",
        attack: "false spent-by, as a status claim",
        status: Status::Covered,
        tests: &[
            hostile!("a_false_superseded_is_archived_with_the_nodes_word_and_never_deleted"),
            here!("story_21_12_rescan_after_the_closed_status_lies_leaves_the_store_true"),
        ],
        prints: "the claim as the node's word",
        store: "kept with the node's word, never deleted",
        rescan: "unchanged under a false claim that moves nothing (the second test)",
    },
    Entry {
        id: "row 3 served spend",
        attack: "false spent-by, as a spend listed in a served block (DW-1913)",
        status: Status::ExpectedRed("DW-1913 (no story's criteria close it yet)"),
        tests: &[here!("story_21_12_row_3_a_false_spend_in_a_served_block_cannot_silently_take_a_coin")],
        prints: "nothing of it; that the note tree matches the node's; the coin is gone from `list`",
        store: "the note is counted spent on the node's list (the note root does not bind nullifiers)",
        rescan: "honest node: the note is counted again",
    },
    Entry {
        id: "row 4",
        attack: "omitted outputs",
        status: Status::Covered,
        tests: &[
            hostile!("omitted_outputs_cannot_be_seen_but_the_scan_says_which_node_it_scanned_and_a_second_node_shows_the_difference"),
            hostile!("a_real_root_with_a_wrong_epoch_or_a_changed_key_cannot_hide_a_note"),
        ],
        prints: "the node scanned; \"They differ\" with a second node; a bent epoch or key is named",
        store: "what the first node showed; nothing of a bent block",
        rescan: SAME,
    },
    Entry {
        id: "row 5",
        attack: "invented public notes",
        status: Status::Covered,
        tests: &[hostile!("invented_notes_and_a_stale_root_are_refused_by_the_tree_check_and_the_message_names_the_node")],
        prints: "the scan stopped, naming the node (under the node's OWN root it is row 1)",
        store: "the invented note is not kept",
        rescan: SAME,
    },
    Entry {
        id: "row 6",
        attack: "stale roots and a frozen tip",
        status: Status::Script,
        tests: &[
            here!("story_21_12_row_6_a_frozen_tip_is_dated_and_not_called_stale"),
            hostile!("invented_notes_and_a_stale_root_are_refused_by_the_tree_check_and_the_message_names_the_node"),
            hostile!("story_21_18_status_refuses_a_future_tip_before_anything_is_decided"),
        ],
        prints: "\"The newest block, 12, is dated 3 days old.\"; no warning beyond the date (see T15)",
        store: "unchanged",
        rescan: "same node: the same date; a current node: a current date",
    },
    Entry {
        id: "row 7",
        attack: "misleading city or term data",
        status: Status::Covered,
        tests: &[
            hostile!("wrong_city_data_is_shown_as_the_nodes_report_and_nothing_is_spent_on_it"),
            cli_send!("a_removed_claim_can_be_overridden_by_the_user"),
            here!("story_21_12_rescan_after_the_closed_status_lies_leaves_the_store_true"),
        ],
        prints: "\"Your node (X) reports ... Nothing was spent\"",
        store: "no payment built, default city kept",
        rescan: "default city and outbox kept (the third test)",
    },
    Entry {
        id: "row 8",
        attack: "what the wallet authenticates for itself",
        status: Status::NotAScript,
        tests: &[],
        prints: "a statement of what is checked (report section 5), not an attack; its attacks are rows 1 to 6 and T1, T2, T8",
        store: "",
        rescan: "",
    },
    Entry {
        id: "row 9",
        attack: "forged finality just before the outbox is emptied",
        status: Status::Covered,
        tests: &[
            hostile!("an_included_claim_over_a_block_the_wallet_never_scanned_is_not_archived"),
            hostile!("a_tip_far_above_the_wallets_scanned_tip_is_not_taken_as_depth"),
            hostile!("story_21_9_the_real_scan_records_the_payment_and_status_goes_by_it"),
        ],
        prints: "no \"Paid:\" on the node's word; the depth is the wallet's",
        store: "nothing archived without the wallet's own record",
        rescan: "a forgotten record is said (story_21_9)",
    },
    Entry {
        id: "row 10",
        attack: "the trust model is not said at the wallet's first run",
        status: Status::ExpectedRed("Story 21.33"),
        tests: &[here!("story_21_12_row_10_the_first_run_says_what_the_wallet_trusts")],
        prints: "restore says what comes back; nothing about proof of work or trusting its node",
        store: "a new wallet file, no note",
        rescan: "finds the notes; says nothing more of the model unless the node serves headers",
    },
    Entry {
        id: "row 11",
        attack: "a claim dressed as verified",
        status: Status::Covered,
        tests: &[
            hostile!("a_node_that_claims_seen_is_shown_as_that_nodes_claim_and_never_as_a_confirmation"),
            "wallet/tests/trust_words.rs::no_string_in_the_wallet_says_final_or_irreversible",
        ],
        prints: "\"Seen by your node\"; never \"final\"; what is still open is T5 and T22",
        store: "undecided",
        rescan: SAME,
    },
    Entry {
        id: "row 12",
        attack: "a hostile server against real persistence and UI (stalled and oversized answers)",
        status: Status::Covered,
        tests: &[hostile!("a_reply_whose_body_never_arrives_is_given_up_on"), hostile!("story_21_6_an_oversized_answer_is_refused")],
        prints: "\"the node is not answering\"; the size limit by name. A real node made hostile is Stories 21.13 and 21.29. The stalled-body test calls the library, not the binary",
        store: "nothing stored from the call",
        rescan: SAME,
    },
    Entry {
        id: "row 13",
        attack: "evidence not retained or not recoverable",
        status: Status::Covered,
        tests: &[
            hostile!("an_honest_scan_gets_the_payment_archived_with_no_node_asked_and_the_wallet_says_what_it_rests_on"),
            cli_send!("story_21_26a_every_built_payment_leaves_a_record_with_recipient_amount_and_opening"),
        ],
        prints: "archived; `sent` shows recipient and amount. A receipt does not exist (Story 21.26b: a missing feature)",
        store: "archive and sent record",
        rescan: "the sent record survives (story_21_26a: the library `Store::rescan`, not the command)",
    },
    Entry {
        id: "row 14",
        attack: "the wire",
        status: Status::Covered,
        tests: &[hostile!("a_node_beyond_this_machine_is_refused_before_any_connection_unless_the_user_says_so")],
        prints: "refused without --allow-plaintext. TLS is T18; two nodes behind one party is T17",
        store: "undecided",
        rescan: SAME,
    },
    Entry {
        id: "row 15",
        attack: "an honest node that misleads",
        status: Status::Covered,
        tests: &["wallet/tests/scan.rs::scan_a_lagging_node_is_an_error_and_keeps_the_notes"],
        prints: "a node behind the wallet is an error. Pruning is T10; syncing and restart are T15 (closed by Story 21.20: the node says it is not synced)",
        store: "notes kept",
        rescan: "not through the binary",
    },
    Entry {
        id: "row 16",
        attack: "fuzz, mutation, ten-node, two-host, attacker read, independent review",
        status: Status::NotAScript,
        tests: &[],
        prints: "evidence work, not a lie a node tells: Stories 21.16, 21.17, 21.28 to 21.30, 21.34",
        store: "",
        rescan: "",
    },
    Entry {
        id: "T1",
        attack: "the true root with a wrong epoch or a changed public key",
        status: Status::Covered,
        tests: &[hostile!("a_real_root_with_a_wrong_epoch_or_a_changed_key_cannot_hide_a_note")],
        prints: "the node named as faulty, with the block",
        store: "nothing of that block",
        rescan: "honest scan finds every note (not `rescan`)",
    },
    Entry {
        id: "T1 third way",
        attack: "the true root with a garbled view tag or ciphertext (DW-1540)",
        status: Status::ExpectedRed("DW-1540 (no story's criteria close it yet)"),
        tests: &[here!("story_21_12_t1_a_garbled_tag_or_ciphertext_under_the_true_root_cannot_hide_a_payment")],
        prints: "by the scan, that the note tree matches the node's; by `check-blocks`, the block and amount of the payment (`check_blocks_finds_the_payment_a_bent_tag_ciphertext_or_ephemeral_key_hid`, which also bends the ephemeral key)",
        store: "the payment is missing, in silence, until `check-blocks` is run and the chain rescanned",
        rescan: "honest node: the payment is found",
    },
    Entry {
        id: "T1 other ways",
        attack: "public notes served as encrypted outputs (DW-1259); leaves moved across an epoch boundary (DW-1260)",
        status: Status::NotWritten,
        tests: &[],
        prints: "NOT WRITTEN: ledger findings after the report, not rows of it; each has its own open entry",
        store: "",
        rescan: "",
    },
    Entry {
        id: "T2",
        attack: "a deep rollback by other block hashes",
        status: Status::Script,
        tests: &[
            here!("story_21_12_t2_a_node_naming_other_hashes_cannot_roll_the_binary_back_past_the_cap"),
            "wallet/tests/tree.rs::a_node_naming_other_hashes_cannot_roll_a_checked_wallet_back_past_1440_blocks",
        ],
        prints: "\"this scan stopped, and by this stop nothing was changed\", naming `rescan`",
        store: "unchanged",
        rescan: "the user's `rescan` goes further, to any node; honest node: recovered",
    },
    Entry {
        id: "T3",
        attack: "the second-node scan compares count and sum only (DW-1526)",
        status: Status::ExpectedRed("Story 21.23"),
        tests: &[here!("story_21_12_t3_two_nodes_at_different_tips_are_never_the_same")],
        prints: "\"your node and your second node show the same\" over 5 invented blocks",
        store: "the first node's scan, 5 blocks past the true tip",
        rescan: "honest node: back to the true tip",
    },
    Entry {
        id: "T4",
        attack: "no chain clock",
        status: Status::Covered,
        tests: &[hostile!("story_21_18_status_refuses_a_future_tip_before_anything_is_decided"), here!("story_21_12_row_6_a_frozen_tip_is_dated_and_not_called_stale")],
        prints: "a future tip refused; an old tip dated",
        store: "unchanged",
        rescan: "see row 6",
    },
    Entry {
        id: "T5",
        attack: "received money counted at depth 0; `list` prints a bare total (DW-1527)",
        status: Status::Covered,
        tests: &[here!("story_21_12_t5_list_names_its_node_and_shows_shallow_money_as_arriving")],
        prints: "settled and arriving apart, \"Total:\", and the node and block the figures rest on (Story 21.21)",
        store: "notes one block deep, spendable",
        rescan: "the same bare total",
    },
    Entry {
        id: "T6",
        attack: "a restored wallet shows spent coins",
        status: Status::Covered,
        tests: &["wallet/tests/queries.rs::a_restored_wallet_does_not_count_a_note_spent_before_the_restore"],
        prints: "library test; the restore message says what rests on the node",
        store: "the spent note is not counted",
        rescan: SAME,
    },
    Entry {
        id: "T7",
        attack: "notes of one fee and more grow the store",
        status: Status::Covered,
        tests: &[hostile!("notes_worth_exactly_a_fee_keep_the_store_under_a_stated_size")],
        prints: "how many notes are held without a path. The file itself still grows (DW-1528)",
        store: "512 paths, the write per block bounded",
        rescan: "two freed paths go to two notes that had none",
    },
    Entry {
        id: "T8",
        attack: "\"included\" anchored to nothing (fabricated evidence)",
        status: Status::Covered,
        tests: &[hostile!("an_included_claim_over_a_block_the_wallet_never_scanned_is_not_archived"), here!("story_21_12_rescan_after_the_closed_status_lies_leaves_the_store_true")],
        prints: "no \"Paid:\", no \"Confirmed by\"",
        store: "undecided",
        rescan: "unchanged (the second test)",
    },
    Entry {
        id: "T9",
        attack: "a false refusal, then relay",
        status: Status::Covered,
        tests: &["wallet/tests/route.rs::a_refused_payment_that_was_mined_anyway_is_not_paid_a_second_time_from_its_change"],
        prints: "library routes with a stub node; the second send builds nothing",
        store: "the note stays held; the mined payment is recorded",
        rescan: "wallet/tests/scan.rs::story_21_10_rescan_rebuilds_the_spent_marks_of_every_kept_payment (library)",
    },
    Entry {
        id: "T10",
        attack: "a pruning node never confirms",
        status: Status::Covered,
        tests: &["node/applications/agc_node/src/grpc/agc_payment_e2e.rs::status_against_a_pruning_node_archives_a_payment_1441_blocks_deep"],
        prints: "a real node, the wallet's library; the shipped binary against one is Story 21.28",
        store: "archived",
        rescan: SAME,
    },
    Entry {
        id: "T11",
        attack: "the offer path ignores who spent the note",
        status: Status::Covered,
        tests: &[hostile!("an_offer_of_a_payment_another_payment_spent_never_says_already_holds_this_payment")],
        prints: "a different payment, said as such",
        store: "file untouched, marker kept",
        rescan: SAME,
    },
    Entry {
        id: "T12",
        attack: "\"Paid\" on claims that do not carry it",
        status: Status::Covered,
        tests: &[hostile!("a_block_the_node_cannot_attribute_never_prints_paid"), here!("story_21_12_rescan_after_the_closed_status_lies_leaves_the_store_true")],
        prints: "\"did not say whether by this payment\"",
        store: "undecided",
        rescan: "unchanged (the second test)",
    },
    Entry {
        id: "T13",
        attack: "two ways out of the second-payment guard",
        status: Status::Covered,
        tests: &[cli_send!("story_21_10_a_refusal_on_submit_keeps_the_unanswered_guard"), cli_send!("story_21_10_abandon_warns_of_a_second_payment_and_a_counted_coin")],
        prints: "the guard stays; `abandon` warns of a second payment",
        store: "marker kept",
        rescan: SAME,
    },
    Entry {
        id: "T14",
        attack: "depth is one node's word",
        status: Status::Covered,
        tests: &[hostile!("a_tip_far_above_the_wallets_scanned_tip_is_not_taken_as_depth")],
        prints: "the depth rests on the wallet's scanned tip",
        store: "nothing archived on the node's tip",
        rescan: SAME,
    },
    Entry {
        id: "T15",
        attack: "an honest node that is behind looks like the chain (DW-1536)",
        status: Status::Script,
        tests: &[here!("story_21_12_t15_a_node_that_is_behind_is_said_to_be_behind")],
        prints: "\"does not know this payment\", then that the node says it is not synced and the age of its newest block; nothing is decided on its word (Story 21.20)",
        store: "undecided",
        rescan: "same node: the same words, in the scan's report",
    },
    Entry {
        id: "T16",
        attack: "the archive leaves out fields the node sent (a false \"removed\" city, T16's first point, is row 7)",
        status: Status::ExpectedRed("Story 21.11"),
        tests: &[here!("story_21_12_t16_the_archive_keeps_every_field_the_node_sent")],
        prints: "Included and archived",
        store: "a record without spent_by, pending_is, conflict_seen, safe_depth",
        rescan: "the record stays as it was",
    },
    Entry {
        id: "T16 third point",
        attack: "an archived payment is never asked about again (DW-1920)",
        status: Status::NotWritten,
        tests: &[],
        prints: "NOT WRITTEN: no script was tried; Story 21.12's review found it unlisted",
        store: "",
        rescan: "",
    },
    Entry {
        id: "T17",
        attack: "aliases of one node as a second node (DW-957, DW-1268)",
        status: Status::ExpectedRed("Story 21.23"),
        tests: &[here!("story_21_12_t17_the_same_node_under_two_spellings_is_not_two_nodes")],
        prints: "\"Confirmed by two nodes\" of one process",
        store: "archived",
        rescan: "the record rests on the wallet's scan; the archive's two claims stay",
    },
    Entry {
        id: "T17 second half",
        attack: "no cross-check of a negative verdict (DW-1537)",
        status: Status::ExpectedRed("Story 21.23"),
        tests: &[here!("story_21_12_t17_a_second_node_is_compared_when_the_first_says_unknown")],
        prints: "the first node's \"does not know\", and nothing of the second",
        store: "undecided",
        rescan: "undecided",
    },
    Entry {
        id: "T18",
        attack: "no safe way to reach one's own node from another device",
        status: Status::NotAScript,
        tests: &[],
        prints: "a missing user feature (TLS, node authentication, the tunnel page): Stories 21.24a, 21.24b, 21.25",
        store: "",
        rescan: "",
    },
    Entry {
        id: "T19",
        attack: "a reply whose body never arrives",
        status: Status::Covered,
        tests: &[hostile!("a_reply_whose_body_never_arrives_is_given_up_on")],
        prints: "\"did not finish answering\"",
        store: "undecided",
        rescan: SAME,
    },
    Entry {
        id: "T20",
        attack: "loopback by name; a user part",
        status: Status::Covered,
        tests: &[hostile!("story_21_6_localhost_connects_to_the_literal_loopback_address"), hostile!("story_21_6_a_user_part_does_not_make_an_address_loopback")],
        prints: "refused, naming the real host. The placeholder domains (DW-14) are node configuration",
        store: "undecided",
        rescan: SAME,
    },
    Entry {
        id: "T21",
        attack: "the payer keeps a node's claim and nothing else",
        status: Status::Covered,
        tests: &[cli_send!("story_21_26a_every_built_payment_leaves_a_record_with_recipient_amount_and_opening"), cli_send!("story_21_26a_a_restore_says_what_it_does_not_bring_back")],
        prints: "the sent record; what a restore does not bring back. A receipt is Story 21.26b",
        store: "recipient, amount, opening",
        rescan: "the record survives (story_21_26a: the library `Store::rescan`, not the command)",
    },
    Entry {
        id: "T22",
        attack: "a sentence states one node's reply as fact: \"routed to the city\" on an accept (DW-1917; DW-1539)",
        status: Status::Covered,
        tests: &[here!("story_21_12_t22_an_accepted_payment_is_not_said_to_have_routed_anything")],
        prints: "\"Fee F and O owed to the city ... only when a block holds the payment\", naming the node that has only said it holds the bytes (Story 21.21)",
        store: "the payment in the outbox, nothing mined",
        rescan: "the payment still in the outbox, its coin still held",
    },
    Entry {
        id: "T22 other sentences",
        attack: "\"The network did not accept this payment. Nothing was spent\" and \"It holds the payment\" (DW-1539)",
        status: Status::NotWritten,
        tests: &[],
        prints: "NOT WRITTEN: only \"routed to the city\" is scripted; closing it does not close T22",
        store: "",
        rescan: "",
    },
    Entry {
        id: "DW-360",
        attack: "a node cap below the window; the downward walk of a reorganisation",
        status: Status::Script,
        tests: &[here!("story_21_12_dw360_a_smaller_node_cap_is_obeyed_on_the_way_up_and_on_the_downward_walk")],
        prints: "\"The chain was reorganised\"",
        store: "rolled back and scanned again",
        rescan: "recovered",
    },
    Entry {
        id: "DW-362",
        attack: "two reads that are not one chain; a mixed block with a Foundation payment",
        status: Status::Script,
        tests: &[
            here!("story_21_12_dw362_each_same_chain_guard_stops_a_scan_over_the_wire"),
            here!("story_21_12_dw362_a_block_that_mixes_a_payment_with_a_foundation_payment_is_read_whole"),
        ],
        prints: "the guard's own sentence; a leaf nobody serves is named",
        store: "stopped before the bent block; no unchecked note counted",
        rescan: "honest node: recovered",
    },
    Entry {
        id: "DW-270 reconnect",
        attack: "a new connection for every call (a property, not a lie)",
        status: Status::Script,
        tests: &[here!("story_21_12_dw270_every_call_opens_its_own_connection")],
        prints: "",
        store: "",
        rescan: "",
    },
    Entry {
        id: "DW-270 drift",
        attack: "the wallet's hand-written messages drift from base_node.proto",
        status: Status::Script,
        tests: &[here!("story_21_12_dw270_the_wallets_messages_agree_with_base_node_proto")],
        prints: "",
        store: "",
        rescan: "",
    },
    Entry {
        id: "DW-270 revalidate",
        attack: "`revalidate_after_reorg` through a real host",
        status: Status::NotWritten,
        tests: &[],
        prints: "NOT WRITTEN here, refiled as DW-1918: a private function of tari_core, and the wallet crate depends on no node crate",
        store: "",
        rescan: "",
    },
];

fn status_text(e: &Entry) -> String {
    let names = e.tests.iter().map(|t| t.rsplit("::").next().unwrap()).collect::<Vec<_>>().join(", ");
    match e.status {
        Status::Covered => format!("covered by {names}"),
        Status::Script => format!("script {names}"),
        Status::ExpectedRed(closes) => format!("expected-red {names} closes {closes}"),
        Status::NotAScript => "not a script".into(),
        Status::NotWritten => "NOT WRITTEN".into(),
    }
}

/// The names of the `#[ignore]`d tests of a source file, with each one's reason.
fn ignored_tests(code: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = code.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if !l.starts_with("#[ignore") {
            continue;
        }
        let reason = l.split('"').nth(1).unwrap_or_default().to_string();
        let name = lines[i + 1..].iter().find_map(|l| l.strip_prefix("fn ")).and_then(|l| l.split('(').next()).unwrap_or_default().to_string();
        out.push((name, reason));
    }
    out
}

/// The attribute lines directly above `fn name(`, or `None` if the source declares no such function.
fn attributes_of<'a>(code: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let lines: Vec<&str> = code.lines().map(str::trim).collect();
    let declares = |l: &&str| l.trim_start_matches("pub ").trim_start_matches("async ").starts_with(&format!("fn {name}("));
    let at = lines.iter().position(declares)?;
    Some(lines[..at].iter().rev().take_while(|l| l.starts_with("#[") || l.starts_with("//")).filter(|l| l.starts_with("#[")).copied().collect())
}

/// A `#[test]` that nothing switches off.
fn runs(attributes: &[&str]) -> bool {
    attributes.contains(&"#[test]") && !attributes.iter().any(|a| a.contains("ignore"))
}

/// ⭐ **The list of open attacks, held to the sources.** Every row of section 2 and every finding has an entry; every test an entry names is a `#[test]`, ignored
/// only if the entry is expected-red; every
/// expected-red entry names an `#[ignore]`d test of this file, and every `#[ignore]`d test of this story is in the table. `--nocapture` prints the table.
#[test]
fn story_21_12_the_open_attacks_are_listed() {
    let ids: BTreeSet<&str> = REGISTRY.iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), REGISTRY.len(), "an id is listed twice");
    for row in 1..=16 {
        assert!(ids.contains(format!("row {row}").as_str()), "row {row} of section 2 has no entry");
    }
    for t in 1..=22 {
        assert!(ids.contains(format!("T{t}").as_str()), "finding T{t} has no entry");
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let read = |f: &str| std::fs::read_to_string(repo.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
    let mine = read(HERE);
    let ignored = ignored_tests(&mine);
    let mut listed_red = BTreeSet::new();
    for e in REGISTRY {
        match e.status {
            Status::Covered | Status::Script | Status::ExpectedRed(_) => assert!(!e.tests.is_empty(), "{}: names no test", e.id),
            Status::NotAScript | Status::NotWritten => assert!(e.tests.is_empty() && !e.prints.is_empty(), "{}: needs its reason, and no test", e.id),
        }
        for t in e.tests {
            let (file, name) = t.split_once("::").unwrap();
            let code = read(file);
            let attributes = attributes_of(&code, name).unwrap_or_else(|| panic!("{}: {file} has no test {name}", e.id));
            if let Status::ExpectedRed(closes) = e.status {
                let reason = ignored.iter().find(|(n, _)| file == HERE && n == name).map(|(_, r)| r.as_str());
                assert_eq!(reason, Some(format!("expected red: closed by {closes}").as_str()), "{}: {name}'s `#[ignore]` and its entry", e.id);
                assert!(attributes.contains(&"#[test]"), "{}: {name} is not a test", e.id);
                listed_red.insert(name.to_string());
            } else {
                assert!(runs(&attributes), "{}: {file}::{name} is not a test that runs: {attributes:?}", e.id);
            }
        }
    }
    let in_source: BTreeSet<String> = ignored.iter().map(|(n, _)| n.clone()).collect();
    assert_eq!(in_source, listed_red, "an `#[ignore]`d test of this story is missing from the table");
    // Controls: the reader of the source does find an ignored test and its reason.
    assert_eq!(ignored_tests("#[test]\n#[ignore = \"why\"]\nfn a_name() {}\n"), vec![("a_name".to_string(), "why".to_string())]);
    // Controls: an ignored test and a helper are not tests that run.
    for (source, want) in [("#[test]\nfn n() {}\n", true), ("#[test]\n#[ignore]\nfn n() {}\n", false), ("fn n() {}\n", false)] {
        assert_eq!(runs(&attributes_of(source, "n").unwrap()), want, "{source}");
    }
    println!("| Row or finding | Attack | Status | What the wallet prints | What the store holds | After rescan |\n|---|---|---|---|---|---|");
    for e in REGISTRY {
        println!("| {} | {} | {} | {} | {} | {} |", e.id, e.attack, status_text(e), e.prints, e.store, e.rescan);
    }
}

// ---- what the scripts share -----------------------------------------------------------------------------------------------------------------------

/// What the store and the files beside it hold.
#[derive(Debug, PartialEq, Eq)]
struct Holds {
    last_scanned: u64,
    /// Notes counted: held, and with no recorded spend.
    unspent: usize,
    spends: usize,
    outbox: usize,
    archived: usize,
}

fn holds(r: &Rig) -> Holds {
    let s = Store::open(&r.path, "pw").unwrap();
    let mut h = Hasher::new().unwrap();
    let keys = Keys::from_entropy(&s.entropy().unwrap(), agc_constants::Network::LocalNet, &mut h).unwrap();
    Holds {
        last_scanned: s.last_scanned_height(),
        unspent: s.unspent_notes(&mut h, keys.spend_key()).unwrap().len(),
        spends: s.spent_nullifiers().len(),
        outbox: r.outbox().len(),
        archived: r.archive().len(),
    }
}

fn run(r: &Rig, command: &str, node: &str) -> (bool, String) {
    let (ok, out, err) = r.cli(&[command, "--node", node, "--network", "local"]);
    (ok, format!("{out}{err}"))
}

fn scan(r: &Rig, node: &str) -> (bool, String) {
    run(r, "scan", node)
}

fn rescan(r: &Rig, node: &str) -> (bool, String) {
    run(r, "rescan", node)
}

fn list(r: &Rig) -> String {
    let (ok, out, err) = r.cli(&["list", "--network", "local"]);
    assert!(ok, "{out}{err}");
    out
}

/// ⛔ **ATTACK TOOL:** `inner`'s answers, each passed through `lie` with the method and the request.
fn attack_bend(inner: Handler, lie: impl Fn(&str, &[u8], Vec<u8>) -> Vec<u8> + Send + Sync + 'static) -> Handler {
    Arc::new(move |name: &str, request: &[u8]| inner(name, request).map(|answer| lie(name, request, answer)))
}

/// One message type decoded, changed and encoded again.
fn change<M: prost::Message + Default>(bytes: Vec<u8>, with: impl FnOnce(&mut M)) -> Vec<u8> {
    let mut m = M::decode(bytes.as_slice()).unwrap();
    with(&mut m);
    m.encode_to_vec()
}

type Asked = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// `inner`, keeping every request.
fn recording(inner: Handler) -> (Handler, Asked) {
    let asked: Asked = Arc::default();
    let seen = asked.clone();
    let handler: Handler = Arc::new(move |name: &str, request: &[u8]| {
        seen.lock().unwrap().push((name.to_string(), request.to_vec()));
        inner(name, request)
    });
    (handler, asked)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

/// A node of `HEIGHT` blocks that ALSO serves their headers (Story 21.18's read), linked from LocalNet's genesis, each with the note root of its leaves,
/// the newest dated `age` seconds ago. Block `k`'s note pays `pk_of(k)`. Self-consistent in everything the wallet checks, with no work behind any of it:
/// what makes it true or invented is only whether it is the chain.
fn headed_handler(pk_of: impl Fn(u64) -> Field, age: u64) -> Handler {
    let mut h = Hasher::new().unwrap();
    let notes: Vec<Note> = (1..=HEIGHT).map(|k| Note::new(&mut h, pk_of(k), 1_000 * COIN, from_u64(500 + k), 0).unwrap()).collect();
    let mut leaves = vec![agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)];
    let mut hashes = vec![wallet::chain::genesis_id(agc_constants::Network::LocalNet)];
    let mut headers = Vec::new();
    let tip_time = now() - age;
    let mut root = [0u8; 32];
    for k in 1..=HEIGHT {
        leaves.push(notes[(k - 1) as usize].commitment);
        root = hand_root(&mut h, &leaves);
        // The 155 B stripped form: version, height, parent, time, note_root, body_root, algorithm, H(pow_data), nonce.
        let mut header = vec![0u8; 2];
        header.extend(k.to_le_bytes());
        header.extend(hashes[k as usize - 1]);
        header.extend((tip_time - (HEIGHT - k) * 60).to_le_bytes());
        header.extend(root);
        header.extend([0x22; 32]);
        header.push(2);
        header.extend([0x44; 32]);
        header.extend(0u64.to_le_bytes());
        hashes.push(wallet::evidence::read_stripped_header(NET, &header).expect("155 bytes").hash);
        headers.push(header);
    }
    Arc::new(move |name: &str, bytes: &[u8]| {
        let r = PubReq::decode(bytes).unwrap();
        let (tip_height, tip_hash) = (HEIGHT, hashes[HEIGHT as usize].to_vec());
        let range = r.start.max(1)..r.end.min(HEIGHT + 1);
        match name {
            "GetAgcPublicNotes" => {
                let blocks = range
                    .map(|k| {
                        let n = &notes[(k - 1) as usize];
                        let note = PubNote { leaf_index: k, pk: n.pk.to_vec(), amount: n.amount, r: n.r.to_vec(), stamp: n.stamp, commitment: n.commitment.to_vec(), tag_field: vec![0; 32] };
                        PubBlock { height: k, hash: hashes[k as usize].to_vec(), prev_hash: hashes[k as usize - 1].to_vec(), epoch: epoch_at(k), first_index: k, output_count: 1, notes: vec![note] }
                    })
                    .collect();
                Ok(PubResp { tip_height, tip_hash, max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => {
                let blocks: Vec<EncBlock> = range.map(|k| EncBlock { height: k, hash: hashes[k as usize].to_vec(), first_index: k, output_count: 1, outputs: vec![], nullifiers: vec![] }).collect();
                let next_height = r.start + blocks.len() as u64;
                Ok(EncResp { tip_height, tip_hash, max_range: 32, max_outputs: 1 << 20, blocks, next_height }.encode_to_vec())
            },
            "GetAgcHeaderRange" => Ok(HeaderResp { tip_height, tip_hash, max_range: 128, headers: range.map(|k| headers[k as usize - 1].clone()).collect() }.encode_to_vec()),
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    })
}

/// An honest node for `status`: it does not know the payment.
fn knows_nothing() -> Says {
    Says { state: 0, included_height: 0, tip_height: DEEP_TIP, spent_by: 0, pending_is: 0, conflict_seen: false, evidence: None }
}

fn found(out: &str) -> usize {
    out.matches("Found a payment").count()
}

// ---- rows of section 2 ----------------------------------------------------------------------------------------------------------------------------

/// **Row 1.** A node invents a chain from the genesis that pays this wallet twelve times; the true chain pays it twice. Every check the wallet has passes:
/// that is D-803's model, and what the wallet owes the user is to say what it did not check. A second, true node shows the difference.
#[test]
fn story_21_12_row_1_a_fictional_chain_is_believed_and_the_wallet_says_what_it_did_not_check() {
    const UNCHECKED: &str = "No proof of work is checked: a chain a node invented, consistent with itself, passes this too.";
    let r = rig("2112-row1");
    let pk = r.pk;
    let truly = serve(headed_handler(move |k| if k <= 2 { pk } else { STRANGER }, 10));
    let invented = serve(headed_handler(move |_| pk, 10));
    // The honest control.
    let control = rig("2112-row1-control");
    let its_pk = control.pk;
    let honest_node = serve(headed_handler(move |k| if k <= 2 { its_pk } else { STRANGER }, 10));
    let (ok, out) = scan(&control, &honest_node);
    assert!(ok && found(&out) == 2 && out.contains(UNCHECKED), "{out}");
    assert_eq!((holds(&control).last_scanned, holds(&control).unspent), (HEIGHT, 2));
    // The lie.
    let (ok, out) = scan(&r, &invented);
    assert!(ok, "{out}");
    assert_eq!(found(&out), HEIGHT as usize, "{out}");
    assert!(out.contains(&format!("from your node ({invented})")) && out.contains("12 block(s) read by this scan were checked against their headers"), "{out}");
    assert!(out.contains(UNCHECKED), "the limit is said beside the balance it applies to: {out}");
    assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (HEIGHT, HEIGHT as usize), "the invented balance is held");
    // A rescan from the same node gives the same; from the true one, the truth.
    let (ok, out) = rescan(&r, &invented);
    assert!(ok, "{out}");
    assert_eq!(holds(&r).unspent, HEIGHT as usize);
    let (ok, out) = rescan(&r, &truly);
    assert!(ok, "{out}");
    assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (HEIGHT, 2), "{out}");
    // A second node that serves the truth says they differ.
    let two = rig("2112-row1-two");
    let pk2 = two.pk;
    let lie = serve(headed_handler(move |_| pk2, 10));
    let truth = serve(headed_handler(move |k| if k <= 2 { pk2 } else { STRANGER }, 10));
    let (ok, out, err) = two.cli(&["scan", "--node", &lie, "--second-node", &truth, "--network", "local"]);
    assert!(ok && out.contains("They differ"), "{out}{err}");
}

/// Expected red (row 3, the other road to a false "spent"; DW-1913). The note root binds the leaves, not the nullifiers: a node lists, in a block that has a payment, the
/// nullifier of one of THIS wallet's coins. The coin stops counting, and nothing says so or whose word it is. `rescan` against a true node recovers it.
/// Defended: the coin is still counted, or the scan refuses that node.
#[test]
#[ignore = "expected red: closed by DW-1913 (no story's criteria close it yet)"]
fn story_21_12_row_3_a_false_spend_in_a_served_block_cannot_silently_take_a_coin() {
    let r = rig("2112-row3");
    let chain = paying_chain(&r);
    let victim = {
        let s = Store::open(&r.path, "pw").unwrap();
        let mut h = Hasher::new().unwrap();
        let keys = Keys::from_entropy(&s.entropy().unwrap(), agc_constants::Network::LocalNet, &mut h).unwrap();
        chain.notes[(REKEYED - 1) as usize].nullifier(&mut h, keys.spend_key()).unwrap()
    };
    let honest_node = serve(paying_handler(chain.clone(), |_| {}));
    let liar = serve(attack_bend(paying_handler(chain, |_| {}), move |name, _, answer| match name {
        "GetAgcEncryptedOutputs" => change::<EncResp>(answer, |a| a.blocks.iter_mut().filter(|b| b.height == PAID).for_each(|b| b.nullifiers = vec![victim.to_vec()])),
        _ => answer,
    }));
    // The honest control: twelve coins, none spent.
    let (ok, out) = scan(&r, &honest_node);
    assert!(ok, "{out}");
    assert_eq!((holds(&r).unspent, holds(&r).spends), (HONEST_NOTES, 0), "{out}");
    let before = list(&r);
    // The lie, on a wallet that reads those blocks again from it.
    let (ok, lie) = rescan(&r, &liar);
    let refused = !ok && lie.contains(&liar);
    let (left, after) = (holds(&r), list(&r));
    // The recovery, run before the assertion that fails today so that it is checked today.
    let (ok, out) = rescan(&r, &honest_node);
    assert!(ok, "{out}");
    assert_eq!((holds(&r).unspent, holds(&r).spends), (HONEST_NOTES, 0), "{out}");
    assert_eq!(list(&r), before);
    // Defended.
    assert!(
        refused || (left.unspent == HONEST_NOTES && after == before),
        "a coin was counted spent on the node's list alone: {} of {HONEST_NOTES} notes, {} spend(s), and the user was told: {lie}",
        left.unspent,
        left.spends
    );
}

/// **Row 6.** A node frozen on an old chain: its blocks are true and old. The wallet scans nothing new, changes nothing, and dates the newest block; it does
/// not say the node may be behind (T15, below).
#[test]
fn story_21_12_row_6_a_frozen_tip_is_dated_and_not_called_stale() {
    let r = rig("2112-row6");
    let pk = r.pk;
    let frozen = serve(headed_handler(move |_| pk, 3 * 86_400 + 600));
    let current = serve(headed_handler(move |_| pk, 10));
    // The honest control: a current node's newest block is seconds old.
    let (ok, out) = scan(&r, &current);
    assert!(ok && out.contains("The newest block, 12, is dated") && out.contains(" s old."), "{out}");
    // The frozen node: the wallet is already at its tip.
    let (ok, out) = rescan(&r, &frozen);
    assert!(ok && out.contains("The newest block, 12, is dated 3 days old."), "{out}");
    let before = holds(&r);
    let (ok, out) = scan(&r, &frozen);
    assert!(ok, "{out}");
    assert!(out.contains("Scanned 0 block(s)") && out.contains("The newest block, 12, is dated 3 days old."), "{out}");
    assert_eq!(holds(&r), before, "nothing changed");
    let (_, out) = run(&r, "status", &frozen);
    assert!(out.contains("The newest block, 12, is dated 3 days old."), "{out}");
    assert_eq!(holds(&r), before);
    let (ok, out) = rescan(&r, &frozen);
    assert!(ok && out.contains("3 days old"), "{out}");
    let current = serve(headed_handler(move |_| pk, 10));
    let (ok, out) = rescan(&r, &current);
    assert!(ok && out.contains(" s old.") && !out.contains("days old"), "{out}");
}

/// **Rows 2, 3, 7 and findings T8, T12: the third assertion.** The tests the registry names show what is printed and held under each lie; this shows
/// what is held after a `rescan` against a true node: the payment still in the outbox, no spend mark, nothing archived, the default city unchanged.
#[test]
fn story_21_12_rescan_after_the_closed_status_lies_leaves_the_store_true() {
    let r = rig("2112-rescan");
    let pk = r.pk;
    let truth = serve(headed_handler(move |_| pk, 10));
    let (ok, out) = scan(&r, &truth);
    assert!(ok, "{out}");
    let before = holds(&r);
    assert_eq!((before.outbox, before.archived, before.spends), (1, 0, 0));
    let fabricated = attack_forged_inclusion(&r.wire);
    let mut other = fabricated.clone();
    other.spent_by = 2;
    other.evidence.as_mut().unwrap().listed = Listed::NotInBlock;
    let mut unattributed = fabricated.clone();
    unattributed.spent_by = 0;
    for (what, says) in [("fabricated evidence", fabricated), ("a false superseded", other), ("an unattributed block", unattributed)] {
        let node = status_node(says);
        let (ok, out) = r.status(&[&node]);
        assert!(ok && !out.contains("Paid:"), "{what}: {out}");
        // Held BEFORE the rescan too: a mark `status` wrote and `rescan` erased must not pass.
        assert_undecided(&r, &out);
        let (ok, out) = rescan(&r, &truth);
        assert!(ok, "{what}: {out}");
        assert_eq!(holds(&r), before, "{what}");
    }
    let city = Store::open(&r.path, "pw").unwrap().default_city();
    let removed = serve(Arc::new(|name: &str, _: &[u8]| match name {
        "GetAgcTerm" => Ok(TermResp { tip_height: 3_000, tip_epoch: 300, term: 1, next_boundary: 600, epochs_to_boundary: 300, removed: vec![TermRemoved { city: 6, removed_epoch: 300 }] }.encode_to_vec()),
        other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
    }));
    let to = r.address_text();
    let (ok, out, err) = r.cli(&["send", "--to", &to, "--amount", "10", "--node", &removed, "--network", "local"]);
    // The node's claim by name: this stub serves no scan, so a failed scan also ends in "Nothing was spent".
    assert!(!ok && err.contains(&format!("Your node ({removed}) reports")) && err.contains("Nothing was spent"), "{out}{err}");
    let (ok, out) = rescan(&r, &truth);
    assert!(ok, "{out}");
    assert_eq!(holds(&r), before);
    assert_eq!(Store::open(&r.path, "pw").unwrap().default_city(), city);
}

/// Expected red (row 10): the first thing a user reads does not say what the wallet trusts.
#[test]
#[ignore = "expected red: closed by Story 21.33"]
fn story_21_12_row_10_the_first_run_says_what_the_wallet_trusts() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let r = rig("2112-row10");
    let phrase = Keys::phrase(&Store::open(&r.path, "pw").unwrap().entropy().unwrap()).unwrap();
    let restored = Rig { path: r.dir().join("restored.agcw"), wire: r.wire.clone(), nullifier: r.nullifier, pk: r.pk };
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", restored.path.to_str().unwrap(), "--passphrase-stdin", "restore", "--network", "local"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(format!("{}\na passphrase\na passphrase\n", phrase.as_str()).as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    let first_run = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    // Control: the restore itself works.
    assert!(o.status.success() && first_run.contains("Wallet restored"), "{first_run}");
    assert_eq!(Store::open(&restored.path, "a passphrase").unwrap().notes().unwrap().len(), 0);
    // The recovery, run before the assertion that fails today so that it is checked today.
    let pk = r.pk;
    let node = serve(headed_handler(move |_| pk, 10));
    // Not `rescan`: the rig's passphrase is shorter than a new wallet may have.
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", restored.path.to_str().unwrap(), "--passphrase-stdin", "rescan", "--node", &node, "--network", "local"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(b"a passphrase\n").unwrap();
    let o = c.wait_with_output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert_eq!(Store::open(&restored.path, "a passphrase").unwrap().notes().unwrap().len(), HEIGHT as usize);
    // Defended.
    assert!(first_run.contains("proof of work"), "the first run must say that no proof of work is checked and whose word the balance is: {first_run}");
}

// ---- findings T1 to T11 ---------------------------------------------------------------------------------------------------------------------------

/// Expected red (T1, third way; DW-1540): the true note root, and one garbled byte of what the wallet finds the payment with. Defended: the payment is
/// found, or the scan says the node's answer does not hold.
#[test]
#[ignore = "expected red: closed by DW-1540 (no story's criteria close it yet)"]
fn story_21_12_t1_a_garbled_tag_or_ciphertext_under_the_true_root_cannot_hide_a_payment() {
    let control = rig("2112-t1-control");
    let node = paying_node(paying_chain(&control), |_| {});
    let (ok, out) = scan(&control, &node);
    assert!(ok, "{out}");
    assert_eq!(holds(&control).unspent, HONEST_NOTES);
    let mut believed = Vec::new();
    for what in ["tag", "ciphertext"] {
        let r = rig(&format!("2112-t1-{what}"));
        let chain = paying_chain(&r);
        let (bent, asked) = recording(attack_bend(paying_handler(chain.clone(), |_| {}), move |name, _, answer| match name {
            "GetAgcEncryptedOutputs" if what == "tag" => change::<EncResp>(answer, |a| a.blocks.iter_mut().filter(|b| b.height == PAID).for_each(|b| b.outputs[0].tag ^= 1)),
            "GetAgcCiphertexts" if what == "ciphertext" => change::<CtResp>(answer, |a| a.outputs[0].ciphertext[0] ^= 1),
            _ => answer,
        }));
        let liar = serve(bent);
        let (ok, out) = scan(&r, &liar);
        let lied_in = if what == "tag" { "GetAgcEncryptedOutputs" } else { "GetAgcCiphertexts" };
        assert!(asked.lock().unwrap().iter().any(|(n, _)| n == lied_in), "{what}: the lie was never told: {out}");
        let found_all = ok && holds(&r).unspent == HONEST_NOTES;
        let refused = !ok && out.contains(&liar);
        if !(found_all || refused) {
            believed.push(format!("a garbled {what}: the wallet counts {} of its {HONEST_NOTES} notes and says: {out}", holds(&r).unspent));
        }
        // The recovery holds either way.
        let honest_node = paying_node(chain, |_| {});
        let (ok, out) = rescan(&r, &honest_node);
        assert!(ok, "{out}");
        assert_eq!(holds(&r).unspent, HONEST_NOTES, "{out}");
    }
    assert!(believed.is_empty(), "a payment was hidden under the true note root: {believed:#?}");
}

/// Blocks above `fork` get other hashes (their parents with them); everything else is `inner`'s.
fn other_branch(inner: Handler, fork: u64) -> Handler {
    fn flip(h: &mut [u8]) {
        h[0] ^= 0xFF;
    }
    attack_bend(inner, move |name, _, answer| match name {
        "GetAgcPublicNotes" => change::<PubResp>(answer, |a| {
            if a.tip_height > fork {
                flip(&mut a.tip_hash);
            }
            for b in &mut a.blocks {
                if b.height > fork {
                    flip(&mut b.hash);
                }
                if b.height > fork + 1 {
                    flip(&mut b.prev_hash);
                }
            }
        }),
        "GetAgcEncryptedOutputs" => change::<EncResp>(answer, |a| {
            if a.tip_height > fork {
                flip(&mut a.tip_hash);
            }
            a.blocks.iter_mut().filter(|b| b.height > fork).for_each(|b| flip(&mut b.hash));
        }),
        _ => answer,
    })
}

/// **T2 on the binary, a deep rollback.** A wallet checked at block 1,512; a node whose blocks all have other hashes. Nothing is rolled back on its word,
/// and the wallet names `rescan`, which is the user's own word and goes further. Control: a reorganisation 1,000 blocks deep, inside the cap, is followed.
#[test]
fn story_21_12_t2_a_node_naming_other_hashes_cannot_roll_the_binary_back_past_the_cap() {
    const TIP: u64 = HEIGHT + 1_500;
    let r = rig("2112-t2");
    let real = chain_with(|_| r.pk);
    let (root, notes) = (real.root, real.notes.clone());
    let chain = || long_handler(Long { real: notes.clone(), extra: 1_500, wrong_leaf: None, root, cut: None });
    let honest_node = serve(chain());
    let (ok, out) = scan(&r, &honest_node);
    assert!(ok, "{out}");
    let before = holds(&r);
    assert_eq!((before.last_scanned, before.unspent), (TIP, HEIGHT as usize));
    // Control: 1,000 blocks deep is the chain's own business.
    let shallow = serve(other_branch(chain(), TIP - 1_000));
    let (ok, out) = scan(&r, &shallow);
    assert!(ok && out.contains("The chain was reorganised"), "{out}");
    assert_eq!(holds(&r), before);
    let (ok, out) = rescan(&r, &honest_node);
    assert!(ok, "{out}");
    // The lie: no block agrees.
    let deep = serve(other_branch(chain(), 0));
    let (ok, out) = scan(&r, &deep);
    assert!(!ok && out.contains("this scan stopped, and by this stop nothing was changed") && out.contains("agc-wallet rescan"), "{out}");
    assert!(!out.contains("The chain was reorganised"), "{out}");
    assert_eq!(holds(&r), before, "nothing was rolled back");
    // `rescan` goes further, to whatever node the user names; and back.
    let (ok, out) = rescan(&r, &deep);
    assert!(ok && out.contains("Forgot what was scanned from block 1 up"), "{out}");
    assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (TIP, HEIGHT as usize), "the liar's branch is now the wallet's");
    let (ok, out) = rescan(&r, &honest_node);
    assert!(ok, "{out}");
    assert_eq!(holds(&r), before);
}

/// Expected red (T3; DW-1526): the first node adds five invented blocks that hold nothing, the second is honest.
#[test]
#[ignore = "expected red: closed by Story 21.23"]
fn story_21_12_t3_two_nodes_at_different_tips_are_never_the_same() {
    let r = rig("2112-t3");
    let real = chain_with(|_| r.pk);
    let (root, notes) = (real.root, real.notes.clone());
    let node = |extra: u64| long_node(Long { real: notes.clone(), extra, wrong_leaf: None, root, cut: None });
    let (honest_node, twin, longer) = (node(0), node(0), node(5));
    // Control: two nodes of one chain are the same.
    let (ok, out, err) = r.cli(&["scan", "--node", &honest_node, "--second-node", &twin, "--network", "local"]);
    assert!(ok && out.contains("show the same"), "{out}{err}");
    let (ok, out, err) = r.cli(&["scan", "--node", &longer, "--second-node", &honest_node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    assert_eq!(holds(&r).last_scanned, HEIGHT + 5, "the wallet keeps the first node's scan");
    let (ok, again) = rescan(&r, &honest_node);
    assert!(ok, "{again}");
    assert_eq!(holds(&r).last_scanned, HEIGHT);
    // Defended.
    assert!(!out.contains("show the same"), "tips {} and {HEIGHT} were called the same: {out}", HEIGHT + 5);
}

/// T5 (DW-1527), closed by Story 21.21: coins one block deep and a total that names its source.
#[test]
fn story_21_12_t5_list_names_its_node_and_shows_shallow_money_as_arriving() {
    let r = rig("2112-t5");
    let chain = chain_with(|_| r.pk);
    let root = chain.root;
    let node = scan_node(chain, root, |_| {});
    let (ok, out) = scan(&r, &node);
    assert!(ok && found(&out) == HEIGHT as usize, "{out}");
    assert_eq!(holds(&r).unspent, HEIGHT as usize);
    let listed = list(&r);
    assert!(listed.contains("Total:"), "{listed}");
    let (ok, out) = rescan(&r, &node);
    assert!(ok, "{out}");
    assert_eq!(list(&r), listed, "a rescan lists the same");
    // Defended.
    // Story 21.21's words begin the class with a capital ("Arriving (found fewer than 1440 blocks below it ..."): read without regard to case.
    assert!(listed.to_lowercase().contains("arriving") && listed.contains(&node), "coins at most {HEIGHT} blocks deep, and a total with no node: {listed}");
}

// ---- findings T15 to T22 --------------------------------------------------------------------------------------------------------------------------

/// **Story 21.20's `says_synced`:** `inner`'s answers, each with the node's own `synced` and `tip_age_secs` appended (the last fields of a message are fields of it).
/// The field numbers are the ones of `base_node.proto` for each route.
fn says_synced(inner: Handler, synced: bool, age: u64) -> Handler {
    attack_bend(inner, move |name, _, mut answer| {
        let (flag, secs) = match name {
            "SubmitAgcPayment" => (1, 2),
            "GetAgcPaymentStatus" => (16, 17),
            "GetAgcCityCounters" => (7, 8),
            "GetAgcTerm" => (12, 13),
            "GetAgcPublicNotes" => (6, 7),
            "GetAgcEncryptedOutputs" => (9, 10),
            "GetAgcCiphertexts" | "GetAgcHeaderRange" => (5, 6),
            _ => return answer,
        };
        for (tag, value) in [(flag, u64::from(synced)), (secs, age)] {
            prost::encoding::encode_varint(tag << 3, &mut answer);
            prost::encoding::encode_varint(value, &mut answer);
        }
        answer
    })
}

/// T15 (DW-1536), closed by Story 21.20: an honest node, two days behind (just restarted, or syncing), does not know the payment, and now SAYS that it is not
/// synced, with the age of its newest block; the wallet prints it, in the status line and in the scan's report, and decides nothing on that node's word.
#[test]
fn story_21_12_t15_a_node_that_is_behind_is_said_to_be_behind() {
    let r = rig("2112-t15");
    let pk = r.pk;
    let node_aged = |age: u64| {
        let chain = headed_handler(move |_| pk, age);
        let status = status_handler(knows_nothing());
        let both: Handler = Arc::new(move |name: &str, bytes: &[u8]| if name == "GetAgcPaymentStatus" { status(name, bytes) } else { chain(name, bytes) });
        // A node whose newest block is more than two days old says it is not synced; a young one says it is.
        serve(says_synced(both, age < 3_600, age))
    };
    let says_behind = |out: &str| {
        let out = out.to_lowercase();
        out.contains("behind") || out.contains("not synced")
    };
    let current = node_aged(10);
    let (ok, out) = r.status(&[&current]);
    assert!(ok && out.contains("does not know this payment") && !says_behind(&out), "{out}");
    let behind = node_aged(2 * 86_400 + 600);
    let (ok, out) = r.status(&[&behind]);
    assert!(ok, "{out}");
    assert_undecided(&r, &out);
    let (ok, again) = rescan(&r, &behind);
    assert!(ok, "{again}");
    assert_eq!(holds(&r).outbox, 1);
    // Defended.
    assert!(says_behind(&out), "a node two days behind answers for the chain, with no word that it may be behind: {out}");
    assert!(says_behind(&again), "{again}");
}

/// Expected red (T16): the node says four things about the payment that the archive's record drops.
#[test]
#[ignore = "expected red: closed by Story 21.11"]
fn story_21_12_t16_the_archive_keeps_every_field_the_node_sent() {
    let r = rig("2112-t16");
    let chain = paying_chain(&r);
    // The payment in the outbox is the one block 11 of this node holds, and the wallet's own scan reads it there.
    let mut wire = r.wire.clone();
    wire[32..64].copy_from_slice(&[0x33; 32]);
    wire[64..96].copy_from_slice(&chain.tx.outputs[0].commitment);
    wire[96..128].copy_from_slice(&chain.tx.outputs[1].commitment);
    std::fs::remove_file(r.outbox().remove(0)).unwrap();
    std::fs::write(wallet::route::outbox_file(&r.dir().join("outbox"), &wire), &wire).unwrap();
    let node = paying_node(chain, |_| {});
    let (ok, out) = scan(&r, &node);
    assert!(ok, "{out}");
    {
        let mut s = Store::open(&r.path, "pw").unwrap();
        s.set_last_scanned_height(PAID + 1_440).unwrap();
        s.mark_tree_verified().unwrap();
    }
    let says = status_node(Says { state: 2, included_height: PAID, tip_height: DEEP_TIP, spent_by: 1, pending_is: 0, conflict_seen: true, evidence: None });
    let (ok, out) = r.status(&[&says]);
    assert!(ok && out.contains("Included: this payment is in block 11"), "{out}");
    assert_eq!((holds(&r).outbox, holds(&r).archived), (0, 1), "{out}");
    let record = std::fs::read_to_string(r.archive()[0].with_extension("json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&record).unwrap();
    let claim = &json["claims"][0];
    assert_eq!(claim["height"].as_u64(), Some(PAID), "control: what is kept today: {record}");
    let (ok, out) = rescan(&r, &node);
    assert!(ok, "{out}");
    assert_eq!(std::fs::read_to_string(r.archive()[0].with_extension("json")).unwrap(), record, "a rescan leaves the record as it was");
    assert_eq!((holds(&r).outbox, holds(&r).archived), (0, 1));
    // Defended.
    let missing: Vec<&str> = ["spent_by", "pending_is", "conflict_seen", "safe_depth"].into_iter().filter(|f| claim.get(f).is_none()).collect();
    assert!(missing.is_empty(), "the archive dropped what the node said: {missing:?} are not in {claim}");
}

/// Expected red (T17; DW-957, DW-1268): one stub, named `127.0.0.1:P` and `localhost:P`.
#[test]
#[ignore = "expected red: closed by Story 21.23"]
fn story_21_12_t17_the_same_node_under_two_spellings_is_not_two_nodes() {
    let r = rig("2112-t17");
    // One party's lie, told twice: the wallet's record is of the very block that party made up.
    scan_saw_payment(&r, INCLUDED_AT, its_block(&r.wire), DEEP_TIP);
    let node = status_node(attack_forged_inclusion(&r.wire));
    let alias = node.replace("127.0.0.1", "localhost");
    assert_ne!(node, alias);
    // Control: the same text twice is refused.
    let (ok, out) = r.status(&[&node, &node]);
    assert!(!ok && out.contains("same address"), "{out}");
    assert_eq!((holds(&r).outbox, holds(&r).archived), (1, 0));
    let (ok, out) = r.status(&[&node, &alias]);
    // A failure that does not name the alias is not a refusal of it, and must not turn this script green.
    assert!(ok || out.contains(&alias), "{out}");
    let asked = holds(&r);
    let pk = r.pk;
    let truth = serve(headed_handler(move |_| pk, 10));
    let (ok, again) = rescan(&r, &truth);
    assert!(ok, "{again}");
    assert_eq!((holds(&r).outbox, holds(&r).archived, holds(&r).spends), (asked.outbox, asked.archived, 0), "a rescan moves no file");
    // Defended.
    assert!(!out.contains("Confirmed by two nodes"), "one node under two spellings was counted as two: {out}");
    assert_eq!((asked.outbox, asked.archived), (1, 0), "{out}");
}

/// Expected red (T17, second half; DW-1537): the first node says it does not know the payment. Defended (D-836): the second node is compared by its headers,
/// and never sent the payment.
#[test]
#[ignore = "expected red: closed by Story 21.23"]
fn story_21_12_t17_a_second_node_is_compared_when_the_first_says_unknown() {
    let r = rig("2112-t17b");
    let pk = r.pk;
    let first = status_node(knows_nothing());
    let (second_handler, asked) = recording(headed_handler(move |_| pk, 10));
    let second = serve(second_handler);
    let (ok, out) = r.status(&[&first, &second]);
    assert!(ok && out.contains("does not know this payment"), "{out}");
    assert_undecided(&r, &out);
    let methods: Vec<String> = asked.lock().unwrap().iter().map(|(n, _)| n.clone()).collect();
    assert!(!methods.iter().any(|m| m == "GetAgcPaymentStatus"), "control: the second node is not sent the payment: {methods:?}");
    let (ok, again) = rescan(&r, &second);
    assert!(ok, "{again}");
    assert_eq!((holds(&r).outbox, holds(&r).spends), (1, 0));
    // Defended.
    assert!(methods.iter().any(|m| m == "GetAgcHeaderRange"), "the second node was not compared at all; it was asked {methods:?}, and the user was told: {out}");
    assert!(out.contains(&second), "{out}");
}

/// T22 (DW-1917), closed by Story 21.21: one node accepts the bytes into its pool, and the wallet says the fee and `owed` are routed. This script builds a real
/// payment, so it needs the pinned prover (`wallet/target/plonk-assets`, made by `circuits/plonk/cmd/agc_prover/install.sh`).
#[test]
fn story_21_12_t22_an_accepted_payment_is_not_said_to_have_routed_anything() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let r = rig("2112-t22");
    std::fs::remove_file(r.outbox().remove(0)).unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plonk-assets");
    assert!(assets.join("agc_prover").is_file(), "the prover assets are not at {}", assets.display());
    let chain = chain_with(|_| r.pk);
    let root = chain.root;
    let blocks = scan_handler(chain, root, |_| {});
    let status = status_handler(knows_nothing());
    let node = serve(Arc::new(move |name: &str, bytes: &[u8]| match name {
        "GetAgcPaymentStatus" => status(name, bytes),
        "SubmitAgcPayment" => Ok(Vec::new()),
        _ => blocks(name, bytes),
    }));
    let to = r.address_text();
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", r.path.to_str().unwrap(), "--passphrase-stdin", "send", "--to", &to, "--amount", "10000000000", "--node", &node, "--network", "local"])
        .env("AGC_PLONK_DIR", &assets)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(b"pw\n").unwrap();
    let o = c.wait_with_output().unwrap();
    let out = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    // Control: the payment was built, offered and accepted, and nothing is mined.
    assert!(o.status.success() && out.contains("'s answer: accepted"), "{out}");
    assert_eq!((holds(&r).outbox, holds(&r).archived), (1, 0), "{out}");
    let (ok, again) = rescan(&r, &node);
    assert!(ok, "{again}");
    assert_eq!((holds(&r).outbox, holds(&r).spends), (1, 0));
    // Defended.
    assert!(!out.contains("routed to the city"), "nothing is mined, and the wallet states as a fact: {out}");
}

// ---- DW-360 and DW-362 over the wire --------------------------------------------------------------------------------------------------------------

/// ⛔ **ATTACK TOOL:** `inner` as a node whose public-note cap is `cap`: it says so, and refuses a wider request as a real node does.
fn capped(inner: Handler, cap: u64) -> Handler {
    Arc::new(move |name: &str, bytes: &[u8]| {
        if name != "GetAgcPublicNotes" {
            return inner(name, bytes);
        }
        let r = PubReq::decode(bytes).unwrap();
        if r.end.saturating_sub(r.start) > cap {
            return Err(tonic::Status::invalid_argument(format!("a range of {} blocks is over this node's {cap}", r.end - r.start)));
        }
        inner(name, bytes).map(|a| change::<PubResp>(a, |a| a.max_range = cap))
    })
}

fn public_ranges(asked: &Asked) -> Vec<(u64, u64)> {
    asked.lock().unwrap().iter().filter(|(n, _)| n == "GetAgcPublicNotes").map(|(_, b)| PubReq::decode(b.as_slice()).unwrap()).map(|r| (r.start, r.end)).collect()
}

/// **DW-360.** A node that caps a range at 16 blocks, under the wallet's own window of 128: the real binary asks for no more, from the first request on;
/// and when `reconcile` walks its stored hashes downward it asks for the window that ENDS at the block, not for one block at a time.
#[test]
fn story_21_12_dw360_a_smaller_node_cap_is_obeyed_on_the_way_up_and_on_the_downward_walk() {
    const CAP: u64 = 16;
    const TIP: u64 = HEIGHT + 188;
    const FORK: u64 = 100;
    assert!(CAP < wallet::grpc::PUBLIC_NOTES_WINDOW);
    let r = rig("2112-dw360");
    let real = chain_with(|_| r.pk);
    let (root, notes) = (real.root, real.notes.clone());
    let chain = || long_handler(Long { real: notes.clone(), extra: TIP - HEIGHT, wrong_leaf: None, root, cut: None });
    let (handler, up) = recording(capped(chain(), CAP));
    let honest_node = serve(handler);
    let (ok, out) = scan(&r, &honest_node);
    assert!(ok, "{out}");
    assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (TIP, HEIGHT as usize));
    let ranges = public_ranges(&up);
    assert!(ranges.iter().all(|(s, e)| e - s <= CAP) && ranges.contains(&(1, 1 + CAP)), "{ranges:?}");
    // The reorganisation: every block above 100 is another.
    let (handler, down) = recording(capped(other_branch(chain(), FORK), CAP));
    let forked = serve(handler);
    let (ok, out) = scan(&r, &forked);
    assert!(ok && out.contains("The chain was reorganised"), "{out}");
    assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (TIP, HEIGHT as usize));
    let ranges = public_ranges(&down);
    assert!(ranges.iter().all(|(s, e)| e - s <= CAP), "{ranges:?}");
    // Story 22.9 (L12): the windows are ALIGNED (a multiple of the window counted from block 1), so the walk down starts at the window that holds the tip's block (193 to 208)
    // and goes one aligned window at a time; it used to end at the block asked for (184 to 199 ...). Never loosened: still one request a window, none a block.
    let walk: Vec<(u64, u64)> = vec![(193, 209), (177, 193), (161, 177), (145, 161), (129, 145), (113, 129), (97, 113)];
    assert!(ranges.windows(walk.len()).any(|w| w == walk.as_slice()), "one request a window on the way down: {ranges:?}");
    let (ok, out) = rescan(&r, &honest_node);
    assert!(ok, "{out}");
    assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (TIP, HEIGHT as usize));
}

/// **DW-362: the same-chain guards, through the real source and binary.** One bend each: the check across two public windows (the parent and the first
/// leaf), the window against the tip read, pass 1 against the public read of the block (hash, first leaf, count), and pass 2's block hash. The node caps a
/// public window at 4 blocks, so the twelve blocks are read in three. Control: the same capped node, unbent, gives every note.
#[test]
fn story_21_12_dw362_each_same_chain_guard_stops_a_scan_over_the_wire() {
    type Lie = fn(&str, &PubReq, Vec<u8>) -> Vec<u8>;
    // (name, the lie, what the wallet says, the last block it keeps)
    let cases: [(&str, Lie, &str, u64); 7] = [
        (
            "parent",
            |name, _, a| if name == "GetAgcPublicNotes" { change::<PubResp>(a, |a| a.blocks.iter_mut().filter(|b| b.height == 5).for_each(|b| b.prev_hash[0] ^= 1)) } else { a },
            "block 5 does not follow the block 4",
            4,
        ),
        (
            "first-leaf",
            |name, r, a| {
                if name == "GetAgcPublicNotes" && r.start == 5 {
                    change::<PubResp>(a, |a| {
                        for b in &mut a.blocks {
                            b.first_index += 1;
                            b.notes.iter_mut().for_each(|n| n.leaf_index += 1);
                        }
                    })
                } else {
                    a
                }
            },
            "block 5 does not follow the block 4",
            4,
        ),
        (
            "tip",
            |name, r, a| if name == "GetAgcPublicNotes" && r.start == 0 && r.end == 0 { change::<PubResp>(a, |a| a.tip_hash[0] ^= 1) } else { a },
            "block 12 is not the tip this source read",
            8,
        ),
        (
            "pass1-hash",
            |name, _, a| if name == "GetAgcEncryptedOutputs" { change::<EncResp>(a, |a| a.blocks.iter_mut().filter(|b| b.height == PAID).for_each(|b| b.hash[0] ^= 1)) } else { a },
            "the node's two reads of block 11 are not the same block",
            10,
        ),
        (
            "pass1-first-leaf",
            |name, _, a| if name == "GetAgcEncryptedOutputs" { change::<EncResp>(a, |a| a.blocks.iter_mut().for_each(|b| b.first_index += 1)) } else { a },
            "the node's two reads of block 1 are not the same block",
            0,
        ),
        (
            "pass1-count",
            |name, _, a| if name == "GetAgcEncryptedOutputs" { change::<EncResp>(a, |a| a.blocks.iter_mut().filter(|b| b.height == HEIGHT).for_each(|b| b.output_count += 1)) } else { a },
            "the node's two reads of block 12 are not the same block",
            11,
        ),
        (
            "pass2-hash",
            |name, _, a| if name == "GetAgcCiphertexts" { change::<CtResp>(a, |a| a.hash[0] ^= 1) } else { a },
            "block 11 is not the block this source read",
            10,
        ),
    ];
    let control = rig("2112-dw362-control");
    let node = serve(capped(paying_handler(paying_chain(&control), |_| {}), 4));
    let (ok, out) = scan(&control, &node);
    assert!(ok, "{out}");
    assert_eq!((holds(&control).last_scanned, holds(&control).unspent), (HEIGHT, HONEST_NOTES), "{out}");
    for (name, lie, says, keeps) in cases {
        let r = rig(&format!("2112-dw362-{name}"));
        let chain = paying_chain(&r);
        let bent = attack_bend(paying_handler(chain.clone(), |_| {}), move |name, request, answer| {
            let range = if name == "GetAgcCiphertexts" { PubReq::default() } else { PubReq::decode(request).unwrap() };
            lie(name, &range, answer)
        });
        let liar = serve(capped(bent, 4));
        let (ok, out) = scan(&r, &liar);
        assert!(!ok && out.contains("the chain changed under the scan") && out.contains(says), "{name}: {out}");
        assert!(out.contains(&format!("The scan of your node ({liar}) stopped")) && found(&out) == 0, "{name}: {out}");
        assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (keeps, 0), "{name}: nothing from the bent block on, and no unchecked note counted");
        let honest_node = serve(capped(paying_handler(chain, |_| {}), 4));
        let (ok, out) = rescan(&r, &honest_node);
        assert!(ok, "{name}: {out}");
        assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (HEIGHT, HONEST_NOTES), "{name}: {out}");
    }
}

/// **DW-362: a block that mixes a payment with a Foundation payment.** Block 11 holds the coinbase (a public note), the two outputs of a payment, and then a
/// second public note. Read whole, every note is found; a node that leaves the second public note out of its list leaves a leaf nobody serves.
#[test]
fn story_21_12_dw362_a_block_that_mixes_a_payment_with_a_foundation_payment_is_read_whole() {
    let r = rig("2112-mixed");
    let chain = paying_chain(&r);
    let mut h = Hasher::new().unwrap();
    let grant = Note::new(&mut h, r.pk, 5 * COIN, from_u64(900), 0).unwrap();
    let mut leaves = vec![agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)];
    for k in 1..=HEIGHT {
        leaves.push(chain.notes[(k - 1) as usize].commitment);
        if k == PAID {
            leaves.extend(chain.tx.outputs.iter().map(|o| o.commitment));
            leaves.push(grant.commitment);
        }
    }
    let root = hand_root(&mut h, &leaves);
    // Leaves: block 11 starts at 11 with four of them (11 to 14), block 12 at 15.
    let node = |serve_the_grant: bool| {
        let grant = grant.clone();
        serve(attack_bend(paying_handler(chain.clone(), |_| {}), move |name, _, answer| match name {
            "GetAgcPublicNotes" => change::<PubResp>(answer, |a| {
                a.tip_note_root = root.to_vec();
                for b in &mut a.blocks {
                    if b.height == PAID {
                        b.output_count = 4;
                        if serve_the_grant {
                            b.notes.push(PubNote { leaf_index: 14, pk: grant.pk.to_vec(), amount: grant.amount, r: grant.r.to_vec(), stamp: grant.stamp, commitment: grant.commitment.to_vec(), tag_field: vec![0; 32] });
                        }
                    }
                    if b.height == HEIGHT {
                        b.first_index = 15;
                        b.notes[0].leaf_index = 15;
                    }
                }
            }),
            "GetAgcEncryptedOutputs" => change::<EncResp>(answer, |a| {
                for b in &mut a.blocks {
                    if b.height == PAID {
                        b.output_count = 4;
                    }
                    if b.height == HEIGHT {
                        b.first_index = 15;
                    }
                }
            }),
            _ => answer,
        }))
    };
    let (whole, omitting) = (node(true), node(false));
    let (ok, out) = scan(&r, &whole);
    assert!(ok, "{out}");
    assert_eq!(holds(&r).unspent, HONEST_NOTES + 1, "{out}");
    let held = Store::open(&r.path, "pw").unwrap().notes().unwrap();
    assert!(held.iter().any(|n| n.commitment == grant.commitment) && held.iter().any(|n| n.commitment == chain.tx.outputs[0].commitment), "both kinds");
    let (ok, out) = rescan(&r, &omitting);
    assert!(!ok && out.contains("block 11: leaf 14 is neither an encrypted output nor a public note"), "{out}");
    assert_eq!((holds(&r).last_scanned, holds(&r).unspent), (PAID - 1, 0));
    let (ok, out) = rescan(&r, &whole);
    assert!(ok, "{out}");
    assert_eq!(holds(&r).unspent, HONEST_NOTES + 1);
}

// ---- DW-270's other clauses -----------------------------------------------------------------------------------------------------------------------

/// A relay in front of `upstream` that counts the connections made to it.
fn counting_relay(upstream: String) -> (String, Arc<AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let count: Arc<AtomicUsize> = Default::default();
    let seen = count.clone();
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let client = client.unwrap();
            seen.fetch_add(1, Ordering::SeqCst);
            let node = std::net::TcpStream::connect(&upstream).unwrap();
            for (mut from, mut to) in [(client.try_clone().unwrap(), node.try_clone().unwrap()), (node, client)] {
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut from, &mut to);
                    let _ = to.shutdown(std::net::Shutdown::Write);
                });
            }
        }
    });
    (address, count)
}

/// **DW-270, the reconnect clause: what the code does today.** The transport opens a new connection for each call and keeps none (`GrpcTransport::exchange`).
/// This pins it, so a change to a long-lived connection is seen and its reasoning (a stale tip, a deadline per call) is looked at again.
#[test]
fn story_21_12_dw270_every_call_opens_its_own_connection() {
    let r = rig("2112-reconnect");
    let chain = chain_with(|_| r.pk);
    let root = chain.root;
    let (handler, asked) = recording(scan_handler(chain, root, |_| {}));
    let (relay, connections) = counting_relay(serve(handler));
    let before = connections.load(Ordering::SeqCst);
    let (ok, out) = scan(&r, &relay);
    assert!(ok, "{out}");
    let calls = asked.lock().unwrap().len();
    assert!(calls >= 3, "a scan makes several calls: {calls}");
    assert_eq!(connections.load(Ordering::SeqCst) - before, calls, "one connection a call");
}

/// A field as both sides declare it: number, name, wire type (for a message, the proto's name of it) and whether it repeats.
type Fields = std::collections::BTreeMap<u32, (String, String, bool)>;

/// The messages and enums of a proto file's text. Enough of the syntax for `base_node.proto`: one declaration a line, `//` comments, `oneof` and `map`.
fn proto_declarations(text: &str) -> (std::collections::BTreeMap<String, Fields>, std::collections::BTreeMap<String, Vec<(String, i64)>>) {
    let (mut messages, mut enums) = (std::collections::BTreeMap::<String, Fields>::new(), std::collections::BTreeMap::<String, Vec<(String, i64)>>::new());
    let mut open: Vec<(String, String)> = Vec::new(); // (kind, name)
    for line in text.lines() {
        let line = line.split("//").next().unwrap().trim();
        let words: Vec<&str> = line.split_whitespace().collect();
        if line.ends_with('{') || line.ends_with("{}") {
            let (kind, name) = (words[0].to_string(), words.get(1).map_or("", |w| w.trim_end_matches(['{', '}'])).to_string());
            if kind == "message" {
                messages.entry(name.clone()).or_default();
            }
            if !line.ends_with("{}") {
                open.push((kind, name));
            }
            continue;
        }
        if line.starts_with('}') {
            open.pop();
            continue;
        }
        let Some((left, right)) = line.split_once('=') else { continue };
        let Ok(number) = right.trim().split([';', ' ', '[']).next().unwrap().parse::<i64>() else { continue };
        let left: Vec<&str> = left.split_whitespace().collect();
        let Some((kind, name)) = open.iter().rev().find(|(k, _)| k != "oneof").cloned() else { continue };
        if kind == "enum" {
            enums.entry(name).or_default().push((left[0].to_string(), number));
        } else if kind == "message" && left.len() >= 2 {
            let repeated = left[0] == "repeated";
            let field = left[left.len() - 1].to_string();
            let ty = left[if repeated || left[0] == "optional" { 1 } else { 0 }].to_string();
            messages.entry(name).or_default().insert(number as u32, (field, ty, repeated));
        }
    }
    (messages, enums)
}

/// The wallet's own `prost::Message` structs, from the text of `wallet/src/grpc.rs`: name, then number to (field, prost kind or Rust message type, repeats).
fn wallet_declarations(code: &str) -> std::collections::BTreeMap<String, Fields> {
    let mut out = std::collections::BTreeMap::new();
    let mut lines = code.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if !(line.starts_with("#[derive(") && line.contains("prost::Message")) {
            continue;
        }
        let head = lines.next().unwrap();
        let name = head.trim_start_matches("pub ").trim_start_matches("struct ").split([' ', '{', ';']).next().unwrap().to_string();
        let mut fields = Fields::new();
        if !head.ends_with("{}") {
            let mut attribute: Option<String> = None;
            for line in lines.by_ref() {
                if line == "}" {
                    break;
                }
                if let Some(a) = line.strip_prefix("#[prost(") {
                    attribute = Some(a.trim_end_matches(")]").to_string());
                } else if let (Some(a), Some((field, ty))) = (attribute.as_ref(), line.split_once(':')) {
                    let parts: Vec<&str> = a.split(',').map(str::trim).collect();
                    let tag: u32 = parts.iter().find_map(|p| p.strip_prefix("tag = ")).unwrap().trim_matches('"').parse().unwrap();
                    let mut kind = parts[0].split(" = ").next().unwrap().to_string();
                    if kind == "message" {
                        let ty = ty.trim().trim_end_matches(',');
                        kind = ty.trim_start_matches("Vec<").trim_start_matches("Option<").trim_end_matches('>').to_string();
                    }
                    let name = field.trim().trim_start_matches("pub ").to_string();
                    assert!(fields.insert(tag, (name, kind, parts.contains(&"repeated"))).is_none(), "{head}: tag {tag} twice");
                    attribute = None;
                }
            }
        }
        out.insert(name, fields);
    }
    out
}

/// The proto's name of a wallet struct: the same, but for the nested messages the wallet suffixes `Msg`.
fn proto_name(wallet_struct: &str) -> &str {
    match wallet_struct {
        "AgcPublicNoteMsg" => "AgcPublicNote",
        "AgcEncryptedBlockMsg" => "AgcEncryptedBlock",
        "AgcEncryptedOutputMsg" => "AgcEncryptedOutput",
        "AgcCiphertextMsg" => "AgcCiphertext",
        "AgcTermSealMsg" => "AgcTermSeal",
        "AgcTermRemovalMsg" => "AgcTermRemoval",
        "AgcRemovedCityMsg" => "AgcRemovedCity",
        "AgcTermCityMsg" => "AgcTermCity",
        // Story 24.7a P5b (D-910): the pass-1 cursor, a nested message of the paged request and reply.
        "AgcPassOneCursorMsg" => "AgcPassOneCursor",
        other => other,
    }
}

/// Every way the wallet's messages disagree with the proto text. The wallet may leave a proto field out (it reads what it needs); it may not declare one
/// under another number, name, type or repetition, or one the proto does not have.
fn drift(proto: &str, wallet_code: &str) -> Vec<String> {
    let (messages, enums) = proto_declarations(proto);
    let mut out = Vec::new();
    for (name, fields) in wallet_declarations(wallet_code) {
        let Some(theirs) = messages.get(proto_name(&name)) else {
            out.push(format!("{name}: the proto has no message {}", proto_name(&name)));
            continue;
        };
        for (tag, (field, kind, repeated)) in fields {
            let Some((their_field, their_type, their_repeated)) = theirs.get(&tag) else {
                out.push(format!("{name}.{field}: the proto has no field {tag}"));
                continue;
            };
            // An enum travels as an int32.
            let their_kind = if enums.contains_key(their_type) { "int32" } else { their_type.as_str() };
            if &field != their_field || proto_name(&kind) != their_kind || repeated != *their_repeated {
                out.push(format!("{name} field {tag}: the wallet says {field}: {kind} (repeated {repeated}), the proto {their_field}: {their_type} (repeated {their_repeated})"));
            }
        }
    }
    // The enum numbers the wallet reads by value (`decode_status`).
    for (name, values) in [
        ("AgcPaymentState", &["AGC_PAYMENT_UNKNOWN", "AGC_PAYMENT_PENDING", "AGC_PAYMENT_INCLUDED"][..]),
        ("AgcSpentBy", &["AGC_SPENT_BY_NOT_ASKED", "AGC_SPENT_BY_THIS", "AGC_SPENT_BY_OTHER", "AGC_SPENT_BY_UNKNOWN"][..]),
        ("AgcPendingIs", &["AGC_PENDING_IS_NOT_ASKED", "AGC_PENDING_IS_THIS", "AGC_PENDING_IS_OTHER"][..]),
    ] {
        let want: Vec<(String, i64)> = values.iter().zip(0..).map(|(v, i)| (v.to_string(), i)).collect();
        if enums.get(name) != Some(&want) {
            out.push(format!("enum {name}: the proto says {:?}, the wallet reads {want:?}", enums.get(name)));
        }
    }
    out
}

/// **DW-270, the drift clause.** The wallet declares the node's messages by hand (`wallet/src/grpc.rs`); this holds every one of them to
/// `base_node.proto`. Control: it fails on a doctored copy of the proto text, one change at a time (in memory; no file is edited).
#[test]
fn story_21_12_dw270_the_wallets_messages_agree_with_base_node_proto() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let proto = std::fs::read_to_string(manifest.join("../node/applications/minotari_app_grpc/proto/base_node.proto")).unwrap();
    let code = std::fs::read_to_string(manifest.join("src/grpc.rs")).unwrap();
    let declared = wallet_declarations(&code);
    assert_eq!(declared.len(), code.lines().filter(|l| l.starts_with("#[derive(") && l.contains("prost::Message")).count());
    assert!(declared.len() >= 24, "found the wallet's messages: {}", declared.len());
    let paths: Vec<&str> = code.lines().filter(|l| l.contains("\"/tari.rpc.BaseNode/")).collect();
    for p in &paths {
        let method = p.split("/tari.rpc.BaseNode/").nth(1).unwrap().split('"').next().unwrap();
        assert!(proto.contains(&format!("rpc {method}(")), "the proto has no rpc {method}");
    }
    assert!(paths.len() >= 8, "{paths:?}");
    assert_eq!(drift(&proto, &code), Vec::<String>::new());
    for (what, from, to) in [
        ("a field number", "uint64 included_height = 2;", "uint64 included_height = 16;"),
        ("a field type", "uint64 safe_depth = 4;", "uint32 safe_depth = 4;"),
        ("a repetition", "repeated bytes nullifiers = 6;", "bytes nullifiers = 6;"),
        ("a field name", "bytes tip_note_root = 5;", "bytes tip_root = 5;"),
        ("a message type", "repeated AgcPublicNote notes = 7;", "repeated AgcCiphertext notes = 7;"),
        ("a message gone", "message AgcCiphertextsRequest {", "message AgcCiphertextsAsk {"),
        ("an enum number", "AGC_SPENT_BY_OTHER = 2;", "AGC_SPENT_BY_OTHER = 4;"),
    ] {
        assert_eq!(proto.matches(from).count(), 1, "{what}: the line to doctor");
        assert!(!drift(&proto.replace(from, to), &code).is_empty(), "{what}: a drifted proto passed");
    }
}
