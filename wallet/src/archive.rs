//! Story 16.6 (D-803 2a): **the archive.** A payment that is decided (included, or superseded: Story 21.9, by the wallet's own scan) is never deleted:
//! the payment file moves here, beside the
//! outbox, and a small JSON record beside it keeps what the node said and the evidence it served, so a later wallet that verifies headers needs no new RPC (a whole header only: the stripped one of a pruning node, Story 21.8, has no `pow_data`).
//! Since Story 21.9 the record also keeps `scan`, what the wallet's own scan recorded and what the move rested on.
//!
//! ```text
//! <wallet dir>/outbox/<16 hex>.agcpay      a payment waiting to be mined (Story 3.7)
//! <wallet dir>/archive/<16 hex>.agcpay     the same bytes, once the wallet's scan recorded where they went
//! <wallet dir>/archive/<16 hex>.json       that record, and the node's answer(s) and evidence, verbatim
//! ```
//!
//! ⭐ **Story 22.14 (D-836, L16): sealed.** The payment files are sealed under the wallet's key (`seal`), and so is each record; the file name is a keyed hash
//! (`seal::keyed_name`), not the first bytes of the sha256 of the payment. A payment file is MOVED here as it is (its own name, its own sealed bytes); a record
//! is written sealed when a key is given. A plain file from before is read as it is and never rewritten.
//!
//! Nothing in this crate deletes from the archive. A user who wants it gone removes the directory by hand (`docs/wallet/wallet-ux.md` section 6.4); the wallet
//! file's seed restores the keys, never this directory, so a restore onto another device has no archive and says so.
use crate::evidence::{Evidence, Listed};
use crate::inclusion::Fact;
use crate::grpc::SpentBy;
use crate::submit::{EvidenceState, Inclusion, NodeClaim, PendingIs, Scanned};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The extension of an archived payment.
pub const ARCHIVE_EXTENSION: &str = "agcpay";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// ⭐ **Story 21.11: the record's format.** 1 before the story (the evidence's id lists whole, the claim without the node's `spent_by`, `pending_is`,
/// `conflict_seen` and `safe_depth`); 2 since. A record without `format` is 1. An old record still reads, and a field it does not hold reads as UNKNOWN
/// ([`said`]), never as the value a node would have said ("false", "not asked").
pub const RECORD_FORMAT: u64 = 2;

/// ⭐ **Story 21.11: the bound on one record, in bytes of its JSON text (512 KiB).** Why this figure: a record holds one claim per node asked (a handful), each
/// with a 155 to a few hundred byte header, 160 B of list roots and at most [`IDS_INLINE_BYTES`] of ids per list in hex, so an honest record is far below
/// it; before the cut an evidence's id lists alone could reach [`crate::evidence::MAX_IDS`] ids a list (several MB a claim). A record over the bound is
/// REFUSED at write by name ([`record_too_large`]), never truncated silently.
pub const MAX_RECORD_BYTES: usize = 512 * 1024;

/// ⭐ **Story 21.11: the most id bytes of one list kept whole (16 KiB, 512 ids).** A block with more ids than this keeps, instead of the list, its count, the
/// sha256 of the whole list and [`IDS_WINDOW`] ids each side of the payment's position (`"ids": "windowed"`).
pub const IDS_INLINE_BYTES: usize = 16 * 1024;
/// Ids kept each side of the payment's position in a windowed list.
pub const IDS_WINDOW: usize = 16;

/// The error text of a record over [`MAX_RECORD_BYTES`].
pub fn record_too_large(size: usize) -> String {
    format!("the archive record is {size} bytes, over the {MAX_RECORD_BYTES} an archive record may hold (Story 21.11); nothing was written and the payment stays where it is")
}

fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(b))
}

/// One id list as the record keeps it: whole when it fits [`IDS_INLINE_BYTES`], else its count, its sha256 and a window around `position`.
fn ids_json(ids: &[u8], position: usize) -> Value {
    if ids.len() <= IDS_INLINE_BYTES {
        return json!({ "ids": "whole", "count": ids.len() / 32, "hex": hex(ids) });
    }
    let count = ids.len() / 32;
    let from = position.saturating_sub(IDS_WINDOW).min(count);
    let to = position.saturating_add(IDS_WINDOW + 1).min(count);
    json!({ "ids": "windowed", "count": count, "sha256": sha256_hex(ids), "window_from": from, "window_hex": hex(&ids[from * 32..to * 32]) })
}

