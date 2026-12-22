//! Deterministic synthetic blocks, for the tests and the benchmark. Everything here is seeded, so a re-run
//! builds the same bytes. Not part of AGC.

use crate::{encrypt, Address, Ivk, Note};

/// 32 deterministic bytes from a label and an index.
pub fn seed_bytes(label: &str, i: u64) -> [u8; 32] {
    let h = blake2b_simd::Params::new().hash_length(32).personal(b"AGC_bench").to_state().update(label.as_bytes()).update(&i.to_le_bytes()).finalize();
    h.as_bytes().try_into().unwrap()
}

/// The wallet number `i`: a stand-in recipient.
pub fn wallet(label: &str, i: u64) -> Ivk {
    Ivk::from_sk(&seed_bytes(label, i)).expect("a hash that reduces to a zero scalar has probability 2^-254")
}

/// `n` distinct-looking recipient addresses that are not the wallet being tested.
pub fn other_addresses(n: usize) -> Vec<Address> {
    (0..n as u64).map(|i| wallet("other", i).address()).collect()
}

/// The note the output at block position `i` carries: to `mine` if `i` is in `mine_positions`, else to somebody else.
pub fn note_at(i: usize, epoch: u32, mine: &Address, mine_positions: &[usize], others: &[Address]) -> Note {
    assert!(!others.is_empty(), "note_at needs at least one other recipient to address the rest of the block to");
    let is_mine = mine_positions.contains(&i);
    Note {
        to: if is_mine { mine.clone() } else { others[i % others.len()].clone() },
        value: if is_mine { 1_000_000_000 + i as u64 } else { i as u64 },
        rseed: seed_bytes("rseed", i as u64),
        epoch,
    }
}

/// A block of `n` outputs as wire bytes. [`encrypt`] costs three scalar multiplications an output here (the third is this
/// bench's artefact, see there), so it is spread over `threads`; the timing benchmark never includes it. Every position in
/// `mine_positions` must be below `n`.
pub fn make_block(n: usize, epoch: u32, mine: &Address, mine_positions: &[usize], others: &[Address], threads: usize) -> Vec<Vec<u8>> {
    assert!(!others.is_empty(), "make_block needs at least one other recipient (an empty list would divide by zero)");
    // A "mine" position at or past the end would silently put none of our notes there, and a scan would then "find exactly
    // our notes" by finding fewer than the caller counts on.
    if let Some(&bad) = mine_positions.iter().find(|&&p| p >= n) {
        panic!("make_block: a \"mine\" position {bad} is not below the block size {n}");
    }
    // A repeated position puts one note where the caller counts two.
    let mut sorted = mine_positions.to_vec();
    sorted.sort_unstable();
    if let Some(w) = sorted.windows(2).find(|w| w[0] == w[1]) {
        panic!("make_block: the \"mine\" position {} is given twice", w[0]);
    }
    let mut out: Vec<Vec<u8>> = vec![Vec::new(); n];
    let chunk = n.div_ceil(threads.max(1)).max(1);
    std::thread::scope(|s| {
        for (c, slice) in out.chunks_mut(chunk).enumerate() {
            s.spawn(move || {
                for (j, slot) in slice.iter_mut().enumerate() {
                    let i = c * chunk + j;
                    *slot = encrypt(&note_at(i, epoch, mine, mine_positions, others)).to_bytes();
                }
            });
        }
    });
    out
}
