//! Story 16.6 (D-803 2d): **the one place that words whose claim a statement is.** Every status line the CLI prints about a payment goes through here, so it
//! names its source ("your node (host:port)", "your second node (host:port)", "two nodes") and no sentence says a bare "final" or that anything is beyond
//! undoing: the wallet does not verify proof of work (D-803 section 3), so everything it shows about a payment is a node's word, checked only for
//! consistency (`evidence`). `docs/wallet/wallet-ux.md` section 7 is the vocabulary in prose; Story 16.22 extends it ("seen by the network").
//!
//! `tests/trust_words.rs` greps this crate's source for the two words the project never uses here, and unit-tests each phrase against the matrix of
//! the story.
use crate::grpc::SpentBy;
use crate::inclusion::{Fact, PaymentRecord, Undone};
use crate::keys::network_name;
use crate::node_sync::{NodeSync, SyncVerdict, STALE_TIP_SECS};
use crate::plonk_prover::Figures;
use crate::pair_pay::{WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST};
use crate::route::{Hold, NotMoved, Place, Released, RELEASE_WAIT};
use crate::store::{SentRecord, ROLLBACK_CAP};
use crate::submit::{Confirmation, EvidenceState, Inclusion, NodeClaim, PendingIs, Scanned, Settled};
use std::path::Path;

/// ⛔ Story 18.1 (EA-4, DR-18): text that came from a node, made INERT for a terminal. Every control byte (C0, DEL, C1, so the escape byte too) becomes a
/// visible code (`\x1b`, `\u{9b}`); everything else, non-ASCII letters included, is kept byte for byte.
pub fn inert(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let n = c as u32;
        if n < 0x20 || n == 0x7f {
            out.push_str(&format!("\\x{n:02x}"));
        } else if (0x80..=0x9f).contains(&n) {
            out.push_str(&format!("\\u{{{n:x}}}"));
        } else {
            out.push(c);
        }
    }
    out
}

/// Story 18.1: a scheme other than `http`, refused by name (the scheme is the user's own text, but is shown inert anyway).
pub fn scheme_refusal(scheme: &str) -> String {
    let base = format!(
        "{}:// is not supported: this wallet has no TLS, so it cannot encrypt a connection; use http://HOST:PORT (loopback, or --allow-plaintext knowing it is unencrypted)",
        inert(scheme)
    );
    // Story 21.24b: the one scheme that can be honoured, with a pin, says how.
    if scheme.eq_ignore_ascii_case("https") {
        format!("{base}. {HTTPS_NEEDS_PIN}")
    } else {
        base
    }
}

/// "your node (host:port)", or "your node" when the transport has no address.
pub fn your_node(host: &str) -> String {
    if host.is_empty() {
        "your node".into()
    } else {
        format!("your node ({host})")
    }
}

/// "your second node (host:port)".
pub fn your_second_node(host: &str) -> String {
    if host.is_empty() {
        "your second node".into()
    } else {
        format!("your second node ({host})")
    }
}

/// Refusal (b): a non-loopback address without `--allow-plaintext`.
pub const PLAINTEXT_REFUSAL: &str =
    "this connection would be unencrypted beyond this machine; pass --allow-plaintext to accept that";

/// Story 21.24b: an `https://` address with no pin. The first part is Story 18.1's refusal by name (the scheme is unsupported without a pin); the rest says how to
/// get what the user wanted.
pub const HTTPS_NEEDS_PIN: &str = "an https:// node address is accepted only with the node's certificate pinned: pass --node-cert-sha256 <64 hex characters> (the SHA-256 of the node's certificate; see wallet/README.md)";

/// Story 21.24b: a pin given together with an `http://` address (or a bare `host:port`).
pub fn pin_with_http(node: &str) -> String {
    format!(
        "{}: --node-cert-sha256 pins a certificate, and an http:// address has none; use https://HOST:PORT with the pin, or drop the pin and use a loopback address or a tunnel (nothing was sent)",
        inert(node)
    )
}

/// Story 21.24b: `--allow-plaintext` and a pin say opposite things.
pub const PIN_AND_PLAINTEXT: &str = "--allow-plaintext and --node-cert-sha256 do not combine: one accepts an unencrypted connection, the other demands an encrypted one";

/// Story 21.24b: the pin is not 64 hex characters.
pub fn pin_shape(given: &str) -> String {
    format!("--node-cert-sha256 needs the certificate's SHA-256 as 64 hex characters (colons between bytes are fine), not {:?}", inert(given))
}

/// Story 21.24b: the node's certificate is not the pinned one. Said before any request was sent; both hashes are public values, the user's password is not here.
pub fn pin_mismatch(pin: &str, seen: &str) -> String {
    format!(
        "the node's certificate does not match your pin (--node-cert-sha256 {pin}); the certificate it presented has SHA-256 {seen}. Nothing was sent. \
         Either this is not your node, or its certificate was made again: read the node's certificate hash yourself (wallet/README.md) before you change the pin"
    )
}

/// Story 21.24b: the credentials file or variable is not `username:password`.
pub const NODE_AUTH_SHAPE: &str = "the node's username and password must be written as username:password (one line)";

/// Story 21.24b: credentials with no pinned channel to carry them.
pub const AUTH_NEEDS_PIN: &str = "the node's username and password are sent only over a pinned TLS channel, never over plain http: give --node-cert-sha256 and an https:// node address, or drop the credentials";

/// Story 21.6 (D-835): a call that did not end within its deadline. It claims nothing about whether the node received the request.
pub fn call_deadline_passed(node: &str, deadline: std::time::Duration) -> String {
    format!(
        "{} did not finish answering within {deadline:?}: the node is not answering. This wallet gave up on the call and took nothing from it; it does not know whether the node received the request",
        inert(node)
    )
}

/// Story 21.6: an answer over the decode limit. `why` is the transport library's own line, which gives the answer's size.
pub fn answer_too_large(limit: usize, why: &str) -> String {
    format!("the node's answer is over the {limit} bytes this wallet reads: refused, nothing was taken from it ({})", inert(why))
}

/// Story 21.6: a node answered one request with more than one message.
pub const SECOND_ANSWER: &str = "the node sent more than one answer to one request: refused, nothing was taken from it";

/// Story 21.6: an address with text between its host and its port, or with a port that is no port. `host_and_port` carries no user part.
pub fn not_host_and_port(host_and_port: &str) -> String {
    format!("{} is not a node address: after the host only :PORT may follow (a number up to 65535)", inert(host_and_port))
}

/// Story 21.6: said beside a failed connection to a node the user named `localhost`.
pub const LOCALHOST_IS_IPV4: &str = "this wallet connects to localhost as 127.0.0.1; for a node on the IPv6 loopback, write [::1]:PORT";

/// **Story 21.22: the line of `list` for the notes held without a path**, beside the dust line. `total` is their value as the balance would count it, `bound` the
/// most notes that have a path. It says what the user must do to spend one.
pub fn held_without_path(total: &str, count: usize, bound: usize) -> String {
    format!(
        "Held without a path, not counted above: {total} in {count} note(s). A payment needs a note's path, and this wallet keeps one for at most {bound} notes, the largest first. \
These notes are yours and are kept, but no payment can use one until it has a path. To give them one: (1) spend notes counted above (a payment of nearly everything in two of them, to your \
own address, makes one note of two and frees a path); (2) once a block holds the payment, run `agc-wallet scan --node HOST:PORT`, which sees those notes spent; (3) run \
`agc-wallet rescan --node HOST:PORT` without --from: each free path goes to the largest note held without one. If spent notes have already freed paths (after a restore, say), step (3) \
alone gives them out."
    )
}

/// Story 21.22: what a scan says when it left a note without a path.
pub fn scan_left_without_path(count: usize, bound: usize) -> String {
    format!(
        "This wallet keeps a path, which a payment needs, for at most {bound} notes. {count} note(s) are held without one now: they are yours and are kept, but are not counted in the balance and \
no payment can use them yet. `agc-wallet list` shows their value and how to spend them."
    )
}

/// Story 18.6 and 21.22: `list`'s second dust line, for dust notes a lower fee would now cover.
pub fn dust_now_worth_a_fee(count: usize, bound: usize) -> String {
    format!("{count} of them are worth at least a fee at today's price: run `agc-wallet rescan` to find them again, no longer dust (a path goes to the largest {bound} notes first).")
}

/// Story 21.22: `rescan` could not record which notes are spent, which it does before it forgets anything.
pub fn rescan_not_started(why: &str) -> String {
    format!("Nothing was forgotten: {why}")
}

/// Story 21.22: the wallet file carries the name `scan --second-node` gives its copy, so the copy would overwrite it.
pub fn wallet_named_like_the_second_copy(extension: &str) -> String {
    format!("Nothing was scanned or changed: the wallet file's name ends in .{extension}, the name of the second scan's copy of it. Rename the wallet file.")
}

/// Story 21.22: a file that is not this wallet's copy sits under the name of the second scan's copy.
pub fn second_copy_name_taken(path: &str) -> String {
    format!("Nothing was scanned or changed: {path} is not a copy of this wallet, and `scan --second-node` would overwrite and then remove it. Move or rename that file.")
}

/// **Story 21.19 (D-835): what `restore` says a restore brings back, and what it does not.**
pub const WHAT_A_RESTORE_BRINGS_BACK: &str = "A restore brings back your keys and, once you scan, the coins paid to your address, less the ones the scanned blocks show spent (on this \
device or any other). That rests on the node you scan: it can leave a spend out of what it shows, so a spent coin is counted, or claim one that never happened, so a coin of yours is not \
counted; this wallet cannot check either. If `list` then shows notes held without a path, `agc-wallet rescan --node HOST:PORT` gives them the paths that spent notes no longer use. A restore \
from the seed does not bring back the record of payments (to whom you paid and how much, which `agc-wallet sent` reads: it is kept only inside the wallet file that built them, so it does \
not come back even in the same directory), the outbox or the archive (payment files already beside this wallet stay there; those of another device or wallet directory are not here), your \
default city, or your awards (the keys you bound for them): an award's coins come back only when you give its code again (`agc-wallet award-pk --c HEX`) and then run `agc-wallet rescan`. \
Nor does it bring back the payment keys this wallet kept with each person it had paid: the next payment to each is a first payment again, with a new handshake, so about twice as large (1,551 B and not 751 B) \
and visible as a first payment, and no tag of this wallet's own pairs is used a second time.";

/// **Story 24.7b (D-901 items 3 and 4): a scan met a payment of this wallet's own that this wallet file did not build.** The payment keys the file kept for paying were
/// discarded.
pub const PAIRS_DISCARDED: &str = "This scan found a payment of your own that this wallet file has no record of building: this file is older than that payment, or another copy of this wallet \
is in use. The payment keys this file kept with each person you had paid were discarded, so the next payment to each person is a first payment again (a new handshake, about twice as large \
and visible as a first payment), and no tag of this wallet's own pairs is used a second time. Two copies of one wallet file in use at once link their payments to each other: stop using the \
other copy, and scan before you pay from this one.";

/// **Story 24.7b: idle payment pairs this wallet forgot over its bound in THIS scan** (`max` of them are kept: `Store::max_payers`). A later payment under such a pair is not
/// found by a scan, and a plain scan from the start does not change that while the chain is the same: it reads the same blocks in the same order under the same bound. A scan
/// from the start with a larger bound does. Blocks that are later undone are the other exception (DW-2262, [`pairs_forgotten_before_undone_blocks`]).
pub fn pairs_forgotten(n: u64, max: usize) -> String {
    let limit = crate::pair_state::MAX_IDLE_PAIRS_LIMIT;
    let head = format!(
        "In this scan, {n} person(s) who had paid you once and not since were forgotten, because this wallet keeps at most {max} of them, the least valuable first. The payment that started \
each is still yours and is kept. A LATER payment from one of them would not be found by a scan"
    );
    if max >= limit {
        return format!(
            "{head}, and this wallet cannot keep more of them. If one of them pays again, ask them for the opening of that payment (`agc-wallet sent` on their side), then run \
`agc-wallet import-note` with it and `agc-wallet rescan`."
        );
    }
    format!(
        "{head}, and a plain `rescan` would not find it either while the chain is the same: it reads the same blocks under the same limit. To keep more of them, run \
`agc-wallet rescan --node HOST:PORT --max-payers N`, with N above {max} and at most {limit}. It reads the chain again from the start, finds the later payments of everyone it now keeps, \
and later scans of this wallet file keep to N."
    )
}

/// **DW-2262: blocks were undone, and this wallet had forgotten payers over its bound.** What pushed them out may have been in the undone blocks (one node can serve an invented
/// branch full of first payments), and undoing a block does not bring a forgotten pair back; reading the chain again from the start does. `n` is the file's running total.
pub fn pairs_forgotten_before_undone_blocks(n: u64, max: usize) -> String {
    format!(
        "Blocks this wallet had read are no longer in the chain, and it has forgotten {n} person(s) who had paid you, over its limit of {max}. If the undone blocks are what pushed them out, a \
later payment from them is not found until you run `agc-wallet rescan`, which reads the chain again from the start."
    )
}

/// `rescan --max-payers` outside its range.
pub fn max_payers_range() -> String {
    format!("--max-payers needs a whole number from {} to {}", crate::pair_state::MAX_IDLE_PAIRS, crate::pair_state::MAX_IDLE_PAIRS_LIMIT)
}

/// `rescan --max-payers` with a later starting block: the payers to get back are the ones whose first payment is below it.
pub const MAX_PAYERS_NEEDS_THE_START: &str = "--max-payers reads the chain again from the start, so leave out --from: a forgotten payer's later payment is found only when their first payment is read again";

/// Said before the scan of `rescan --max-payers`.
pub fn max_payers_set(max: usize) -> String {
    format!("This wallet file now keeps up to {max} people who paid you once and not since, in this scan and in later ones.")
}

/// **Story 21.19: a block that holds payments, from a node that listed no spent coin for it** (an older node, or one that withholds the list). It is not
/// read as "no coin was spent". `node` is its `host:port`.
pub fn spends_not_served(node: &str, height: u64) -> String {
    format!(
        "{} did not say which coins were spent in block {height}, which holds payments: it is an older node, or one that withholds the list. This wallet does not read that as \"no coin was \
spent\". The scan stopped at that block and took nothing from it. No note found above the last block whose note tree a scan checked is counted, and a coin that a block read before this \
one showed spent is already not counted; a coin spent in block {height} or later may still be counted. Scan a node of the current version.",
        capital(&your_node(node))
    )
}

/// Story 21.19: the wallet holds blocks up to `through` that it scanned before it read spends.
pub fn spends_unread(through: u64) -> String {
    format!(
        "This wallet scanned blocks up to {through} before it read which coins a block spends, so a coin of yours spent in them (on another device, or before a restore) may still be counted. \
`agc-wallet rescan --node HOST:PORT`, without --from, reads those blocks again."
    )
}

// ---- Story 21.26a (DW-863): the record of what this wallet built -------------------------------------------------------------------------------

/// Story 21.26a: the record could not be saved, so the payment goes nowhere.
pub fn sent_not_recorded(why: &dyn std::fmt::Display) -> String {
    format!("the record of this payment could not be written to the wallet file ({why}), so the payment was not written to the outbox and not offered")
}

/// The first line of `agc-wallet sent`.
pub const SENT_LEAD: &str = "The payments this wallet built, oldest first, from the record inside its encrypted file. An entry says what was built, for whom and how much; it never says that the payment arrived.";

/// `sent` with nothing to show.
pub const SENT_NONE: &str = "This wallet's file holds no record of a payment.";

/// The last line of `sent`: which payments have no record.
pub const SENT_NOT_HERE: &str = "A payment has no record here if it was built before this wallet kept one, by another wallet file or on another device, or before a restore from the seed. No record is made up for it.";

/// One entry of `sent`: whom, how much (`amount` is already in AGC), and the recipient output's opening. The address is written for the network the
/// payment was built for.
pub fn sent_entry(r: &SentRecord, amount: &str, own: bool) -> String {
    format!(
        "payment {}\n  to the keys {} and {} ({}{}): {amount}\n  the recipient's output: commitment {}\n  its opening, with the keys and the amount: amount {} base units, rseed {}, stamp {}",
        inert(&r.payment),
        hex(&r.paid.recipient.pk),
        hex(&r.paid.recipient.pk_d),
        network_name(r.network),
        if own { ", your own address" } else { "" },
        hex(&r.commitment),
        r.paid.amount,
        hex(&r.paid.rseed),
        r.paid.stamp
    )
}

