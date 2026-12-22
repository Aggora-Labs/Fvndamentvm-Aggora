//! T3: every single-bit flip of every committed real payment through the decoder's check, deterministically: refused with a named error, or accepted AND round-tripping
//! (the check asserts the identity); never a panic and never an oversize allocation. The number that still decode is printed (`--nocapture`) and recorded in
//! `testnet/results/story-16-13/fuzz-runs.md`.
mod common;
use agc_fuzz_targets::{alloc_guard::guard_installed, checks::*, install_guard_allocator};
use common::*;
use tari_core::validation::payment::{PaymentTransaction, TwoInputPayment};

install_guard_allocator!();

fn flips(prefix: &str, file_dir: &str, check: fn(&[u8]), decodes: impl Fn(&[u8]) -> bool) {
    assert!(guard_installed());
    let mut wires = 0usize;
    let mut cases = 0usize;
    let mut decoded = 0usize;
    for path in read_dir_sorted(&crate_dir().join("seeds").join(file_dir)) {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        // The committed real payments only (`py-wire-NN-<case>`): not the edge-length seeds that share the prefix.
        if !name.strip_prefix(prefix).is_some_and(|rest| rest.as_bytes().first().is_some_and(u8::is_ascii_digit)) {
            continue;
        }
        let wire = std::fs::read(&path).unwrap();
        wires += 1;
        let mut per_wire = 0usize;
        for bit in 0..wire.len() * 8 {
            let mut b = wire.clone();
            b[bit / 8] ^= 1 << (bit % 8);
            cases += 1;
            if let Err(why) = run(check, &b) {
                panic!("{file_dir}/{name} bit {bit}: {why}");
            }
            if decodes(&b) {
                per_wire += 1;
            }
        }
        decoded += per_wire;
        eprintln!("{file_dir}/{name}: {} flips, {per_wire} still decode", wire.len() * 8);
    }
    assert!(wires > 0);
    eprintln!("{file_dir}: {wires} wires, {cases} flips, {decoded} decode and round-trip");
}

#[test]
fn every_bit_flip_of_every_one_input_wire() {
    flips("py-wire-", "payment_wire", check_payment_wire, |b| PaymentTransaction::from_wire_bytes(b).is_ok());
}

#[test]
fn every_bit_flip_of_every_two_input_wire() {
    flips("py-wire-", "two_input_wire", check_two_input_wire, |b| TwoInputPayment::from_wire_bytes(b).is_ok());
}
