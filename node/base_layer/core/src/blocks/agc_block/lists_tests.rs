// Story 17.20 (D-828, D-829 A6): the golden corpus of version 0 and the tests of the list-set table.
//
// The corpus (`body_root_version_*`) was captured from the code as it stood BEFORE the story (HEAD f65bce30, run unchanged with the old fixed six-root
// fold) and is asserted here against the version-aware code: at version 0 every root and every wire byte is what it was. The table tests (`list_set_*`)
// use the two `#[cfg(test)]` hypothetical sets of `lists.rs` (versions 1001 and 1002); no production switch exists.
use super::*;
use super::super::lists::{self, ListId, SlotState, TEST_OMITS_CANCELS, TEST_RETIRES_TERM, VERSION_0};

/// sha256 of `bytes`, as `0x` hex.
fn sha(bytes: &[u8]) -> String {
    hex(sha2::Sha256::digest(bytes).as_slice())
}

fn plain_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// An empty non-genesis block (a coinbase, no payment, no item), at version 0.
fn empty_block() -> AgcBlock {
    let body = AgcBlockBody { coinbase: Some(CoinbaseOutput::new([0x0C; 32], [0xCB; TAG_FIELD_LEN]).expect("canonical")), ..Default::default() };
    block_at(3, FixedHash::from([0xAA; 32]), [0x05; 32], body)
}

/// A block with items in each of the six lists (the KAT block's), at version 0.
fn one_each_block() -> AgcBlock {
    kat_block()
}

/// `block` re-headed at `version`, its `body_root` recomputed under that version's set.
fn at_version(mut block: AgcBlock, version: u16) -> AgcBlock {
    block.header.version = version;
    block.header.body_root = block.body.body_root_for_network(NET, version).expect("root");
    block
}

// ---- the golden corpus of version 0 (V1, V2) -----------------------------------------------------------------------------------------------