/// `sent`: where the payment's file is, which is all the wallet knows of what was done with it. `file` is the one [`crate::inclusion::PaymentWatch`] found.
pub fn sent_file(file: Option<&Path>) -> String {
    let Some(file) = file else {
        // "From its files": the scan's record, said on the next line, may still show the payment in a block.
        return "This wallet found no payment file of it in outbox/, outbox/refused/, outbox/abandoned/ or archive/ beside it, so from its files it cannot say whether its bytes left this device.".into();
    };
    let at = file.display();
    match file.parent().and_then(Path::file_name).and_then(|d| d.to_str()) {
        Some("refused") => format!("File: {at}. A node refused it when it was offered. That is that node's word: whoever holds these bytes may still put them in a block, and this wallet holds its coin."),
        Some("abandoned") => format!("File: {at}. It was let go: either you let it go with `abandon`, on your own word (whoever holds these bytes may still put them in a block), or this wallet let it go after its own scan, or its own reading of the payment's epoch, showed that the chain it scanned can no longer take these bytes."),
        Some("archive") => format!("File: {at}, in the archive."),
        _ => format!("File: {at}, in the outbox. That does not say a node holds it: `agc-wallet status --node HOST:PORT` asks."),
    }
}

/// `sent`: the payment files could not be read, so nothing is said of where a payment's file is.
pub fn sent_files_unreadable(why: &str) -> String {
    format!("The payment files beside this wallet could not be read ({why}), so where this payment's file is is not said.")
}

/// `sent`, said once at the end: the payment files could not be read, so those with no entry were not counted. It speaks of no one payment: there may be
/// no entry at all.
pub fn sent_files_not_counted(why: &str) -> String {
    format!("The payment files beside this wallet could not be read ({why}), so whether any of them has no record here is not said.")
}

/// `sent`: what this wallet's own scan records of the payment ([`archived_state`]'s words for a record), and what no record does not mean.
pub fn sent_scan(record: Option<&PaymentRecord>) -> String {
    match record {
        Some(r) => {
            let spent_list = if r.fact == Fact::Superseded { format!(" {SPENT_LIST_NOT_CHECKED}") } else { String::new() };
            let state = archived_state("", None, Some(r));
            // The sentence of a record that is not counted yet names the scan itself.
            let state = if r.checked { format!("This wallet's scan: {state}") } else { capital(&state) };
            format!("{state}. {NO_WORK_CHECKED}{spent_list}")
        },
        None => format!("{} it. {NO_RECORD_IS_NOT_NO}", capital(NO_RECORD_LEAD)),
    }
}

/// `sent`: payment files beside the wallet that have no entry (a wallet file from before the record, or files of another wallet file).
pub fn sent_files_without_record(count: usize) -> String {
    format!("{count} payment file(s) beside this wallet have no record here: from such a file this wallet cannot say whom it pays or how much.")
}

// ---- Story 21.9 (D-835): the wallet's own record of a payment, and what is said where it has none ---------------------------------------------------

/// How a sentence about a payment the wallet has no record of says so.
pub const NO_RECORD_LEAD: &str = "this wallet's own scan has no record of";

/// The one thing that is never inferred.
const NO_RECORD_IS_NOT_NO: &str = "No record does not mean it was not included: do not pay again on it.";

/// ⭐ Story 21.33 (D-803, D-835): the trust model in the short form the wallet prints when it makes a wallet. The full text is `wallet/README.md`, "What this wallet trusts,
/// and what it checks itself", and `docs/design.md` section 7a; it says the same four things in the same order: what the wallet checks, what is the node's word, what a
/// second node adds, what neither can show.
pub const FIRST_RUN_TRUST: &str = "Whose word this wallet takes (D-803): it trusts your own node, and a second node of your choosing can cross-check it.\n\
The wallet checks for itself the blocks it scans (their hashes, back to its genesis) and whether a coin opens with your keys; it checks no proof of work.\n\
What a node says of a payment, the tip or a city is that node's word; a second node (--second-node) can contradict it, and two that agree are not proof.\n\
Neither can show a chain both repeat, or hide from your node which addresses you ask about. Read wallet/README.md, \"What this wallet trusts\".";

/// What a scan's record does not show (D-803): said beside every statement that rests on one.
pub const NO_WORK_CHECKED: &str = "The wallet does not check proof of work: a chain a node invented, consistent with itself, passes this too.";

// ---- Story 21.18 (D-835): the chain a scan read ------------------------------------------------------------------------------------------------

/// How the wrong `--network` is said (DW-956): a sentence about the wallet's setting, never an accusation of the node.
pub const WRONG_GENESIS_LEAD: &str = "this node serves a chain whose genesis is not ";

pub fn wrong_genesis(network: agc_constants::Network) -> String {
    // Story 28.9: a test network can be started again, and a program from before that has the old genesis.
    let reset = if network == agc_constants::Network::MainNet {
        ""
    } else {
        ". If the test network was reset, this wallet or the node is from before the reset: update the older one (`git pull`, then `make wallet` or `make node`). \
The updated wallet names the command to run; your seed and keys stay as they are"
    };
    format!("{WRONG_GENESIS_LEAD}{network:?}'s: check --network{reset}")
}

/// **Story 28.9:** the wallet file was last scanned on a chain of this network that starts from another genesis than this program's. It names the one command to
/// run, with this file and this network; `node` is the `--node` the user gave, if any. Said instead of anything the file recorded on that chain.
pub fn other_genesis_wallet(network: agc_constants::Network, wallet: &std::path::Path, node: Option<&str>) -> String {
    let looks = if network == agc_constants::Network::MainNet { "" } else { " (this is what a test network reset looks like)" };
    format!(
        "This wallet file was last scanned on a {network:?} chain that starts from another genesis than this program's{looks}. The coins and payments it recorded \
there do not exist on the chain this program follows, so none of them is shown. Nothing was changed. Your seed and keys are in this file and stay.\n\
Run this one command, then go on as before:\n\n    agc-wallet --wallet {} rescan --network {} --node {}\n",
        shell_quote(&wallet.display().to_string()),
        crate::keys::network_flag(network),
        node.map_or_else(|| "HOST:PORT".to_string(), shell_quote),
    )
}

/// `text` as one word of a POSIX shell: as it is where nothing in it is special, else in single quotes.
fn shell_quote(text: &str) -> String {
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-:".contains(&b)) {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub fn tip_from_the_future(height: u64, ahead: u64, limit: u64) -> String {
    format!(
        "the node's newest block ({height}) is dated {ahead} seconds ahead of this device's clock, more than the {limit} seconds the chain allows: refused. \
         Check this device's clock; if it is right, use another node"
    )
}

pub fn tip_age(height: u64, age: i64) -> String {
    let when = match age {
        a if a < 0 => format!("{} s ahead of this device's clock", a.unsigned_abs()),
        a if a < 120 => format!("{a} s old"),
        a if a < 7_200 => format!("{} min old", a / 60),
        a if a < 172_800 => format!("{} h old", a / 3_600),
        a => format!("{} days old", a / 86_400),
    };
    format!("The newest block, {height}, is dated {when}.")
}

// ---- Story 21.20 (D-835, T15): a node says when it is not the chain ----------------------------------------------------------------------------------

/// A duration in seconds, in the unit a person reads (as [`tip_age`] does).
fn span(secs: u64) -> String {
    match secs {
        s if s < 120 => format!("{s} s"),
        s if s < 7_200 => format!("{} min", s / 60),
        s if s < 172_800 => format!("{} h", s / 3_600),
        s => format!("{} days", s / 86_400),
    }
}

/// What a node said of the age of its newest block, if it said one it could read.
fn newest_block_age(sync: &NodeSync) -> String {
    match sync.tip_age() {
        Some(age) => format!("its newest block is {} old", span(age)),
        None => "it could not say how old its newest block is".to_string(),
    }
}

/// **Said whenever a node says it is not the chain:** it is not synced (a node behind, or one that has just restarted and has not decided yet), or its
/// newest block is older than [`STALE_TIP_SECS`]. `None` for a node that is current, and for one that sent neither field (an older node, said by
/// [`node_sync_unsaid`]). The sentence names the node and the age, and says what the wallet does about it: nothing is decided on that node's word.
pub fn node_state(node: &str, sync: &NodeSync) -> Option<String> {
    node_state_of(capital(&your_node(node)), sync)
}

fn node_state_of(who: String, sync: &NodeSync) -> Option<String> {
    match sync.verdict() {
        SyncVerdict::Unknown | SyncVerdict::Current => None,
        SyncVerdict::NotSynced => Some(format!(
            "{who} says it is not synced ({}): what it says of the chain and of your payments may be an older chain's. This wallet decides nothing on its word; \
             ask again when it is synced, or ask another node (--second-node).",
            newest_block_age(sync)
        )),
        SyncVerdict::Stale => Some(format!(
            "{who} says it is synced, but {}, more than the {} this wallet allows: the chain may have stalled, or the node is cut off from it. This wallet decides \
             nothing on its word; ask again later, or ask another node (--second-node).",
            newest_block_age(sync),
            span(STALE_TIP_SECS)
        )),
    }
}

/// A node that sends neither sync field (an older node): said as unknown, never as synced.
pub fn node_sync_unsaid(node: &str) -> String {
    format!("{} did not say whether it is synced (it may be an older node), so this wallet cannot tell whether its answers are current.", capital(&your_node(node)))
}

/// Why a payment is held when the node that answered about it is not the chain: what that node said of the payment is not used.
pub fn unsynced_hold(c: &NodeClaim) -> String {
    let said = match (c.spent_by, c.height, c.pending) {
        (SpentBy::Other, _, _) => "that a different payment of this coin was mined",
        (_, Some(_), _) => "that a block holds it",
        (_, None, true) => "that it is pending",
        _ => "that it does not know it",
    };
    format!(
        "{} (it said {said}). Nothing was archived, released or called lost on that answer: the payment stays in the outbox.",
        node_state(&c.node, &c.sync).unwrap_or_else(|| format!("{} is not the chain.", capital(&your_node(&c.node))))
    )
}

pub fn tip_age_unread(node: &str, why: &str) -> String {
    format!("The age of the newest block of {} could not be read: {why}.", your_node(node))
}

pub fn tip_is_genesis(node: &str) -> String {
    format!("{} holds no block above the genesis.", capital(&your_node(node)))
}

pub const HEADERS_NOT_OFFERED: &str = "the node does not offer block headers (an older node, or the method is not allowed on it)";

// ⭐ Story 21.11: `compare-archive`.

/// Said under every comparison, agreeing or not.
pub const COMPARE_NOT_PROOF: &str = "Two nodes that agree are not proof: they can serve one invented chain, and nothing here checks proof of work. Two nodes that differ show that one of them is wrong, and not which. (What two nodes cannot show is in the line that says so.)";

pub const COMPARE_NOTHING_ARCHIVED: &str = "Nothing to compare: no archived payment of this wallet has a block recorded (or the archive could not be opened). Nothing was asked of any node.";

pub fn compare_too_wide(blocks: u64, max: u64) -> String {
    format!("The archived payments span {blocks} blocks, more than the {max} one comparison covers. Nothing was asked of any node; a part of the range would be a choice a payment made, so none is compared.")
}

pub fn compare_node_failed(node: &str, why: &str) -> String {
    format!("{node} could not be compared: {why}.")
}

/// The line that says what was asked, and what was not.
pub fn compare_asked(first: &str, second: &str, start: u64, end: u64) -> String {
    format!(
        "Asked {first} and {second} for the block headers of blocks {start} to {} (a range wider than your archived payments' blocks, in whole windows; each node is told the range and nothing of any payment, its id, its nullifier or its commitment).",
        end.saturating_sub(1)
    )
}

pub fn compare_agreed(first: &str, second: &str, compared: u64, start: u64, end: u64) -> String {
    format!("{first} and {second} agree on the block hash and the note root of all {compared} blocks they both served between block {start} and block {}. {COMPARE_NOT_PROOF}", end.saturating_sub(1))
}

pub fn compare_differs(first: &str, second: &str, d: &crate::compare::Difference) -> String {
    let hex = |b: &[u8; 32]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let what = match (d.hash_differs(), d.note_root_differs()) {
        (true, true) => "the block hash and the note root",
        (false, _) => "the note root",
        (true, false) => "the block hash",
    };
    format!(
        "They DIFFER at block {}: {what}. {first} says hash {} and note root {}; {second} says hash {} and note root {}. Each is that node's word alone. One of the two is wrong, and this command cannot say which. {COMPARE_NOT_PROOF}",
        d.height,
        hex(&d.hash.0),
        hex(&d.note_root.0),
        hex(&d.hash.1),
        hex(&d.note_root.1)
    )
}

pub fn compare_served_to(first: &str, a: u64, second: &str, b: u64) -> String {
    format!("Served up to: {first} block {a}, {second} block {b}. A block only one of them serves is the end of the comparison, not a difference.")
}

pub fn headers_pruned_below(floor: u64) -> String {
    format!("the node keeps no header below block {floor}")
}

/// A node without the header read is not an error: the scan is what it was before, and the user is told what was not done.
pub fn chain_not_checked(why: &str) -> String {
    format!("The chain check was not possible for some or all of this scan: {why}. Those blocks were not checked, by their headers, to form one chain.")
}

/// Said beside every scan that made the check: what it showed, and what it cannot.
pub fn chain_checked(blocks: u64) -> String {
    format!(
        "{blocks} block(s) read by this scan were checked against their headers (hash, parent, note root). No proof of work is checked: a chain a node \
         invented, consistent with itself, passes this too."
    )
}

/// What a "superseded" record does not show: it rests on the block's list of spent coins, which the note root does not bind (Story 21.19).
pub const SPENT_LIST_NOT_CHECKED: &str = "The list of the coins a block spends is that node's, and the note root does not bind it.";

/// Why the wallet may have no record of a block it has read.
const WHY_A_BLOCK_WAS_NOT_MATCHED: &str = "A scan does not read a block a second time, and it records a payment only in a block it read while the payment's file was beside the wallet \
(in outbox/, outbox/refused/, outbox/abandoned/ or archive/), with a version that keeps this record.";

/// What the wallet's scan knows of a payment it has no checked record of.
#[derive(Clone, Copy, Debug)]
pub struct ScanKnows {
    /// A record at this height, above the last block whose note root a scan checked.
    pub unchecked: Option<u64>,
    /// The highest block in which the scan saw a coin of the payment spent.
    pub spend_seen: Option<u64>,
    /// The block the wallet has scanned to.
    pub scanned: u64,
}

fn rescan_from(h: u64) -> String {
    format!("`agc-wallet rescan --node HOST:PORT --from {h}`, if need be against another node of yours,")
}

/// **A node says a payment is decided, and the wallet's own scan has no record of it.** Nothing is archived on the node's word.
pub fn no_record(c: &NodeClaim, knows: &ScanKnows) -> String {
    let next = match (knows.spend_seen, c.height) {
        (Some(s), _) => format!(
            "This wallet's own scan saw a coin of this payment spent in block {s}, and did not record whether that block holds this payment. {WHY_A_BLOCK_WAS_NOT_MATCHED} Run {} then `status` again.",
            rescan_from(s)
        ),
        (None, Some(h)) => format!(
            "Run `agc-wallet scan --node HOST:PORT`, then `status` again. {WHY_A_BLOCK_WAS_NOT_MATCHED} If this wallet had already scanned past block {h}, run {} then `status` again.",
            rescan_from(h)
        ),
        (None, None) => format!("Run `agc-wallet scan --node HOST:PORT`, then `status` again. {WHY_A_BLOCK_WAS_NOT_MATCHED}"),
    };
    format!(
        "{} says {}, but {NO_RECORD_LEAD} it. Nothing was archived: the payment stays in the outbox, and its coin is not offered again. {NO_RECORD_IS_NOT_NO} {next}",
        capital(&your_node(&c.node)),
        decided_as(c)
    )
}

/// Said beside any other outcome of a payment with no record, where there is something the user must not infer. `None` where the line already says a
/// node only holds it pending and the wallet's scan has seen nothing of it.
pub fn no_record_note(c: &NodeClaim, knows: &ScanKnows) -> Option<String> {
    if let Some(h) = knows.unchecked {
        return Some(format!(
            "This wallet's scan has a record of this payment at block {h}, above the last block whose note root a scan checked, so it is not counted yet: run `agc-wallet scan --node HOST:PORT` to reach the tip."
        ));
    }
    if let Some(s) = knows.spend_seen {
        return Some(format!(
            "This wallet's own scan saw a coin of this payment spent in block {s}, and {NO_RECORD_LEAD} whether that block holds this payment. {NO_RECORD_IS_NOT_NO} {WHY_A_BLOCK_WAS_NOT_MATCHED} Run {} to read it again.",
            rescan_from(s)
        ));
    }
    match c.height {
        Some(h) if knows.scanned >= h => Some(format!(
            "This wallet has scanned block {h}, and {NO_RECORD_LEAD} this payment there. {NO_RECORD_IS_NOT_NO} {WHY_A_BLOCK_WAS_NOT_MATCHED} Run {} to read it again.",
            rescan_from(h)
        )),
        Some(h) => Some(format!(
            "This wallet has not scanned block {h}, and {NO_RECORD_LEAD} this payment. {NO_RECORD_IS_NOT_NO} Run `agc-wallet scan --node HOST:PORT`, then `status` again."
        )),
        None if !c.pending => Some(format!("{} it either. {NO_RECORD_IS_NOT_NO}", capital(NO_RECORD_LEAD))),
        _ => None,
    }
}

