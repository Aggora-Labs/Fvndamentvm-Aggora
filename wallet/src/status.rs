//! Story 16.6 (D-803): **where each payment in the outbox is**, and the archiving of what is decided. ⭐ Story 21.9 (D-835): what is decided is what the
//! wallet's OWN scan recorded (`inclusion.rs`), at a depth below the wallet's own tip; the user's node is asked, its answer said and kept. **This does not
//! scan** (Story 21.9 keeps it so): a scan reads every block from the wallet's last one, can take long, changes what the wallet counts and may roll it
//! back, so it stays the user's own command, and a line that waits on it says to run it. The decision is `submit::settle`; the sentences are `words`. A
//! node that does not answer, or whose answer does not check, never costs the wallet a payment: the file stays in the outbox, unless the wallet's own
//! record already decides it, and the line says why.
//!
//! ⭐ **Story 22.11 (D-836, L14): a node is asked about a payment only when the scan cannot decide it, ONE payment a run, and a second node is asked about
//! none.** Before it, every file of the outbox was handed to the node, so the node read the outbox as a set and linked the payments as one wallet's.
//! Now each file is first settled from the wallet's own store with no node asked (`submit::decide_from_scan`): a checked record that is deep enough
//! archives it, one not yet deep enough waits. Only the files with no checked record are UNDECIDED, and of those at most [`STATUS_ASKS_PER_RUN`], drawn at
//! random, is asked of the first node (`submit::settle_one`); the others say they were not asked. A node that sees several runs from one address still
//! learns the undecided payments one by one: that residual is stated in `docs/wallet/wallet-ux.md`, not hidden. `--second-node` is kept for its address checks and
//! is never called about a payment (the header-range comparison of Stories 21.11 and 21.23 is what returns the cross-check).
use crate::archive;
use crate::route::{outbox_dir, OUTBOX_EXTENSION};
use crate::store::Store;
use crate::submit::{self, Confirmation, Transport};
use rand::{Rng, SeedableRng};
use crate::words;
use std::path::{Path, PathBuf};

/// What a status run did, line by line.
#[derive(Debug, Default)]
pub struct StatusReport {
    /// One entry per payment in the outbox, in file order: the payment's file and what to tell the user.
    pub lines: Vec<(PathBuf, Vec<String>)>,
    pub archived: usize,
    pub kept: usize,
    /// Story 22.11: the one line said when a second node was named: it was asked nothing about any payment. `None` when no second node was given.
    pub second_node: Option<String>,
}

/// ⭐ Story 22.11: how many undecided payments one `status` run asks a node about. One, so that a node cannot read the outbox as a set (L14).
pub const STATUS_ASKS_PER_RUN: usize = 1;

/// The line for an undecided payment this run did not ask about.
pub const NOT_ASKED_IN_THIS_RUN: &str = "Not asked in this run: a node is told about one payment at a time so that it cannot read your outbox as a set. Run `status` again; `scan` first settles any payment the wallet can find in a block.";

/// Appended to a line that the wallet's own scan decided or holds.
pub const NO_NODE_WAS_ASKED: &str = "No node was asked.";

/// What the "Paid:" line rests on when the wallet's own scan decided the payment and no node was asked.
pub const PAID_NO_NODE_ASKED: &str = "resting on this wallet's scan alone: no node was asked";

/// The line printed once for `--second-node`: it is named, and asked nothing about any payment.
pub fn second_node_not_asked(name: &str) -> String {
    format!(
        "Your second node ({name}) was not asked about any payment: a node that is asked learns it (Story 22.11). It is compared with your node by block hashes and note roots over whole header windows at their common tip (Story 21.23), which names no payment."
    )
}

/// How many more blocks a recorded payment needs below the wallet's own tip before it is archived.
fn blocks_remaining(scan: &submit::Scanned) -> u64 {
    scan.needed_depth.saturating_sub(scan.depth())
}

/// The payment files of an outbox directory, in name order. A missing directory is an empty outbox.
pub fn outbox_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.extension().is_some_and(|x| x == OUTBOX_EXTENSION) {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// A node as `check_outbox` is given it: the transport and the name the words use for it.
pub struct Node<'a> {
    pub name: &'a str,
    pub transport: &'a dyn Transport,
}

/// What a status run does with the outbox beside `wallet_file` (see the module head): settles each file from the wallet's own scan with no node asked, asks
/// `first` about at most [`STATUS_ASKS_PER_RUN`] of the undecided ones, drawn at random with the operating system's generator, and says what happened to each.
/// `second` is used for its name only: it is never asked anything. Nothing is deleted.
pub fn check_outbox(wallet_file: &Path, store: &mut Store, first: &Node<'_>, second: Option<&Node<'_>>) -> Result<StatusReport, String> {
    check_outbox_with(wallet_file, store, first, second, &mut rand::rngs::OsRng)
}