const GOLDEN_EMPTY_ROOT_MAINNET: &str = "0xa769917c9bf2005fc97b17ef7fe66d70c39cf6f82be19e8cd09786ff971c5299";
const GOLDEN_EMPTY_ROOT_TESTNET: &str = "0x601076fd287dba895a67921b583dc0a46fb83154cbc228a538bd5d8737a5dc12";
const GOLDEN_EMPTY_ROOT_LOCALNET: &str = "0x7e13db1dec54d9a81b07256d27e6b14efe2ee7c76cc152744776ee692b018bc7";
const GOLDEN_GENESIS_WIRE_SHA_MAINNET: &str = "0xca11364c3ceb4cf6669ab729d232b7ce098f1d5ccc03d4a05f17c5a208eb5983"; // AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key moved the manifest): it was 0x5f01..; Story 26.10, the Foundation payment moved to the boundary block: it was 0x0f2a..; Story 26.10, the second reading (more known-answer lines): it was 0x0d98..; Story 26.10 (the manifest gained the block order lines): it was 0x639c..; Story 26.9 (the manifest gained the known-answer lines): it was 0xc778..; Story 26.2 (the manifest gained the rule lines): it was 0x47d9..; Story 19.3 (the genesis moved with Story 19.2c: the manifest digest in the not-before bytes and the note root; MainNet read from the node's run, the other two derived the same way from the committed seed and checked by the run): it was 0xb61906a49296...; Story 24.7a P6 (the genesis moved: the manifest carries the pair-key keys and wire constants): it was 0x8d84ca5bcdbb...; Story 23.7 (the genesis moved): it was 0x52b263da...; Story 23.5 (the genesis moved): it was 0x99273fbe...; Story 23.4 (the genesis moved): it was 0x022fc3e6...; Story 23.3 (D-844/D-846); was 0x368560f2... (Story 1.26), 0x68f907af...
const GOLDEN_GENESIS_WIRE_SHA_TESTNET: &str = "0x9477d8e2a9537e2dbaf43ff23eb112a7375d1485c919f5d0ac3b929881787924"; // AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key moved the manifest): it was 0x060b..; Story 26.10, the Foundation payment moved to the boundary block: it was 0x8ba1..; Story 26.10, the second reading (more known-answer lines): it was 0x9dfd..; Story 26.10 (the manifest gained the block order lines): it was 0x0a2e..; Story 26.9 (the manifest gained the known-answer lines): it was 0x12f1..; Story 26.2 (the manifest gained the rule lines): it was 0x417f..; Story 19.3 (the genesis moved with Story 19.2c: the manifest digest in the not-before bytes and the note root; MainNet read from the node's run, the other two derived the same way from the committed seed and checked by the run): it was 0x6578928e72f0...; Story 24.7a P6 (the genesis moved: the manifest carries the pair-key keys and wire constants): it was 0xd8a71d9e6da0...; Story 23.7 (the genesis moved): it was 0x386ff0fb...; Story 23.5 (the genesis moved): it was 0xd5b44a0a...; Story 23.4 (the genesis moved): it was 0xe99a6ea5...; Story 23.3 (D-844/D-846); was 0x577a444c... (Story 1.26)
const GOLDEN_GENESIS_WIRE_SHA_LOCALNET: &str = "0x94d4c8c33708b8d18f990d1da4a8f7857e515d4fbf091e20fa09a492738173d1"; // AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key moved the manifest): it was 0xd689..; Story 26.10, the Foundation payment moved to the boundary block: it was 0x70f6..; Story 26.10, the second reading (more known-answer lines): it was 0x4e66..; Story 26.10 (the manifest gained the block order lines): it was 0x0c1f..; Story 26.9 (the manifest gained the known-answer lines): it was 0x2db5..; Story 26.2 (the manifest gained the rule lines): it was 0x4806..; Story 19.3 (the genesis moved with Story 19.2c: the manifest digest in the not-before bytes and the note root; MainNet read from the node's run, the other two derived the same way from the committed seed and checked by the run): it was 0x3248bbcf977a...; Story 24.7a P6 (the genesis moved: the manifest carries the pair-key keys and wire constants): it was 0x69524fdf001c...; Story 23.7 (the genesis moved): it was 0xe8dc9389...; Story 23.5 (the genesis moved): it was 0x748d1a4a...; Story 23.4 (the genesis moved): it was 0x4f512f6d...; Story 23.3 (D-844/D-846); was 0xb99cd197... (Story 1.26)
const GOLDEN_GENESIS_HASH_MAINNET: &str = "0xf2d6de50df67517597b26f0fea397c56d1cfe6fb68771acc8561664b902dbe46"; // AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key moved the manifest): it was 0xed17..; Story 26.10, the Foundation payment moved to the boundary block: it was 0x73cc..; Story 26.10, the second reading (more known-answer lines): it was 0x445d..; Story 26.10 (the manifest gained the block order lines): it was 0x463e..; Story 26.9 (the manifest gained the known-answer lines): it was 0x81c9..; Story 26.2 (the manifest gained the rule lines): it was 0xe77a..; Story 19.3 (the 1.010 rise cap's constant and Story 19.2c's per-height RandomX entry moved the manifest): it was 0xc556..; Story 24.7a P6 (the pair-key cutover: the keys and the payment wire constants moved the manifest): it was 0x7be7..; Story 23.7 (the genesis moved, no value changed): it was 0x079f..; Story 23.5 (the founder checkpoint key is hybrid): it was 0x626b..; Story 23.4 (the Foundation signer is hybrid): it was 0xc289..; Story 1.26 (D-843): it was 0x2a3e26ba...f2925
const GOLDEN_GENESIS_HASH_TESTNET: &str = "0x59c963c313de8f344b3b99820848d8deba4a33a5560fb27ad9cae4e3f4a4c67b"; // AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key moved the manifest): it was 0xd848..; Story 26.10, the Foundation payment moved to the boundary block: it was 0x7303..; Story 26.10, the second reading (more known-answer lines): it was 0x315d..; Story 26.10 (the manifest gained the block order lines): it was 0x5dbe..; Story 26.9 (the manifest gained the known-answer lines): it was 0x3482..; Story 26.2 (the manifest gained the rule lines): it was 0xc01d..; Story 19.3 (the 1.010 rise cap's constant and Story 19.2c's per-height RandomX entry moved the manifest): it was 0xb68d..; Story 24.7a P6 (the pair-key cutover: the keys and the payment wire constants moved the manifest): it was 0x713c..; Story 23.7 (the genesis moved, no value changed): it was 0xf0a2..; Story 23.5 (the founder checkpoint key is hybrid): it was 0x3c55..; Story 23.4 (the Foundation signer is hybrid): it was 0x9aa7..; Story 1.26: it was 0xdb76c05a...663f9
const GOLDEN_GENESIS_HASH_LOCALNET: &str = "0x07f49f32d08d8fe2e4710a5a2e209fa7bde14ceff329d03092dab374b9a63647"; // AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key moved the manifest): it was 0x28e9..; Story 26.10, the Foundation payment moved to the boundary block: it was 0xfd08..; Story 26.10, the second reading (more known-answer lines): it was 0x2a89..; Story 26.10 (the manifest gained the block order lines): it was 0x7b87..; Story 26.9 (the manifest gained the known-answer lines): it was 0x37b6..; Story 26.2 (the manifest gained the rule lines): it was 0x0a06..; Story 19.3 (the 1.010 rise cap's constant and Story 19.2c's per-height RandomX entry moved the manifest): it was 0xb882..; Story 24.7a P6 (the pair-key cutover: the keys and the payment wire constants moved the manifest): it was 0x43cf..; Story 23.7 (the genesis moved, no value changed): it was 0x54cd..; Story 23.5 (the founder checkpoint key is hybrid): it was 0x39b5..; Story 23.4 (the Foundation signer is hybrid): it was 0xdf8a..; Story 1.26: it was 0x0056eb6b...bc347d
/// An empty block's whole wire at version 0, written by the code before this story: header, coinbase, the payment count, and SIX zero counts (24 B).
const GOLDEN_EMPTY_BLOCK_WIRE: &str = "00000300000000000000aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaae83cb16a000000000505050505050505050505050505050505050505050505050505050505050505c0b57f3cd540e1d8c49d360b320edb0b01c38d9afb542dc39a891e29fa14a5a5000000000003000000000000000c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0ccbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcbcb00000000000000000000000000000000000000000000000000000000";
const GOLDEN_EMPTY_BLOCK_BODY_ROOT: &str = "0xc0b57f3cd540e1d8c49d360b320edb0b01c38d9afb542dc39a891e29fa14a5a5";
/// The KAT block at version 0 (an item in every list, a two-input payment): its body root is `KAT_BODY_ROOT`; its wire as the OLD code wrote it, a digest and a length.
// Story 23.3 (D-844): the award and the cancellation carry the 7,920 B hybrid signature, so the wire is 27,388 B (it was 3,788 B, `0x4fcc58eb...`); the body root is the KAT's, re-pinned.
const GOLDEN_ONE_EACH_WIRE_SHA: &str = "0x911bf4cefc6575675b1426b9dc436bb6133d216cf6d8d177cdfd26a20d9456ce"; // Story 24.7a (the pair-key payments): was 0xe6137f9c..., derived by an independent hand-built wire (`kat_independent.py`'s tables), not by the node
// Story 23.4 (D-844): the Foundation payment and the term seal carry hybrid signatures, 2 x 7,856 B more: 43,100 B (it was 27,388 B).
// Story 24.7a: the KAT block's payments are the pair-key shapes, one of each flag in each list (751 + 1,551 B and 793 + 1,593 B: 4,688 B, it was 2 x 778 + 822 = 2,378 B), so the length is 45,410 B.
const GOLDEN_ONE_EACH_WIRE_LEN: usize = 45410;