/// "the chain your node (X) served and this wallet scanned": X is the node that served the block to the SCAN, which need not be the one asked now.
fn scanned_chain(r: &PaymentRecord) -> String {
    format!("the chain {} served and this wallet scanned", your_node(&inert(&r.served_by)))
}

/// "in block H of the chain your node (X) served and this wallet scanned, D blocks deep".
fn in_scanned_block(s: &Scanned) -> String {
    format!("in block {} of {}, {}", s.record.height, scanned_chain(&s.record), blocks_deep(s.depth()))
}

/// What a statement that rests on this record does not show.
fn not_shown(s: &Scanned) -> String {
    if s.is_included() {
        NO_WORK_CHECKED.to_string()
    } else {
        format!("{NO_WORK_CHECKED} {SPENT_LIST_NOT_CHECKED}")
    }
}

/// What the record says, as a sentence without its end.
fn record_says(s: &Scanned) -> String {
    match s.record.fact {
        Fact::Included { .. } => format!("this payment is {}", in_scanned_block(s)),
        Fact::Superseded => format!(
            "block {} of {} spends a coin of this payment and does not hold this payment, {}. So a different payment of this coin was mined there, and nothing arrived from this payment",
            s.record.height,
            scanned_chain(&s.record),
            blocks_deep(s.depth())
        ),
    }
}

/// Whose tip the record's depth is counted to: always the wallet's own (Story 21.9).
fn record_tip(s: &Scanned) -> String {
    match s.unchecked_to {
        Some(read) => format!("this wallet's last checked block, {} (it has scanned to block {read}; the blocks above {} are not checked)", s.tip, s.tip),
        None => format!("this wallet's scanned tip, block {}", s.tip),
    }
}

/// What each node said where it is not what the record says, and what its evidence came to. It is said and kept; it decides nothing.
fn nodes_beside(s: &Settled, scan: &Scanned) -> String {
    let r = &scan.record;
    let mut out = String::new();
    for (i, c) in s.claims.iter().enumerate() {
        let who = capital(&your_node(&c.node));
        if let (0, Some(why)) = (i, &s.silent) {
            out.push_str(&format!(" {who} did not answer ({}); this wallet's own scan decides.", inert(why)));
            continue;
        }
        let mut differs = Vec::new();
        match (scan.is_included(), c.spent_by) {
            (true, SpentBy::Other) => differs.push("says a different payment of this coin was mined".to_string()),
            (false, SpentBy::This) if c.height.is_some() => differs.push("says a block holds this payment".to_string()),
            _ => {},
        }
        match c.height {
            Some(h) if h != r.height => differs.push(format!("names block {h}")),
            None if c.pending => differs.push("names no block and reports it pending".to_string()),
            None => differs.push("names no block for it".to_string()),
            Some(_) => {},
        }
        match &c.evidence {
            EvidenceState::Consistent(e, checked) if checked.height != r.height || e.block_hash != r.block_hash => differs.push(format!(
                "sent evidence for block {} ({}), which is not the block this wallet scanned at height {} ({})",
                checked.height,
                hash_start(&e.block_hash),
                r.height,
                hash_start(&r.block_hash)
            )),
            EvidenceState::Consistent(..) => out.push_str(&format!(" {who} sent evidence that names the same block; it is consistent with itself, and the work behind it is not checked.")),
            EvidenceState::Failed(why) if why.starts_with(WRONG_GENESIS_LEAD) => differs.push(format!("sent evidence of another network ({why})")),
            EvidenceState::Failed(why) => differs.push(format!("sent evidence that does not check ({why})")),
            EvidenceState::Missing => differs.push("gave no evidence".to_string()),
            EvidenceState::NotOffered => {},
        }
        if !differs.is_empty() {
            out.push_str(&format!(" {who} {}; this wallet's own scan decides.", differs.join(", and ")));
        }
    }
    out
}

/// The line for a payment the wallet's own record speaks of.
fn settled_by_record(s: &Settled, scan: &Scanned) -> String {
    let at = s.archived_at.as_deref().map(Path::display).map_or(String::new(), |a| a.to_string());
    let says = record_says(scan);
    let rests = format!(" The depth rests on {}.", record_tip(scan));
    let limits = not_shown(scan);
    let lead = if scan.is_included() { "Included" } else { "Superseded" };
    match &s.confirmation {
        Confirmation::Included | Confirmation::Superseded => {
            let kept = if scan.is_included() { "" } else { ", not deleted" };
            // Story 22.11: a payment the scan decided with no node asked has no node's word to keep.
            let (said, beside) = if s.asked { (" and what was said by each node asked", nodes_beside(s, scan)) } else { ("", String::new()) };
            format!("{lead}: {says}. {limits} Archived at {at}{kept}, with the scan's record{said}.{beside}{rests}")
        },
        Confirmation::Held(why) => {
            let how = if scan.deep_enough() {
                String::new()
            } else {
                format!(
                    " It is also not archived before it is {}: `status` does not scan, so run `agc-wallet scan --node HOST:PORT` to bring that tip up.",
                    needed_deep(scan.needed_depth)
                )
            };
            format!("{why} This wallet's own scan records that {says}. {limits}{rests}{how}")
        },
        Confirmation::NotYet | Confirmation::NoEvidence | Confirmation::EvidenceFails(_) => {
            let how = if scan.deep_enough() { "" } else { " `status` does not scan: run `agc-wallet scan --node HOST:PORT` to bring that tip up." };
            format!(
                "{lead}, not yet archived: {says}; this wallet waits until it is {} before it archives it, and the payment stays in the outbox. {limits}{}{rests}{how}",
                needed_deep(scan.needed_depth),
                if s.asked { nodes_beside(s, scan) } else { String::new() }
            )
        },
    }
}

/// Story 21.9: a payment's record that was counted and is not the same any more (a reorganisation, a refused note root, a `rescan`).
pub fn record_undone(u: &Undone) -> String {
    let kept = u.path.as_ref().map_or("a payment of yours".to_string(), |p| format!("the payment kept at {}", p.display()));
    let was = match u.was.fact {
        Fact::Included { .. } => format!("was recorded as included in block {}", u.was.height),
        Fact::Superseded => format!("was recorded as superseded (block {} spent a coin of it without holding it)", u.was.height),
    };
    match &u.now {
        Some(now) => {
            let is = match now.fact {
                Fact::Included { .. } => format!("is now recorded as included in block {}", now.height),
                Fact::Superseded => format!("is now recorded as superseded in block {}", now.height),
            };
            format!("The chain this wallet scanned changed: {kept} {was}, and {is}.")
        },
        None => {
            // Offered again only where the wallet had it as paid and still means it: not a payment a node refused or one that was let go (the user may have
            // paid again since, from other coins), and not one another payment had beaten.
            let offer = u.path.as_ref().filter(|p| matches!(u.was.fact, Fact::Included { .. }) && !crate::route::is_set_aside(p)).map_or(String::new(), |p| {
                format!(" The same bytes can be offered again with `agc-wallet submit {} --node HOST:PORT` (the same payment can be mined at most once).", p.display())
            });
            format!(
                "The chain this wallet scanned changed, or is being read again: {kept} {was}. That record is undone, and this wallet no longer counts it. The payment may still be mined, or be in a block not yet read again: do not pay again on this.{offer}"
            )
        },
    }
}

// ---- Story 21.10 (D-835): a refusal is one node's word ---------------------------------------------------------------------------------------------

/// Why offering a refused payment's bytes to another node cannot pay twice, and what can.
fn offer_elsewhere(kept: &Path) -> String {
    format!(
        "You can offer the same bytes to another node with `agc-wallet submit {} --node HOST:PORT`: that is safe, because the nullifier is the same, so at most one block can take them. A NEW payment made from another coin is not safe while these bytes can still be mined: both can be, and the recipient is paid twice.",
        kept.display()
    )
}

/// For a file in `outbox/abandoned/`: offering it again is not said to be safe, for the user may have paid again since.
const OFFER_LET_GO: &str = "It was let go, so offering these bytes again is not safe if you have paid again since from another coin: both payments can be mined, and the recipient is paid twice.";

/// After `submit` of a file in `outbox/abandoned/` that was not refused. Nothing holds its coin, so `send` is not stopped while these bytes can be mined, and
/// only the user can know not to pay again. True of every such answer, the node's "already pending" and "already in a block" too.
pub const STILL_LET_GO: &str = "The file stays in outbox/abandoned/: it was let go, and no coin of this wallet is held for this file, so `send` does not wait for it. If these bytes are mined and you also pay again from another coin, the recipient is paid twice.";

/// ⭐ W2 and W9: the only way a scan lets a payment go by itself, with its condition, what is left where the condition does not hold, and what the wait
/// rests on. Every sentence that says a scan can let a payment go is this one.
fn let_go_by_scan(kept: &Path) -> String {
    let at = kept.display();
    format!(
        "`agc-wallet scan --node HOST:PORT` lets it go by itself only where this wallet has a record of the block it was built at and its scan was not rolled back below that block, and then only once that scan has gone {RELEASE_WAIT} blocks past the first later block that adds to its note tree (the scan says how far it has to go); otherwise only `agc-wallet abandon {at}` lets it go, on your word. No node's word about a window or a tip shortens that wait, but the wait rests on the chain your own node served and this wallet scanned. {NO_WORK_CHECKED}"
    )
}

/// What holds while a payment is in `outbox/refused/`, and the ways it ends.
fn held_while_refused(kept: &Path) -> String {
    format!(
        "This wallet holds the coin it spends, and `send` builds nothing, until the payment is let go or this wallet's own scan records it as mined in a checked block: these bytes can still be mined, so a new payment from another coin could pay twice. `agc-wallet abandon {}` lets it go at any time, on your word, after a warning. {}",
        kept.display(),
        let_go_by_scan(kept)
    )
}

/// A payment file that was to move and could not (W8): the file, where to, and why.
fn not_moved(n: &NotMoved) -> String {
    format!(
        "This wallet could not move {} to {} ({}). The file stays where it is and its coin stays held.{}",
        n.file.display(),
        n.to.display(),
        n.why,
        if n.unanswered { " It is in the outbox with no settled answer, so nothing else is built until it is settled." } else { "" }
    )
}

/// The release rule was to let a payment go, and its file could not be moved.
pub fn release_not_moved(n: &NotMoved) -> String {
    format!(
        "{} This wallet's scan allows letting it go. Put right what stops the move (what is at that path, or its permissions): a later `agc-wallet scan --node HOST:PORT` tries the move again, and the file holds until a move succeeds.",
        not_moved(n)
    )
}

/// What holds of a file directly in outbox/ whose offer carries no unanswered marker.
fn held_in_outbox(file: &Path) -> String {
    format!(
        "This wallet holds the coin it spends while the file is in outbox/: `agc-wallet status --node HOST:PORT` archives it once this wallet's own record decides it, and `agc-wallet abandon {}` lets it go on your word.",
        file.display()
    )
}

const NOTHING_OF_ELSEWHERE: &str = "That file is not in this wallet's outbox/, so nothing is said here of whether this wallet holds the coin it spends.";

/// **A node refused a payment on `send` or `sweep`.** `passed_epoch`: the wallet's own data showed the payment's epoch has passed, so it let the coin go at
/// once and `kept` is in `outbox/abandoned/`. `stuck`: a move failed, and `kept` is where the file stayed.
pub fn refused_on_send(node: &str, reason: &str, kept: &Path, passed_epoch: Option<u32>, stuck: Option<&NotMoved>) -> String {
    let lead = format!("{} refused this payment: {reason}. That is one node's word.", capital(&your_node(node)));
    match passed_epoch {
        Some(epoch) => format!(
            "{lead} This wallet's own data shows more: the payment is for epoch {epoch}, and every block that can still be added, even after a reorganisation of {ROLLBACK_CAP} blocks below the tip this wallet checked, is in a later one. So the wallet let it go at once and its coin can be used again. That rests on the chain your own node served and this wallet scanned. {NO_WORK_CHECKED} The payment is kept at {}.",
            kept.display()
        ),
        None => {
            let how = match stuck {
                // Left in the outbox: the unanswered-offer guard stays on it.
                Some(n) if n.unanswered => format!("{} {}", not_moved(n), let_go_by_scan(kept)),
                Some(n) => format!("{} {}", not_moved(n), held_while_refused(kept)),
                None => held_while_refused(kept),
            };
            format!(
                "{lead} That node, or anyone who received these bytes, may still put them in a block. The payment is kept at {}. {how} {}",
                kept.display(),
                offer_elsewhere(kept)
            )
        },
    }
}

/// **A node refused `submit FILE`.** `place`: where the file stands among this wallet's directories, which is all `submit` knows of what is held (it does not
/// open the wallet file).
pub fn refused_on_submit(node: &str, reason: &str, file: &Path, place: Place) -> String {
    let what_holds = match place {
        Place::Outbox { unanswered: true } => format!(
            "The refusal does not settle it: this wallet builds no other payment until a node says it holds these bytes, `agc-wallet status --node HOST:PORT` archives it, or the payment is let go. {}",
            let_go_by_scan(file)
        ),
        Place::Outbox { unanswered: false } => held_in_outbox(file),
        Place::Refused => held_while_refused(file),
        // W1: nothing is held for it, and `abandon` does not take it.
        Place::Abandoned => "The file is in outbox/abandoned/: it was let go (by you, or by this wallet itself), and no coin of this wallet is held for this file.".to_string(),
        Place::Elsewhere => NOTHING_OF_ELSEWHERE.to_string(),
    };
    let again = match place {
        Place::Abandoned => OFFER_LET_GO.to_string(),
        // It may be a copy of a payment that was let go.
        Place::Elsewhere => format!("{} That does not hold if this payment was let go and you have paid again since from another coin: both can be mined.", offer_elsewhere(file)),
        _ => offer_elsewhere(file),
    };
    format!(
        "{} refused this payment: {reason}. That is one node's word: that node, or anyone who received these bytes, may still put them in a block. The payment is kept at {}. {what_holds} {again}",
        capital(&your_node(node)),
        file.display()
    )
}

/// After `submit` of a file in `outbox/refused/` that was not refused: the file does not move, so what it holds is said.
pub const STILL_IN_REFUSED: &str = "The file stays in outbox/refused/: its coin stays held, and `send` builds nothing, until this wallet's scan records the payment as mined in a checked block or the payment is let go.";

/// `send` or `sweep` got no verdict: the payment stays in the outbox, and nothing else is built until it is settled.
pub fn no_answer(why: &str, kept: &Path) -> String {
    let at = kept.display();
    format!(
        "The AGC node did not answer ({why}). The payment may already be in the network. It is kept at {at} and nothing else is built until it is settled: check with `agc-wallet status --node HOST:PORT`, or offer the same bytes again with `agc-wallet submit {at} --node HOST:PORT` (the same payment can be mined at most once). {}",
        let_go_by_scan(kept)
    )
}

/// **`submit FILE` got no verdict.** Any failure but a refusal may come after bytes were sent, for the question of where a payment is carries the whole
/// payment. `send` words every such failure [`no_answer`], so this does too. What holds and what is safe follow from `place`.
pub fn no_answer_on_submit(why: &str, file: &Path, place: Place) -> String {
    let what_holds = match place {
        // `send`'s own case, in `send`'s words.
        Place::Outbox { unanswered: true } => return no_answer(why, file),
        Place::Outbox { unanswered: false } => format!("{} {}", held_in_outbox(file), offer_elsewhere(file)),
        Place::Refused => format!("{} {}", held_while_refused(file), offer_elsewhere(file)),
        Place::Abandoned => STILL_LET_GO.to_string(),
        // It may be a copy of a payment that was let go, so offering it is not called safe.
        Place::Elsewhere => format!("{NOTHING_OF_ELSEWHERE} These bytes may still be mined, so a new payment from another coin could pay twice."),
    };
    format!("The AGC node did not answer ({why}). This wallet does not know whether the node has the payment. It is kept at {}. {what_holds}", file.display())
}

/// **`send`, while a refused payment is still held** ([`crate::route::refused_stop`]): why nothing is built, and the ways on. `more`: how many other refused
/// payments stop it too.
pub fn refused_still_held(kept: &Path, hold: Hold, more: usize) -> String {
    let at = kept.display();
    let others = if more == 0 { String::new() } else { format!(" ({more} more in outbox/refused/ are held too; `agc-wallet list` names them)") };
    let why = match hold {
        Hold::Due => "This wallet's scan already allows letting it go, but the file has not been moved, so its coin is still held and nothing else is built: `agc-wallet scan --node HOST:PORT` tries the move, and says why where it cannot.".to_string(),
        Hold::MinedUnchecked { height } => format!(
            "This wallet's scan has a record of it in block {height} that is not yet checked, so it is not counted: run `agc-wallet scan --node HOST:PORT` to reach the tip. Until then a new payment from another coin could pay twice."
        ),
        _ => "A refusal is one node's word: those bytes can still be mined, so a new payment from another coin could pay twice.".to_string(),
    };
    format!(
        "Nothing new was built: a payment a node refused is still held, kept at {at}{others}. {why} Ways on: offer the same bytes to another node with `agc-wallet submit {at} --node HOST:PORT` (the payment stays held until this wallet's scan records it as mined or it is let go); `agc-wallet abandon {at}` lets it go at any time, on your word, after a warning; or scan. {}",
        let_go_by_scan(kept)
    )
}

