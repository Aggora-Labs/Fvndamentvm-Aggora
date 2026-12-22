// Copyright 2026. The AggoraCoin Project
//
// Story 15.2 (DW-107, the founder 2026-11-06): **a pruned node drops the coinbase prefix (`pow_data`) below the rewind floor.** The pruned record (Story 6.4)
// keeps a 155 B stripped header (every field but `pow_data`, in its place `H(pow_data)`, Story 15.1) and the header hash is recomputed from it.
// A header below the floor is no longer served (it cannot be re-proved without its bytes): `pruned below F`, first, never an empty stream.
// The default (archive) node is unchanged. These tests reuse Story 6.4's `Rig` and host helpers and never name a rewind number: the floor is
// `rewind_floor()` / `pruning_floor()`.
use std::collections::HashSet;

use tari_comms::protocol::rpc::RpcStatusCode;
use tari_transaction_components::tari_proof_of_work::PowData;

use super::{
    story_6_4_pruning::{empty_chain, feed, fresh_state, payment_chain, pruning_host, PrunePeer, Rig, FLOOR_AT_TIP, TIP},
    *,
};
use crate::{
    base_node::sync::agc_sync::{AgcSyncError, AgcSyncPeer, AgcSyncService},
    blocks::agc_block::pruned::{
        is_pruned_record,
        prune_block_bytes,
        PrunedBlock,
        PrunedError,
        PrunedHeader,
        PRUNED_HEADER_BYTES,
        PRUNED_MAGIC,
    },
    chain_storage::{
        agc_block_store::{Kept, KeptBlockStore},
        agc_selector::{kept_checked, prune_kept_blocks, Pruner},
        chain_model_driver::ChainModelDriver,
    },
    proto::base_node::{AgcSyncBlocksRequest, AgcSyncHeadersRequest},
};