#[test]
fn body_root_version_zero_reproduces_every_root_and_wire_byte_of_the_fixed_six_list_code() {
    for (network, empty, wire_sha, hash) in [
        (Network::MainNet, GOLDEN_EMPTY_ROOT_MAINNET, GOLDEN_GENESIS_WIRE_SHA_MAINNET, GOLDEN_GENESIS_HASH_MAINNET),
        (Network::TestNet, GOLDEN_EMPTY_ROOT_TESTNET, GOLDEN_GENESIS_WIRE_SHA_TESTNET, GOLDEN_GENESIS_HASH_TESTNET),
        (Network::LocalNet, GOLDEN_EMPTY_ROOT_LOCALNET, GOLDEN_GENESIS_WIRE_SHA_LOCALNET, GOLDEN_GENESIS_HASH_LOCALNET),
    ] {
        let g = get_agc_genesis_block(network);
        assert_eq!(g.header.version, lists::GENESIS_VERSION, "{network:?}: the genesis carries version 0");
        assert_eq!(hex(g.header.body_root.as_slice()), empty, "{network:?}: the genesis body root");
        assert_eq!(hex(body_root_for_network(network, 0, None, &[]).unwrap().as_slice()), empty, "{network:?}: an empty body's root");
        assert_eq!(sha(&g.to_bytes().unwrap()), wire_sha, "{network:?}: the genesis wire bytes");
        assert_eq!(hex(g.hash_for_network(network).as_slice()), hash, "{network:?}: the genesis hash");
        g.check_body_root_for_network(network).expect("the genesis commits to its own empty body");
    }
    // An empty block and a block with an item in every list.
    let e = empty_block();
    assert_eq!(hex(e.header.body_root.as_slice()), GOLDEN_EMPTY_BLOCK_BODY_ROOT);
    assert_eq!(plain_hex(&e.to_bytes().unwrap()), GOLDEN_EMPTY_BLOCK_WIRE, "an empty block's wire at version 0 is what the old code wrote");
    let o = one_each_block();
    assert_eq!(hex(o.body.body_root_for_network(NET, 0).unwrap().as_slice()), KAT_BODY_ROOT, "the KAT body root (one of each list)");
    let wire = o.to_bytes().unwrap();
    assert_eq!(wire.len(), GOLDEN_ONE_EACH_WIRE_LEN);
    assert_eq!(sha(&wire), GOLDEN_ONE_EACH_WIRE_SHA, "the whole wire, header and body, is what the old code wrote");
}

/// V2 and the store: a block stored under the OLD code decodes to the same block, and re-encodes to the same bytes.
#[test]
fn body_root_version_a_block_written_by_the_old_code_decodes_to_the_same_block() {
    let old_wire = (0..GOLDEN_EMPTY_BLOCK_WIRE.len() / 2)
        .map(|i| u8::from_str_radix(&GOLDEN_EMPTY_BLOCK_WIRE[2 * i..2 * i + 2], 16).unwrap())
        .collect::<Vec<u8>>();
    let b = AgcBlock::from_bytes(&old_wire).expect("the old bytes decode");
    assert_eq!((b.header.version, b.header.height), (0, 3));
    assert_eq!(b.to_bytes().unwrap(), old_wire);
    assert_eq!(hex(b.body.body_root_for_network(NET, 0).unwrap().as_slice()), GOLDEN_EMPTY_BLOCK_BODY_ROOT);
    b.check_body_root_for_network(NET).expect("commits");
    // And a block with items: bytes out equal bytes in.
    let o = one_each_block();
    let wire = o.to_bytes().unwrap();
    assert_eq!(AgcBlock::from_bytes(&wire).unwrap().to_bytes().unwrap(), wire);
}

// ---- the table ---------------------------------------------------------------------------------------------------------------------------

