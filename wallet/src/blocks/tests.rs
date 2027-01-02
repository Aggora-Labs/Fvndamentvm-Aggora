//! The reading of a whole block, held to the node's own bytes and known answers.
use super::*;

const NET: Network = Network::LocalNet;

/// Ten blocks a node made on LocalNet (`agc_block` bytes, each behind its `u32` length). No payment in them.
const NODE_BLOCKS: &[u8] = include_bytes!("../../../node/base_layer/core/tests/data/story_14_9/blocks.bin");

fn node_blocks() -> Vec<&'static [u8]> {
    let (mut rest, mut out) = (NODE_BLOCKS, Vec::new());
    while !rest.is_empty() {
        let len = take_u32(&mut rest).unwrap() as usize;
        out.push(take(&mut rest, len).unwrap());
    }
    out
}

#[test]
fn a_nodes_own_blocks_are_read_and_chain_from_the_genesis() {
    let blocks = node_blocks();
    assert_eq!(blocks.len(), 10);
    let mut parent = crate::chain::genesis_id(NET);
    for (i, bytes) in blocks.into_iter().enumerate() {
        let block = read_block(NET, i as u64 + 1, bytes).unwrap();
        assert_eq!((block.header.height, block.header.prev_hash, block.payments.len()), (i as u64 + 1, parent, 0));
        parent = block.header.hash;
    }
}

/// A header may name any height: one no chain reaches is refused, and nothing is computed from it.
#[test]
fn a_block_that_names_another_height_is_refused() {
    let mut bytes = node_blocks()[0].to_vec();
    bytes[2..10].fill(0xFF);
    assert!(read_block(NET, 1, &bytes).err().unwrap().contains("the block served is block 18446744073709551615"));
}

/// A byte bent anywhere is either refused outright or makes another block hash, which the chain check refuses.
#[test]
fn no_byte_of_a_block_can_be_bent_and_still_pass_for_it() {
    let bytes = node_blocks()[0];
    let hash = read_block(NET, 1, bytes).unwrap().header.hash;
    for at in 0..bytes.len() {
        let mut bent = bytes.to_vec();
        bent[at] ^= 1;
        assert!(read_block(NET, 1, &bent).map_or(true, |b| b.header.hash != hash), "byte {at}");
    }
    for len in 0..bytes.len() {
        assert!(read_block(NET, 1, &bytes[..len]).is_err(), "cut to {len}");
    }
    assert!(read_block(NET, 1, &[bytes, &[0]].concat()).is_err(), "a byte too many");
}

// ---- the node's known-answer block: `kat_block()` of `node/base_layer/core/src/blocks/agc_block/tests.rs`, byte for byte as `kat_independent.py` writes it -------

fn le32(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}

fn le64(v: u64) -> [u8; 8] {
    v.to_le_bytes()
}

fn filled(b: u8) -> [u8; 32] {
    [b; 32]
}

fn ciphertext(step: usize, add: usize) -> Vec<u8> {
    (0..CT_LEN).map(|i| (i * step + add) as u8).collect()
}

fn trailer(n: usize) -> Vec<u8> {
    (0..TRAILER_LEN).map(|i| (i * 13 + n + (i >> 8)) as u8).collect()
}

fn proof() -> Vec<u8> {
    let mut p = vec![0u8; 512];
    for at in [0, 32, 64, 96, 128, 160, 192, 224, 448] {
        p[at] = 0x80;
        p[at + 31] = 1;
    }
    p
}

struct Kat {
    outs: [u8; 2],
    ct: [Vec<u8>; 2],
    tag: [u8; 2],
    trailer: Option<Vec<u8>>,
}

impl Kat {
    fn carried(&self) -> Vec<u8> {
        let mut v = vec![u8::from(self.trailer.is_some())];
        for i in 0..2 {
            v.extend_from_slice(&self.ct[i]);
            v.extend_from_slice(&[self.tag[i]; 4]);
        }
        v.extend(self.trailer.iter().flatten());
        v
    }
}

fn one_input(n: u8) -> (Vec<u8>, Kat) {
    let k = Kat {
        outs: [0x20 + n, 0x28 + n],
        ct: [ciphertext(3, usize::from(n)), ciphertext(5, usize::from(n))],
        tag: [0x66 + n, 0x88 - n],
        trailer: (n == 1).then(|| trailer(1)),
    };
    let mut w = [filled(1 + n), filled(0x10 + n), filled(k.outs[0]), filled(k.outs[1])].concat();
    w.extend_from_slice(&le32(7 + u32::from(n)));
    w.extend_from_slice(&(12345 + u16::from(n)).to_le_bytes());
    w.extend_from_slice(&le64(2_000_000 + u64::from(n)));
    w.extend_from_slice(&le64(555));
    w.extend(k.carried());
    w.extend(proof());
    (w, k)
}