/// The evidence as the record keeps it. ⭐ Story 21.11: the id lists are kept whole only up to [`IDS_INLINE_BYTES`] each; a longer one is cut to its count, the
/// sha256 of the whole list and a window of ids around the position (`payment_ids_cut`, `two_input_ids_cut`). **What a check can no longer do after the cut:**
/// recompute the block's `body_root` from the ids (it needs every id), so a receipt (Story 21.26b) cannot be made from a cut record (it is refused by name: it
/// "holds no evidence"). **What it still can:** show the header and the block hash, the position, the list roots, the coinbase, that the payment's id is in the
/// window at that position, and that a list fetched again from a node hashes to the sha256 kept here.
pub fn evidence_json(e: &Evidence) -> Value {
    let position = e.position as usize;
    let mut v = json!({
        "block_hash": hex(&e.block_hash),
        "header": hex(&e.header),
        "coinbase": hex(&e.coinbase),
        "list_roots": hex(&e.list_roots),
        "position": e.position,
        "listed": match e.listed { Listed::OneInput => "one_input", Listed::TwoInput => "two_input", Listed::NotInBlock => "not_in_block" },
    });
    for (key, cut_key, ids, mine) in [
        ("payment_ids", "payment_ids_cut", &e.payment_ids, e.listed == Listed::OneInput),
        ("two_input_ids", "two_input_ids_cut", &e.two_input_ids, e.listed == Listed::TwoInput),
    ] {
        if ids.len() <= IDS_INLINE_BYTES {
            v[key] = json!(hex(ids));
        } else {
            // The window is centred on the payment only in the list it is in; the other list keeps its count and sha256 and an EMPTY window (position `count`).
            v[cut_key] = ids_json(ids, if mine { position } else { usize::MAX });
        }
    }
    v
}

/// ⭐ Story 21.11: a field a node said, as the record keeps it: the value, the node that said it and the tip height it said it at.
fn said_json(value: Value, c: &NodeClaim) -> Value {
    json!({ "value": value, "node": c.node, "at_height": c.tip_height })
}

/// ⭐ Story 21.11: what a claim's record holds of one field of the node's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// The value as the node sent it (`spent_by`: `not_asked`, `this`, `other`, `unknown`; `pending_is`: `not_asked`, `this`, `other`; `conflict_seen`: a boolean;
    /// `safe_depth`: a number), as text.
    pub value: String,
    /// The node that said it.
    pub node: String,
    /// The tip height of the node's answer.
    pub at_height: Option<u64>,
}

