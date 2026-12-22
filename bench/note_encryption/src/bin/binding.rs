//! Prints `ct_binding` (the labelled alternative, README §5; not AGC's binding, which is Story 2.4's per-output Poseidon2
//! digest) for a two-output transaction, honest and tampered, as Noir field literals. `bind/bind.sh` feeds these to the
//! superseded `archive/experiments/money-flow/noir/pay`. Deterministic: same bytes on every run.

use note_encryption::block::{other_addresses, wallet};
use note_encryption::*;

fn hex(b: &[u8; 32]) -> String {
    format!("0x{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

fn main() {
    let alice = wallet("alice", 0);
    let bob = other_addresses(1).remove(0);
    let pay = encrypt(&Note { to: bob, value: 40_000_000_000, rseed: [1; 32], epoch: 3 });
    let change = encrypt(&Note { to: alice.address(), value: 54_250_380_000, rseed: [2; 32], epoch: 3 });
    let honest = ct_binding(&[&pay, &change]);
    let mut tampered = pay.clone();
    tampered.ct.0[0] ^= 1; // one bit of the first ciphertext, as a relay might flip it
    let bad = ct_binding(&[&tampered, &change]);
    println!("bytes_bound={}", pay.bound_bytes().len() + change.bound_bytes().len());
    println!("payment_ct_len={}", pay.payment_ct_bytes().len());
    println!("honest={}", hex(&honest));
    println!("tampered={}", hex(&bad));
}