/// Pseudo-random, non-repeating-window bytes (a counter through a mixer), so no 8-byte window of one length recurs in another place.
fn noise(len: usize, salt: u64) -> Vec<u8> {
    let mut x = salt.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// A block of the fixture with `pow_data` of `len` bytes (the body, hence `body_root`, is untouched: the record check does not read `pow_data`).
fn with_pow_data(i: usize, len: usize) -> AgcBlock {
    let mut b = payment_chain()[i].clone();
    b.header.pow.pow_data = PowData::try_from(noise(len, len as u64 + 1)).unwrap();
    b
}

fn windows8(bytes: &[u8]) -> HashSet<[u8; 8]> {
    bytes.windows(8).map(|w| w.try_into().unwrap()).collect()
}

const SIZES: [usize; 5] = [0, 1, 1_752, 31_000, 65_535];

/// (a) The record is the block's NAME without its prefix: it hashes to the block's hash, holds no `pow_data` byte, has the current magic (version 6 since Story 24.7a, D-904; it was 5), and is
/// exactly as long whatever the length of the `pow_data` it replaced.
#[test]
fn story_15_2_the_record_is_the_blocks_name_without_its_prefix() {
    let mut lens = HashSet::new();
    for len in SIZES {
        for i in [0usize, 39] {
            // height 1 (empty body) and height 40 (two payments)
            let b = with_pow_data(i, len);
            let full = b.to_bytes().unwrap();
            let record = prune_block_bytes(NET, &full).unwrap();
            assert_eq!(&record[..8], &PRUNED_MAGIC);
            assert_eq!(PRUNED_MAGIC[7], 6, "Story 24.7a (D-904) moved the record to version 6: the statement keeps the length its flag says");
            let (stripped, rest) = PrunedBlock::decode_header(&record).unwrap();
            assert_eq!(record.len() - rest.len(), 8 + PRUNED_HEADER_BYTES);
            assert_eq!(stripped.encode().len(), PRUNED_HEADER_BYTES, "155 B, fixed");
            assert_eq!(stripped.hash_for_network(NET), b.header.hash_for_network(NET), "len {len}, block {i}");
            if len >= 8 {
                let in_record = windows8(&record);
                let pow = noise(len, len as u64 + 1);
                assert!(pow.windows(8).all(|w| !in_record.contains(<&[u8; 8]>::try_from(w).unwrap())), "pow_data bytes appear in the record");
            }
            // The formula: the saving is the whole header's bytes less the stripped one's, whatever the length.
            let full_header = borsh::to_vec(&b.header).unwrap().len();
            assert_eq!(full_header, 127 + len);
            if i == 39 {
                lens.insert(record.len());
            }
        }
    }
    assert_eq!(lens.len(), 1, "the record is the same size for empty, typical and maximal pow_data: {lens:?}");
    // The mining hash has ONE definition: the parts function and the method agree.
    let h = &payment_chain()[0].header;
    assert_eq!(
        h.mining_hash_for_network(NET),
        AgcBlockHeader::mining_hash_of_parts(NET, h.version, h.height, &h.prev_hash, h.timestamp, &h.note_root, &h.body_root)
    );
}

/// (b) Linked across the floor: the whole header at h+1 names the hash recomputed from the pruned record at h, and the record's body root passes.
#[test]
fn story_15_2_a_pruned_header_links_to_the_whole_one_above_it() {
    let mut r = Rig::new(true);
    r.replay(TIP);
    let floor = r.floor();
    assert_eq!(floor, FLOOR_AT_TIP);
    for h in (floor - 3)..=(floor + 2) {
        let kept = r.kept(h);
        assert_eq!(matches!(kept, Kept::Pruned(_)), h < floor, "height {h}");
        let here = r.s.hash_of_kept(&kept).expect("a hash");
        let above = &payment_chain()[h as usize].header; // height h+1
        assert_eq!(above.prev_hash, here, "prev_hash of {} is the hash of {h}", h + 1);
        if let Kept::Pruned(rec) = &kept {
            PrunedBlock::from_bytes(rec).unwrap().check_body_root(NET).unwrap();
        }
    }
}

/// (c) The floor is the only line: moving it by one moves exactly one block; and the pruning code names no number.
#[test]
fn story_15_2_the_floor_is_the_only_line() {
    for f in [29u64, 30, 31] {
        let mut r = Rig::new(true);
        r.replay(60); // the real floor is 0 here: nothing is pruned
        assert_eq!(r.floor(), 0);
        assert!((1..=60).all(|h| matches!(r.kept(h), Kept::Full(_))));
        r.s.hooks.rewind_floor_override = Some(f);
        assert_eq!(r.floor(), f);
        let mut pruner = Pruner::new(true);
        prune_kept_blocks(&mut r.store, &r.s, &mut pruner);
        for h in 1..=60 {
            match (h < f, r.kept(h)) {
                (true, Kept::Pruned(rec)) => assert!(is_pruned_record(&rec), "f {f}: {h}"),
                (false, Kept::Full(_)) => {},
                (below, other) => panic!("f {f}: height {h} (below: {below}) is {other:?}"),
            }
        }
    }
    let host = include_str!("../../agc_selector.rs");
    let from = host.find("pub(crate) fn prune_kept_blocks").expect("the pruner");
    let body = &host[from..from + host[from..].find("\nfn fault(").expect("end")];
    for banned in ["720", "1440", "1_440", "tip -", "tip_height -", "MAX_REWIND_DEPTH", "ROOT_RETENTION"] {
        assert!(!body.contains(banned), "the pruner must not name {banned}");
    }
    let pruned: String = include_str!("../../../blocks/agc_block/pruned.rs").lines().filter(|l| !l.trim_start().starts_with("//")).collect();
    for banned in ["720", "1440", "MAX_REWIND_DEPTH"] {
        assert!(!pruned.contains(banned), "the record code must not name {banned}");
    }
}

/// (d) A crash never leaves two floors or half a record, on a real directory.
#[test]
fn story_15_2_a_crash_leaves_the_whole_block_or_the_whole_record() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = KeptBlockStore::in_directory(dir.path()).unwrap();
    let s = {
        let mut s = fresh_state(ModelCheck::default());
        for b in payment_chain().iter().take(5) {
            s.apply_block(b).unwrap();
            store.put(b.header.height, &b.to_bytes().unwrap()).unwrap();
        }
        s
    };
    let full = store.get(3).unwrap().unwrap();
    let record = s.prune_block_bytes(&full).unwrap();
    // The record is not written yet: the whole block.
    assert_eq!(kept_checked(&s, &mut store, 3).unwrap(), Kept::Full(full.clone()));
    // Written, and the block's file back (a kill after the rename, before the removal): both exist, the whole block wins.
    store.replace_with_pruned(3, &record).unwrap();
    store.put(3, &full).unwrap();
    assert_eq!(kept_checked(&s, &mut store, 3).unwrap(), Kept::Full(full.clone()), "never a mix");
    // The next prune pass (a fresh pruner, as after a restart) finishes it.
    let mut s = s;
    s.hooks.rewind_floor_override = Some(4);
    prune_kept_blocks(&mut store, &s, &mut Pruner::new(true));
    assert_eq!(kept_checked(&s, &mut store, 3).unwrap(), Kept::Pruned(record.clone()));
    assert_eq!(store.get(3).unwrap(), None);
    assert!(matches!(kept_checked(&s, &mut store, 4).unwrap(), Kept::Full(_)), "the floor itself is kept");
    // A torn record (truncated) names nothing: Absent, never served.
    store.replace_with_pruned(2, &record[..record.len() / 2]).unwrap();
    assert_eq!(kept_checked(&s, &mut store, 2).unwrap(), Kept::Absent);
}

