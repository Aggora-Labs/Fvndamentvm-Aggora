//! Jawad scratch: cost of one tagged node hash through barretenberg-rs PipeBackend (the node's path), and a
//! full append at depth D (D hashes) as the node's NoteTree::append_output does it.
use agc_payment_harness::bbapi::Bb;
use agc_payment_harness::field::from_u64;
use std::time::Instant;
fn main() {
    let mut bb = Bb::new();
    let mut cur = from_u64(1);
    for _ in 0..1000 { cur = bb.node(&cur, &from_u64(7)); }
    let mut med = vec![];
    for _ in 0..5 {
        let n = 20000;
        let t = Instant::now();
        for _ in 0..n { cur = bb.node(&cur, &from_u64(7)); }
        med.push(t.elapsed().as_secs_f64() * 1e6 / n as f64);
    }
    med.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("node hash via pipe: median {:.2} us/call (5 x 20000), runs {:?}", med[2], med);
}