#[test]
fn list_set_version_zero_is_the_six_lists_in_today_order_all_active() {
    let set = lists::list_set(0).expect("version 0 has an entry");
    assert_eq!(
        set.iter().map(|s| s.list).collect::<Vec<_>>(),
        vec![ListId::Awards, ListId::StageActions, ListId::Cancels, ListId::Foundation, ListId::Term, ListId::TwoInput]
    );
    assert!(set.iter().all(|s| s.state == SlotState::Active));
    assert_eq!(set, VERSION_0.as_slice());
    assert_eq!(lists::counts_wire_bytes(set), EMPTY_LISTS_WIRE_BYTES + TWO_INPUT_COUNT_BYTES, "six counts: an empty block's 24 B trailer");
}

/// V3: a version with no table entry is refused by name by every consumer, never a default.
#[test]
fn list_set_an_unknown_version_is_refused_by_name_by_the_root_the_codec_and_the_pruned_record() {
    assert_eq!(lists::list_set(7), None);
    assert_eq!(body_root_for_network(NET, 7, None, &[]).err(), Some(AgcBlockError::UnknownListSet(7)));
    assert_eq!(empty_block().body.body_root_for_network(NET, 7).err(), Some(AgcBlockError::UnknownListSet(7)));
    assert_eq!(empty_block().body.encoded_len(7).err(), Some(AgcBlockError::UnknownListSet(7)));
    let mut b = empty_block();
    b.header.version = 7;
    assert_eq!(b.to_bytes().err(), Some(AgcBlockError::UnknownListSet(7)));
    assert_eq!(b.check_shape().err(), Some(AgcBlockError::UnknownListSet(7)));
    assert_eq!(b.check_body_root_for_network(NET).err(), Some(AgcBlockError::UnknownListSet(7)));
    // The decode refuses it before the body is read: the bytes after the header are not even a body.
    let mut wire = borsh::to_vec(&b.header).unwrap();
    wire.extend_from_slice(&[0xFF; 5]);
    assert_eq!(AgcBlock::from_bytes(&wire).err(), Some(AgcBlockError::UnknownListSet(7)));
    // The message path refuses it too (the count rules run on the header's version).
    assert!(crate::proto::core::AgcBlock::try_from(&b).is_err(), "and so does the outbound message conversion");
    // The pruned record: a version with no entry is refused by name.
    assert_eq!(lists::require_pruned_layout(7), Err(AgcBlockError::UnknownListSet(7)));
}

/// V4: a hypothetical version whose set RETIRES the term list.
#[test]
fn list_set_a_retired_list_stays_in_the_set_with_its_root_folded_and_must_be_empty() {
    let v = TEST_RETIRES_TERM;
    // Empty everywhere: accepted; the retired list's (empty) root is still folded, so the root equals version 0's for the same empty items.
    let ok = at_version(empty_block(), v);
    assert_eq!(ok.header.body_root, empty_block().header.body_root, "a retired list's root is still folded, in the same place");
    let wire = ok.to_bytes().expect("a retired list with zero items encodes");
    assert_eq!(wire.len(), empty_block().to_bytes().unwrap().len(), "and its count is still on the wire");
    assert_eq!(AgcBlock::from_bytes(&wire).expect("decodes").header.version, v);
    ok.check_body_root_for_network(NET).expect("commits");

    // A term item makes the encoder, the root and the shape check refuse it by name...
    let mut with_term = kat_block();
    with_term.header.version = v;
    let refused = AgcBlockError::ListRetired { list: "term items", version: v };
    assert_eq!(with_term.body.body_root_for_network(NET, v).err(), Some(refused.clone()));
    assert_eq!(with_term.to_bytes().err(), Some(refused.clone()));
    assert_eq!(with_term.check_shape().err(), Some(refused.clone()));

    // ...and the decoder refuses a non-zero count BEFORE any item is parsed: the bytes after the count are not an item at all.
    let mut wire = borsh::to_vec(&ok.header).unwrap();
    wire.extend_from_slice(&[0x0C; 32]); // the coinbase pk
    wire.extend_from_slice(&[0xCB; TAG_FIELD_LEN]);
    wire.extend_from_slice(&[0; 4]); // no payments
    wire.extend_from_slice(&[0; 16]); // awards, stage actions, cancellations, Foundation: empty
    wire.extend_from_slice(&1u32.to_le_bytes()); // the retired term list claims ONE item...
    wire.extend_from_slice(&[0xFF, 0xFF, 0xFF]); // ...that no item decoder would accept
    wire.extend_from_slice(&[0; 4]); // the two-input count
    assert_eq!(AgcBlock::from_bytes(&wire).err(), Some(refused), "named, not an item error");
}

