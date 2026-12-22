// Copyright 2026. The AggoraCoin Project
//
// Story 2.6s (D-125 §3.1-§3.3, renegotiating the frozen Intent's item 2): **no Mimblewimble-typed ITEM is left in the non-test code
// of `tari_core` or `tari_node_components`, except an EXHAUSTIVE exemption list kept in this file.**
//
// An item is a type, a field, a function signature, a `use` or a protobuf message that names one of `NEEDLES`; a word in a comment is
// not one. Each exemption is a path, the exact text of the line it allows, a one-line reason and an owner. The test FAILS on
//   * a planted violation (a new line that names a needle and is on no exemption), and
//   * a STALE exemption (one that matches no line any more), so the list can only shrink to the truth.
// It lists only what the compiler will not let go. Only ONE class is occupied today, and a new class is never added here: anything else
// the test finds is DELETED, or it is a HALT to the room (D-125 §3.2):
//   (a) the legacy genesis path behind `aux_chain_id` (owner DW-334 -> Story 1.12). EMPTY classes: (b) the wire/proto types (every
//       Mimblewimble message and conversion was deleted by Story 2.6s, so none is exempt) and (c) the `pre_mine` items (none feeds a
//       no-premine check; Story 2.6s deleted the ones that built Tari's premine outputs).
use std::path::{Path, PathBuf};

/// The Mimblewimble types whose presence in a live item this test refuses.
const NEEDLES: &[&str] = &[
    "TransactionOutput",
    "TransactionInput",
    "TransactionKernel",
    "AggregateBody",
    "RangeProof",
    "CompressedCommitment",
];

/// One allowed item: the file (by suffix from `node/`), the exact text of the (trimmed) line, why, and who owns removing it.
struct Exemption {
    path: &'static str,
    item: &'static str,
    reason: &'static str,
    owner: &'static str,
}

/// Class (a): the legacy genesis path. `aux_chain_id` (`genesis_block.rs`) is derived from the legacy genesis `ChainBlock`, and the
/// merge-mining proof-of-work check uses it (`chain_storage/agc_state/mod.rs`), so it is a genesis-frozen, consensus-live binding
/// parameter (D-24 §3). Re-deriving it from AGC's own genesis is a consensus-visible change that belongs to the spec freeze (D-125 §3.4).
const EXEMPTIONS: &[Exemption] = &[
    Exemption {
        path: "base_layer/core/src/blocks/genesis_block.rs",
        item: "aggregated_body::AggregateBody,",
        reason: "the `use` for the legacy genesis block's empty body, which `aux_chain_id` hashes",
        owner: "DW-334 -> Story 1.12",
    },
    Exemption {
        path: "base_layer/core/src/blocks/genesis_block.rs",
        item: "body: AggregateBody::new_unsorted(vec![], vec![], vec![]),",
        reason: "the legacy genesis block's (empty) body: the input to `aux_chain_id`",
        owner: "DW-334 -> Story 1.12",
    },
    Exemption {
        path: "base_layer/node_components/src/blocks/block.rs",
        item: "use tari_transaction_components::{aggregated_body::AggregateBody, transaction_components::TransactionError};",
        reason: "the `use` for the `Block` type the legacy genesis `ChainBlock` wraps",
        owner: "DW-334 -> Story 1.12",
    },
    Exemption {
        path: "base_layer/node_components/src/blocks/block.rs",
        item: "pub body: AggregateBody,",
        reason: "the `body` field of the `Block` the legacy genesis `ChainBlock` wraps",
        owner: "DW-334 -> Story 1.12",
    },
    Exemption {
        path: "base_layer/node_components/src/blocks/block.rs",
        item: "pub fn new(header: BlockHeader, body: AggregateBody) -> Self {",
        reason: "the constructor the legacy genesis path calls",
        owner: "DW-334 -> Story 1.12",
    },
];