/// ⭐ **Story 21.11: one of the four fields (`spent_by`, `pending_is`, `conflict_seen`, `safe_depth`) of claim `index` of a record, or `None` for UNKNOWN**: a record
/// of format 1 does not hold it, and a field the node did not send is not a node's "false". Never read an absent field as a value.
pub fn said(record: &Value, index: usize, field: &str) -> Option<Said> {
    let f = &record["claims"][index][field];
    let value = match &f["value"] {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    Some(Said { value, node: f["node"].as_str().unwrap_or_default().to_string(), at_height: f["at_height"].as_u64() })
}

/// One claim as the record keeps it: what the node said, in its own terms, and what this wallet did and did not check of it.
pub fn claim_json(c: &NodeClaim) -> Value {
    let (state, detail, evidence) = match &c.evidence {
        EvidenceState::NotOffered => ("not_offered", Value::Null, Value::Null),
        EvidenceState::Missing => ("missing", Value::Null, Value::Null),
        EvidenceState::Failed(why) => ("failed", json!(why), Value::Null),
        EvidenceState::Consistent(e, checked) => (
            "consistent",
            json!({
                "payment_placed": checked.payment_placed,
                "body_root_matches_header": checked.body_root_matches_header,
                "block_hash_matches_header": checked.block_hash_matches_header,
                "height": checked.height,
                "not_checked": "proof of work: a node that fabricates the header too passes every check here (D-803 section 3)",
            }),
            evidence_json(e),
        ),
    };
    json!({
        "node": c.node,
        "spent_by": said_json(json!(match c.spent_by { SpentBy::NotAsked => "not_asked", SpentBy::This => "this", SpentBy::Other => "other", SpentBy::Unknown => "unknown" }), c),
        "pending_is": said_json(json!(match c.pending_is { PendingIs::NotAsked => "not_asked", PendingIs::This => "this", PendingIs::Other => "other" }), c),
        "conflict_seen": said_json(json!(c.conflict_seen), c),
        "safe_depth": said_json(json!(c.safe_depth), c),
        "said": match c.inclusion { Inclusion::NotYet => "not_yet", Inclusion::Included => "included", Inclusion::Superseded => "superseded" },
        "pending": c.pending,
        "height": c.height,
        "tip_height": c.tip_height,
        "needed_depth": c.needed_depth,
        "scanned_tip": c.scanned_tip,
        "block_hash": c.block_hash.map(|h| hex(&h)),
        "evidence_state": state,
        "evidence_checks": detail,
        "evidence": evidence,
    })
}

/// Story 21.9: what the wallet's own scan recorded, as the archive keeps it.
fn scan_json(s: &Scanned) -> Value {
    json!({
        "record": match s.record.fact { Fact::Included { .. } => "included", Fact::Superseded => "superseded" },
        "height": s.record.height,
        "first_leaf": match s.record.fact { Fact::Included { first_leaf } => Some(first_leaf), Fact::Superseded => None },
        "block_hash": hex(&s.record.block_hash),
        "served_by": s.record.served_by,
        "scanned_tip": s.tip,
        "depth": s.depth(),
        "needed_depth": s.needed_depth,
    })
}

/// The archive name of a payment: the outbox's own (the first 8 bytes of the sha256 of its bytes), so the same payment is always the same file and two
/// different payments never share a name.
pub fn archive_file(dir: &Path, wire: &[u8]) -> PathBuf {
    crate::route::outbox_file(dir, wire)
}

/// [`file_with_record`] with no record of the scan's own.
pub fn file_into(path: &Path, wire: &[u8], dir: &Path, outcome: &str, claims: &[NodeClaim], key: Option<&crate::seal::LocalKey>) -> Result<PathBuf, String> {
    file_with_record(path, wire, dir, outcome, claims, None, key)
}

/// Moves the payment at `path` into `dir` with a record of `claims` and of what the wallet's scan recorded (`scan`), in the crash-safe order: the record
/// first (atomically), then the move. A crash between the two leaves the payment in the outbox, where the next check finds and archives it; it never
/// leaves a payment nowhere.
///
/// ⭐ Story 22.14: with `Some(key)` the record is SEALED and the payment file is moved under its own name (it is already sealed; its bytes are never rewritten);
/// with `None` it behaves as before the story (the sha name, a plain record).
pub fn file_with_record(path: &Path, wire: &[u8], dir: &Path, outcome: &str, claims: &[NodeClaim], scan: Option<&Scanned>, key: Option<&crate::seal::LocalKey>) -> Result<PathBuf, String> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let io = |what: &Path, e: std::io::Error| format!("{}: {e}", what.display());
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| io(dir, e))?;
    let target = match (key, path.file_name()) {
        (Some(_), Some(name)) => dir.join(name),
        _ => archive_file(dir, wire),
    };
    let record = target.with_extension("json");
    let body = record_body(wire, outcome, claims, scan)?;
    let text = serde_json::to_string_pretty(&body).expect("a record serialises");
    let tmp = dir.join(format!(".{}.{}.tmp", target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), std::process::id()));
    let written = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        match key {
            Some(k) => f.write_all(&k.seal(text.as_bytes()))?,
            None => f.write_all(text.as_bytes())?,
        }
        f.sync_all()?;
        // NEVER overwrite a record: an earlier node's recorded word is evidence. A hard link fails if the name is taken, so the next number is tried.
        let stem = record.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        for n in 0u32.. {
            let name = if n == 0 { record.clone() } else { dir.join(format!("{stem}.{n}.json")) };
            match std::fs::hard_link(&tmp, &name) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        std::fs::remove_file(&tmp)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(io(&record, e));
    }
    // The move. A file already gone (a concurrent check moved it) is the answer we wanted.
    match std::fs::rename(path, &target) {
        Ok(()) => {},
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && target.exists() => {},
        Err(e) => return Err(io(path, e)),
    }
    Ok(target)
}

