//! Never panics, on hostile input: fixed seeds, deterministic. A panic anywhere here is a test failure; a refusal names its check (Display).

mod common;
use common::*;

use agc_plonk_verifier::{verify, Proof, VerifyingKey};

#[test]
fn a_hundred_thousand_random_byte_strings_never_panic_the_parser() {
    let mut rng = Rng(0xA6C0_1D5E_ED00_0001);
    let mut refused_by_name = std::collections::BTreeMap::<String, u32>::new();
    for n in 0..120_000u32 {
        // lengths around 512, plus short, long and the gnark-native 520
        let len = match n % 8 {
            0 => 512,
            1 => 511,
            2 => 513,
            3 => 520,
            4 => rng.below(32) as usize,
            5 => 505 + rng.below(16) as usize,
            6 => 512,
            _ => rng.below(2048) as usize,
        };
        let mut b = vec![0u8; len];
        rng.fill(&mut b);
        if n % 3 == 0 {
            // make the flag bits legal so the parser reaches the field arithmetic
            for off in agc_plonk_verifier::POINT_OFFSETS {
                if let Some(x) = b.get_mut(off) {
                    *x = (*x & 0x3f) | 0x80;
                }
            }
        }
        if let Err(e) = Proof::from_bytes(&b) {
            let s = e.to_string();
            assert!(!s.is_empty());
            *refused_by_name.entry(s.split(':').next().unwrap().to_string()).or_default() += 1;
        }
    }
    println!("refusals by name: {refused_by_name:?}");
    for want in ["ProofLength", "PointUncompressed", "PointIdentity", "PointXNotCanonical", "PointNotOnCurve", "ScalarNotCanonical"] {
        assert!(refused_by_name.contains_key(want), "the random run never reached {want}");
    }
}

#[test]
fn near_valid_structured_proofs_never_panic_and_are_refused() {
    let c = load_corpus();
    let vk = main_vk(&c);
    let h = &c.honest[0];
    let mut rng = Rng(0xA6C0_1D5E_ED00_0002);
    // every byte position set to 00, ff, and a few other values
    for i in 0..512 {
        for v in [0x00u8, 0xff, 0x01, 0x80, 0x40, 0xc0, 0x3f] {
            let mut b = h.proof.clone();
            if b[i] == v {
                continue;
            }
            b[i] = v;
            assert!(verify(&vk, &b, &h.inputs).is_err(), "byte {i} = {v:#x} verified");
        }
    }
    // random 1-4 byte changes of an honest proof, and of an honest input
    let mut accepted = 0;
    for _ in 0..25_000 {
        let mut b = h.proof.clone();
        let mut inputs = h.inputs.clone();
        for _ in 0..1 + rng.below(4) {
            if rng.below(4) == 0 {
                let k = rng.below(10) as usize;
                let j = rng.below(32) as usize;
                inputs[k][j] = rng.next() as u8;
            } else {
                let i = rng.below(512) as usize;
                b[i] = rng.next() as u8;
            }
        }
        if b == h.proof && inputs == h.inputs {
            continue;
        }
        if verify(&vk, &b, &inputs).is_ok() {
            accepted += 1;
        }
    }
    assert_eq!(accepted, 0, "a changed proof or input verified");
}

#[test]
fn the_key_parser_never_panics_on_random_and_near_valid_keys() {
    let c = load_corpus();
    let mut rng = Rng(0xA6C0_1D5E_ED00_0003);
    for _ in 0..3_000 {
        let mut b = vec![0u8; rng.below(40_000) as usize];
        rng.fill(&mut b);
        let _ = VerifyingKey::from_bytes(&b);
    }
    for _ in 0..1_500 {
        let mut b = c.vk_main.clone();
        for _ in 0..1 + rng.below(3) {
            let i = rng.below(b.len() as u64) as usize;
            b[i] = rng.next() as u8;
        }
        match rng.below(6) {
            0 => b.truncate(rng.below(b.len() as u64) as usize),
            1 => b.push(rng.next() as u8),
            _ => {}
        }
        let _ = VerifyingKey::from_bytes(&b);
    }
    // every length from 0 to the full key, truncated
    for len in (0..c.vk_main.len()).step_by(97) {
        assert!(VerifyingKey::from_bytes(&c.vk_main[..len]).is_err());
    }
}

#[test]
fn degenerate_inputs_are_refused_not_panicked() {
    let c = load_corpus();
    let vk = main_vk(&c);
    let h = &c.honest[0];
    assert!(verify(&vk, &[], &[]).is_err());
    assert!(verify(&vk, &h.proof, &vec![[0xffu8; 32]; 10]).is_err());
    assert!(verify(&vk, &h.proof, &vec![[0u8; 32]; 10]).is_err());
    assert!(verify(&vk, &vec![0u8; 512], &h.inputs).is_err());
    assert!(verify(&vk, &vec![0xffu8; 512], &h.inputs).is_err());
    assert!(verify(&vk, &vec![0u8; 1 << 20], &h.inputs).is_err());
}