/// V5: a hypothetical version whose set OMITS the cancellations list.
#[test]
fn list_set_an_omitted_list_has_no_root_and_no_count() {
    let v = TEST_OMITS_CANCELS;
    let at_v0 = empty_block();
    let omitted = at_version(empty_block(), v);
    assert_ne!(omitted.header.body_root, at_v0.header.body_root, "the same items, a different set: a different root");
    let (w0, wv) = (at_v0.to_bytes().unwrap(), omitted.to_bytes().expect("encodes"));
    assert_eq!(w0.len() - wv.len(), 4, "the omitted list's count is not on the wire");
    assert_eq!(omitted.encoded_len().unwrap(), wv.len(), "and the weight agrees with the wire");
    let back = AgcBlock::from_bytes(&wv).expect("decodes under its own set");
    assert_eq!(back.to_bytes().unwrap(), wv);
    back.check_body_root_for_network(NET).expect("commits");
    // An item for the omitted list has nowhere to go: refused by name at the encoder, the root and the shape check.
    let mut b = kat_block();
    b.header.version = v;
    let refused = AgcBlockError::ListNotInSet { list: "cancellations", version: v };
    assert_eq!(b.body.body_root_for_network(NET, v).err(), Some(refused.clone()));
    assert_eq!(b.to_bytes().err(), Some(refused.clone()));
    assert_eq!(b.check_shape().err(), Some(refused));
    // The version-0 bytes of the same empty block are not a block of this version (the wire is one list longer: trailing bytes).
    let mut wrong = borsh::to_vec(&omitted.header).unwrap();
    wrong.extend_from_slice(&w0[borsh::to_vec(&at_v0.header).unwrap().len()..]);
    assert_eq!(AgcBlock::from_bytes(&wrong).err(), Some(AgcBlockError::TrailingBytes { found: 4 }));
}

/// V6: the last list's count must account for exactly the bytes that remain, at every version.
#[test]
fn list_set_the_last_lists_count_must_account_for_the_remaining_bytes_at_every_version() {
    for v in [0u16, TEST_RETIRES_TERM, TEST_OMITS_CANCELS] {
        let b = at_version(empty_block(), v);
        let good = b.to_bytes().unwrap();
        // Claim one two-input payment with no bytes behind the count: refused by name, before anything is decoded.
        let mut over = good.clone();
        let n = over.len();
        over[n - 4..].copy_from_slice(&1u32.to_le_bytes());
        assert!(
            matches!(AgcBlock::from_bytes(&over), Err(AgcBlockError::TwoInputCountMismatch { count: 1, each: PAIR_TWO_INPUT_WIRE_LEN, found: 0 })),
            "version {v}: {:?}",
            AgcBlock::from_bytes(&over).err()
        );
        // A byte after the last list: refused.
        let mut extra = good.clone();
        extra.push(0);
        assert_eq!(AgcBlock::from_bytes(&extra).err(), Some(AgcBlockError::TrailingBytes { found: 1 }), "version {v}");
        // Truncated inside the last count.
        assert!(matches!(AgcBlock::from_bytes(&good[..good.len() - 1]), Err(AgcBlockError::Truncated { .. })), "version {v}");
    }
}

/// V7: every version a network's `ConsensusConstants` can schedule has a table entry, so the schedule cannot name a version the table lacks.
#[test]
fn list_set_every_version_a_network_can_schedule_has_an_entry() {
    use tari_transaction_components::consensus::ConsensusConstants;
    let mut seen = 0;
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        for (i, cc) in ConsensusConstants::for_network(network).iter().enumerate() {
            for version in cc.valid_blockchain_version_range().clone() {
                assert!(lists::list_set(version).is_some(), "{network:?} entry {i} schedules version {version}, which has no list set");
                seen += 1;
            }
            let v = u16::from(cc.blockchain_version());
            assert!(lists::list_set(v).is_some(), "{network:?} entry {i}'s own blockchain_version {v} has no list set");
            assert!(cc.valid_blockchain_version_range().contains(&v), "{network:?} entry {i}: the version it mines is in its own range");
        }
    }
    assert!(seen >= 3, "every network has at least one entry with a range");
    // The table itself: sorted, unique, and every set's lists are distinct (a list twice would fold two roots for one list).
    let versions: Vec<u16> = lists::known_versions().collect();
    let mut sorted = versions.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(versions.len(), sorted.len(), "a version has exactly one entry");
    for v in versions {
        let set = lists::list_set(v).unwrap();
        for (i, a) in set.iter().enumerate() {
            assert!(set[i + 1..].iter().all(|b| b.list != a.list), "version {v}: {:?} appears twice", a.list);
        }
    }
}

/// The weight is the canonical length at every version (the template, the width rule and the byte cap read it).
#[test]
fn list_set_the_weight_is_the_wire_length_at_every_version() {
    for v in [0u16, TEST_RETIRES_TERM, TEST_OMITS_CANCELS] {
        let b = at_version(empty_block(), v);
        assert_eq!(b.encoded_len().unwrap(), b.to_bytes().unwrap().len(), "version {v}");
    }
    let o = one_each_block();
    assert_eq!(o.encoded_len().unwrap(), o.to_bytes().unwrap().len());
}

/// V9: the pruned record's recompute reads the header's version and gives the full block's root; a set it has no layout for is refused by name.
#[test]
fn list_set_the_pruned_record_recomputes_the_same_root_and_refuses_a_set_it_cannot_lay_out() {
    use super::pruned::{prune_block_bytes, PrunedBlock};
    let b = one_each_block();
    let record = prune_block_bytes(NET, &b.to_bytes().unwrap()).expect("prunes at version 0");
    let pruned = PrunedBlock::from_bytes(&record).expect("decodes");
    assert_eq!(pruned.body_root(NET).unwrap(), b.header.body_root);
    pruned.check_body_root(NET).expect("belongs to its header");
    // A block of another set: the pruned layout is version 0's, so it is refused by name rather than misread.
    let other = at_version(empty_block(), TEST_OMITS_CANCELS);
    assert_eq!(
        prune_block_bytes(NET, &other.to_bytes().unwrap()).err(),
        Some(super::pruned::PrunedError::Block(AgcBlockError::ListSetNotPrunable(TEST_OMITS_CANCELS)))
    );
    assert_eq!(lists::require_pruned_layout(0), Ok(()));
}