async fn first_item_is_pruned_below<T: std::fmt::Debug>(items: Vec<Result<T, tari_comms::protocol::rpc::RpcStatus>>, floor: u64, what: &str) {
    assert!(!items.is_empty(), "{what}: never an empty stream");
    assert_eq!(items.len(), 1, "{what}: the refusal is the only item");
    let e = items[0].as_ref().err().unwrap_or_else(|| panic!("{what}: an error item"));
    assert_eq!(e.as_status_code(), RpcStatusCode::NotFound, "{what}");
    assert!(e.to_string().contains(&format!("pruned below {floor}")), "{what}: {e:?}");
}

/// (e) Header, block, compact stream and payments below the floor are all `pruned below F` first; at or above it they are served; the requester
/// files `PrunedBelow(F)` and a peer that earns only that is credited with nothing.
#[tokio::test(flavor = "multi_thread")]
async fn story_15_2_every_read_below_the_floor_says_pruned_below_first() {
    let dir = tempfile::tempdir().unwrap();
    let a = pruning_host(dir.path(), true);
    tokio::task::spawn_blocking({
        let a = a.clone();
        move || feed(&a, empty_chain())
    })
    .await
    .unwrap();
    let floor = a.pruning_floor().unwrap().expect("a floor");
    assert_eq!(floor, FLOOR_AT_TIP);
    let peer = PrunePeer::new(&a, false);

    // Headers: below, and straddling.
    for start in [5, floor - 2] {
        let req = peer.mock.request_with_context(Default::default(), AgcSyncHeadersRequest { start_height: start, count: 10 });
        let mut rx = peer.service.sync_agc_headers(req).await.unwrap().into_inner();
        let mut items = Vec::new();
        while let Some(i) = rx.recv().await {
            items.push(i);
        }
        first_item_is_pruned_below(items, floor, "headers").await;
    }
    // The driver: a pruned height gives no header, no block.
    assert_eq!(a.header_bytes_at(floor - 1).unwrap(), None);
    assert_eq!(a.block_bytes_at(floor - 1).unwrap(), None);
    assert!(a.header_bytes_at(floor).unwrap().is_some(), "the floor itself is whole");
    // Blocks and the compact stream.
    first_item_is_pruned_below(peer.blocks_stream(5, 10).await, floor, "blocks").await;
    let req = peer.mock.request_with_context(Default::default(), AgcSyncBlocksRequest { start_height: 5, count: 10 });
    let mut rx = peer.service.sync_agc_blocks_compact(req).await.unwrap().into_inner();
    let mut items = Vec::new();
    while let Some(i) = rx.recv().await {
        items.push(i);
    }
    first_item_is_pruned_below(items, floor, "compact").await;
    // Payments of a block below the floor.
    let hash = a.hash_at(7).unwrap().unwrap();
    let ask = crate::agc_service::relay::FetchByShortIds { nonce: 0, short_ids: vec![[9; 8]] };
    let msg = crate::proto::base_node::AgcFetchPaymentsRequest { height: 7, request: ask.to_bytes().unwrap(), block_hash: hash.to_vec() };
    let e = peer.service.fetch_agc_payments(peer.mock.request_with_context(Default::default(), msg)).await.unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotFound);
    assert!(e.to_string().contains(&format!("pruned below {floor}")), "{e:?}");
    // At and above the floor: served.
    let headers = peer.headers(floor, 5).await.unwrap();
    assert_eq!(headers.len(), 5);
    assert_eq!(peer.blocks_stream(floor, 3).await.len(), 3);
    // The requester: typed refusal, no ban class, and the peer is not credited.
    let e = peer.headers(5, 10).await.unwrap_err();
    assert!(matches!(&e, AgcSyncError::PrunedBelow(f) if *f == floor), "{e:?}");
    assert_eq!(crate::agc_service::ban_policy::FaultClass::of_sync_error(&e), None);
    let b = tempfile::tempdir().unwrap();
    let requester = pruning_host(b.path(), false);
    let e = crate::base_node::sync::agc_sync::AgcSynchronizer::new(requester.clone())
        .sync_with_claim(&peer, peer.tip_claim().await.unwrap())
        .await
        .expect_err("a pruned peer alone cannot be synced from");
    assert!(e.is_pruned_refusal(), "{e:?}");
    assert_eq!(requester.tip().unwrap().unwrap().height, 0, "nothing was taken, nothing credited");
}