/// What the release rule says of one refused or unanswered payment, for `scan` and `list`.
pub fn held(file: &Path, hold: Hold) -> String {
    let at = file.display();
    let refused = crate::route::is_set_aside(file);
    let what = if refused { "A refused payment" } else { "A payment with no settled answer" };
    let on_your_word = format!("It is never let go by itself; `agc-wallet abandon {at}` lets it go on your word.");
    match hold {
        Hold::Due => format!(
            "{what}, {at}: its coin is held. This wallet's scan already allows letting it go, and the file is still here: `agc-wallet scan --node HOST:PORT` tries to move it to outbox/abandoned/, and says why where it cannot."
        ),
        Hold::Waiting { blocks } => format!(
            "{what}, {at}: its coin is held. These bytes may still be mined; {blocks} more block(s) must pass this wallet's checked tip before it is let go."
        ),
        Hold::RootCurrent => format!(
            "{what}, {at}: its coin is held. No block this wallet scanned since it built the payment has added to its note tree, so the payment's root is still current, however many blocks pass. The {RELEASE_WAIT}-block wait has not started."
        ),
        Hold::Orphaned => format!(
            "{what}, {at}: its coin is held. This wallet's scan was rolled back below the block it built the payment at, so it cannot tell when the payment's root stops being accepted. {on_your_word}"
        ),
        Hold::NoAnchor => format!(
            "{what}, {at}: its coin is held. This wallet has no record of the block it was built at (an older version, another wallet file or a restore), so it cannot tell when these bytes can no longer be mined. {on_your_word}"
        ),
        Hold::MinedUnchecked { height } => format!(
            "{what}, {at}: its coin is held. This wallet's scan has a record of it in block {height}, above the last block whose note root a scan checked, so that record is not yet checked and not counted: run `agc-wallet scan --node HOST:PORT` to reach the tip. It is not let go on this record."
        ),
        Hold::Mined { height } => {
            // W7: an unanswered offer is not settled by the record alone. `status` archives only a file directly in outbox/, and only on a record
            // `ROLLBACK_CAP` blocks deep (`status.rs`, `submit::settle`); `submit` settles it where the node says it holds these bytes.
            let next = if refused {
                "It stays in outbox/refused/ and does not stop `send`.".to_string()
            } else {
                format!(
                    "Its offer is not settled yet, so nothing else is built until it is: `agc-wallet submit {at} --node HOST:PORT` settles it where the node says it holds these bytes (the node is asked first), and `agc-wallet status --node HOST:PORT` settles it by archiving it, which it does once this wallet's record is at least {ROLLBACK_CAP} blocks below its checked tip (`agc-wallet scan --node HOST:PORT` brings that tip up)."
                )
            };
            format!("{what}, {at}: this wallet's own scan records it as mined, in block {height}. It paid its recipient: do not pay that again. {NO_WORK_CHECKED} {next}")
        },
    }
}

/// **The release rule let a payment go.** What was done, why, that the file is kept, and what the judgement rests on.
pub fn released(r: &Released) -> String {
    let what = if r.unanswered { "a payment no node's answer had settled" } else { "a refused payment" };
    let coin = match r.spent_elsewhere {
        // W6: the record says another payment spent a coin of it.
        Some(height) => format!(
            "This wallet's scan records that a different payment spent a coin of it, in block {height}, so that coin is not free; only coins the scan has not seen spent are counted."
        ),
        // Story 22.9 (G3): no command re-proves the file's bytes; a new payment of the coin is a new proof, against the tree this wallet has now.
        None => "Its coin can be used again. A new payment of it is proved afresh, against the note tree this wallet has now.".to_string(),
    };
    format!(
        "This wallet let go of {what}, kept before at {}: its own scan has gone {RELEASE_WAIT} blocks past the first block that moved its note tree beyond the payment's root, so the chain it scanned, extended, no longer takes these bytes. A reorganisation could still put them in a block: 62 blocks deep is enough at the earliest release, deeper the later it was. {coin} The file is kept at {}. This rests on the chain your node served and this wallet scanned. {NO_WORK_CHECKED}",
        r.was.display(),
        r.kept.display()
    )
}

/// The scan is done, and the payment files could not be gone through.
pub fn not_released(why: &str) -> String {
    format!("The payment files beside this wallet could not be gone through ({why}), so whether any can be let go is not said. A payment not moved still holds its coin.")
}

/// A refused or let-go payment that the wallet's scan has now recorded in a checked block.
pub fn set_aside_mined(file: &Path, height: u64) -> String {
    let refused = file.parent().and_then(Path::file_name).is_some_and(|d| d == "refused");
    // W3: `abandoned/` holds what the user let go and what the wallet let go itself.
    let what = if refused { "A payment a node refused" } else { "A payment that had been let go (by you with `abandon`, or by this wallet itself)" };
    format!(
        "{what} was mined in block {height} of the chain this wallet scanned: the payment kept at {}. It paid its recipient: do not pay that again. {NO_WORK_CHECKED}",
        file.display()
    )
}

/// `send`, where its own scan was the first to show a refused or let-go payment mined.
pub const NOT_BUILT_ONE_WAS_MINED: &str = "Nothing new was built: this send's own scan is the first to show that a refused or let-go payment was mined (the sentence above that says it was mined), and this send may be the same payment made again. `agc-wallet sent` shows whom each payment pays and how much. If you still mean to send, run the command again.";

/// `abandon`'s warning, said before the user is asked to confirm. `record`: what this wallet's own scan records of the payment.
pub fn abandon_warning(file: &Path, record: Option<&PaymentRecord>) -> String {
    let at = file.display();
    const COUNTED: &str = "Your balance may also count a coin that is already spent, if a block this wallet has not scanned holds this payment.";
    match record {
        // W7: recorded as mined in a checked block.
        Some(r) if r.checked && r.fact != Fact::Superseded => format!(
            "This wallet's own scan records {at} as mined, in block {} of the chain it scanned. It paid its recipient: do not pay that again, because a new payment would pay them a second time. The coin it spent stays spent. Letting it go only moves the file to outbox/abandoned/, where it is kept (and, where its offer is not settled, ends the guard that stops other payments). {NO_WORK_CHECKED}",
            r.height
        ),
        // W6: recorded in a checked block as beaten by another payment of a coin of it.
        Some(r) if r.checked => format!(
            "This wallet's own scan records that a different payment spent a coin of {at}, in block {}, which does not hold this payment. On the chain this wallet scanned these bytes cannot be mined; a reorganisation that removes that block could let them be, and then a new payment made from another coin may pay twice. {COUNTED} The coin that block spends stays spent. Letting it go moves the file to outbox/abandoned/, where it is kept. {NO_WORK_CHECKED}",
            r.height
        ),
        _ => {
            let unchecked = record.map_or(String::new(), |r| {
                format!("This wallet's scan has a record about this payment at block {} that is not yet checked: run `agc-wallet scan --node HOST:PORT` to reach the tip before you decide. ", r.height)
            });
            let frees = if record.is_none() { "Abandoning only frees the coin for a new payment" } else { "Abandoning only stops this file holding its coin" };
            format!(
                "{unchecked}{at} may still be mined. Any node that holds those bytes can still put them in a block, and this wallet has not shown that none can. If you let it go and then pay again, a new payment made from another coin may pay twice: both can be mined. (A new payment of the same coin cannot: at most one of the two is mined, and if the old one is, the new one is refused.) {COUNTED} {frees}; the file is kept in outbox/abandoned/."
            )
        },
    }
}

/// `abandon`, done. `record` as for [`abandon_warning`].
pub fn let_go(kept: &Path, record: Option<&PaymentRecord>) -> String {
    let coin = if record.is_none() {
        "its note can be spent again."
    } else {
        "this file holds no coin any more, and a coin this wallet's scan saw spent stays spent."
    };
    format!("Let go. The payment is kept at {}; {coin}", kept.display())
}

/// A `*.agcpay` file in `outbox/` or `outbox/refused/` that is not the size of a payment (W10): a note it might hold would be offered again if it were
/// passed over.
pub fn not_a_payment(file: &Path, len: usize) -> String {
    let dir = file.parent().map(|d| d.display().to_string()).unwrap_or_default();
    format!(
        "{} is in {dir} but is not a payment ({len} bytes; a payment is {WIRE_LEN}, {WIRE_LEN_FIRST}, {WIRE_LEN_TWO} or {WIRE_LEN_TWO_FIRST}): move it away from that directory to a place where you keep it, then try again",
        file.display()
    )
}

/// Story 21.9: `list`'s words for an archived payment: what the wallet's scan records of it NOW, else what its archive file says.
pub fn archived_state(outcome: &str, height: Option<u64>, record: Option<&PaymentRecord>) -> String {
    if let Some(r) = record {
        if !r.checked {
            let was = if outcome.is_empty() { String::new() } else { format!("archived as {outcome}; ") };
            return format!(
                "{was}this wallet's scan has a record of it at block {}, above the last block whose note root a scan checked, so it is not counted yet: run `agc-wallet scan --node HOST:PORT` to reach the tip",
                r.height
            );
        }
        return match r.fact {
            Fact::Included { .. } => format!("included, in block {} of the chain this wallet scanned", r.height),
            Fact::Superseded => format!("superseded, by block {} of the chain this wallet scanned", r.height),
        };
    }
    if outcome.is_empty() {
        return "no record".into();
    }
    let from = height.map_or(String::new(), |h| format!(", block {h}"));
    let reads = height.map_or(String::new(), |h| format!("; `agc-wallet rescan --node HOST:PORT --from {h}` reads that block again"));
    format!("archived as {outcome}{from}; {NO_RECORD_LEAD} that now, which does not mean it was not included{reads}")
}

/// Story 21.9: a payment file the scan could not read.
pub fn payment_files_unreadable(why: &str) -> String {
    format!("Nothing was scanned: a payment file beside this wallet could not be read ({why}). A scan looks in each block for the outputs of your payments and does not read a block twice, so it does not go on without one. Make that file readable, then scan again. A payment file moved out of outbox/, outbox/refused/, outbox/abandoned/ and archive/ is not looked for, and a plain scan does not go back to a block it read without it.")
}

/// The reason `--second-node` equal to `--node` is refused: the wallet cannot see who operates a node, so it refuses the one case it can see.
pub fn same_node_refusal(addr: &str) -> String {
    format!(
        "--second-node {addr} is the same address as --node: a second node must be a different node of your choosing, or the cross-check checks nothing"
    )
}

// ⭐ Story 21.23: two nodes means two, as far as a wallet can tell.

/// Said whenever a second node is named: what the checks cannot show.
pub const TWO_NODES_CANNOT_SHOW: &str = "What two nodes cannot show: one operator running two nodes, or one intermediary on two plaintext links, still passes every check here (the pinned certificate of Story 21.24b and the names of Story 21.32 are the answers). Two nodes that agree are not proof. Choosing a second node that is someone else's: docs/operations/second-node.md.";

/// The address of a node could not be resolved: said by name, never read as "different".
pub fn endpoint_unresolved(addr: &str, why: &str) -> String {
    format!("Could not tell whether {addr} is the same node as the other one: {why}. The address was resolved on this device only (the host you typed, and nothing else); this is not read as a different node.")
}

/// Two addresses that are not one endpoint but are one machine: said, not refused.
pub fn same_machine(node: &str, second: &str) -> String {
    format!("{node} and {second} are on one machine (both are loopback, or they share an IP address), so they are one operator: two nodes on one machine show nothing about independence. The addresses are compared as resolved endpoints, not as spelled; a name that resolves to several addresses counts as the same node when any one of them is shared.")
}

/// The two identity keys are the same.
pub fn same_identity_refusal(second: &str) -> String {
    format!("--second-node {second} answered with the same node identity key as --node: it is one node reached by two addresses, and a cross-check against itself checks nothing. (The key catches a misconfiguration only: a proxy relays it, and one operator can run two keys.)")
}

pub fn identity_differs(node: &str, second: &str) -> String {
    format!("{node} and {second} gave two different node identity keys. That catches a misconfiguration only: a proxy relays a key, and one operator can run two keys.")
}

pub fn identity_not_compared(why: &str) -> String {
    format!("The node identity keys were not compared: {why}. This is not read as two different nodes.")
}

/// A comparison at the tip could not be made.
pub fn second_not_compared(why: &str) -> String {
    format!("Your second node was not compared with your node: {why} Nothing about any payment was sent to it.")
}

pub fn second_nothing_compared(first: &str, a: u64, second: &str, b: u64) -> String {
    format!("Nothing was compared: {first} says its newest block is {a} and {second} says {b}, and no block was served by both. This is not agreement. Nothing about any payment was sent to either node.")
}

pub fn second_asked(first: &str, second: &str, start: u64, end: u64, tips: (u64, u64)) -> String {
    format!(
        "Compared {first} (newest block {}) and {second} (newest block {}) over the block headers of blocks {start} to {} in whole windows ending at their common tip. A range is all either node was told: nothing of any payment, its id, its nullifier, its commitment or a block a payment is in.",
        tips.0,
        tips.1,
        end.saturating_sub(1)
    )
}

pub fn second_agreed(first: &str, second: &str, compared: u64, common_height: u64) -> String {
    format!("{first} and {second} agree on the block hash and the note root of all {compared} blocks they both served, up to block {common_height}. {COMPARE_NOT_PROOF}")
}

pub fn second_differs(first: &str, second: &str, d: &crate::compare::Difference) -> String {
    compare_differs(first, second, d)
}

/// The scan of a second node, said beside the comparison at the common height.
pub fn scan_second_heights(first: &str, a: u64, second: &str, b: u64) -> String {
    format!("{first} scanned to block {a} and {second} to block {b}; the blocks are compared at their common height below.")
}

/// "Why the trust is what it is", the sentence that follows a confirmation by one node.
pub const ONE_NODE_ONLY: &str = "confirmed by your node only";

/// Story 21.9: the same place in the line where the one node asked did not say what the wallet's record says (or said nothing).
pub const SCAN_ONLY: &str = "resting on this wallet's scan alone: the node asked did not confirm it";

fn block_of(c: &NodeClaim) -> String {
    match c.height {
        Some(h) => format!("in block {h}"),
        None => "in a block".into(),
    }
}

/// Story 21.3: what a DECIDED claim says, by whose payment the node says it is: a block of another payment is never worded as this payment's.
fn decided_as(c: &NodeClaim) -> String {
    match c.inclusion {
        Inclusion::Superseded => format!("a different payment of this coin was mined {}", block_of(c)),
        Inclusion::Included | Inclusion::NotYet => format!("this payment is {}", block_of(c)),
    }
}

/// **Story 18.2 (DR-17): how deep a received payment is, as the scanned node's word.** Shallower than [`RECEIVE_DEPTH`] it carries its depth and says a
/// reorganisation can still undo it; it is never called confirmed. At or beyond it, the depth and whose word it rests on.
pub fn receive_depth(height: u64, tip: u64) -> String {
    let d = tip.saturating_sub(height);
    if d < RECEIVE_DEPTH {
        format!("{}; until it is {} a reorganisation can still undo it", blocks_deep(d), blocks_deep(RECEIVE_DEPTH))
    } else {
        format!("{}, on your node's word", blocks_deep(d))
    }
}

/// The depth `docs/wallet/wallet-ux.md` section 6.5 sets for a payment (1,440 blocks): the one needed depth on every network. No `safe_depth` a node says changes it (Story 21.4).
pub const RECEIVE_DEPTH: u64 = crate::grpc::SAFE_DEPTH_FLOOR;

fn blocks_deep(n: u64) -> String {
    format!("{n} block{} deep", if n == 1 { "" } else { "s" })
}

/// Story 21.4: the depth this wallet waits for, as a sentence says it. A shorter one than [`RECEIVE_DEPTH`] only a test can set, and it is called that.
fn needed_deep(n: u64) -> String {
    if n < RECEIVE_DEPTH {
        format!("{} (a test depth)", blocks_deep(n))
    } else {
        blocks_deep(n)
    }
}

/// How deep the block a claim names is, as far as this wallet may say (Story 21.4).
fn depth_of(c: &NodeClaim) -> String {
    match c.depth() {
        Some(d) => blocks_deep(d),
        None if c.depth_unseen() => "depth not seen by this wallet".into(),
        None => "depth unknown".into(),
    }
}