/// The non-test, non-comment lines of `src` that name a needle, as `(1-based line, text)`.
fn hits(path: &str, src: &str) -> Vec<(usize, String)> {
    let proto = path.ends_with(".proto");
    let lines: Vec<&str> = src.lines().collect();
    let mut found = vec![];
    for (n, line) in lines.iter().enumerate() {
        // A test MODULE with a BODY ends the scan (everything after it is test code); a `#[cfg(test)]` on any other item (a `use`, a
        // fn) does not, or a real item below it would hide; nor does an out-of-line `#[cfg(test)] mod tests;` declaration.
        if !proto &&
            line.trim_start().starts_with("#[cfg(test)]") &&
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
        if line.trim_start().starts_with("//") {
            continue;
        }
        if NEEDLES.iter().any(|needle| line.contains(needle)) {
            found.push((n + 1, line.trim().to_string()));
        }
    }
    found
}

/// What the scan reports: lines on no exemption, and exemptions that matched no line. An exemption allows ONE item: a second line
/// with the same text (a new field or `use` copied from the allowed one) is an offender, not a second use of the entry.
fn judge(files: &[(String, String)], exemptions: &[Exemption]) -> (Vec<String>, Vec<String>) {
    let mut used = vec![false; exemptions.len()];
    let mut offenders = vec![];
    for (path, src) in files {
        for (n, text) in hits(path, src) {
            let mut allowed = false;
            for (i, e) in exemptions.iter().enumerate() {
                if !used[i] && path.ends_with(&format!("/{}", e.path)) && text == e.item {
                    used[i] = true;
                    allowed = true;
                    break;
                }
            }
            if !allowed {
                offenders.push(format!("{path}:{n}: {text}"));
            }
        }
    }
    let stale = exemptions
        .iter()
        .zip(&used)
        .filter(|(_, u)| !**u)
        .map(|(e, _)| format!("{} :: {} (owner {})", e.path, e.item, e.owner))
        .collect();
    (offenders, stale)
}

fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() {
            // `tests` directories, and the `src/**/tests/` folders of unit tests, are test code.
            if !matches!(name.as_str(), "target" | "tests" | ".git") {
                source_files(&p, out);
            }
        } else if (name.ends_with(".rs") || name.ends_with(".proto")) && name != "tests.rs" && !name.starts_with("story_") {
            out.push(p);
        }
    }
}

fn read_tree() -> Vec<(String, String)> {
    let node = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = vec![];
    for sub in ["base_layer/core/src", "base_layer/node_components/src"] {
        source_files(&node.join(sub), &mut paths);
    }
    paths
        .iter()
        .map(|p| {
            let full = std::fs::canonicalize(p).unwrap();
            let rel = full.strip_prefix(std::fs::canonicalize(&node).unwrap()).unwrap().to_string_lossy().replace('\\', "/");
            (format!("node/{rel}"), std::fs::read_to_string(p).unwrap())
        })
        .collect()
}

#[test]
fn no_mimblewimble_item_is_left_outside_the_exemption_list() {
    let files = read_tree();
    assert!(files.len() > 100, "the scan must actually have walked both crates ({} files)", files.len());
    let (offenders, stale) = judge(&files, EXEMPTIONS);
    assert!(
        offenders.is_empty(),
        "a Mimblewimble-typed item is live outside the exemption list. Delete it (bounded by the compiler); it is NEVER a new exemption \
         class (D-125 §3.2): {offenders:#?}"
    );
    assert!(stale.is_empty(), "exemptions that match no line (the item was removed or moved; delete the entry): {stale:#?}");
}

/// Every exemption names a reason and an owner, and only the legacy genesis path (class (a)) is exempt.
#[test]
fn every_exemption_has_a_reason_and_an_owner_and_is_class_a() {
    for e in EXEMPTIONS {
        assert!(!e.reason.is_empty() && !e.owner.is_empty(), "{} :: {}", e.path, e.item);
        assert_eq!(e.owner, "DW-334 -> Story 1.12", "{} :: {}: only class (a) is occupied (D-125 §3.2)", e.path, e.item);
        assert!(
            e.path == "base_layer/core/src/blocks/genesis_block.rs" || e.path == "base_layer/node_components/src/blocks/block.rs",
            "{}: class (a) is the genesis file and the `Block` type it wraps",
            e.path
        );
    }
}

