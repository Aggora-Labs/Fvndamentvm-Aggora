//! T3: lying lengths and counts, deterministically. The 2^26 B block ceiling is not fuzzed by length (a fuzzer's inputs stay small), so the claim "a length or count field
//! cannot size an allocation" is proven HERE, by hand-built inputs whose fields lie (a count of `u32::MAX` after a short body, a schedule length byte past the end, a
//! `pow_data` length of `u32::MAX`, a bincode length of `u64::MAX`), and by a sweep that forces EVERY 1, 2, 4 and 8 byte window of every small seed to all-0xFF and to all-0x00.
//! Every case runs under the guard allocator through the target's own check, and the hand-built ones also assert that the decoder REFUSES.
mod common;
use agc_fuzz_targets::{alloc_guard::guard_installed, checks::*, install_guard_allocator, registry::targets};
use common::*;
use tari_core::blocks::agc_block::{decode_lists, AgcBlock};

install_guard_allocator!();

fn seed(target: &str, name: &str) -> Vec<u8> {
    std::fs::read(crate_dir().join("seeds").join(target).join(name)).unwrap_or_else(|e| panic!("seeds/{target}/{name}: {e}"))
}

fn must_pass(check: fn(&[u8]), data: &[u8], what: &str) {
    assert!(guard_installed());
    if let Err(why) = run(check, data) {
        panic!("{what}: {why}");
    }
}

#[test]
fn a_list_count_of_u32_max_is_refused_before_anything_is_allocated_for_it() {
    // Five lists: the lying count is in list k, the lists before it are empty, a short body follows.
    for k in 0..5usize {
        let mut bytes = vec![0u8; 4 * k];
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 12]);
        assert!(decode_lists(&bytes).is_err(), "list {k}");
        must_pass(check_items_lists, &bytes, &format!("lists, count of u32::MAX in list {k}"));
    }
    // A count whose product with MIN_WIRE overflows a u32 but not a usize, and one that is only one more than the bytes can hold.
    for count in [u32::MAX, 0x8000_0000, 0x0100_0000, 1 << 20, 3] {
        let mut bytes = count.to_le_bytes().to_vec();
        bytes.extend_from_slice(&[0u8; 64]);
        bytes.extend_from_slice(&[0u8; 16]);
        must_pass(check_items_lists, &bytes, &format!("first list count {count}"));
    }
}

#[test]
fn every_count_of_a_block_may_lie_and_none_allocates() {
    // The empty block: header, coinbase, payment count, five list counts, the two-input count (`py` seeds are the empty block's tail: the last 24 bytes are six counts).
    for name in ["rs-block-coinbase-only", "rs-genesis-localnet"] {
        let block = seed("block", name);
        assert!(AgcBlock::from_bytes(&block).is_ok(), "{name} decodes before it is made to lie");
        // The payment count is the 4 bytes before the six counts (24 bytes).
        for k in 0..7usize {
            let at = block.len() - 28 + 4 * k;
            for lie in [u32::MAX, 0x8000_0000, 0x4000_0000, 1 << 24, 1] {
                let mut b = block.clone();
                b[at..at + 4].copy_from_slice(&lie.to_le_bytes());
                assert!(AgcBlock::from_bytes(&b).is_err(), "{name}: count {k} = {lie} must be refused");
                must_pass(check_block, &b, &format!("{name}: count {k} = {lie}"));
                must_pass(check_pruned_block, &b, &format!("{name}: pruned reader, count {k} = {lie}"));
            }
        }
    }
}

#[test]
fn a_pow_data_length_of_u32_max_is_refused() {
    let block = seed("block", "rs-genesis-localnet");
    let (header, _) = AgcBlock::decode_header(&block).expect("genesis header");
    let len = header.pow.pow_data.len() as u32;
    // The borsh header: version u16, height u64, prev_hash 32, timestamp u64, note_root 32, body_root 32, then the proof of work (algorithm byte, then `pow_data` as a u32 length and bytes).
    let at = 2 + 8 + 32 + 8 + 32 + 32 + 1;
    assert_eq!(&block[at..at + 4], &len.to_le_bytes(), "the offset of pow_data's length in the borsh header (found from the decoded header, not assumed)");
    for lie in [u32::MAX, 0x8000_0000, len + 1, 1 << 24] {
        let mut b = block.clone();
        b[at..at + 4].copy_from_slice(&lie.to_le_bytes());
        assert!(AgcBlock::from_bytes(&b).is_err(), "pow_data length {lie} must be refused");
        must_pass(check_block, &b, &format!("pow_data length {lie}"));
    }
}