/// ⭐ **Story 21.4 (D-835): whose tip a depth rests on**, the sentence that goes with [`depth_of`]; `node` names the node that made the claim ("your node",
/// "your second node"). `None` where no depth was put against the wallet's own tip (no block named, or a claim not settled against a store).
fn rests_on(c: &NodeClaim, node: &str) -> Option<String> {
    let (block, theirs, mine) = (c.height?, c.tip_height?, c.scanned_tip?);
    // Where the wallet scanned above its last checked block, `mine` is the checked one: it is called that, never the block the wallet scanned to.
    let (reached, my_tip) = match c.unchecked_to {
        Some(read) => (
            format!("this wallet has checked its scan only to block {mine} (it has scanned to block {read}, and no node's note root has checked the blocks above {mine})"),
            format!("this wallet's last checked block, {mine} (it has scanned to block {read}; the blocks above {mine} are not checked)"),
        ),
        None => (format!("this wallet has scanned only to block {mine}"), format!("this wallet's scanned tip, block {mine}")),
    };
    Some(if theirs < block {
        format!("{node}'s tip, block {theirs}, is below the block it names, so no depth can be counted")
    } else if c.test_depth() {
        format!("the depth rests on {node}'s tip, block {theirs}, alone, under a test depth")
    } else if c.depth_unseen() {
        format!("{reached}, not past block {block}, so it has not seen how deep that is (run `agc-wallet scan --node HOST:PORT`)")
    } else if mine <= theirs {
        format!("the depth rests on {my_tip}")
    } else {
        format!("the depth rests on {node}'s tip, block {theirs}, which is below {my_tip}")
    })
}

/// [`rests_on`] as a sentence of its own after a full stop; empty where there is nothing to say. Where the wallet's own tip is what holds the depth short, it
/// also says how to move that tip: `status` does not scan.
fn and_rests_on(c: &NodeClaim, node: &str) -> String {
    let held_by_my_tip = !c.test_depth()
        && matches!((c.depth(), c.needed_depth, c.scanned_tip, c.tip_height), (Some(d), Some(need), Some(mine), Some(theirs)) if d < need && mine < theirs);
    let how = if held_by_my_tip { " `status` does not scan: run `agc-wallet scan --node HOST:PORT` to bring that tip up." } else { "" };
    rests_on(c, node).map_or(String::new(), |s| format!(" {}.{how}", capital(&s)))
}

fn hash_start(h: &[u8; 32]) -> String {
    h[..4].iter().map(|b| format!("{b:02x}")).collect()
}

/// "in block H, D blocks deep".
fn where_and_deep(c: &NodeClaim) -> String {
    match c.height {
        Some(_) => format!("{}, {}", block_of(c), depth_of(c)),
        None => block_of(c),
    }
}

/// **The merchant's "paid" line** (D-803 2d), which rests on the wallet's own record of the payment and nothing else (Story 21.9): the block, how deep by
/// the wallet's own tip, and the trust, in the one line. A payment still shallower than the depth the wallet waits for says so, because it can still be
/// undone by a reorganisation. (Story 22.11: no second node is asked about a payment, so there is no "confirmed by two nodes".)
pub fn paid(scan: &Scanned, first: &NodeClaim) -> String {
    let trust = if scan.agreed_by(first) { ONE_NODE_ONLY } else { SCAN_ONLY };
    paid_with(scan, trust)
}

/// [`paid`] with the trust phrase given (Story 22.11: a payment the scan decided with no node asked says that, in `status.rs`).
pub fn paid_with(scan: &Scanned, trust: &str) -> String {
    let mut line = format!("Paid: {}, {trust}", in_scanned_block(scan));
    if !scan.deep_enough() {
        line.push_str(&format!("; a reorganisation can still undo it until it is {}", needed_deep(scan.needed_depth)));
    }
    line.push_str(&format!("; the depth rests on {}; this wallet does not check proof of work", record_tip(scan)));
    line
}

/// The line for what [`crate::submit::settle`] did. Where the wallet has a record it says the record (Story 21.9); where it has none it names the
/// node(s), never says more than the node(s) said, and says what the wallet's scan does not know.
pub fn settled(s: &Settled) -> String {
    let mut line = settled_line(s);
    // Story 21.20: a Held line already says why (`unsynced_hold`); anything else a node that is not the chain said is said beside it.
    if !matches!(&s.confirmation, Confirmation::Held(why) if why.contains(UNSYNCED_LEAD)) {
        for c in s.claims.iter().filter(|c| !c.decisive()) {
            let who = capital(&your_node(&c.node));
            if let Some(sentence) = node_state_of(who, &c.sync) {
                line.push(' ');
                line.push_str(&sentence);
            }
        }
    }
    line
}

/// The words every [`unsynced_hold`] line carries.
const UNSYNCED_LEAD: &str = "This wallet decides nothing on its word";

fn settled_line(s: &Settled) -> String {
    if let Some(scan) = &s.scan {
        return settled_by_record(s, scan);
    }
    let first = &s.claims[0];
    let mut line = match (&s.confirmation, s.claims.get(1)) {
        // Neither is reached without a record (`submit::settle`); said as no more than the node's word if it ever were.
        (Confirmation::Included | Confirmation::Superseded, _) => format!("{} says {}, and {NO_RECORD_LEAD} it.", capital(&your_node(&first.node)), decided_as(first)),
        (Confirmation::NotYet, second) => not_yet_by(first, second),
        (Confirmation::NoEvidence, _) => format!(
            "{} says {} but gave no evidence for it (it may be an older node). The payment stays in the outbox; it is not archived as checked.",
            capital(&your_node(&first.node)),
            decided_as(first)
        ),
        // Story 21.18 (DW-956): the wrong --network is not a node that lies.
        (Confirmation::EvidenceFails(why), _) if why.starts_with(WRONG_GENESIS_LEAD) => format!(
            "{} says {}, but {why}. Nothing was archived; the payment stays in the outbox.",
            capital(&your_node(&first.node)),
            decided_as(first)
        ),
        (Confirmation::EvidenceFails(why), _) => format!(
            "{} claims {}, but its evidence does not check: {why}. Nothing was archived; the payment stays in the outbox.",
            capital(&your_node(&first.node)),
            decided_as(first)
        ),
        (Confirmation::Held(reason), _) => reason.clone(),
    };
    if let Some(note) = &s.note {
        line.push(' ');
        line.push_str(note);
    }
    line
}

/// What one node says of a payment that is not yet decided.
pub fn not_yet(c: &NodeClaim) -> String {
    not_yet_by(c, None)
}

/// The warning for a conflict a node saw: another payment of the same coin, which a block may hold instead of this one.
pub const CONFLICT_SEEN: &str = "Warning: a different payment of the same coin was also seen; until a block holds yours, either can be mined.";

/// **Story 16.22 (D-805 section 6): the "seen by the network" state, and only that.** A payment a node holds in its pool, said as that node's word and
/// never as a decision: the wallet checks nothing about it, and a conflicting payment of the same coin can be handed straight to a pool. The words
/// "confirmed", "paid", "final" and "received" are never used here (`tests/trust_words.rs` greps this function's phrases), and the merchant's "Paid"
/// line (`paid`) never becomes true on this state.
///
/// `first` is the user's own node's claim, `second` the second node's when one was asked.
pub fn seen(first: &NodeClaim, second: Option<&NodeClaim>) -> String {
    let who = capital(&your_node(&first.node));
    let mut line = match first.pending_is {
        PendingIs::This => match second {
            Some(b) if b.pending && b.pending_is == PendingIs::This => format!(
                "Seen by your two nodes ({}, {}), not yet in a block. That is their word; a different payment of this coin can still be mined instead.",
                first.node, b.node
            ),
            Some(b) => format!(
                "Seen by {}, not yet in a block. That is its word; a different payment of this coin can still be mined instead. {}",
                your_node(&first.node),
                second_view(b)
            ),
            None => format!(
                "Seen by {}, not yet in a block. That is its word; a different payment of this coin can still be mined instead.",
                your_node(&first.node)
            ),
        },
        PendingIs::Other => format!(
            "{who} holds a different payment of this coin, not this one. Until a block holds yours it may never be mined.{}",
            second.map_or(String::new(), |b| format!(" {}", second_view(b)))
        ),
        PendingIs::NotAsked => format!(
            "{who} reports it pending, and did not say which payment it holds (it may be an older node).{}",
            second.map_or(String::new(), |b| format!(" {}", second_view(b)))
        ),
    };
    if first.conflict_seen || second.is_some_and(|b| b.conflict_seen) {
        line.push(' ');
        line.push_str(CONFLICT_SEEN);
    }
    line
}

/// What the second node said of a payment the first holds pending, in one sentence.
fn second_view(b: &NodeClaim) -> String {
    let who = capital(&your_second_node(&b.node));
    match (b.pending, b.pending_is) {
        (true, PendingIs::This) => format!("{who} also holds it."),
        (true, PendingIs::Other) => format!("{who} holds a different payment of this coin."),
        (true, PendingIs::NotAsked) => format!("{who} reports it pending, and did not say which payment it holds."),
        (false, _) if b.height.is_some() => format!("{who} says a block holds a payment of this coin."),
        (false, _) => format!("{who} does not hold it."),
    }
}

/// What the claims say of a payment that is not yet decided: a block still too shallow, a pending payment (the "seen" state), or nothing known.
pub fn not_yet_by(first: &NodeClaim, second: Option<&NodeClaim>) -> String {
    let other = |c: &NodeClaim| c.spent_by == SpentBy::Other;
    if other(first) || second.is_some_and(other) {
        // Story 18.2 (EA-5): a block holds a DIFFERENT payment of this coin; never worded as this payment being in a block. The node that said it is named.
        let (src, name, whose) = match second {
            Some(b) if !other(first) => (b, your_second_node(&b.node), "your second node"),
            _ => (first, your_node(&first.node), "your node"),
        };
        let who = capital(&name);
        if src.height.is_none() && src.pending {
            // Story 21.3: no block is named, so nothing is said to be mined.
            return format!("{who} holds a different payment of this coin, not this one, pending a block. The payment stays in the outbox.");
        }
        return format!(
            "{who} says a different payment of this coin was mined ({}), and that nothing has arrived from this payment. The payment stays in the outbox until that block is deep enough to archive it.{}",
            where_and_deep(src),
            and_rests_on(src, whose)
        );
    }
    let who = capital(&your_node(&first.node));
    // Story 21.4: a block the node names is said as one even where the wallet has seen no depth of it.
    if first.height.is_some() {
        if first.spent_by != SpentBy::This {
            // Story 21.3: a block the node does not attribute is said as exactly that. No depth makes the wallet archive it, so none is promised.
            return format!(
                "{who} says this coin was spent {}, and did not say whether by this payment. The payment stays in the outbox; it is not archived on that answer.{}",
                where_and_deep(first),
                and_rests_on(first, "your node")
            );
        }
        // Story 21.9: the node's depth alone archives nothing.
        let need = first.needed_depth.map_or(String::new(), |n| format!("; this wallet waits until it is {} before it archives it, and archives it only on its own scan's record", needed_deep(n)));
        format!("{who} has this payment {}{need}.{}", where_and_deep(first), and_rests_on(first, "your node"))
    } else if first.pending {
        seen(first, second)
    } else {
        format!("{who} does not know this payment.")
    }
}