// ---- Story 17.21 (D-828): the test-only seventh list, version 1 ---------------------------------------------------------------------------
//
// The codec, root and table tests of the first real use of the hook (the state-level tests, the schedule and the reorg are `story_17_21.rs`).
// Run with `--features test-list7`; without it the gate and the "feature off means Story 17.20's node" tests below run.

/// V11 (the codec half): the two-entry table. `list_set(0)` is the six lists; `list_set(1)` is those plus the test list LAST.
#[cfg(feature = "test-list7")]
#[test]
fn seventh_list_the_two_entry_table_is_version_zeros_six_plus_the_test_list_last() {
    let v0 = lists::list_set(0).expect("version 0");
    let v1 = lists::list_set(lists::TEST_LIST7_VERSION).expect("version 1");
    assert_eq!(v0, VERSION_0.as_slice(), "version 0 is untouched");
    assert_eq!(v1.len(), 7);
    assert_eq!(&v1[..6], v0, "version 1 is version 0's six lists in the same order");
    assert_eq!(v1[6].list, ListId::TestSeventh, "plus the test list, last");
    assert!(v1.iter().all(|s| s.state == SlotState::Active));
    assert_eq!(lists::counts_wire_bytes(v1), lists::counts_wire_bytes(v0) + 4, "4 B a block for the added list's count: the cost of the activation");
    assert_eq!(lists::known_versions().filter(|v| *v < 1000).collect::<Vec<_>>(), vec![0, 1]);
}

/// A version-1 block (header version 1, root under version 1's set) over `test`.
#[cfg(feature = "test-list7")]
fn v1_block(test: Vec<TestSeventhItem>) -> AgcBlock {
    let mut b = empty_block();
    b.body.test_seventh = test;
    b.header.version = lists::TEST_LIST7_VERSION;
    b.header.body_root = b.body.body_root_for_network(NET, lists::TEST_LIST7_VERSION).expect("root");
    b
}

#[cfg(feature = "test-list7")]
fn item(tag: u64) -> TestSeventhItem {
    TestSeventhItem { tag, data: [tag as u8; 32] }
}

/// V5: a block at version 1 with zero and with two test items encodes, decodes and round-trips; the wire has seven counts; the root differs from version 0's.
#[cfg(feature = "test-list7")]
#[test]
fn seventh_list_a_version_one_block_round_trips_with_seven_counts_and_its_own_root() {
    let v0_wire_len = empty_block().to_bytes().unwrap().len();
    for items in [vec![], vec![item(1), item(2)]] {
        let b = v1_block(items.clone());
        let wire = b.to_bytes().expect("encodes");
        assert_eq!(wire.len(), v0_wire_len + 4 + 40 * items.len(), "seven counts: 4 B more than version 0, plus 40 B an item");
        assert_eq!(b.encoded_len().unwrap(), wire.len(), "the weight is the wire length");
        let back = AgcBlock::from_bytes(&wire).expect("decodes");
        assert_eq!(back.body.test_seventh, items);
        assert_eq!(back.to_bytes().unwrap(), wire, "one encoding");
        back.check_body_root_for_network(NET).expect("commits");
        // The version-0 fold of the same other lists is a different root: even an EMPTY seventh list folds its (empty-list) root.
        assert_ne!(b.header.body_root, empty_block().header.body_root);
        assert_ne!(b.header.body_root, b.body.body_root_for_network(NET, 0).unwrap_or_default());
    }
    // The empty seventh root is its own value, under its own label.
    assert_ne!(items::list_root::<TestSeventhItem>(NET, LABEL_TEST_SEVENTH, &[]).unwrap(), items::list_root::<TermItem>(NET, items::LABEL_TERM, &[]).unwrap());
}

/// V5: the LAST list's count must account for exactly the remaining bytes: a long count and a short tail are each refused, naming the list.
#[cfg(feature = "test-list7")]
#[test]
fn seventh_list_the_last_lists_count_must_account_for_exactly_the_remaining_bytes() {
    let good = v1_block(vec![item(1), item(2)]).to_bytes().unwrap();
    let n = good.len();
    let count_at = n - 80 - 4;
    // More items than the bytes hold: refused before anything is allocated, naming the list.
    let mut over = good.clone();
    over[count_at..count_at + 4].copy_from_slice(&3u32.to_le_bytes());
    assert!(matches!(AgcBlock::from_bytes(&over), Err(AgcBlockError::ListCountMismatch { section: "test-only seventh list", count: 3, min_each: 40, found: 80 })), "{:?}", AgcBlock::from_bytes(&over).err());
    // Fewer items than the bytes hold: the tail is left over, refused naming the list (a block has one encoding).
    let mut short = good.clone();
    short[count_at..count_at + 4].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(AgcBlock::from_bytes(&short).err(), Some(AgcBlockError::LastListTail { list: "test-only seventh list", found: 40 }));
    // One byte after the list.
    let mut extra = good.clone();
    extra.push(0);
    assert_eq!(AgcBlock::from_bytes(&extra).err(), Some(AgcBlockError::LastListTail { list: "test-only seventh list", found: 1 }));
    // Truncated inside the last count, and inside an item.
    let no_count = &good[..count_at + 2];
    assert!(matches!(AgcBlock::from_bytes(no_count), Err(AgcBlockError::Truncated { .. })), "{:?}", AgcBlock::from_bytes(no_count).err());
    assert!(matches!(AgcBlock::from_bytes(&good[..n - 1]), Err(AgcBlockError::ListCountMismatch { .. })));
    // At version 0 the rule is still the two-input list's (not the test list's): its short count is `TrailingBytes`, its long count `TwoInputCountMismatch`.
    let e0 = empty_block().to_bytes().unwrap();
    let mut over0 = e0.clone();
    let m = over0.len();
    over0[m - 4..].copy_from_slice(&1u32.to_le_bytes());
    assert!(matches!(AgcBlock::from_bytes(&over0), Err(AgcBlockError::TwoInputCountMismatch { count: 1, .. })));
    let mut extra0 = e0;
    extra0.push(0);
    assert_eq!(AgcBlock::from_bytes(&extra0).err(), Some(AgcBlockError::TrailingBytes { found: 1 }));
}

