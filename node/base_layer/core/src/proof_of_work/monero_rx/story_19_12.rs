// Copyright 2026. The AggoraCoin Project
//
// Story 19.12 (D-834; package C-2 of the AGC-07 report), deliverable A: RandomX's own published vectors and the two real Monero
// fixtures already in the tree hash identically under every flag set (JIT, no JIT, software AES, and `FLAG_DEFAULT`). [CANDIDATE]; nothing
// here clears I-9. Tests only: no rule is stated here. The fixture is `tests/data/story_19_12/randomx_vectors.tsv` (its header names
// the source of every row); this file reads it, so a vector cannot be edited without its sha256 line changing.
//
// Light mode only (the 256 MiB cache, one VM at a time): no 2 GB dataset. Written under the no-test window and OWED until after it.
use randomx_rs::{RandomXCache, RandomXFlag, RandomXVM};
use sha2::{Digest, Sha256};
use tari_utilities::hex::{from_hex, Hex};


const VECTORS: &str = include_str!("../../../tests/data/story_19_12/randomx_vectors.tsv");
const VECTORS_SHA256: &str = include_str!("../../../tests/data/story_19_12/SHA256SUMS");

struct Vector {
    name: String,
    key: Vec<u8>,
    input: Vec<u8>,
    expected: String,
}

fn vectors() -> Vec<Vector> {
    VECTORS
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            assert_eq!(c.len(), 4, "a vector row has four columns: {l}");
            Vector {
                name: c[0].to_string(),
                key: from_hex(c[1]).unwrap(),
                input: from_hex(c[2]).unwrap(),
                expected: c[3].to_string(),
            }
        })
        .collect()
}

/// The flag sets: what the node runs (the recommended flags: JIT and hardware AES where the CPU has them), the same without JIT, the same
/// without hardware AES (software AES, JIT kept), and `FLAG_DEFAULT` (neither).
fn flag_sets() -> Vec<(&'static str, RandomXFlag)> {
    let rec = RandomXFlag::get_recommended_flags();
    vec![
        ("recommended", rec),
        ("no_jit", rec & !RandomXFlag::FLAG_JIT),
        ("software_aes", rec & !RandomXFlag::FLAG_HARD_AES),
        ("default", RandomXFlag::FLAG_DEFAULT),
    ]
}

#[test]
fn story_19_12_the_vector_file_is_the_one_that_was_committed() {
    let want = VECTORS_SHA256.lines().find_map(|l| l.strip_suffix("  randomx_vectors.tsv")).expect("SHA256SUMS commits the vectors file");
    let got = hex::encode(Sha256::digest(VECTORS.as_bytes()));
    assert_eq!(got, want, "tests/data/story_19_12/randomx_vectors.tsv changed without its SHA256SUMS line");
    let v = vectors();
    assert_eq!(v.len(), 8, "six published vectors and the two real Monero blocks");
    assert!(v.iter().any(|x| x.name == "monero_mainnet_2375600") && v.iter().any(|x| x.name == "monero_stagenet_672576"));
}

#[test]
fn story_19_12_every_vector_hashes_identically_under_each_flag_set() {
    let sets = flag_sets();
    // The legs must differ from the recommended set, or the test compares a flag set with itself: a host without JIT or hardware AES
    // cannot show the claim, and says so rather than passing.
    assert!(
        sets[0].1.contains(RandomXFlag::FLAG_JIT) && sets[0].1.contains(RandomXFlag::FLAG_HARD_AES),
        "this host's recommended RandomX flags ({:?}) lack JIT or hardware AES: it cannot show that the hashes agree with and without them",
        sets[0].1
    );
    assert_ne!(sets[1].1, sets[0].1, "the no-JIT leg must differ from the recommended set");
    assert_ne!(sets[2].1, sets[0].1, "the software-AES leg must differ from the recommended set");
    for (label, flags) in sets {
        // Each leg is built DIRECTLY with its flags, light mode (the 256 MiB cache), unwrapped: no fallback to `FLAG_DEFAULT` (the node's
        // factory falls back silently, randomx_factory.rs), so a cache that cannot be built fails here by name. randomx-rs 1.6.0's
        // `RandomXVM::new` does not check `randomx_create_vm` for null, so a VM that cannot be built fails inside `calculate_hash` instead, still red. One VM at a time.
        for v in vectors() {
            let cache = RandomXCache::new(flags, &v.key).unwrap_or_else(|e| panic!("the flag set {label} ({flags:?}) cannot build a cache: {e}"));
            let vm = RandomXVM::new(flags, Some(cache), None).unwrap_or_else(|e| panic!("the flag set {label} ({flags:?}) cannot build a VM: {e}"));
            let got = vm.calculate_hash(&v.input).unwrap().to_hex();
            assert_eq!(got, v.expected, "vector {} under the flag set {label} ({flags:?})", v.name);
        }
    }
}

/// Story 26.10: the same vectors through the node's own VM factory and `get_random_x_difficulty`, the function the block
/// check reads a hash's difficulty with. The manifest line `kat.randomx.vectors` pins the file read here.
#[test]
fn story_19_12_every_vector_gives_its_difficulty_through_the_node() {
    use primitive_types::U256;

    let factory = crate::proof_of_work::randomx_factory::RandomXFactory::default();
    for v in vectors() {
        let vm = factory.create(&v.key, None, None).expect("a VM");
        let (difficulty, hash) = super::helpers::get_random_x_difficulty(&v.input, &vm).expect("a difficulty");
        assert_eq!(hash.to_hex(), v.expected, "vector {}", v.name);
        let expected = U256::MAX / U256::from_little_endian(&from_hex(&v.expected).unwrap());
        assert_eq!(U256::from(difficulty.as_u64()), expected.min(U256::from(u64::MAX)), "vector {}", v.name);
    }
}
