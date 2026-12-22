//! The codec against real `bb -t evm` proofs of the bench circuit at 2^14, 2^15 and 2^16.
//!
//! Two tests, so the wire layout is pinned by real bytes in a bare checkout:
//!  * `committed_proofs_round_trip` reads the three proofs committed under `tests/fixtures/` and always runs.
//!    `codec::compress` requires every one of the 13 + log_n point positions to be a point on BN254, so a
//!    layout that moves a word between groups puts a scalar where a point should be and fails here.
//!  * `real_proofs_round_trip_at_2_14_2_15_2_16` reads a fresh `targets.sh` output and is `#[ignore]`d:
//!      cargo test --release -- --include-ignored
//!    Run it, and refresh the fixtures from `b1`, `b4` and `b16` (`out_evm/proof` -> `2_14.proof`, `2_15.proof`,
//!    `2_16.proof`), whenever `toolchain/pins.env` moves `bb`: the fixtures are only as current as the last refresh.
use vbench::codec::{self, WORD};

const FIXTURES: [(usize, &[u8]); 3] = [
    (14, include_bytes!("fixtures/2_14.proof")),
    (15, include_bytes!("fixtures/2_15.proof")),
    (16, include_bytes!("fixtures/2_16.proof")),
];

#[test]
fn committed_proofs_round_trip() {
    for (log_n, proof) in FIXTURES {
        assert_eq!(proof.len(), codec::proof_bytes(log_n), "2^{log_n}: a D-22 proof is 82 + 12 log_n words");
        // the pairing-point object is all zero: AGC's circuit verifies no proof inside itself
        assert!(proof[..codec::PAIRING_WORDS * WORD].iter().all(|b| *b == 0), "2^{log_n}");
        let comp = codec::compress(proof, log_n).unwrap_or_else(|e| panic!("2^{log_n}: layout does not fit the real proof: {e}"));
        assert_eq!(comp.len(), codec::compressed_bytes(log_n));
        assert_eq!(codec::decompress(&comp, log_n).unwrap(), proof, "2^{log_n}");
    }
    // sizes on the wire, pinned (D-33: points compressed, pairing object not sent): 6,880 / 7,232 / 7,584 B
    assert_eq!(codec::compressed_bytes(14), 6_880);
    assert_eq!(codec::compressed_bytes(15), 7_232);
    assert_eq!(codec::compressed_bytes(16), 7_584);
}

fn load(b: u32) -> (usize, Vec<u8>) {
    let d = format!("{}/../b{b}/out_evm", env!("CARGO_MANIFEST_DIR"));
    let vk = std::fs::read(format!("{d}/vk")).unwrap_or_else(|_| panic!("run archive/experiments/noir-proof-size/targets.sh {b} first"));
    let proof = std::fs::read(format!("{d}/proof")).unwrap();
    assert!(vk[..24].iter().all(|b| *b == 0));
    (u64::from_be_bytes(vk[24..WORD].try_into().unwrap()) as usize, proof)
}

#[test]
#[ignore = "needs archive/experiments/noir-proof-size/b1, b4, b16 from targets.sh"]
fn real_proofs_round_trip_at_2_14_2_15_2_16() {
    for (b, log_n, proof_b, comp_b) in [(1, 14, 8_000, 6_880), (4, 15, 8_384, 7_232), (16, 16, 8_768, 7_584)] {
        let (l, proof) = load(b);
        assert_eq!(l, log_n);
        assert_eq!(proof.len(), proof_b);
        // compress() checks that every one of the 13 + log_n point positions is on the curve
        let comp = codec::compress(&proof, log_n).unwrap();
        assert_eq!(comp.len(), comp_b);
        assert_eq!(codec::decompress(&comp, log_n).unwrap(), proof);
    }
}