#[test]
fn a_schedule_length_byte_past_the_end_is_refused() {
    let award = seed("item_award", "rs-award-schedule-4");
    let at = 32 + 4 + 16 + 4 + 32; // code, city, total, expiry, commitment, then the schedule's length byte
    assert_eq!(award[at], 4);
    for lie in [5u8, 16, 17, 100, 255] {
        let mut b = award.clone();
        b[at] = lie;
        must_pass(check_item_award, &b, &format!("schedule length byte {lie}"));
        if lie > 4 {
            assert!(tari_core::blocks::agc_block::decode_message_items::<tari_core::chain_storage::awards::SignedAward>(&[b]).is_err(), "schedule length {lie}");
        }
    }
}

#[test]
fn bincode_lengths_of_u64_max_are_refused() {
    // A fetch request is a u64 nonce, a u64 length, then 8 B salted short ids (Story 4.7, D-815 §2).
    for len in [u64::MAX, u64::MAX / 8, 1 << 40, 1 << 32, 1 << 20, 2] {
        let mut b = 0u64.to_le_bytes().to_vec();
        b.extend_from_slice(&len.to_le_bytes());
        b.extend_from_slice(&[7u8; 64]);
        must_pass(check_relay_fetch, &b, &format!("fetch with id count {len}"));
        assert!(tari_core::agc_service::relay::FetchByShortIds::from_bytes(&b).is_err() || len == 2);
    }
    // The announcement: sweep a u64 lie over every offset of both announcement seeds (below), here the first 8 bytes and the empty message.
    must_pass(check_relay_announce, &[0xFF; 8], "announcement, all-ff");
    must_pass(check_relay_announce, &[], "announcement, empty");
}

#[test]
fn a_checkpoint_signature_count_that_lies_is_refused() {
    let cp = seed("checkpoint", "rs-one-signature");
    // Story 23.5: four is the most a checkpoint carries, so four and five lie over one signer's bytes too.
    for lie in [0u8, 2, 4, 5, 16, 17, 255] {
        let mut b = cp.clone();
        b[40] = lie;
        must_pass(check_checkpoint, &b, &format!("signature count {lie}"));
        assert!(tari_core::consensus::checkpoints::Checkpoint::from_wire(&b).is_err(), "count {lie} over {} bytes", b.len());
    }
}

/// The sweep: every 1, 2, 4 and 8 byte window of every small seed forced to all-0xFF and to all-0x00, through that target's own check.
#[test]
fn forcing_every_window_of_every_small_seed_to_ff_or_zero_never_panics_or_allocates() {
    assert!(guard_installed());
    let mut cases = 0usize;
    let mut failures = Vec::new();
    for t in targets() {
        if t.name == "vk" {
            continue; // 34 KB x 8 widths x 2: covered by the fuzzer; the key is compiled in, not peer-reachable
        }
        for path in read_dir_sorted(&crate_dir().join("seeds").join(t.name)) {
            let data = std::fs::read(&path).unwrap();
            if data.len() > 4096 {
                continue;
            }
            for width in [1usize, 2, 4, 8] {
                for at in 0..data.len().saturating_sub(width - 1) {
                    for fill in [0xFFu8, 0x00] {
                        let mut b = data.clone();
                        b[at..at + width].fill(fill);
                        if b == data {
                            continue;
                        }
                        cases += 1;
                        if let Err(why) = run(t.check, &b) {
                            failures.push(format!("{} {} window {width}@{at} fill {fill:#x}: {why}", t.name, path.file_name().unwrap().to_string_lossy()));
                            if failures.len() > 20 {
                                panic!("{}", failures.join("\n"));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    eprintln!("lying-window sweep: {cases} cases, all clean");
}