/// `root, nf_a, nf_b, out0, out1, epoch, (city, owed) × 2, fee`, then the carried bytes and the proof.
fn two_input(root: u8, nf: [u8; 2], k: Kat, epoch: u32, city: [u16; 2], owed: [u64; 2], fee: u64) -> (Vec<u8>, Kat) {
    let mut w = [filled(root), filled(nf[0]), filled(nf[1]), filled(k.outs[0]), filled(k.outs[1])].concat();
    w.extend_from_slice(&le32(epoch));
    for i in 0..2 {
        w.extend_from_slice(&city[i].to_le_bytes());
        w.extend_from_slice(&le64(owed[i]));
    }
    w.extend_from_slice(&le64(fee));
    w.extend(k.carried());
    w.extend(proof());
    (w, k)
}

fn award(n: u8) -> Vec<u8> {
    let schedule: &[u16] = if n == 0 { &[2500, 5000, 10000] } else { &[10000] };
    let mut v = filled(0x30 + n).to_vec();
    v.extend_from_slice(&le32(1000 + u32::from(n)));
    v.extend_from_slice(&(5_000_000_000u128 + u128::from(n)).to_le_bytes());
    v.extend_from_slice(&le32(6 + u32::from(n)));
    v.extend_from_slice(&filled(0x40 + n));
    v.push(schedule.len() as u8);
    v.extend(schedule.iter().flat_map(|b| b.to_le_bytes()));
    v.extend(vec![0x50 + n; HYBRID_SIGNATURE_BYTES]);
    v
}

fn signature(fill: u8) -> Vec<u8> {
    vec![fill; HYBRID_SIGNATURE_BYTES]
}

fn text(t: &[u8]) -> Vec<u8> {
    [&(t.len() as u16).to_le_bytes()[..], t].concat()
}