/// ⭐ Story 21.11: the record's JSON for `wire`, or the refusal by name when it is over [`MAX_RECORD_BYTES`] (checked on the text that would be written).
pub fn record_body(wire: &[u8], outcome: &str, claims: &[NodeClaim], scan: Option<&Scanned>) -> Result<Value, String> {
    let body = json!({
        "format": RECORD_FORMAT,
        // ⭐ Story 22.14: the payment's id in the wallet's store (`route::payment_name`), so a receipt finds its evidence though the file is named by a keyed hash.
        "payment": crate::route::payment_name(wire),
        "outcome": outcome,
        "words": "`scan` is what this wallet's own scan recorded; `claims` are what the node(s) said, each with `spent_by`, `pending_is`, `conflict_seen` and `safe_depth` as the node sent them, the node and the tip height. A field a record of format 1 lacks is UNKNOWN, not a node's 'false'. No proof of work was checked (D-803)",
        "scan": scan.map(scan_json),
        "claims": claims.iter().map(claim_json).collect::<Vec<_>>(),
    });
    let size = serde_json::to_string_pretty(&body).expect("a record serialises").len();
    if size > MAX_RECORD_BYTES {
        return Err(record_too_large(size));
    }
    Ok(body)
}

/// An archived payment, as listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archived {
    pub path: PathBuf,
    /// `included` or `superseded`, as the record says; empty when there is no readable record.
    pub outcome: String,
    /// The block the wallet's scan recorded; for a record from before Story 21.9, the block the first node named, when it has one.
    pub height: Option<u64>,
    /// ⭐ Story 22.14: why the record was not read, when it is sealed and was not opened (no key, or it does not open).
    pub note: Option<String>,
}