/// V2 (the codec half): a version-0 body that carries a test item is refused by name at `to_bytes`, the shape check, the root and `check_body_root`; the
/// seven-count wire of a version-1 block is not a version-0 block either (the decode refuses what the version cannot say).
#[cfg(feature = "test-list7")]
#[test]
fn seventh_list_a_version_zero_block_carrying_a_test_item_is_refused_by_name() {
    let refused = AgcBlockError::ListNotInSet { list: "test-only seventh list", version: 0 };
    let mut b = empty_block();
    b.body.test_seventh = vec![item(9)];
    assert_eq!(b.body.body_root_for_network(NET, 0).err(), Some(refused.clone()), "its root is never computed");
    assert_eq!(b.to_bytes().err(), Some(refused.clone()));
    assert_eq!(b.check_shape().err(), Some(refused.clone()));
    assert_eq!(b.check_body_root_for_network(NET).err(), Some(refused.clone()));
    // The version-1 wire re-headed at version 0: the decoder reads six lists, then finds the seventh's bytes left over.
    let v1 = v1_block(vec![item(9)]);
    let mut wire = v1.to_bytes().unwrap();
    let mut h0 = v1.header.clone();
    h0.version = 0;
    let h0_bytes = borsh::to_vec(&h0).unwrap();
    wire.splice(..h0_bytes.len(), h0_bytes.clone());
    assert_eq!(AgcBlock::from_bytes(&wire).err(), Some(AgcBlockError::TrailingBytes { found: 4 + 40 }));
    // The message (proto) form has no seventh list: a body that carries items has no message form.
    assert!(crate::proto::core::AgcBlock::try_from(&v1).is_err());
}

/// V12: `body_root` does not bind `version` (the header hash does), so a block whose header version is swapped between 0 and 1 fails the header hash or the
/// root recompute; and the version-0 and version-1 roots of the same other lists differ.
#[cfg(feature = "test-list7")]
#[test]
fn seventh_list_a_header_version_swapped_between_zero_and_one_fails_the_hash_or_the_root() {
    let v1 = v1_block(vec![]);
    let mut as_v0 = v1.clone();
    as_v0.header.version = 0;
    assert_ne!(as_v0.hash_for_network(NET), v1.hash_for_network(NET), "the header hash binds the version");
    assert_eq!(as_v0.check_body_root_for_network(NET).err(), Some(AgcBlockError::BodyRootMismatch), "the stored version-1 root is not version 0's");
    let v0 = empty_block();
    let mut as_v1 = v0.clone();
    as_v1.header.version = 1;
    assert_ne!(as_v1.hash_for_network(NET), v0.hash_for_network(NET));
    assert_eq!(as_v1.check_body_root_for_network(NET).err(), Some(AgcBlockError::BodyRootMismatch));
    assert_ne!(v0.body.body_root_for_network(NET, 0).unwrap(), v0.body.body_root_for_network(NET, 1).unwrap());
}

/// V9 (the codec half): the pruned record of a version-1 block is refused by name, never a panic or a wrong root.
#[cfg(feature = "test-list7")]
#[test]
fn seventh_list_the_pruned_record_of_a_version_one_block_is_refused_by_name() {
    use super::pruned::{prune_block_bytes, PrunedError};
    let wire = v1_block(vec![item(1)]).to_bytes().unwrap();
    assert_eq!(prune_block_bytes(NET, &wire).err(), Some(PrunedError::Block(AgcBlockError::ListSetNotPrunable(1))));
    assert_eq!(lists::require_pruned_layout(1), Err(AgcBlockError::ListSetNotPrunable(1)));
}