/// The first node could not be asked.
pub fn node_unreachable(host: &str, why: &str) -> String {
    format!("{} did not answer ({why}). The payment stays in the outbox.", capital(&your_node(host)))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// What `scan --node` says it scanned, so a second-node scan can be compared by eye: omitted outputs cannot be seen from a node that omits them.
pub fn scanned_from(host: &str, blocks: u64, height: u64) -> String {
    format!("Scanned {blocks} block(s) from {}; this wallet is at block {height}, and its note tree matches that node's. Another node may show more or less.", your_node(host))
}

/// What a second node's scan showed against the first's: said as a comparison of two nodes' words, never resolved for the user.
pub fn scan_comparison(first: &str, mine: (usize, u128), second: &str, theirs: (usize, u128)) -> String {
    if mine == theirs {
        format!("{} and {} show the same: {} note(s), {} base units.", your_node(first), your_second_node(second), mine.0, mine.1)
    } else {
        format!(
            "{} shows {} note(s), {} base units; {} shows {} note(s), {} base units. They differ, and one of them may be leaving something out: the wallet cannot tell which, and keeps your own node's scan.",
            your_node(first), mine.0, mine.1, your_second_node(second), theirs.0, theirs.1
        )
    }
}

/// The node's answer to an offer, in the node's own terms and named.
pub fn offered_accepted(host: &str) -> String {
    format!("{}'s answer: accepted. It holds the payment, pending a block.", capital(&your_node(host)))
}

pub fn offered_pending(host: &str) -> String {
    format!("{} already holds this payment, pending a block. Nothing was offered again.", capital(&your_node(host)))
}

pub fn offered_included(host: &str, height: u64) -> String {
    format!("{} says its chain already holds this payment, in block {height}. Nothing was offered again.", capital(&your_node(host)))
}

/// **Story 21.3:** the pool of the node holds a DIFFERENT payment of this coin. These bytes are not submitted.
pub fn offered_pending_other(host: &str) -> String {
    format!("{} holds a different payment of this coin, not this one, pending a block. This one was not submitted.", capital(&your_node(host)))
}

/// Story 21.3: the node says a block holds a DIFFERENT payment of this coin.
pub fn offered_included_other(host: &str, height: u64) -> String {
    format!("{} says a different payment of this coin was mined, in block {height}, not this one. This one was not submitted.", capital(&your_node(host)))
}

/// Story 21.3: the node says a payment of this coin is pending and does not say which.
pub fn offered_pending_unattributed(host: &str) -> String {
    format!("{} reports a payment of this coin pending a block, and did not say whether it is this one. Nothing was submitted.", capital(&your_node(host)))
}

/// Story 21.3: the node says the coin was spent in a block and does not say by which payment.
pub fn offered_included_unattributed(host: &str, height: u64) -> String {
    format!("{} says this coin was spent in block {height}, and did not say whether by this payment. Nothing was submitted.", capital(&your_node(host)))
}

/// Story 21.3: follows an offer's answer that did not settle a payment whose offer is still marked unanswered (Story 18.3). The question "where is this
/// payment" carries the whole payment, so the node has the bytes even when nothing was submitted.
pub fn offer_unsettled(kept: &Path) -> String {
    format!(
        "That answer does not settle this payment: the node was sent its bytes with the question, and it may be in the network. Until it is settled this wallet builds no other payment. To settle it, offer the same bytes to a node again with `agc-wallet submit {} --node HOST:PORT`. `agc-wallet status --node HOST:PORT` reports where it is; it settles it only when it archives the payment.",
        kept.display()
    )
}

/// Story 21.3: said BEFORE the preview of a `send` or the plan of a `sweep` that was not submitted, whose lines speak of what the built bytes would do.
pub const NOT_SUBMITTED_LEAD: &str = "Nothing was submitted. The lines below describe the payment that was built.";

/// Story 21.3: what a built payment carries, when it was not submitted and no node said it holds it (so nothing is said to be routed).
pub fn built_not_submitted(fee: &str, owed: &str, wire_len: usize) -> String {
    format!("Built with a fee of {fee} and {owed} for the city, in a payment of {wire_len} bytes; it was not submitted.")
}

/// What `send` and `sweep` ask at a terminal, after [`before_proving`].
pub const ASK_BEFORE_PROVING: &str = "Type `yes` to go on; anything else stops here and nothing is proved or sent: ";

/// An address is about 1,200 characters, which nobody compares: its two ends, and its length.
pub fn short_address(text: &str) -> String {
    const END: usize = 16;
    if !text.is_ascii() || text.len() <= 2 * END {
        return text.to_string();
    }
    format!("{}...{} ({} characters)", &text[..END], &text[text.len() - END..], text.len())
}

/// What a fingerprint is for, said wherever one is shown beside an address.
pub const FINGERPRINT_USE: &str = "The fingerprint is made from the whole address: before a payment, compare it with the other person, by phone or in person, to see that nobody changed the address on the way.";

/// Twenty characters from a hash of the WHOLE address text, in groups of four: what two people can compare by voice. The two ends do not stand
/// for the middle, which can be made to differ behind equal ends. The 32 characters leave out 0, O, 1 and I, which are taken for each other.
/// 100 bits, so nobody can make a second address with the same one.
pub fn address_fingerprint(text: &str) -> String {
    const CHARS: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let hash = blake2b_simd::Params::new().hash_length(32).personal(b"AGC_addr_print").hash(text.as_bytes());
    let mut bits = u128::from_be_bytes(hash.as_bytes()[..16].try_into().expect("16 bytes"));
    let mut out = String::with_capacity(24);
    for i in 0..20 {
        if i > 0 && i % 4 == 0 {
            out.push(' ');
        }
        out.push(char::from(CHARS[(bits >> 123) as usize]));
        bits <<= 5;
    }
    out
}

/// The fingerprint and what it is for, as `address`, `create` and `restore` print them under the address.
pub fn fingerprint_lines(text: &str) -> String {
    format!("Fingerprint: {}\n{FINGERPRINT_USE}", address_fingerprint(text))
}

/// The recipient as `send` shows it before anything is proved.
pub fn recipient_shown(text: &str) -> String {
    format!("{}\n  Fingerprint: {}\n  {FINGERPRINT_USE}", short_address(text), address_fingerprint(text))
}

/// A sweep's recipient: the wallet's own address, which nobody typed, with the fingerprint `address` shows.
pub fn own_address_shown(text: &str) -> String {
    format!("your own address (a sweep)\n  Fingerprint: {} (the one `agc-wallet address` shows)", address_fingerprint(text))
}

/// What is about to be proved, said before any proving: `to`, then the figures. `cities` names the city of each tuple, in `f.published`'s order.
pub fn before_proving(to: &str, f: &Figures, cities: &[String]) -> String {
    let agc = |units: u64| crate::view::agc(u128::from(units));
    let owed: u64 = f.published.iter().map(|(_, owed)| owed).sum();
    let mut s = format!("Before anything is proved:\n  Recipient: {to}\n  Amount:    {}\n  Fee:       {}\n  Owed:      {} to the city", agc(f.amount), agc(f.fee), agc(owed));
    for (city, (_, owed)) in cities.iter().zip(&f.published) {
        s.push_str(&format!("\n  City:      {city}"));
        if f.published.len() > 1 {
            s.push_str(&format!(", owed {}", agc(*owed)));
        }
    }
    s.push_str(&format!("\n  Change:    {} back to you", agc(f.change)));
    s
}

/// Story 18.3's guard, said (Story 21.3: an answer that does not name these bytes leaves a payment unresolved too).
pub fn unresolved(kept: &Path) -> String {
    format!(
        "Nothing new was built: an earlier payment was offered and is not settled (no node answered, or the node asked did not say it holds that payment), so it may be in the network. It is kept at {}. Offer the same bytes again with `agc-wallet submit {} --node HOST:PORT` (the node is asked first, and a payment it already holds is reported as held). `agc-wallet status --node HOST:PORT` reports where it is; it settles it only when it archives the payment, which it does only on this wallet's own record, at least {ROLLBACK_CAP} blocks below the tip this wallet checked. A second payment of another note is not built while this one is unresolved. If `agc-wallet list` or a scan says it was mined, do not pay it again. {}",
        kept.display(),
        kept.display(),
        let_go_by_scan(kept)
    )
}

/// A city fact the node reported, labelled as the node's claim and never as fact (nothing is spent on it without the user).
pub fn node_reports(host: &str, what: &str) -> String {
    format!("{} reports {what}.", capital(&your_node(host)))
}

// ---- the city a payment publishes, and the term (Story 10.6; Story 21.5, D-835) -------------------------------------------------------------------
// A sentence that says something of a city or of a term BEGINS with whose word it is ([`node_reports`]).

/// The flag of `send` and `sweep` that builds the payment although the node says its city is removed.
pub const DESPITE_NODE_CLAIM: &str = "--despite-node-claim";

/// The way to another city, after a claimed removal.
pub const CHOOSE_ANOTHER_CITY: &str = "Choose another city: `city search TEXT`, then `city set INDEX`, or `--city INDEX` for one payment.";

/// The end of an announced removal's warning, where the user chose the city.
pub const ANNOUNCED_CHOOSE_AGAIN: &str = "so choose another city before then: `city search TEXT`, then `city set INDEX`, or `--city INDEX` for one payment";

/// The end of an announced removal's warning for a sweep, whose city the user did not choose.
pub const ANNOUNCED_SWEEP: &str = "and this sweep goes on: its city was drawn at random, so there is nothing to change in this wallet";

fn removal(city: u32, removed_epoch: u32, in_force: bool) -> String {
    if in_force {
        format!("the Foundation removed city {city} at epoch {removed_epoch}")
    } else {
        format!("the Foundation will remove city {city} from epoch {removed_epoch}")
    }
}

/// The claim of a removal with the chain's rule about it, as one sentence that begins with the node. "will remove ... from" is said while the node's
/// flag is one epoch ahead of its tip.
pub fn city_removed(host: &str, city: u32, removed_epoch: u32, in_force: bool) -> String {
    let rule = if in_force { "the chain refuses a payment that names a removed city" } else { "the chain will refuse a payment that names it from then" };
    node_reports(host, &format!("that {}; {rule}", removal(city, removed_epoch, in_force)))
}

/// `CityError::Removed` as text, where no node address is at hand.
pub fn city_error_removed(city: u32, removed_epoch: u32, in_force: bool) -> String {
    format!("{} Nothing was spent. {CHOOSE_ANOTHER_CITY}", city_removed("", city, removed_epoch, in_force))
}

/// A removal the seal announces: a warning with the notice left and the Foundation's reason as the node served it. `way_out` ends the sentence.
pub fn city_announced(host: &str, city: u32, boundary: u64, epochs_of_notice: u64, reason_code: u16, reason: &str, way_out: &str) -> String {
    let s = if epochs_of_notice == 1 { "" } else { "s" };
    node_reports(
        host,
        &format!(
            "a warning, that the Foundation has announced that city {city} will be removed at epoch {boundary}, {epochs_of_notice} epoch{s} from now (reason {reason_code}: {reason:?}); until then it is still a valid destination, a later announcement can lift this, and from then a payment that names it is refused, {way_out}"
        ),
    )
}

/// `send` stopped on a claimed removal: whose claim, the way to another city, and the way past the claim.
pub fn send_city_refused(host: &str, city: u32, removed_epoch: u32, in_force: bool) -> String {
    format!(
        "{} Nothing was spent. {CHOOSE_ANOTHER_CITY} If you do not accept that claim, run the same command with `{DESPITE_NODE_CLAIM}` to build the payment for city {city} anyway; the chain may refuse it.",
        city_removed(host, city, removed_epoch, in_force)
    )
}

/// `sweep` stopped on a claimed removal of the city it drew.
pub fn sweep_city_refused(host: &str, city: u32, removed_epoch: u32, in_force: bool) -> String {
    format!(
        "{} Nothing was swept, and no other city was put in its place. A sweep's city is drawn at random, so running `sweep` again draws again. If you do not accept that claim, `sweep {DESPITE_NODE_CLAIM}` builds the sweep for whatever city it then draws; the chain may refuse it.",
        city_removed(host, city, removed_epoch, in_force)
    )
}

/// The user passed [`DESPITE_NODE_CLAIM`]: one sentence that says whose claim is set aside, for which city, and that the chain may refuse what is built.
/// `what` is "payment" or "sweep".
pub fn city_claim_set_aside(host: &str, city: u32, removed_epoch: u32, in_force: bool, what: &str) -> String {
    node_reports(
        host,
        &format!(
            "that {}, and because you passed {DESPITE_NODE_CLAIM} this wallet sets that claim of your node aside and builds the {what} for city {city} anyway, which the chain may refuse, since it refuses a payment that names a removed city",
            removal(city, removed_epoch, in_force)
        ),
    )
}

/// `city show` and `city set` with `--node`, where the node says the default is removed.
pub fn default_city_removed(host: &str, city: u32, removed_epoch: u32, in_force: bool) -> String {
    let rule = if in_force { "the chain refuses a payment that names a removed city" } else { "the chain will refuse a payment that names it from then" };
    let claim = node_reports(host, &format!("that {}, so on its word your default city can no longer be used: {rule}", removal(city, removed_epoch, in_force)));
    format!("{claim} {CHOOSE_ANOTHER_CITY} If you do not accept that claim, `send {DESPITE_NODE_CLAIM}` builds a payment for this city anyway; the chain may refuse it.")
}

/// `city show` and `city set` with `--node`, where the node could not answer: never read as "fine".
pub fn default_city_not_checked(why: &str) -> String {
    format!("Could not check this city with the node: {why}")
}

/// `send` and `sweep`, where the node could not answer: never read as "fine".
pub fn spend_city_not_checked(why: &str) -> String {
    format!("Could not check this city with the node ({why}); the node refuses a payment that names a removed city.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(node: &str, inclusion: Inclusion, height: u64, tip: u64) -> NodeClaim {
        NodeClaim {
            node: node.into(),
            inclusion,
            pending: false,
            pending_is: PendingIs::NotAsked,
            conflict_seen: false,
            // An honest node's attribution: a block it names holds this payment, unless it says another one was mined (Story 21.3).
            spent_by: if inclusion == Inclusion::Superseded { SpentBy::Other } else { SpentBy::This },
            height: Some(height),
            tip_height: Some(tip),
            safe_depth: None,
            needed_depth: Some(1_440),
            scanned_tip: None,
            unchecked_to: None,
            block_hash: Some([0xAB; 32]),
            evidence: EvidenceState::NotOffered,
            sync: crate::node_sync::NodeSync::UNKNOWN,
        }
    }

    /// Story 21.9: the wallet's own record of a payment in block `height`, against its tip `tip`.
    fn record(fact: Fact, height: u64, tip: u64) -> Scanned {
        let record = PaymentRecord { fact, height, block_hash: [0xAB; 32], served_by: "127.0.0.1:1".into(), checked: true };
        Scanned { record, tip, unchecked_to: None, needed_depth: 1_440 }
    }

    const INCLUDED: Fact = Fact::Included { first_leaf: 1 };

    /// Story 21.26a: what `sent` says of an abandoned payment's file, and of each kind of record the scan can hold, with what that record does not show.
    #[test]
    fn story_21_26a_sent_says_what_a_file_and_a_record_do_not_show() {
        let abandoned = sent_file(Some(Path::new("w/outbox/abandoned/a.agcpay")));
        assert!(abandoned.contains("It was let go: either you let it go with `abandon`") && abandoned.contains("may still put them in a block") && abandoned.contains("or this wallet let it go"), "{abandoned}");
        let of = |fact, checked| sent_scan(Some(&PaymentRecord { fact, height: 7, block_hash: [0xAB; 32], served_by: "127.0.0.1:1".into(), checked }));
        let included = of(INCLUDED, true);
        assert!(included.starts_with("This wallet's scan: included, in block 7"), "{included}");
        assert!(included.contains(NO_WORK_CHECKED) && !included.contains(SPENT_LIST_NOT_CHECKED), "{included}");
        let superseded = of(Fact::Superseded, true);
        assert!(superseded.starts_with("This wallet's scan: superseded, by block 7"), "{superseded}");
        assert!(superseded.contains(NO_WORK_CHECKED) && superseded.contains(SPENT_LIST_NOT_CHECKED), "{superseded}");
        let unchecked = of(INCLUDED, false);
        assert!(unchecked.starts_with("This wallet's scan has a record of it at block 7") && unchecked.contains("not counted yet"), "{unchecked}");
        assert!(unchecked.contains(NO_WORK_CHECKED), "{unchecked}");
    }

    /// ⭐ **Story 21.10, rules W1 to W10:** no sentence about a held, refused, let-go or mined payment says more than the wallet knows.
    #[test]
    fn story_21_10_no_sentence_says_more_than_the_wallet_knows() {
        let refused = Path::new("w/outbox/refused/a.agcpay");
        let waiting = Path::new("w/outbox/a.agcpay");
        let abandoned = Path::new("w/outbox/abandoned/a.agcpay");
        let scanned = |fact, checked| PaymentRecord { fact, height: 7, block_hash: [0xAB; 32], served_by: "127.0.0.1:1".into(), checked };
        let by_submit = |place| refused_on_submit("n:1", "Why", abandoned, place);

        // W1: nothing is held for a file in `abandoned/`, and `abandon` does not take it.
        let t = by_submit(Place::Abandoned);
        assert!(t.contains("no coin of this wallet is held for this file") && !t.contains("This wallet holds") && !t.contains("agc-wallet abandon"), "{t}");
        assert!(by_submit(Place::Elsewhere).contains("nothing is said here of whether this wallet holds"));
        assert!(by_submit(Place::Elsewhere).contains("if this payment was let go and you have paid again since"));
        let t = by_submit(Place::Outbox { unanswered: false });
        assert!(t.contains("while the file is in outbox/") && !t.contains("lets it go by itself") && !t.contains("agc-wallet scan"), "{t}");

        // W2: wherever a scan is said to let a payment go, the condition is said with it, and so is what is left where it does not hold.
        let promises = [
            refused_on_send("n:1", "Why", refused, None, None),
            refused_on_submit("n:1", "Why", refused, Place::Refused),
            refused_on_submit("n:1", "Why", waiting, Place::Outbox { unanswered: true }),
            no_answer("gone", waiting),
            unresolved(waiting),
            refused_still_held(refused, Hold::RootCurrent, 0),
            refused_still_held(refused, Hold::NoAnchor, 2),
        ];
        for t in &promises {
            assert!(t.contains("lets it go by itself only where this wallet has a record of the block it was built at and its scan was not rolled back below that block"), "{t}");
            assert!(t.contains("otherwise only `agc-wallet abandon w/outbox/"), "{t}");
            // W9: with every such wait, what it rests on.
            assert!(t.contains("No node's word about a window or a tip shortens that wait, but the wait rests on the chain your own node served and this wallet scanned.") && t.contains(NO_WORK_CHECKED), "{t}");
        }
        assert!(promises[6].contains("2 more in outbox/refused/"));
        // W9: the wrong-epoch release and the window release rest on the same chain.
        let epoch = refused_on_send("n:1", "Why", abandoned, Some(3), None);
        assert!(epoch.contains("rests on the chain your own node served and this wallet scanned") && epoch.contains(NO_WORK_CHECKED), "{epoch}");
        let released_with = |spent_elsewhere| released(&Released { was: refused.into(), kept: abandoned.into(), unanswered: false, spent_elsewhere });
        assert!(released_with(None).contains("rests on the chain your node served") && released_with(None).contains(NO_WORK_CHECKED));

        // W3: `abandoned/` holds what the user let go and what the wallet let go itself.
        for t in [set_aside_mined(abandoned, 7), sent_file(Some(abandoned))] {
            assert!(!t.contains("A payment you let go") && t.contains("abandon") && t.contains("this wallet"), "{t}");
        }
        assert!(set_aside_mined(abandoned, 7).contains("by you with `abandon`, or by this wallet itself"));
        assert!(set_aside_mined(refused, 7).starts_with("A payment a node refused was mined in block 7"));
        // W4.
        assert!(sent_file(Some(abandoned)).contains("either you let it go") && !sent_file(Some(abandoned)).contains("either You"));

        // W5: "do not pay that again" only over a checked record.
        assert!(held(refused, Hold::Mined { height: 7 }).contains("It paid its recipient: do not pay that again."));
        for t in [held(refused, Hold::MinedUnchecked { height: 7 }), held(waiting, Hold::MinedUnchecked { height: 7 }), refused_still_held(refused, Hold::MinedUnchecked { height: 7 }, 0)] {
            assert!(t.contains("not yet checked") && !t.contains("paid its recipient") && !t.contains("do not pay that again"), "{t}");
        }

        // W6: a coin the record shows another payment spent is not said to be usable.
        assert!(released_with(None).contains("Its coin can be used again."), "control");
        let spent = scanned(Fact::Superseded, true);
        for t in [released_with(Some(7)), abandon_warning(waiting, Some(&spent)), let_go(abandoned, Some(&spent))] {
            assert!(!t.contains("can be used again") && !t.contains("can be spent again") && !t.contains("only frees the coin"), "{t}");
        }
        let t = abandon_warning(waiting, Some(&spent));
        assert!(t.contains("may pay twice") && t.contains("balance may also count a coin that is already spent"), "{t}");

        // W7: an unanswered payment recorded as mined names what settles it; `abandon` does not say it may still be mined.
        let t = held(waiting, Hold::Mined { height: 7 });
        assert!(t.contains("agc-wallet submit w/outbox/a.agcpay") && t.contains("agc-wallet status") && t.contains(&format!("at least {ROLLBACK_CAP} blocks below")), "{t}");
        assert!(t.contains("nothing else is built until it is"), "{t}");
        assert!(held(refused, Hold::Mined { height: 7 }).contains("does not stop `send`"));
        let mined = scanned(INCLUDED, true);
        for t in [abandon_warning(waiting, Some(&mined)), let_go(abandoned, Some(&mined))] {
            assert!(!t.contains("may still be mined") && !t.contains("can be spent again") && !t.contains("only frees the coin"), "{t}");
        }
        assert!(abandon_warning(waiting, Some(&mined)).contains("do not pay that again"));
        let t = abandon_warning(waiting, Some(&scanned(INCLUDED, false)));
        assert!(t.contains("not yet checked") && !t.contains("It paid its recipient") && t.contains("may pay twice"), "{t}");
        assert!(let_go(abandoned, None).contains("its note can be spent again"), "control");

        // W8: a failed move names the file and the reason, and one left in the outbox says that nothing else is built.
        let stuck = |file: &Path, unanswered| NotMoved { file: file.into(), to: "w/outbox/refused".into(), why: "Permission denied".into(), unanswered };
        for t in [release_not_moved(&stuck(waiting, true)), refused_on_send("n:1", "Why", waiting, None, Some(&stuck(waiting, true)))] {
            assert!(t.contains("could not move w/outbox/a.agcpay to w/outbox/refused (Permission denied)") && t.contains("nothing else is built until it is settled"), "{t}");
        }
        for t in [held(refused, Hold::Due), held(waiting, Hold::Due), refused_still_held(refused, Hold::Due, 0)] {
            assert!(t.contains("says why") && !t.contains("held until `agc-wallet scan"), "{t}");
        }

        // W10: the directory the file is in, and no advice to delete it.
        let dir = std::env::temp_dir().join(format!("agc-words-21-10-{}", std::process::id()));
        for sub in ["outbox", "outbox/refused"] {
            let _ = std::fs::remove_dir_all(&dir);
            let at = dir.join(sub);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("bad.agcpay"), b"short").unwrap();
            let t = crate::route::pending_nullifiers(&dir.join("outbox"), None).unwrap_err();
            assert!(t.contains(&format!("is in {} but is not a payment (5 bytes", at.display())), "{t}");
            assert!(t.contains("move it away from that directory") && !t.contains("delete"), "{t}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A settled outcome that rests on `scan` (or on none).
    fn outcome(confirmation: Confirmation, claims: Vec<NodeClaim>, archived_at: Option<&str>, scan: Option<Scanned>) -> Settled {
        Settled { confirmation, claims, archived_at: archived_at.map(Into::into), scan, silent: None, note: None, asked: true }
    }

    #[test]
    fn a_merchants_paid_line_states_the_block_the_depth_and_the_trust() {
        let c = claim("127.0.0.1:1", Inclusion::Included, 100, 1_540);
        assert_eq!(
            paid(&record(INCLUDED, 100, 1_540), &c),
            "Paid: in block 100 of the chain your node (127.0.0.1:1) served and this wallet scanned, 1440 blocks deep, confirmed by your node only; the depth rests on this wallet's scanned tip, block 1540; this wallet does not check proof of work"
        );
        // Story 22.11: no second node is asked about a payment, so no "Paid" line says two nodes confirmed it; a payment the scan decided with no node asked says so.
        let unasked = paid_with(&record(INCLUDED, 100, 1_540), "resting on this wallet's scan alone: no node was asked");
        assert!(unasked.contains("no node was asked") && !unasked.contains("two nodes") && !unasked.contains("your node only"), "{unasked}");
        let shallow = paid(&record(INCLUDED, 100, 103), &claim("n", Inclusion::NotYet, 100, 103));
        assert!(shallow.contains("3 blocks deep") && shallow.contains("can still undo it until it is 1440 blocks deep"), "{shallow}");
    }

    /// Story 21.4: a depth says whose tip it rests on, and a depth shorter than the shipped one is called a test depth.
    #[test]
    fn a_depth_says_whose_tip_it_rests_on_and_a_shorter_needed_depth_is_called_a_test_depth() {
        let against = |tip: u64, mine: u64| NodeClaim { scanned_tip: Some(mine), ..claim("n:1", Inclusion::NotYet, 100, tip) };
        let t = paid(&record(INCLUDED, 100, 103), &against(5_000, 103));
        assert!(t.contains("3 blocks deep") && t.contains("the depth rests on this wallet's scanned tip, block 103;") && !t.contains("deep deep") && !t.contains("test depth"), "{t}");
        let t = not_yet(&against(103, 5_000));
        assert!(t.contains("3 blocks deep") && t.ends_with("The depth rests on your node's tip, block 103, which is below this wallet's scanned tip, block 5000."), "{t}");
        let t = not_yet(&against(5_000, 100));
        assert!(t.contains("in block 100, depth not seen by this wallet") && t.contains("scanned only to block 100, not past block 100") && !t.contains("does not know"), "{t}");
        // A test's depth: counted to the node's tip alone, and both the wait and the basis call it a test depth.
        let short = NodeClaim { needed_depth: Some(5), ..against(103, 0) };
        let t = not_yet(&short);
        assert!(t.contains("waits until it is 5 blocks deep (a test depth)") && t.ends_with("The depth rests on your node's tip, block 103, alone, under a test depth."), "{t}");
        let t = paid(&Scanned { needed_depth: 5, ..record(INCLUDED, 100, 103) }, &short);
        assert!(t.contains("can still undo it until it is 5 blocks deep (a test depth)"), "{t}");
        // The wallet's tip holds the depth short: the line says how to move it. Nothing of the kind where the node's tip is the lower one.
        assert!(not_yet(&against(5_000, 103)).contains("`status` does not scan: run `agc-wallet scan --node HOST:PORT` to bring that tip up."));
        assert!(!not_yet(&against(103, 5_000)).contains("does not scan"));
        // Blocks scanned above the checked one: the tip the depth rests on is called the checked block, and the scanned height is said as it is.
        let clamped = NodeClaim { unchecked_to: Some(5_000), ..against(6_000, 103) };
        let t = not_yet(&clamped);
        assert!(t.contains("The depth rests on this wallet's last checked block, 103 (it has scanned to block 5000;") && !t.contains("scanned tip"), "{t}");
        let t = not_yet(&NodeClaim { unchecked_to: Some(5_000), ..against(6_000, 2) });
        assert!(t.contains("checked its scan only to block 2 (it has scanned to block 5000,") && !t.contains("scanned only to"), "{t}");
        // A node whose tip is below the block it names: no depth, and no tip is said to carry one.
        let t = not_yet(&against(50, 5_000));
        assert!(t.contains("depth unknown") && t.contains("Your node's tip, block 50, is below the block it names") && !t.contains("depth rests"), "{t}");
        // An archived "superseded" gives the depth it speaks of.
        let lost = NodeClaim { inclusion: Inclusion::Superseded, spent_by: SpentBy::Other, ..against(1_600, 1_547) };
        let t = settled(&outcome(Confirmation::Superseded, vec![lost], None, Some(record(Fact::Superseded, 100, 1_547))));
        assert!(t.contains("1447 blocks deep") && t.ends_with("The depth rests on this wallet's scanned tip, block 1547."), "{t}");
        // The second node's tip is named as the second node's; a block the wallet did not scan past gets no depth from either of the two other lines.
        let mine = NodeClaim { node: "a:1".into(), pending: true, pending_is: PendingIs::This, ..NodeClaim::bare(Inclusion::NotYet) };
        let theirs = NodeClaim { node: "b:1".into(), spent_by: SpentBy::Other, ..against(103, 5_000) };
        let t = not_yet_by(&mine, Some(&theirs));
        assert!(t.contains("The depth rests on your second node's tip, block 103, which is below"), "{t}");
        let unattributed = NodeClaim { spent_by: SpentBy::Unknown, ..against(5_000, 100) };
        for t in [not_yet(&unattributed)] {
            assert!(t.contains("depth not seen by this wallet") && t.contains("This wallet has scanned only to block 100") && !t.contains("4900"), "{t}");
        }
    }

    /// Story 21.9: the bytes of an undone record are offered again only for a payment recorded as included whose file was not set aside.
    #[test]
    fn story_21_9_an_undone_record_offers_the_bytes_again_only_where_the_payment_still_stands() {
        let undone = |fact: Fact, path: &str| record_undone(&Undone { path: Some(path.into()), was: record(fact, 100, 103).record, now: None });
        for path in ["/w/outbox/a.agcpay", "/w/archive/a.agcpay"] {
            assert!(undone(INCLUDED, path).contains(&format!("agc-wallet submit {path}")), "{path}");
        }
        for (fact, path) in [(INCLUDED, "/w/outbox/refused/a.agcpay"), (INCLUDED, "/w/outbox/abandoned/a.agcpay"), (Fact::Superseded, "/w/outbox/a.agcpay")] {
            let t = undone(fact, path);
            assert!(!t.contains("agc-wallet submit") && t.contains("do not pay again"), "{t}");
        }
    }

    /// Story 21.9: `list` does not say the scan has no record of a payment whose record is only not checked yet.
    #[test]
    fn story_21_9_list_says_an_unchecked_record_is_not_counted_yet() {
        let r = PaymentRecord { checked: false, ..record(INCLUDED, 100, 103).record };
        let t = archived_state("included", Some(100), Some(&r));
        assert!(t.contains("record of it at block 100") && t.contains("not counted yet") && !t.contains("no record"), "{t}");
    }

    #[test]
    fn a_one_node_confirmation_names_the_node_and_its_word() {
        let s = outcome(Confirmation::Included, vec![claim("127.0.0.1:1", Inclusion::Included, 100, 1_540)], Some("/w/archive/x.agcpay"), Some(record(INCLUDED, 100, 1_540)));
        let t = settled(&s);
        assert!(t.starts_with("Included: this payment is in block 100 of the chain your node (127.0.0.1:1) served and this wallet scanned, 1440 blocks deep."), "{t}");
        assert!(t.contains("does not check proof of work") && t.contains("consistent with itself, passes this too") && t.contains("Archived at /w/archive/x.agcpay"), "{t}");
    }

    /// Story 22.11 (rewritten from "two nodes that agree are confirmed by two nodes"): no second node is asked about a payment, so no settled line says two
    /// nodes confirmed one, and the sentences that compared two nodes' answers are gone.
    #[test]
    fn story_22_11_no_settled_line_says_two_nodes_confirmed_a_payment() {
        let a = claim("a:1", Inclusion::Included, 100, 1_540);
        let s = outcome(Confirmation::Included, vec![a], Some("/x"), Some(record(INCLUDED, 100, 1_540)));
        let t = settled(&s);
        assert!(t.starts_with("Included:") && !t.contains("two nodes") && !t.contains("disagree"), "{t}");
        // A payment the scan decided with no node asked keeps no node's word and names none.
        let unasked = Settled { asked: false, ..outcome(Confirmation::Included, vec![NodeClaim::bare(Inclusion::NotYet)], Some("/x"), Some(record(INCLUDED, 100, 1_540))) };
        let t = settled(&unasked);
        assert!(t.starts_with("Included:") && t.contains("with the scan's record.") && !t.contains("what was said by each node") && !t.contains("names no block"), "{t}");
    }

    /// Story 21.3: a claim that ANOTHER payment was mined is never worded as this payment's block, and a second node's claim is named as the second node's.
    /// (Story 22.11 removed the sentences that compared two nodes' answers; `not_yet_by` keeps the second-claim wording for the header-range stories.)
    #[test]
    fn two_node_lines_never_word_another_payments_block_as_this_ones_and_name_the_second_node() {
        let mine = NodeClaim { node: "a:1".into(), pending: true, pending_is: PendingIs::This, ..NodeClaim::bare(Inclusion::NotYet) };
        let theirs = NodeClaim { spent_by: SpentBy::Other, ..claim("b:1", Inclusion::NotYet, 100, 103) };
        let t = not_yet_by(&mine, Some(&theirs));
        assert!(t.starts_with("Your second node (b:1) says a different payment of this coin was mined (in block 100, 3 blocks deep)"), "{t}");
        let t = not_yet_by(&theirs, Some(&mine));
        assert!(t.starts_with("Your node (b:1) says a different payment"), "the first claim is the user's own node's: {t}");
    }

    #[test]
    fn a_false_superseded_is_archived_with_the_nodes_word_recorded_and_never_called_arrived() {
        let s = outcome(Confirmation::Superseded, vec![claim("n:1", Inclusion::Superseded, 100, 1_540)], Some("/w/archive/x.agcpay"), Some(record(Fact::Superseded, 100, 1_540)));
        let t = settled(&s);
        assert!(t.contains("not deleted") && t.contains("spends a coin of this payment and does not hold this payment") && t.contains("a different payment of this coin was mined there, and nothing arrived from this payment"), "{t}");
        assert!(!t.contains("this payment is in block") && !t.contains("Paid"), "{t}");
    }

    #[test]
    fn evidence_that_is_missing_or_does_not_check_leaves_the_payment_in_the_outbox_and_says_so() {
        let c = claim("n:1", Inclusion::Included, 100, 1_540);
        let none = settled(&outcome(Confirmation::NoEvidence, vec![c.clone()], None, None));
        assert!(none.contains("gave no evidence") && none.contains("stays in the outbox") && none.contains("not archived as checked"), "{none}");
        let bad = settled(&outcome(Confirmation::EvidenceFails("the id is wrong".into()), vec![c], None, None));
        assert!(bad.contains("claims this payment is in block 100, but its evidence does not check: the id is wrong") && bad.contains("Nothing was archived"), "{bad}");
    }

    /// Story 21.18 (DW-956): both sentences a user reads for evidence of another network name `--network` and accuse no node; the age's units.
    #[test]
    fn story_21_18_the_wrong_network_sentences_and_the_tip_ages_units() {
        let why = wrong_genesis(agc_constants::Network::MainNet);
        let c = claim("n:1", Inclusion::Included, 100, 1_540);
        for t in [settled(&outcome(Confirmation::EvidenceFails(why.clone()), vec![c], None, None))] {
            assert!(t.contains("check --network") && t.contains("Nothing was archived") && !t.contains("does not check") && !t.contains("claims"), "{t}");
        }
        for (age, said) in [
            (-3, "3 s ahead of this device's clock"),
            (119, "119 s old"),
            (120, "2 min old"),
            (7_199, "119 min old"),
            (7_200, "2 h old"),
            (172_799, "47 h old"),
            (172_800, "2 days old"),
        ] {
            assert_eq!(tip_age(9, age), format!("The newest block, 9, is dated {said}."));
        }
    }

    /// (Rewritten by Story 22.11: the two-node `disagree` line this was about is gone.) A claim with no block hash never prints an empty or unknown block
    /// beside a record that has a hash of its own.
    #[test]
    fn a_claim_with_no_block_hash_says_unknown_block_not_an_empty_string() {
        let mut a = claim("a:1", Inclusion::Included, 100, 1_540);
        a.block_hash = None;
        let s = settled(&outcome(Confirmation::Included, vec![a], Some("/x"), Some(record(INCLUDED, 100, 1_540))));
        assert!(!s.contains("(block )") && !s.contains("unknown block"), "the record has a hash of its own: {s}");
    }

    #[test]
    fn the_refusals_say_why() {
        assert!(PLAINTEXT_REFUSAL.contains("unencrypted beyond this machine") && PLAINTEXT_REFUSAL.contains("--allow-plaintext"));
        assert!(same_node_refusal("a:1").contains("same address"));
    }

    fn pending(node: &str, is: PendingIs, conflict: bool) -> NodeClaim {
        NodeClaim { node: node.into(), pending: true, pending_is: is, conflict_seen: conflict, ..NodeClaim::bare(Inclusion::NotYet) }
    }

    /// Every sentence of the "seen" state, over the matrix of the story.
    fn seen_phrases() -> Vec<String> {
        let (a, b) = ("a:1", "b:1");
        let mut v = vec![
            seen(&pending(a, PendingIs::This, false), None),
            seen(&pending(a, PendingIs::This, false), Some(&pending(b, PendingIs::This, false))),
            seen(&pending(a, PendingIs::This, false), Some(&pending(b, PendingIs::Other, false))),
            seen(&pending(a, PendingIs::This, false), Some(&pending(b, PendingIs::NotAsked, false))),
            seen(&pending(a, PendingIs::This, false), Some(&NodeClaim { node: b.into(), ..NodeClaim::bare(Inclusion::NotYet) })),
            seen(&pending(a, PendingIs::This, false), Some(&claim(b, Inclusion::Included, 5, 9))),
            seen(&pending(a, PendingIs::This, true), None),
            seen(&pending(a, PendingIs::Other, false), None),
            seen(&pending(a, PendingIs::Other, true), Some(&pending(b, PendingIs::This, false))),
            seen(&pending(a, PendingIs::NotAsked, false), None),
            seen(&pending(a, PendingIs::NotAsked, false), Some(&pending(b, PendingIs::NotAsked, true))),
        ];
        v.push(CONFLICT_SEEN.to_string());
        v
    }

    #[test]
    fn a_payment_in_its_nodes_pool_is_seen_by_that_node_and_by_two_nodes_when_both_hold_it() {
        let one = seen(&pending("127.0.0.1:1", PendingIs::This, false), None);
        assert!(one.starts_with("Seen by your node (127.0.0.1:1), not yet in a block."), "{one}");
        assert!(one.contains("its word") && one.contains("a different payment of this coin can still be mined instead"), "{one}");
        let two = seen(&pending("a:1", PendingIs::This, false), Some(&pending("b:1", PendingIs::This, false)));
        assert!(two.starts_with("Seen by your two nodes (a:1, b:1), not yet in a block."), "{two}");
        let split = seen(&pending("a:1", PendingIs::This, false), Some(&pending("b:1", PendingIs::Other, false)));
        assert!(split.starts_with("Seen by your node (a:1)") && !split.contains("two nodes") && split.contains("Your second node (b:1) holds a different payment"), "{split}");
        let absent = seen(&pending("a:1", PendingIs::This, false), Some(&NodeClaim { node: "b:1".into(), ..NodeClaim::bare(Inclusion::NotYet) }));
        assert!(!absent.contains("two nodes") && absent.contains("Your second node (b:1) does not hold it."), "{absent}");
    }

    #[test]
    fn a_pool_holding_another_payment_of_the_coin_is_never_called_seen() {
        let t = seen(&pending("a:1", PendingIs::Other, false), None);
        assert!(t.starts_with("Your node (a:1) holds a different payment of this coin") && !t.to_lowercase().contains("seen"), "{t}");
    }

    #[test]
    fn an_older_node_is_shown_as_reporting_it_pending_without_seen() {
        let t = seen(&pending("a:1", PendingIs::NotAsked, false), None);
        assert!(t.starts_with("Your node (a:1) reports it pending") && !t.to_lowercase().contains("seen"), "{t}");
    }

    #[test]
    fn a_conflict_that_was_seen_is_a_warning_in_the_stories_words() {
        let t = seen(&pending("a:1", PendingIs::This, true), None);
        assert!(t.ends_with("a different payment of the same coin was also seen; until a block holds yours, either can be mined."), "{t}");
        assert!(t.contains("Warning"), "{t}");
        // either node's conflict warns
        let t = seen(&pending("a:1", PendingIs::This, false), Some(&pending("b:1", PendingIs::This, true)));
        assert!(t.contains("also seen"), "{t}");
    }

    #[test]
    fn no_phrase_of_the_seen_state_says_confirmed_paid_final_or_received() {
        for p in seen_phrases() {
            let l = p.to_lowercase();
            // ("final" is spelled in two pieces: `tests/trust_words.rs` bans the word from every literal of this crate's source.)
            for w in ["confirmed", "paid", concat!("fi", "nal"), "received"] {
                assert!(!l.contains(w), "{w:?} in {p}");
            }
        }
        // the merchant's "Paid" line is not what this state prints
        let s = outcome(Confirmation::NotYet, vec![pending("a:1", PendingIs::This, false)], None, None);
        assert!(!settled(&s).contains("Paid"));
    }
}

// ---- Story 21.26b (D-835, E-2): a receipt ----------------------------------------------------------------------------------------------------------

/// What a receipt proves, and what it does not. Written in the command's output and in `wallet/README.md`.
pub const RECEIPT_PROVES: &str = "What this receipt shows: a payment of the amount to the address's first key (`pk`, the key the commitment covers) sits in the block. The address's second key (`pk_d`) is carried in the file but is NOT covered by the commitment and is NOT checked. It does NOT show who paid: the payer and the recipient both hold the opening, so either can make this file (showing who paid needs a signature construction, which is out of scope). It does NOT show that the coin can be spent: a dishonest payer can pay the same output twice, and the two are ONE coin, so two receipts can stand for one payment, and a coin already spent still has its receipt. If you are the one being paid, do not hand anything over on a receipt: scan with your own wallet and look at your balance.";

/// What a receipt reveals, and what it leaves alone.
pub const RECEIPT_REVEALS: &str = "What this receipt reveals to whoever holds it: the link between one leaf of the block and the address's first key and the amount (and the second key the file carries, unchecked). Later spends of that coin stay unlinkable, since a nullifier needs the spending key, which no receipt holds. The file is not secret, but hand it only to the people the question is for.";

/// Said before `receipt --node` asks: what the node learns by it. `node` is [`your_node`]'s name.
pub fn receipt_asks(node: &str, payment: &str) -> String {
    format!("Asking {} once for the inclusion evidence of payment {}: this node now learns that somebody at this connection asks about this payment.", inert(node), inert(payment))
}

/// `receipt --node` when the evidence the wallet kept was enough.
pub const RECEIPT_ASKED_NOBODY: &str = "This wallet already holds the inclusion evidence for this payment. No node was asked.";

/// What the written receipt tells its maker. `asked` is the node the evidence came from, `None` for evidence the wallet had kept.
pub fn receipt_written(file: &Path, amount: &str, height: u64, asked: Option<&str>) -> String {
    let evidence = match asked {
        None => "the inclusion evidence this wallet kept".to_string(),
        Some(node) => format!("the inclusion evidence {} sent for the block this wallet's scan recorded (it is kept in this file only)", inert(node)),
    };
    format!("Wrote {}: the opening of the recipient's output ({amount}), block {height}, and {evidence}. It holds no seed, no spending key and not the opening of the change output.", file.display())
}

/// Whose word the block of a checked receipt stands on, and what is not checked. `nodes` are the names of the nodes that served it, in the order asked.
pub fn receipt_checked(amount: &str, pk: &str, height: u64, hash: &str, leaf: u64, nodes: &[String]) -> String {
    let whose = match nodes {
        [one] => format!("the word of {} alone (one node was asked: a second one, of your choosing, is --second-node)", inert(one)),
        [a, b] => format!("the word of {} and of {}, which served the same block", inert(a), inert(b)),
        more => format!("the word of {} node(s)", more.len()),
    };
    format!(
        "Receipt checked: a payment of {amount} to the key {pk} has a leaf (tree index {leaf}) in block {height} (hash {hash}). The block stands on {whose}. The commitment was recomputed here from the opening, the evidence in the file hashes to the block's header, and the leaf was read from the node's block. The address's second key (pk_d) is in the file but is not covered by the commitment and was not checked. {NO_WORK_CHECKED} (Story 21.27's note says what that would take.)"
    )
}

/// ⭐ Story 22.14: a file beside the wallet is sealed under the wallet's key and was met with no key (`submit` and every command that reads a payment file unlocks the wallet first).
pub fn sealed_needs_unlock(file: &Path) -> String {
    format!("{} is sealed under this wallet's key (Story 22.14) and was met without it: unlock the wallet with its passphrase. It is not a damaged file and it is not read as a non-payment.", file.display())
}

/// ⭐ Story 22.14: a sealed file that does not open: another wallet's key, a cut or a changed byte. Nothing was changed.
pub fn seal_tampered(file: &Path) -> String {
    format!("{} is sealed, and it does not open under this wallet's key: it is from another wallet file, or it was cut or changed. Nothing was changed and the file was not read as a payment.", file.display())
}

/// ⭐ Story 22.14: a sealed archive record listed with no passphrase (no key): the outcome is not read.
pub const SEALED_RECORD_NEEDS_UNLOCK: &str = "sealed: unlock the wallet";

/// ⭐ Story 22.14: `--details-stdin` refused. `why` names a line number and a key, never a value.
pub fn details_refused(why: &str) -> String {
    format!("{why}. Nothing was done.")
}

/// ⭐ Story 22.14: the arguments `--details-stdin` replaces.
pub fn details_args_refused(cmd: &str) -> String {
    let flags = if cmd == "send" { "--to, --amount and --city" } else { "--c" };
    format!("with --details-stdin the details come from standard input, not from arguments: {flags} must not be given. Nothing was done.")
}

// ---- `check-blocks` (`blocks.rs`): a payment a node kept `scan` from finding -------------------------------------------------------------------------

/// Said after every check that ran to its end, passed or not.
pub const CHECK_BLOCKS_LIMITS: &str = "What this does not show: no proof of work is checked, so a chain a node invented, consistent with itself, passes this too. Spent coins are not checked. Coinbase, Foundation and release notes are left to `scan`. A payment its sender made with a wrong tag or a broken ciphertext is not found. A pruning node cannot serve old blocks. [CANDIDATE]";

pub const CHECK_BLOCKS_NOTHING_SCANNED: &str = "This wallet has scanned no block, so there is nothing to check. Run `agc-wallet scan --node HOST:PORT` first.";

pub fn check_blocks_fine(node: &str, from: u64, to: u64, held_to: u64, payments: u64) -> String {
    let held = if held_to > to { format!(" (held to it through the parents up to block {held_to})") } else { String::new() };
    format!(
        "Checked blocks {from} to {to} as {} served them whole: every byte matches the block this wallet scanned{held}. This wallet tried its keys on all {payments} \
         payment(s) in them, and it holds every one that opens.",
        your_node(node)
    )
}

/// `missing`: `(height, amount)`, lowest first. `scanned_from`: the node the wallet's blocks came from, where the file records one.
pub fn check_blocks_missing(missing: &[(u64, String)], scanned_from: Option<&str>) -> String {
    let lines: Vec<String> = missing.iter().map(|(height, amount)| format!("Block {height} holds a payment of {amount} to this wallet, and this wallet does not have it.")).collect();
    let from = missing.first().map_or(1, |m| m.0);
    let liar = scanned_from.map_or_else(|| "the node you scanned from".to_string(), |n| format!("the node you scanned from ({})", inert(n)));
    format!(
        "{}\nThe block is the one this wallet scanned, so {liar} most likely served something else of it. Do not trust that node. Run `agc-wallet rescan --node HOST:PORT --from {from}` \
         against another node, then run this check again.",
        lines.join("\n")
    )
}

pub fn check_blocks_bad_range(from: u64, to: u64, scanned: u64) -> String {
    format!("There is nothing to check from block {from} to block {to}: this wallet has scanned up to block {scanned}.")
}

pub fn check_blocks_no_hash(to: u64) -> String {
    format!("This wallet kept no block hash at or above block {to}, so no block up to there can be held to what it scanned. Run `agc-wallet scan --node HOST:PORT` first.")
}

pub fn check_blocks_stopped(height: u64, why: &str) -> String {
    format!("The check stopped at block {height}: {}. This is NOT a pass: nothing is said about the blocks asked for.", inert(why))
}

pub fn check_blocks_not_served(node: &str, height: u64) -> String {
    format!(
        "The check stopped at block {height}: {} does not serve whole blocks. It is older, or `get_agc_block_range` is not in its `grpc_server_allow_methods`. Nothing was checked.",
        your_node(node)
    )
}

pub fn check_blocks_pruned(node: &str, height: u64, floor: u64) -> String {
    format!(
        "The check stopped at block {height}: {} is a pruning node and holds no whole block below {floor}, so it cannot serve old blocks. Nothing was checked. Ask a node \
         that keeps every block, or pass `--from {floor}` to check only from there.",
        your_node(node)
    )
}

// ---- Story 22.15 (D-836, L9): a payment the sender hid can be recovered, and discovery is not promised -------------------------------------------------------

/// ⭐ Story 22.15: said as the last line of `scan` and `rescan`. States no number, and never says the scan hides or guarantees anything.
pub const SCAN_NOT_PROMISED: &str = "This scan finds a payment only if its tag and its ciphertext are as this wallet reads them. A payment made with a wrong tag or a broken ciphertext is not found. If someone tells you they paid you and it does not appear, ask them to run `agc-wallet sent` and give you the opening it prints, and run `agc-wallet import-note`.";

/// ⭐ Story 22.15: the counts of one scan, on request (`--counts`). `ScanStats` as the scan filled it; never an alarm.
pub fn scan_counts(s: &crate::scan::ScanStats) -> String {
    let unmatched = s.outputs.saturating_sub(s.tag_matches);
    format!(
        "Read: {} output(s); {} handshake(s) tried, {} refused; {} output(s) matched a tag this wallet watches; {} of those did not open under that tag; {} matched no tag.\nMost outputs are other people's: matching no tag is the normal case, and a count of zero here proves nothing about a payment made with a wrong tag or a broken ciphertext, which this scan cannot see. The tags are 4 bytes, so a tag matching by chance is rare (about one in 2^32 per output for each tag watched `[INFERRED]`); a nonzero 'did not open' is therefore a collision, or an output built to carry one of your tags. It is not an alarm and not proof that anything was hidden from you.",
        s.outputs, s.ecdh, s.malformed, s.tag_matches, s.dropped, unmatched
    )
}

/// ⭐ Story 22.15: imported openings no scanned block holds yet.
pub fn imports_pending(n: usize) -> String {
    format!("{n} opening(s) you imported have not been found in a block this wallet scanned. Until they are, those notes are neither counted nor spent.")
}

/// ⭐ Story 22.15: the opening is recorded. `rescan_from` is `Some(H)` when this wallet has already scanned past the payment's epoch's first block.
pub fn import_recorded(stamp: u32, rescan_from: Option<u64>) -> String {
    let first = match rescan_from {
        None => "Recorded. The next scan reads the block that holds it and keeps the note.".to_string(),
        Some(h) => format!(
            "Recorded. This wallet has already scanned past epoch {stamp}'s first block. To read the blocks again run: `agc-wallet rescan --node HOST:PORT --from {h}` (it forgets what was scanned from block {h} and reads it again; your seed, award keys, outbox and this opening are kept)"
        ),
    };
    format!("{first}\nIf no block holds an output with this commitment, the note stays pending: `scan` says so, and nothing is spent or counted.\nThis recovers this one note only: it does not advance any pair counter, so a later payment from the same sender needs its own opening unless the sender's first payment was found; it does not tell you who sent it; and it makes no network request.")
}

/// ⭐ Story 22.15: check (1) failed.
pub const IMPORT_REFUSED_NOT_THIS_KEY: &str = "these four do not make that commitment under this wallet's own key: either one was copied wrongly, or the payment was made to other keys. Nothing was changed.";
/// ⭐ Story 22.15: check (2).
pub const IMPORT_REFUSED_HELD: &str = "already held: nothing was changed.";
/// ⭐ Story 22.15: check (3).
pub const IMPORT_REFUSED_RECORDED: &str = "already recorded: nothing was changed.";

// ---- Story 21.21 (D-835, T5, T22): every sentence about a payment or a balance is made here, and says whose word it rests on -------------------------------

/// ⭐ Story 21.21: what a send's own refusal says after a scan that did not reach the node's tip. Nothing was built, which is the wallet's own act; where an earlier
/// sentence already told of a payment that may be mined, only what THIS command did is said.
pub fn nothing_after_scan(nothing_said_before: bool) -> &'static str {
    if nothing_said_before {
        "Nothing was spent."
    } else {
        "This command built and sent nothing."
    }
}

/// ⭐ Story 21.21: one row of `list` for a note found in a block fewer than [`RECEIVE_DEPTH`] blocks (1,440, the rewind cap of `docs/mechanisms.md` section 2, quoted
/// there) below the last block this wallet scanned. It is spendable (a change note arrives in the same block as its payment); it is called arriving, never settled.
pub fn arriving_row(depth: u64) -> String {
    format!(" Arriving ({}; a reorganisation can still undo it until it is {}). Spendable.", blocks_deep(depth), blocks_deep(RECEIVE_DEPTH))
}

/// ⭐ Story 21.21: a row's mark for a note that is the change of a payment this wallet's own file records building.
pub const OWN_CHANGE_ROW: &str = " Your own change, from a payment this wallet built.";

/// ⭐ Story 21.21: the two classes of `list`, apart. Settled is what this wallet's scan found at least [`RECEIVE_DEPTH`] blocks below its last scanned block.
pub fn class_totals(settled: &str, settled_notes: usize, arriving: &str, arriving_notes: usize) -> String {
    format!(
        "Settled (found {RECEIVE_DEPTH} or more blocks below the last block scanned): {settled} in {settled_notes} note(s).\nArriving (found fewer than {RECEIVE_DEPTH} blocks below it; spendable, and a reorganisation can still undo it): {arriving} in {arriving_notes} note(s)."
    )
}

/// ⭐ Story 21.21 (T5): the line that goes with the total of `list`: the last block this wallet scanned, and the node that scan read from. `list` asks no node.
pub fn list_rests_on(node: Option<&str>, tip: u64) -> String {
    if tip == 0 {
        return "This wallet's own scan has read no block yet, so this list rests on nothing scanned.".into();
    }
    match node {
        Some(n) => format!("These figures rest on this wallet's own scan, up to block {tip}, of the chain {} served. {NO_WORK_CHECKED}", your_node(n)),
        None => format!("These figures rest on this wallet's own scan, up to block {tip}. This file does not record which node that scan read from. {NO_WORK_CHECKED}"),
    }
}

/// ⭐ Story 21.21: `list`'s line for coins a payment in the outbox spends.
pub fn outbox_not_counted(total: &str, notes: usize) -> String {
    format!(
        "Not counted above: {total} in {notes} note(s) that a payment in your outbox spends. Its change is pending: it returns here once a block holds the payment and a scan finds it. (A refused payment in outbox/refused/ holds its coin too; each is named below.)"
    )
}

/// ⭐ Story 21.21: `list`'s line for dust, kept apart from the balance.
pub fn dust_apart(total: &str, count: usize, fee: &str) -> String {
    format!("Dust, not counted above: {total} in {count} note(s), each worth less than the fee of one payment ({fee}). They are yours and are kept, but no payment can be paid for from one.")
}

/// ⭐ Story 21.21: `list`'s count of the payment files beside the wallet.
pub fn payment_files_beside(pending: usize, archived: usize) -> String {
    format!("Payments waiting in the outbox: {pending}. Archived payments: {archived}.")
}

/// ⭐ Story 21.21: `send` built a payment that spends two notes together.
pub fn two_notes_together(wire_len: usize) -> String {
    format!("No single note covers this payment, so it spends two notes together ({wire_len} bytes).")
}

/// ⭐ Story 21.21 (T22, DW-1917): what `send` says of the fee and the owed amount once a node has taken the payment. The fee and the owed amount are in the
/// bytes; they reach the city only when a block holds the payment, and the node's answer is that node's word, so the sentence says neither is routed yet.
pub fn fee_and_owed(host: &str, fee: &str, owed: &str, wire_len: usize) -> String {
    format!(
        "Fee {fee} and {owed} owed to the city, in a payment of {wire_len} bytes: they reach the city only when a block holds the payment, and {} has only said it holds the bytes.",
        your_node(host)
    )
}