/// (h) The archive node is unchanged: with pruning off every kept file is the block's own bytes, there is no floor and no record.
#[test]
fn story_15_2_the_archive_node_keeps_every_file_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let host = pruning_host(dir.path(), false);
    feed(&host, empty_chain());
    assert_eq!(host.pruning_floor().unwrap(), None);
    let store = KeptBlockStore::in_directory(KeptBlockStore::dir_in(dir.path())).unwrap();
    for (i, bytes) in empty_chain().iter().enumerate() {
        let h = i as u64 + 1;
        assert_eq!(store.get(h).unwrap().as_ref(), Some(bytes), "height {h}: the file is the block's bytes");
        assert_eq!(AgcBlock::from_bytes(bytes).unwrap().to_bytes().unwrap(), *bytes);
    }
    assert!(!store.has_pruned_records().unwrap());
    assert!(host.header_bytes_at(1).unwrap().is_some(), "an archive serves every header");
}

/// (i) Old and damaged records: never a panic, never a hash accepted.
#[test]
fn story_15_2_old_and_damaged_records_are_never_misread() {
    let b = with_pow_data(39, 1_752);
    let want = b.header.hash_for_network(NET);
    let s = fresh_state(ModelCheck::default());
    let record = prune_block_bytes(NET, &b.to_bytes().unwrap()).unwrap();
    assert_eq!(s.hash_of_kept(&Kept::Pruned(record.clone())), Some(want));
    // Version 4 (the old magic) and every older one: not a pruned record.
    for v in 1u8..=4 {
        let mut old = record.clone();
        old[7] = v;
        assert!(!is_pruned_record(&old));
        assert!(matches!(PrunedBlock::from_bytes(&old), Err(PrunedError::NotPruned)));
        assert_eq!(s.hash_of_kept(&Kept::Pruned(old)), None, "version {v}");
    }
    // One flipped bit in each byte of the stripped header names another block (or none); never the chain's.
    for at in 8..8 + PRUNED_HEADER_BYTES {
        let mut bad = record.clone();
        bad[at] ^= 1;
        assert_ne!(s.hash_of_kept(&Kept::Pruned(bad)), Some(want), "byte {at}");
    }
    // Truncated headers and records: errors, not panics.
    for n in [0usize, 7, 8, 9, 8 + PRUNED_HEADER_BYTES - 1] {
        assert!(PrunedBlock::from_bytes(&record[..n]).is_err(), "{n}");
        assert_eq!(s.hash_of_kept(&Kept::Pruned(record[..n].to_vec())), None);
    }
    assert!(PrunedHeader::decode(&record[8..8 + PRUNED_HEADER_BYTES - 1]).is_err());
    assert_eq!(s.header_bytes_of_kept(&Kept::Pruned(record)), None, "a record never gives a header");
}