#[test]
fn a_planted_violation_fails_and_a_stale_exemption_fails() {
    let ex = [Exemption { path: "core/src/a.rs", item: "pub body: AggregateBody,", reason: "r", owner: "o" }];
    // The allowed line is clean...
    let ok = ("node/core/src/a.rs".to_string(), "pub struct B {\n    pub body: AggregateBody,\n}\n".to_string());
    let (bad, stale) = judge(&[ok.clone()], &ex);
    assert!(bad.is_empty() && stale.is_empty(), "{bad:?} {stale:?}");
    // ...a NEW line naming a needle, in the same file, is a violation...
    let planted = ("node/core/src/a.rs".to_string(), "pub struct B {\n    pub body: AggregateBody,\n    pub k: Vec<TransactionKernel>,\n}\n".to_string());
    let (bad, _) = judge(&[planted], &ex);
    assert_eq!(bad.len(), 1, "{bad:?}");
    // ...so is a SECOND copy of the allowed line in the same file (an exemption is one item, not a pattern)...
    let copied = ("node/core/src/a.rs".to_string(), "pub struct B {\n    pub body: AggregateBody,\n}\npub struct C {\n    pub body: AggregateBody,\n}\n".to_string());
    let (bad, stale) = judge(&[copied], &ex);
    assert_eq!((bad.len(), stale.len()), (1, 0), "{bad:?} {stale:?}");
    // ...so is the allowed line in the WRONG file...
    let wrong = ("node/core/src/b.rs".to_string(), "    pub body: AggregateBody,\n".to_string());
    let (bad, stale) = judge(&[wrong], &ex);
    assert_eq!((bad.len(), stale.len()), (1, 1), "{bad:?} {stale:?}");
    // ...every needle is found, in a .proto message as in a .rs item...
    for needle in NEEDLES {
        let rs = ("node/core/src/c.rs".to_string(), format!("use x::{needle};\n"));
        assert_eq!(judge(&[rs], &[]).0.len(), 1, "{needle}");
        let proto = ("node/core/src/c.proto".to_string(), format!("message M {{ repeated {needle} x = 1; }}\n"));
        assert_eq!(judge(&[proto], &[]).0.len(), 1, "{needle}");
    }
    // ...and an exemption whose item was removed is STALE.
    let gone = ("node/core/src/a.rs".to_string(), "pub struct B {}\n".to_string());
    let (bad, stale) = judge(&[gone], &ex);
    assert!(bad.is_empty());
    assert_eq!(stale.len(), 1, "{stale:?}");
}

#[test]
fn comments_and_test_modules_are_not_items() {
    let src = "// TransactionKernel in a comment\n/// AggregateBody in a doc\n#[cfg(test)]\nmod test {\n    use x::TransactionOutput;\n}\n";
    assert!(judge(&[("node/core/src/d.rs".into(), src.into())], &[]).0.is_empty());
    // An item-level `#[cfg(test)]` (a `use`) does not end the scan: a real item below it is still found.
    let hidden = "#[cfg(test)]\nuse y::z;\npub fn sneaky(_: TransactionInput) {}\n";
    assert_eq!(judge(&[("node/core/src/e.rs".into(), hidden.into())], &[]).0.len(), 1);
    // An out-of-line `#[cfg(test)] mod tests;` declaration is not a test body either.
    let decl = "#[cfg(test)]\nmod tests;\npub fn sneaky(_: RangeProof) {}\n";
    assert_eq!(judge(&[("node/core/src/f.rs".into(), decl.into())], &[]).0.len(), 1);
}