/// [`check_outbox`] with the draw seeded, so that a run replays byte for byte (the fuzz harness's replay of a crash input depends on it). The draw is as fair as
/// [`check_outbox`]'s; only its source is a seed instead of the operating system. Never used by the `status` command.
pub fn check_outbox_seeded(wallet_file: &Path, store: &mut Store, first: &Node<'_>, second: Option<&Node<'_>>, seed: u64) -> Result<StatusReport, String> {
    check_outbox_with(wallet_file, store, first, second, &mut rand::rngs::StdRng::seed_from_u64(seed))
}

/// [`check_outbox`] with the generator that draws the one payment asked (a seeded one for a test).
pub fn check_outbox_with<R: Rng + ?Sized>(wallet_file: &Path, store: &mut Store, first: &Node<'_>, second: Option<&Node<'_>>, rng: &mut R) -> Result<StatusReport, String> {
    let mut report = StatusReport { second_node: second.map(|b| second_node_not_asked(b.name)), ..StatusReport::default() };
    let files = outbox_files(&outbox_dir(wallet_file))?;
    // Pass 1: what the wallet's own scan decides or holds, with no node asked. What is left is undecided.
    let mut lines: Vec<Option<Vec<String>>> = Vec::with_capacity(files.len());
    let mut undecided = Vec::new();
    for (i, file) in files.iter().enumerate() {
        match submit::decide_from_scan(file, store, first.transport.test_final_depth()) {
            Ok(Some(s)) => {
                if s.archived_at.is_some() {
                    report.archived += 1;
                } else {
                    report.kept += 1;
                }
                lines.push(Some(scan_lines(&s)));
            },
            Ok(None) => {
                undecided.push(i);
                lines.push(None);
            },
            Err(e) => lines.push(Some(vec![format!("{}: {e}", file.display())])),
        }
    }
    // Pass 2: of the undecided files, at most STATUS_ASKS_PER_RUN is asked, drawn uniformly (not the first in name order: a payment that stays undecided for
    // a day would starve every later one of its line).
    let drawn: Vec<usize> = rand::seq::index::sample(rng, undecided.len(), STATUS_ASKS_PER_RUN.min(undecided.len())).into_iter().map(|k| undecided[k]).collect();
    for &i in &undecided {
        let file = &files[i];
        if !drawn.contains(&i) {
            report.kept += 1;
            lines[i] = Some(vec![NOT_ASKED_IN_THIS_RUN.to_string()]);
            continue;
        }
        lines[i] = Some(match submit::settle_one(file, first.transport, store) {
            Err(submit::SubmitError::Unreachable(why)) => vec![words::node_unreachable(first.name, &why)],
            Err(e) => vec![format!("{}: {e}", file.display())],
            Ok(mut s) => {
                // The claim names the node by its address; a transport with no address is named by the caller.
                for c in s.claims.iter_mut().filter(|c| c.node.is_empty()) {
                    c.node = first.name.to_string();
                }
                let mut v = vec![words::settled(&s)];
                // Story 21.9: "Paid" rests on the wallet's own record of the payment and nothing else. Story 21.4: nor over a block this wallet has not
                // scanned past, whose depth it did not see.
                if let Some(scan) = s.scan.as_ref().filter(|scan| scan.is_included() && scan.depth_seen()) {
                    if !matches!(s.confirmation, Confirmation::Held(_)) {
                        v.push(words::paid(scan, &s.claims[0]));
                    }
                }
                if s.archived_at.is_some() {
                    report.archived += 1;
                } else {
                    report.kept += 1;
                }
                v
            },
        });
    }
    report.lines = files.into_iter().zip(lines).map(|(f, l)| (f, l.expect("every file has its lines"))).collect();
    Ok(report)
}

/// The lines for a payment the wallet's own scan decided or holds, with no node asked ([`submit::decide_from_scan`]).
fn scan_lines(s: &submit::Settled) -> Vec<String> {
    let scan = s.scan.as_ref().expect("a payment decided from the scan has its record");
    let mut first = format!("{} {NO_NODE_WAS_ASKED}", words::settled(s));
    if s.archived_at.is_none() {
        let n = blocks_remaining(scan);
        first.push_str(&format!(" {n} more block(s) must pass below this wallet's tip before it is archived."));
    }
    let mut v = vec![first];
    if scan.is_included() && scan.depth_seen() {
        v.push(words::paid_with(scan, PAID_NO_NODE_ASKED));
    }
    v
}

/// The pending and archived payments beside a wallet file, for `list` and `restore`: (outbox files, archive entries).
/// ⭐ Story 22.14: with `key` the archive's sealed records are read; with `None` they are listed with no outcome.
pub fn payments_beside(wallet_file: &Path, key: Option<&crate::seal::LocalKey>) -> Result<(Vec<PathBuf>, Vec<archive::Archived>), String> {
    let pending = outbox_files(&outbox_dir(wallet_file))?;
    let archived = archive::list(&crate::route::archive_dir(wallet_file), key)?;
    Ok((pending, archived))
}