fn lists() -> [(Vec<Vec<u8>>, &'static str); 5] {
    let cancel = [&filled(0x60)[..], &le32(77), &filled(0x40), &signature(0x70)].concat();
    let sync = [&[0][..], &filled(0x80), &filled(0x81), &filled(0x82), &[0x85; 64]].concat();
    let release = [&[1][..], &filled(0x83), &filled(0x84), &5000u16.to_le_bytes()].concat();
    let foundation = [
        &le64(3)[..], &le64(5_000_000_000), &filled(0x90), &filled(0x91), &text(b"Lagos translation of the wallet guide"), &le64(123_456), &le64(1_000_000),
        &1u16.to_le_bytes(), &le32(0), &signature(0x92),
    ]
    .concat();
    let mut seal = [&[0][..], &le32(300), &le32(2), &le32(1), &filled(0xA0), &le64(307_000_000_000_000_000), &2u16.to_le_bytes()].concat();
    for (city, code, why) in [(7, 3u16, &b"no outflow in the term"[..]), (9, 1, b"dormant")] {
        seal.extend([&le32(city)[..], &code.to_le_bytes(), &text(why)].concat());
    }
    seal.extend([&1u16.to_le_bytes()[..], &le32(0), &signature(0xA1)].concat());
    let rate = [&[0][..], &le32(4), &le64(1_000_000_000)].concat();
    let add = [&[1][..], &le32(40_000), &[2], &le64(5), &[0xA2; 64]].concat();
    let chunk = [&[1][..], &le32(300), &le32(0), &2u16.to_le_bytes(), &rate, &add, &[2], &filled(0xA3), &filled(0xA4)].concat();
    [(vec![award(0), award(1)], "awards"), (vec![sync, release], "stages"), (vec![cancel], "cancels"), (vec![foundation], "foundation"), (vec![seal, chunk], "term")]
}

/// The block of the node's known answers, and its four payments in leaf order.
fn kat_block() -> (Vec<u8>, Vec<Vec<u8>>, Vec<Kat>) {
    let (p0, k0) = one_input(0);
    let (p1, k1) = one_input(1);
    let two = Kat { outs: [0x24, 0x2C], ct: [ciphertext(7, 1), ciphertext(11, 2)], tag: [0x6A, 0x8C], trailer: None };
    let first = Kat { outs: [0x25, 0x2D], ct: [ciphertext(17, 3), ciphertext(19, 4)], tag: [0x6B, 0x8D], trailer: Some(trailer(2)) };
    let (q0, j0) = two_input(0x03, [0x14, 0x15], two, 9, [23456, 23457], [777, 888], 2_000_000);
    let (q1, j1) = two_input(0x04, [0x16, 0x17], first, 10, [23458, 23459], [779, 889], 2_000_001);
    assert_eq!([p0.len(), p1.len(), q0.len(), q1.len()], [pay::WIRE_LEN, pay::WIRE_LEN_FIRST, pay::WIRE_LEN_TWO, pay::WIRE_LEN_TWO_FIRST]);

    // The header: its `body_root` is the node's `KAT_BODY_ROOT`.
    let body_root = hex("0d5d4123682838c335bc07aeb5649647751f3db954de6b94a026d68e1a5900d4");
    let mut b = [&0u16.to_le_bytes()[..], &le64(5), &filled(0xAA), &le64(1_790_000_600), &filled(0x05), &body_root].concat();
    b.extend([&[0][..], &le32(7), b"agc-kat", &le64(42)].concat());
    // The coinbase, the one-input payments, the five lists, the two-input payments.
    b.extend([&filled(0x0C)[..], &filled(0xCB), &le32(2), &p0, &p1].concat());
    for (items, _) in lists() {
        b.extend(le32(items.len() as u32));
        b.extend(items.concat());
    }
    b.extend([&le32(2)[..], &q0, &q1].concat());
    (b, vec![p0, p1, q0, q1], vec![k0, k1, j0, j1])
}

fn hex(s: &str) -> [u8; 32] {
    std::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
}

#[test]
fn the_nodes_known_answer_block_is_read_and_every_output_is_taken_from_where_it_stands() {
    let (bytes, wires, kats) = kat_block();
    // `read_block` passes only if the `body_root` of what it split is the header's.
    let block = read_block(NET, 5, &bytes).unwrap();
    assert_eq!(block.header.hash, hex("e1cef3e1158132ec11a0212ad9790c75ad4a968c07d8d0495ab8fc92f993da3f"), "the node's KAT_HEADER_HASH");
    let net = evidence::network_byte(NET);
    assert_eq!(evidence::transaction_id(net, &wires[0]), hex("a629c4e16e36680e78a9fc00e5bba849ebfef1c1dab39f581e93acca43a77bea"), "KAT_TX_ID_0");
    assert_eq!(evidence::transaction_id(net, &wires[1]), hex("7c147c104aaf64750ae38fa622d5d012366456813a8e7023a80960d26b260edd"), "KAT_TX_ID_1");
    assert_eq!(evidence::two_input_transaction_id(net, &wires[2]), hex("4f6ec4d7a93c8af44b84ca7b29e16e779d38868ca6822d7e1359db9dad84b4b2"), "KAT_TX_ID_TWO_INPUT_0");
    assert_eq!(block.payments.len(), kats.len());
    for (tx, kat) in block.payments.iter().zip(&kats) {
        assert_eq!(tx.trailer, kat.trailer);
        assert_eq!(tx.outputs.len(), 2);
        for i in 0..2 {
            assert_eq!(tx.outputs[i].commitment, filled(kat.outs[i]));
            assert_eq!(tx.outputs[i].ciphertext.to_vec(), kat.ct[i]);
            assert_eq!(tx.outputs[i].tag, [kat.tag[i]; 4]);
        }
    }
}

#[test]
fn a_byte_bent_in_any_part_of_the_known_answer_block_is_refused() {
    let (bytes, _, _) = kat_block();
    // The coinbase, a payment's tag and ciphertext, a signature in the middle of the lists, and the last byte (a proof).
    let payments = 134 + 64 + 4;
    for at in [134, payments + pay::OFF_TAG0, payments + pay::OFF_CT0, bytes.len() / 2, bytes.len() - 1] {
        let mut bent = bytes.clone();
        bent[at] ^= 1;
        assert!(read_block(NET, 5, &bent).is_err(), "byte {at}");
    }
}

/// No node vector holds a city re-key, so its length is held to the layout by hand (`chain_storage/foundation/rekey.rs`).
#[test]
fn a_city_rekey_item_ends_where_its_layout_ends() {
    let city = [&le32(9)[..], &[0xB1; HYBRID_KEY_BYTES], &le32(2)].concat();
    let signed = [&le32(0)[..], &signature(0xB2)].concat();
    let item = [&[2][..], &le32(12), &1u16.to_le_bytes(), &text(b"key lost"), &2u16.to_le_bytes(), &city, &city, &[1], &signed, &[2], &signed, &signed].concat();
    let followed = [&item[..], b"next"].concat();
    let mut rest = &followed[..];
    skip_term(&mut rest).unwrap();
    assert_eq!(rest, b"next");
    assert!(skip_term(&mut &item[..item.len() - 1]).is_err());
}

#[test]
fn a_forged_test_block_reads_as_a_block() {
    let (p0, _) = one_input(0);
    let (bytes, hash) = forge_for_test(evidence::network_byte(NET), 3, filled(1), &[5; 64], &[p0]);
    let block = read_block(NET, 3, &bytes).unwrap();
    assert_eq!((block.header.height, block.header.prev_hash, block.header.hash, block.payments.len()), (3, filled(1), hash, 1));
}