/// Every archived payment in `dir`, in file-name order. A missing directory is an empty archive; an unreadable record is listed with no outcome rather than hidden.
/// ⭐ Story 22.14: a sealed record is read through `key`; with `None` it is listed with no outcome and the note [`crate::words::SEALED_RECORD_NEEDS_UNLOCK`]; one
/// that does not open is listed with no outcome and [`crate::words::seal_tampered`]. A plain record is read as it is.
pub fn list(dir: &Path, key: Option<&crate::seal::LocalKey>) -> Result<Vec<Archived>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.extension().is_some_and(|x| x == ARCHIVE_EXTENSION) {
            let record_path = path.with_extension("json");
            let mut note = None;
            let record: Option<Value> = std::fs::read(&record_path).ok().and_then(|bytes| {
                let text = if crate::seal::is_sealed(&bytes) {
                    match key {
                        None => {
                            note = Some(crate::words::SEALED_RECORD_NEEDS_UNLOCK.to_string());
                            return None;
                        },
                        Some(k) => match k.open(&bytes) {
                            Ok(t) => t,
                            Err(_) => {
                                note = Some(crate::words::seal_tampered(&record_path));
                                return None;
                            },
                        },
                    }
                } else {
                    bytes
                };
                serde_json::from_slice(&text).ok()
            });
            let outcome = record.as_ref().and_then(|r| r["outcome"].as_str()).unwrap_or_default().to_string();
            let height = record.as_ref().and_then(|r| r["scan"]["height"].as_u64().or_else(|| r["claims"][0]["height"].as_u64()));
            out.push(Archived { path, outcome, height, note });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence(ids: usize) -> Evidence {
        Evidence {
            block_hash: [7; 32],
            header: vec![1; 155],
            payment_ids: (0..ids).flat_map(|i| [i as u8; 32]).collect(),
            two_input_ids: vec![],
            coinbase: vec![],
            list_roots: vec![2; 160],
            position: 3,
            listed: Listed::OneInput,
        }
    }

    fn claim(node: &str) -> NodeClaim {
        NodeClaim {
            node: node.into(),
            pending: true,
            pending_is: PendingIs::Other,
            conflict_seen: true,
            spent_by: SpentBy::Unknown,
            tip_height: Some(1_234),
            safe_depth: Some(1_440),
            ..NodeClaim::bare(Inclusion::NotYet)
        }
    }

    /// Story 21.11: the record keeps the node's four fields, each with the node and the height; a record of format 1 reads them as UNKNOWN.
    #[test]
    fn story_21_11_the_record_keeps_the_four_fields_and_reads_an_old_record_as_unknown() {
        let body = record_body(b"wire", "included", &[claim("a:1")], None).unwrap();
        assert_eq!(body["format"], RECORD_FORMAT);
        let s = |f| said(&body, 0, f).unwrap_or_else(|| panic!("{f} kept"));
        assert_eq!((s("spent_by").value.as_str(), s("pending_is").value.as_str(), s("conflict_seen").value.as_str(), s("safe_depth").value.as_str()), ("unknown", "other", "true", "1440"));
        assert_eq!((s("spent_by").node.as_str(), s("spent_by").at_height), ("a:1", Some(1_234)));
        // The same record as format 1 wrote it: no such fields.
        let mut old = body.clone();
        old["format"] = json!(1);
        for f in ["spent_by", "pending_is", "conflict_seen", "safe_depth"] {
            old["claims"][0].as_object_mut().unwrap().remove(f);
            assert_eq!(said(&old, 0, f), None, "{f}: unknown, never a node's false");
        }
        // A claim with no node's word (`safe_depth: None`) is unknown too, not 0.
        let bare = record_body(b"wire", "included", &[NodeClaim::bare(Inclusion::NotYet)], None).unwrap();
        assert_eq!(said(&bare, 0, "safe_depth"), None);
    }

    /// Story 21.11: a record over the bound is refused by name; one at exactly the bound is written.
    #[test]
    fn story_21_11_the_size_bound_refuses_an_over_large_record_and_passes_an_exact_one() {
        // `outcome` is written once, as ASCII: each character of it is one byte of the text.
        let size_of = |pad: usize| serde_json::to_string_pretty(&record_body(b"wire", &"o".repeat(pad), &[claim("a:1")], None).unwrap_or_else(|_| json!({}))).unwrap().len();
        let base = size_of(0);
        let exact = MAX_RECORD_BYTES - base;
        assert!(record_body(b"wire", &"o".repeat(exact), &[claim("a:1")], None).is_ok(), "a record of exactly {MAX_RECORD_BYTES} bytes passes");
        let err = record_body(b"wire", &"o".repeat(exact + 1), &[claim("a:1")], None).unwrap_err();
        assert!(err.contains("an archive record may hold") && err.contains(&(MAX_RECORD_BYTES + 1).to_string()), "{err}");
    }

    /// Story 21.11: a long id list is cut to its count, its sha256 and a window, and says so; a short one is kept whole; the receipt reader refuses a cut one.
    #[test]
    fn story_21_11_a_long_id_list_is_cut_to_a_window_and_a_short_one_kept_whole() {
        let whole = evidence_json(&evidence(10));
        assert!(whole["payment_ids"].is_string() && whole["payment_ids_cut"].is_null());
        assert!(crate::receipt::evidence_from_json(&whole).is_some());
        let many = IDS_INLINE_BYTES / 32 + 1;
        let cut = evidence_json(&evidence(many));
        assert!(cut["payment_ids"].is_null());
        assert_eq!(cut["payment_ids_cut"]["ids"], "windowed");
        assert_eq!(cut["payment_ids_cut"]["count"], many);
        assert_eq!(cut["payment_ids_cut"]["window_from"], 0);
        assert_eq!(cut["payment_ids_cut"]["window_hex"].as_str().unwrap().len(), 64 * (3 + IDS_WINDOW + 1));
        assert!(crate::receipt::evidence_from_json(&cut).is_none(), "a cut record cannot make a receipt: the body root needs every id");
        // A block at the ceiling is far under the bound once cut.
        let huge = evidence_json(&evidence(crate::evidence::MAX_IDS.min(40_000)));
        assert!(serde_json::to_string(&huge).unwrap().len() < MAX_RECORD_BYTES / 4);
    }
}