/// More test items than `TEST_LIST_MAX_ITEMS` are refused by the shape check (and so by the encoder); the labels stay distinct.
#[cfg(feature = "test-list7")]
#[test]
fn seventh_list_the_item_cap_holds_and_its_label_is_distinct_from_every_other() {
    let mut b = v1_block((0..TEST_LIST_MAX_ITEMS as u64).map(item).collect());
    b.check_shape().expect("exactly the cap");
    b.body.test_seventh.push(item(99));
    assert!(matches!(b.check_shape(), Err(AgcBlockError::Item { section: "test-only seventh list", .. })));
    assert!(b.to_bytes().is_err());
    let labels = [items::LABEL_AWARDS, items::LABEL_STAGE_ACTIONS, items::LABEL_CANCELS, items::LABEL_FOUNDATION, items::LABEL_TERM, LABEL_TWO_INPUT, LABEL_BODY, LABEL_HEADER, LABEL_MINING, LABEL_POW_DATA, LABEL_TEST_SEVENTH];
    let mut sorted = labels.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), labels.len(), "every label is distinct");
}

/// V4 at the table: with the feature on and nothing scheduling version 1, the node's schedule is Story 17.20's (one range, version 0): the row exists, nothing uses it.
#[test]
fn seventh_list_without_a_scheduled_height_the_networks_schedule_is_version_zero_alone() {
    use tari_transaction_components::consensus::ConsensusConstants;
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        let entries = ConsensusConstants::for_network(network);
        assert!(entries.iter().all(|c| *c.valid_blockchain_version_range() == (0..=0)), "{network:?}: every entry names version 0 alone");
    }
}

/// V7 (the pure gate): a feature build on any network but LocalNet refuses to start; a build without the feature never does, whatever the variable says.
#[test]
fn seventh_list_the_start_gate_refuses_every_network_but_localnet_and_ignores_the_variable_without_the_feature() {
    for n in [Network::MainNet, Network::TestNet] {
        let e = lists::check_test_list7_network(true, n, None).expect_err("a feature build is refused off LocalNet");
        assert!(e.contains("test-list7") && e.contains("refusing to start"), "{e}");
        lists::check_test_list7_network(false, n, Some("5")).expect("a build without the feature is not this rule's business");
        lists::check_test_list7_network(false, n, Some("garbage")).expect("and ignores the variable");
    }
    lists::check_test_list7_network(true, Network::LocalNet, None).expect("honoured on LocalNet, no height set");
    lists::check_test_list7_network(true, Network::LocalNet, Some("7")).expect("a height of at least 1");
    lists::check_test_list7_network(false, Network::LocalNet, Some("0")).expect("a plain build ignores it by name");
    #[cfg(feature = "test-list7")]
    for bad in ["0", "-1", "x", "", "1.5"] {
        assert!(lists::check_test_list7_network(true, Network::LocalNet, Some(bad)).is_err(), "{bad:?} is not a valid activation height");
    }
    // The marker is in a build that carries the feature, and only there.
    #[cfg(feature = "test-list7")]
    assert!(lists::check_test_list7_network(true, Network::MainNet, None).unwrap_err().contains(lists::TEST_LIST7_MARKER));
    #[cfg(not(feature = "test-list7"))]
    assert!(!lists::check_test_list7_network(true, Network::MainNet, None).unwrap_err().contains("AGC-LOCALNET"));
}

/// V7 (the environment): a build WITHOUT the feature never reads the height variable (LocalNet keeps one entry whatever it says); a build WITH it schedules a
/// second entry at H on LocalNet and on no other network.
#[test]
fn seventh_list_the_height_variable_is_read_only_by_a_feature_build_and_only_for_localnet() {
    use tari_transaction_components::consensus::ConsensusConstants;
    // The process environment is shared: this suite runs with `--test-threads=1` (the recipe) and restores the variable.
    const VAR: &str = "AGC_LOCALNET_LIST7_HEIGHT";
    // Restores the variable on every exit, a panic included (review patch, Story 17.21).
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            // SAFETY: single-threaded test run (`--test-threads=1`).
            unsafe {
                match &self.0 {
                    Some(v) => std::env::set_var(VAR, v),
                    None => std::env::remove_var(VAR),
                }
            }
        }
    }
    let (main0, test0, local, main, test);
    {
        let _restore = Restore(std::env::var(VAR).ok());
        unsafe { std::env::remove_var(VAR) };
        (main0, test0) = (ConsensusConstants::mainnet().len(), ConsensusConstants::testnet().len());
        // SAFETY: single-threaded test run (`--test-threads=1`), variable restored by the guard.
        unsafe { std::env::set_var(VAR, "4") };
        local = ConsensusConstants::localnet();
        (main, test) = (ConsensusConstants::mainnet(), ConsensusConstants::testnet());
    }
    assert_eq!((main.len(), test.len()), (main0, test0), "MainNet's and TestNet's constants are the same entries with or without the variable");
    assert!(main.iter().chain(test.iter()).all(|c| *c.valid_blockchain_version_range() == (0..=0)), "no non-LocalNet entry names version 1");
    #[cfg(not(feature = "test-list7"))]
    assert_eq!(local.len(), 1, "a build without the feature ignores the variable");
    #[cfg(feature = "test-list7")]
    {
        assert_eq!(local.len(), 2, "a feature build schedules a second entry");
        assert_eq!((local[0].effective_from_height(), local[0].valid_blockchain_version_range().clone()), (0, 0..=0));
        assert_eq!((local[1].effective_from_height(), local[1].valid_blockchain_version_range().clone()), (4, 1..=1));
        assert_eq!(ConsensusConstants::parse_test_list7_height(None), Ok(None));
        assert!(ConsensusConstants::parse_test_list7_height(Some("0")).is_err());
    }
}