/// (j) Start-up: a host that pruned, restarted with pruning on, reads its version-5 records, does not rewind and does not refuse.
#[test]
fn story_15_2_a_restart_with_pruned_records_neither_rewinds_nor_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let before = {
        let on = pruning_host(dir.path(), true);
        feed(&on, &empty_chain()[..(TIP - 70) as usize]);
        (on.tip().unwrap().unwrap(), on.pruning_floor().unwrap().expect("a floor"))
    };
    let again = pruning_host(dir.path(), true);
    assert_eq!(again.tip().unwrap().unwrap(), before.0, "no rewind");
    assert_eq!(again.pruning_floor().unwrap(), Some(before.1));
    assert!(again.block_bytes_at(before.1).unwrap().is_some());
    assert_eq!(again.block_bytes_at(before.1 - 1).unwrap(), None);
    // Ten more blocks are accepted on top of the reopened pruned store.
    feed(&again, &empty_chain()[(TIP - 70) as usize..(TIP - 60) as usize]);
}

/// T6: the disk a pruned block saves, MEASURED on a real directory at the P2Pool medians of the DW-107 brief (outputs in the Monero coinbase:
/// main 43, nano 408, mini 703). The prefix bytes are SIZED, not parsed: `pow_data` is the real fixture's length plus 44 B an extra output
/// (`MAX_MONERO_COINBASE_PREFIX_SIZE` is `52 + 1,000 x 44`). Run `-- --nocapture` for the table.
#[test]
fn story_15_2_measure_disk_saved_per_pruned_block() {
    let real = {
        let mut s = fresh_state(ModelCheck::default());
        let b = build(&mut s, Build::new(Vec::new(), 10));
        b.header.pow.pow_data.len()
    };
    let (per_year_120, per_year_60) = (365u64 * 86_400 / 120, 365u64 * 86_400 / 60);
    println!("| outputs | pow_data B | whole block file B | pruned record B | saved B/block | saved per 1,000 blocks | GB/year at 120 s | GB/year at 60 s |");
    println!("|---|---|---|---|---|---|---|---|");
    let rows: [(&str, usize); 4] = [("live regtest fixture (real prefix)", 0), ("main 43", 43), ("nano 408", 408), ("mini 703", 703)];
    let mut last = 0;
    for (name, outputs) in rows {
        let len = real + 44 * outputs;
        let dir = tempfile::tempdir().unwrap();
        let mut store = KeptBlockStore::in_directory(dir.path()).unwrap();
        let (mut whole, mut pruned) = (0u64, 0u64);
        for h in 1..=1_000u64 {
            let mut b = with_pow_data(0, len);
            b.header.height = h;
            let bytes = b.to_bytes().unwrap();
            store.put(h, &bytes).unwrap();
            whole += std::fs::metadata(dir.path().join(format!("{h:020}.agcblock"))).unwrap().len();
            let record = prune_block_bytes(NET, &bytes).unwrap();
            store.replace_with_pruned(h, &record).unwrap();
            pruned += std::fs::metadata(dir.path().join(format!("{h:020}.agcpruned"))).unwrap().len();
            assert!(!dir.path().join(format!("{h:020}.agcblock")).exists());
        }
        let saved = (whole - pruned) / 1_000;
        // Empty body: the whole file is the 127 B + `pow_data` header and 8 B of lists/count/coinbase; the record is magic + 155 B instead.
        assert_eq!(saved as usize + 36, len, "the saving is `pow_data` less the 32 B digest, less the 8 B magic, plus the 4 B length prefix");
        assert!(saved >= last, "more outputs, more saved");
        last = saved;
        println!(
            "| {name} | {len} | {} | {} | {saved} | {} | {:.2} | {:.2} |",
            whole / 1_000,
            pruned / 1_000,
            whole - pruned,
            (saved * per_year_120) as f64 / 1e9,
            (saved * per_year_60) as f64 / 1e9
        );
    }
    println!("real fixture pow_data = {real} B");
}
