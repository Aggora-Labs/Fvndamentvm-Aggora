// Copyright 2026. The AggoraCoin Project
//
// Story 23.2 (D-844): what a hybrid authority signature costs to check, on ONE core. Story 23.3 adds the GROUND-junk row: junk ground against the
// verifier (see `mod ground`). `bench/hybrid-verify/README.md`
// says how to run it and holds the recorded runs. It measures the node's own `HybridStrict`; the one direct `slh-dsa`
// call is the "SLH-DSA half alone" row. A measurement tool: no node links it. Every seed is a published, worthless test
// seed.

use std::{
    hint::black_box,
    time::{Duration, Instant},
};

use ed25519_dalek::{Signature, VerifyingKey};
use phase1_math::{HYBRID_CONTEXT, HYBRID_SIGNATURE_BYTES, SignatureScheme};
use sha2::{Digest, Sha256, Sha512};
use slh_dsa::{Sha2_128s, Signature as SlhSignature, VerifyingKey as SlhVerifyingKey};
use tari_core::chain_storage::authority_sig::{HybridStrict, hybrid_public_of, hybrid_sign};

/// ⭐ Story 23.3 (DW-1583): GROUND junk. SLH-DSA verification time depends on the signature's bytes: a WOTS+ chain is walked from the signature's digit to
/// the top, so a layer whose message has small digits costs more. A forger who knows the public key and the digest can pick the bytes. This module is a
/// minimal FIPS 205 SLH-DSA-SHA2-128s verifier (n = 16, h = 63, d = 7, h' = 9, a = 12, k = 14, w = 16), used for two things: (1) to read off, for a given
/// signature, the message of each hypertree layer, and (2) to GRIND: the top authentication node of layer j-1 (of FORS tree 0 for layer 0) is free, and one
/// hash maps it to layer j's message, so each layer's message can be searched independently for the one that makes the chains longest. The timed row then
/// feeds the grown junk to the node's own `HybridStrict`. The module checks itself: it must accept a real signature and its walk must agree with the crate's.
mod ground {
    use sha2::{Digest, Sha256};

    pub const N: usize = 16;
    pub const A: usize = 12;
    pub const K: usize = 14;
    pub const D: usize = 7;
    pub const HP: usize = 9;
    pub const LEN: usize = 35;
    pub const FORS_BYTES: usize = K * (1 + A) * N;
    pub const LAYER_BYTES: usize = (LEN + HP) * N;
    pub const SIG_BYTES: usize = N + FORS_BYTES + D * LAYER_BYTES;

    #[derive(Clone, Copy, Default)]
    struct Adrs {
        layer: u8,
        tree: u64,
        ty: u8,
        w1: u32,
        w2: u32,
        w3: u32,
    }
    const WOTS_HASH: u8 = 0;
    const WOTS_PK: u8 = 1;
    const TREE: u8 = 2;
    const FORS_TREE: u8 = 3;
    const FORS_ROOTS: u8 = 4;

    impl Adrs {
        fn compressed(&self) -> [u8; 22] {
            let mut o = [0u8; 22];
            o[0] = self.layer;
            o[1..9].copy_from_slice(&self.tree.to_be_bytes());
            o[9] = self.ty;
            o[10..14].copy_from_slice(&self.w1.to_be_bytes());
            o[14..18].copy_from_slice(&self.w2.to_be_bytes());
            o[18..22].copy_from_slice(&self.w3.to_be_bytes());
            o
        }
    }

    /// F, H and T_l all are `Trunc_n(SHA-256(PK.seed || 0^(64-n) || ADRSc || M))` for n = 16 (FIPS 205 section 11.2.1).
    fn th(seed: &[u8; N], adrs: &Adrs, m: &[&[u8]]) -> [u8; N] {
        let mut h = Sha256::new();
        h.update(seed);
        h.update([0u8; 64 - N]);
        h.update(adrs.compressed());
        for x in m {
            h.update(x);
        }
        h.finalize()[..N].try_into().unwrap()
    }

    fn base_w(x: &[u8], out_len: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(out_len);
        for i in 0..out_len {
            v.push(if i % 2 == 0 { x[i / 2] >> 4 } else { x[i / 2] & 15 });
        }
        v
    }

    /// The 35 digits of a WOTS+ message: 32 of it, then the 3 of its checksum.
    pub fn digits(msg: &[u8; N]) -> [u8; LEN] {
        let mut d = [0u8; LEN];
        d[..32].copy_from_slice(&base_w(msg, 32));
        let csum: u32 = d[..32].iter().map(|x| 15 - u32::from(*x)).sum::<u32>() << 4;
        d[32..].copy_from_slice(&base_w(&[(csum >> 8) as u8, csum as u8], 3));
        d
    }

    /// The chain steps a verifier runs for a message: each of the 35 chains from its digit to 15. This is what a layer costs, apart from the fixed hashes.
    pub fn steps(msg: &[u8; N]) -> u32 {
        digits(msg).iter().map(|x| 15 - u32::from(*x)).sum()
    }

    fn wots_pk_from_sig(sig: &[u8], msg: &[u8; N], seed: &[u8; N], adrs: &mut Adrs) -> [u8; N] {
        let d = digits(msg);
        let mut tmp: Vec<[u8; N]> = Vec::with_capacity(LEN);
        for i in 0..LEN {
            adrs.w2 = i as u32;
            let mut x: [u8; N] = sig[i * N..(i + 1) * N].try_into().unwrap();
            for j in u32::from(d[i])..15 {
                adrs.w3 = j;
                x = th(seed, adrs, &[&x]);
            }
            tmp.push(x);
        }
        let mut pk = *adrs;
        pk.ty = WOTS_PK;
        pk.w2 = 0;
        pk.w3 = 0;
        let flat: Vec<u8> = tmp.concat();
        th(seed, &pk, &[&flat])
    }

    /// The root of one hypertree layer from its signature, and the node just BEFORE the top authentication node is hashed in.
    fn xmss_root(sig: &[u8], msg: &[u8; N], idx: u32, seed: &[u8; N], layer: u8, tree: u64) -> ([u8; N], [u8; N]) {
        let mut adrs = Adrs { layer, tree, ty: WOTS_HASH, w1: idx, ..Default::default() };
        let mut node = wots_pk_from_sig(&sig[..LEN * N], msg, seed, &mut adrs);
        adrs.ty = TREE;
        adrs.w1 = 0;
        adrs.w2 = 0;
        adrs.w3 = idx;
        let auth = &sig[LEN * N..];
        let mut before_top = node;
        for k in 0..HP {
            before_top = node;
            adrs.w2 = (k + 1) as u32;
            let a = &auth[k * N..(k + 1) * N];
            if (idx >> k) % 2 == 0 {
                adrs.w3 /= 2;
                node = th(seed, &adrs, &[&node, a]);
            } else {
                adrs.w3 = (adrs.w3 - 1) / 2;
                node = th(seed, &adrs, &[a, &node]);
            }
        }
        (node, before_top)
    }

    pub struct Parsed {
        pub fors_indices: [u32; K],
        pub idx_tree: u64,
        pub idx_leaf: u32,
    }

    fn mgf1(seed: &[u8], len: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut c = 0u32;
        while out.len() < len {
            out.extend_from_slice(&Sha256::digest([seed, &c.to_be_bytes()].concat()));
            c += 1;
        }
        out.truncate(len);
        out
    }

    /// `H_msg` and the split of its output (FIPS 205 algorithm 20), over the pure-mode message `0 || |ctx| || ctx || msg`.
    pub fn parse(sig: &[u8], pk: &[u8; 32], ctx: &[u8], msg: &[u8]) -> Parsed {
        let mut m = vec![0u8, ctx.len() as u8];
        m.extend_from_slice(ctx);
        m.extend_from_slice(msg);
        let r = &sig[..N];
        let inner = Sha256::digest([r, &pk[..N], &pk[N..], &m].concat());
        let bytes = mgf1(&[r, &pk[..N], &inner[..]].concat(), 30);
        let mut idx = [0u32; K];
        for (i, slot) in idx.iter_mut().enumerate() {
            let mut v = 0u32;
            for b in 0..A {
                let bit = i * A + b;
                v = (v << 1) | u32::from((bytes[bit / 8] >> (7 - bit % 8)) & 1);
            }
            *slot = v;
        }
        let mut t = [0u8; 8];
        t[1..8].copy_from_slice(&bytes[21..28]);
        let idx_tree = u64::from_be_bytes(t) & ((1u64 << 54) - 1);
        let idx_leaf = u32::from(u16::from_be_bytes([bytes[28], bytes[29]])) & ((1 << HP) - 1);
        Parsed { fors_indices: idx, idx_tree, idx_leaf }
    }

    /// The k roots of a signature's FORS trees (FIPS 205 algorithm 17), and tree 0's node just before its top authentication node is hashed in.
    fn fors_roots(fors: &[u8], p: &Parsed, seed: &[u8; N]) -> (Vec<u8>, [u8; N]) {
        let mut roots: Vec<u8> = Vec::with_capacity(K * N);
        let mut tree0_before_top = [0u8; N];
        for i in 0..K {
            let t = &fors[i * (1 + A) * N..(i + 1) * (1 + A) * N];
            let mut adrs = Adrs { layer: 0, tree: p.idx_tree, ty: FORS_TREE, w1: p.idx_leaf, w2: 0, w3: (i as u32) * (1 << A) + p.fors_indices[i] };
            let mut node = th(seed, &adrs, &[&t[..N]]);
            let idx = p.fors_indices[i];
            for j in 0..A {
                if i == 0 && j == A - 1 {
                    tree0_before_top = node;
                }
                adrs.w2 = (j + 1) as u32;
                let a = &t[(1 + j) * N..(2 + j) * N];
                if (idx >> j) % 2 == 0 {
                    adrs.w3 /= 2;
                    node = th(seed, &adrs, &[&node, a]);
                } else {
                    adrs.w3 = (adrs.w3 - 1) / 2;
                    node = th(seed, &adrs, &[a, &node]);
                }
            }
            roots.extend_from_slice(&node);
        }
        (roots, tree0_before_top)
    }

    fn fors_pk_of(roots: &[u8], p: &Parsed, seed: &[u8; N]) -> [u8; N] {
        let pk = Adrs { layer: 0, tree: p.idx_tree, ty: FORS_ROOTS, w1: p.idx_leaf, w2: 0, w3: 0 };
        th(seed, &pk, &[roots])
    }

    fn fors_pk(fors: &[u8], p: &Parsed, seed: &[u8; N]) -> [u8; N] {
        fors_pk_of(&fors_roots(fors, p, seed).0, p, seed)
    }

    /// The whole walk: the message of each of the seven layers, and the final root (a valid signature ends at `PK.root`).
    pub fn walk(sig: &[u8], pk: &[u8; 32], ctx: &[u8], msg: &[u8]) -> ([[u8; N]; D], [u8; N]) {
        let seed: [u8; N] = pk[..N].try_into().unwrap();
        let p = parse(sig, pk, ctx, msg);
        let mut node = fors_pk(&sig[N..N + FORS_BYTES], &p, &seed);
        let (mut idx_tree, mut idx_leaf) = (p.idx_tree, p.idx_leaf);
        let mut layer_msgs = [[0u8; N]; D];
        for j in 0..D {
            layer_msgs[j] = node;
            let l = &sig[N + FORS_BYTES + j * LAYER_BYTES..N + FORS_BYTES + (j + 1) * LAYER_BYTES];
            node = xmss_root(l, &node, idx_leaf, &seed, j as u8, idx_tree).0;
            idx_leaf = (idx_tree & ((1 << HP) - 1)) as u32;
            idx_tree >>= HP;
        }
        (layer_msgs, node)
    }

    /// Total chain steps of a signature's seven layers.
    pub fn total_steps(layer_msgs: &[[u8; N]; D]) -> u32 {
        layer_msgs.iter().map(steps).sum()
    }

    /// Grinds `junk` (a SIG_BYTES slice of noise) in place: for each layer in turn, tries `tries` values of the free top authentication node feeding it and
    /// keeps the one with the most chain steps. Returns the layer messages' step counts before and after.
    pub fn grind(junk: &mut [u8], pk: &[u8; 32], ctx: &[u8], msg: &[u8], tries: u64, mut noise: impl FnMut(u64) -> [u8; N]) -> (u32, u32) {
        assert_eq!(junk.len(), SIG_BYTES);
        let seed: [u8; N] = pk[..N].try_into().unwrap();
        let before = total_steps(&walk(junk, pk, ctx, msg).0);
        let p = parse(junk, pk, ctx, msg);
        // Layer 0's message is the FORS public key: free the top authentication node of FORS tree 0 (its last 16 bytes).
        {
            let top = N + A * N; // tree 0: sk at 0, auth[j] at (1+j)*N; auth[A-1] at A*N
            let (roots, before_top) = fors_roots(&junk[N..N + FORS_BYTES], &p, &seed);
            let idx0 = p.fors_indices[0];
            let adrs = Adrs { layer: 0, tree: p.idx_tree, ty: FORS_TREE, w1: p.idx_leaf, w2: A as u32, w3: idx0 >> A };
            let mut all = roots.clone();
            let mut best = (0u32, [0u8; N]);
            for t in 0..tries {
                let cand = noise(t);
                let root0 = if (idx0 >> (A - 1)) % 2 == 0 { th(&seed, &adrs, &[&before_top, &cand]) } else { th(&seed, &adrs, &[&cand, &before_top]) };
                all[..N].copy_from_slice(&root0);
                let st = steps(&fors_pk_of(&all, &p, &seed));
                if st > best.0 {
                    best = (st, cand);
                }
            }
            junk[top..top + N].copy_from_slice(&best.1);
        }
        let mut node = fors_pk(&junk[N..N + FORS_BYTES], &p, &seed);
        let (mut idx_tree, mut idx_leaf) = (p.idx_tree, p.idx_leaf);
        for j in 0..D {
            let base = N + FORS_BYTES + j * LAYER_BYTES;
            if j + 1 < D {
                // Layer j+1's message is layer j's root: free the top authentication node of layer j.
                let top = base + LEN * N + (HP - 1) * N;
                let (_, before_top) = xmss_root(&junk[base..base + LAYER_BYTES], &node, idx_leaf, &seed, j as u8, idx_tree);
                let k = HP - 1;
                let adrs = Adrs { layer: j as u8, tree: idx_tree, ty: TREE, w1: 0, w2: (k + 1) as u32, w3: idx_leaf >> (k + 1) };
                let mut best = (0u32, [0u8; N]);
                for t in 0..tries {
                    let cand = noise(t ^ ((j as u64 + 1) << 56));
                    let root = if (idx_leaf >> k) % 2 == 0 { th(&seed, &adrs, &[&before_top, &cand]) } else { th(&seed, &adrs, &[&cand, &before_top]) };
                    let st = steps(&root);
                    if st > best.0 {
                        best = (st, cand);
                    }
                }
                junk[top..top + N].copy_from_slice(&best.1);
            }
            let l = &junk[base..base + LAYER_BYTES];
            node = xmss_root(l, &node, idx_leaf, &seed, j as u8, idx_tree).0;
            idx_leaf = (idx_tree & ((1 << HP) - 1)) as u32;
            idx_tree >>= HP;
        }
        (before, total_steps(&walk(junk, pk, ctx, msg).0))
    }
}

/// Distinct signed messages (the cost of a verify varies with the digest: the one-time-signature chain lengths follow
/// it).
const SIGNED: usize = 64;
/// Timed checks per row.
const SAMPLES: usize = 2_000;
const SLH_AT: usize = 64;

fn noise(label: u64, len: usize) -> Vec<u8> {
    (0u64..)
        .flat_map(|i| Sha256::digest([label.to_le_bytes(), i.to_le_bytes()].concat()))
        .take(len)
        .collect()
}

/// Times `check(i)` for each sample, one at a time, and prints the median, the 99th percentile and the worst.
fn row(name: &str, want: bool, mut check: impl FnMut(usize) -> bool) {
    let mut times: Vec<Duration> = (0..SAMPLES)
        .map(|i| {
            let started = Instant::now();
            let verdict = black_box(check(black_box(i)));
            let took = started.elapsed();
            assert_eq!(verdict, want, "{name}, sample {i}");
            took
        })
        .collect();
    times.sort_unstable();
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    println!(
        "| {name} | {:.1} | {:.1} | {:.1} |",
        us(times[SAMPLES / 2]),
        us(times[SAMPLES * 99 / 100]),
        us(times[SAMPLES - 1])
    );
}

// `sha2_256_backend` is `sha2` 0.11's own cfg (set by RUSTFLAGS to force its software SHA-256), unknown to this crate's
// check.
#[allow(unexpected_cfgs)]
fn main() {
    let cpu = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let field = |name: &str| {
        cpu.lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_once(':'))
            .map_or_else(String::new, |(_, v)| v.trim().to_string())
    };
    println!("cpu: {}", field("model name"));
    println!("cpu has sha_ni: {}", field("flags").split(' ').any(|f| f == "sha_ni"));
    println!(
        "sha2 0.11 SHA-256 forced to the software backend: {}",
        cfg!(sha2_256_backend = "soft")
    );
    println!("debug assertions: {}", cfg!(debug_assertions));
    println!("{SIGNED} signed messages, {SAMPLES} samples a row, one thread");

    let ed_seed: [u8; 32] = Sha256::digest(b"AGC/v1/test-hybrid-ed").into();
    let mut slh_seed = [0u8; 48];
    slh_seed.copy_from_slice(&Sha512::digest(b"AGC/v1/test-hybrid-slh")[..48]);
    let key = hybrid_public_of(&ed_seed, &slh_seed);
    let ed_key: [u8; 32] = key[..32].try_into().expect("32 bytes");
    let slh_key: [u8; 32] = key[32..].try_into().expect("32 bytes");

    let signed: Vec<([u8; 32], [u8; HYBRID_SIGNATURE_BYTES])> = (0..SIGNED as u64)
        .map(|i| {
            let msg: [u8; 32] = Sha256::digest([&b"AGC/v1/hybrid-bench"[..], &i.to_le_bytes()].concat()).into();
            (msg, hybrid_sign(&ed_seed, &slh_seed, &msg))
        })
        .collect();
    // DW-1571: a VALID Ed25519 half copied from a real signature over the same digest, then junk for the SLH-DSA half.
    let copied: Vec<Vec<u8>> = (0..SAMPLES)
        .map(|i| {
            [
                &signed[i % SIGNED].1[..SLH_AT],
                &noise(i as u64, HYBRID_SIGNATURE_BYTES - SLH_AT),
            ]
            .concat()
        })
        .collect();
    // Junk with a well-formed, wrong Ed25519 half: a real half over another message.
    let wrong_ed: Vec<Vec<u8>> = (0..SAMPLES)
        .map(|i| [&signed[(i + 1) % SIGNED].1[..SLH_AT], &signed[i % SIGNED].1[SLH_AT..]].concat())
        .collect();

    // Story 23.3 (DW-1583): GROUND junk. First the module checks itself against the crate: its walk must end at PK.root for a real signature.
    let (real_layers, real_root) = ground::walk(&signed[0].1[SLH_AT..], &slh_key, HYBRID_CONTEXT, &signed[0].0);
    assert_eq!(&real_root[..], &slh_key[16..], "the bench's SLH-DSA walk must agree with the crate on a real signature");
    let grind_tries: u64 = std::env::var("GROUND_TRIES").ok().and_then(|v| v.parse().ok()).unwrap_or(1 << 20);
    const GROUNDS: usize = 16;
    let mut ground_sigs: Vec<Vec<u8>> = Vec::with_capacity(GROUNDS);
    let (mut random_steps, mut ground_steps) = (0u64, 0u64);
    for g in 0..GROUNDS {
        let (msg, sig) = &signed[g % SIGNED];
        let mut slh_junk = noise(10_000 + g as u64, ground::SIG_BYTES);
        let (before, after) =
            ground::grind(&mut slh_junk, &slh_key, HYBRID_CONTEXT, msg, grind_tries, |t| noise(g as u64 * 1_000_003 + t, 16).try_into().expect("16 bytes"));
        random_steps += u64::from(before);
        ground_steps += u64::from(after);
        ground_sigs.push([&sig[..SLH_AT], &slh_junk[..]].concat());
    }
    println!(
        "ground junk: {GROUNDS} signatures, {grind_tries} tries a layer; WOTS+ chain steps over the 7 layers, mean {:.0} for random junk, {:.0} ground ({:.2}x); a real signature {}",
        random_steps as f64 / GROUNDS as f64,
        ground_steps as f64 / GROUNDS as f64,
        ground_steps as f64 / random_steps as f64,
        ground::total_steps(&real_layers),
    );

    println!("\n| check | median us | p99 us | worst us |\n|---|---|---|---|");
    let ed = VerifyingKey::from_bytes(&ed_key).expect("a key");
    row("Ed25519 verify_strict, valid", true, |i| {
        let (msg, sig) = &signed[i % SIGNED];
        ed.verify_strict(msg, &Signature::from_bytes(sig[..SLH_AT].try_into().expect("64 bytes")))
            .is_ok()
    });
    row("Ed25519 refusal (decode the key, verify_strict)", false, |i| {
        let msg = &signed[i % SIGNED].0;
        VerifyingKey::from_bytes(&ed_key)
            .expect("a key")
            .verify_strict(
                msg,
                &Signature::from_bytes(wrong_ed[i][..SLH_AT].try_into().expect("64 bytes")),
            )
            .is_ok()
    });
    row("hybrid, VALID", true, |i| {
        let (msg, sig) = &signed[i % SIGNED];
        HybridStrict::verify(&key, msg, sig)
    });
    row("SLH-DSA half alone, VALID", true, |i| {
        let (msg, sig) = &signed[i % SIGNED];
        let vk = SlhVerifyingKey::<Sha2_128s>::try_from(slh_key.as_slice()).expect("a key");
        let half = SlhSignature::<Sha2_128s>::try_from(&sig[SLH_AT..]).expect("7,856 bytes");
        vk.try_verify_with_context(msg, HYBRID_CONTEXT, &half).is_ok()
    });
    row(
        "hybrid refusal, COPIED valid Ed25519 half + junk SLH-DSA half",
        false,
        |i| HybridStrict::verify(&key, &signed[i % SIGNED].0, &copied[i]),
    );
    row("hybrid refusal, wrong Ed25519 half", false, |i| {
        HybridStrict::verify(&key, &signed[i % SIGNED].0, &wrong_ed[i])
    });
    row(
        "hybrid refusal, COPIED valid Ed25519 half + GROUND junk SLH-DSA half (DW-1583)",
        false,
        |i| HybridStrict::verify(&key, &signed[(i % GROUNDS) % SIGNED].0, &ground_sigs[i % GROUNDS]),
    );

    // Story 23.3 (DW-1577): what the signature memory saves a lane revalidation. After each block the lane re-judges up to 512 items, each a hybrid check of
    // a signature that already passed once. `verify_remembered` is the node's own call: a miss runs the full check, a hit is one Blake2b over the 64 + 32 +
    // 7,920 bytes and a map lookup. Per-check figures over the 64 distinct signatures; a lane of N items is N / 64 of a pass.
    {
        use tari_core::chain_storage::authority_sig::{signature_memory_stats, verify_remembered};
        let pass = || {
            let started = Instant::now();
            for (msg, sig) in &signed {
                assert!(black_box(verify_remembered(&key, msg, sig)));
            }
            started.elapsed()
        };
        let before = signature_memory_stats();
        let first = pass();
        let mid = signature_memory_stats();
        let hits_total: Duration = (0..20).map(|_| pass()).sum();
        let after = signature_memory_stats();
        let per_miss = first.as_secs_f64() * 1e6 / SIGNED as f64;
        let per_hit = hits_total.as_secs_f64() * 1e6 / (20 * SIGNED) as f64;
        println!(
            "\nsignature memory (DW-1577): {SIGNED} distinct valid signatures; first pass {} full verifications ({per_miss:.1} us each), then 20 passes {} hits ({per_hit:.2} us each)",
            mid.verified - before.verified,
            after.hits - mid.hits,
        );
        // The lane's byte cap (`LANE_MAX_BYTES`, four floor blocks of 32,768 B) holds about 16 hybrid items of 8 KB: that, not 512, is a lane full of them.
        for items in [16.0, 512.0] {
            println!(
                "revalidating {items:.0} items: {:.1} ms without the memory, {:.2} ms with it ({:.0}x){}",
                per_miss * items / 1e3,
                per_hit * items / 1e3,
                per_miss / per_hit,
                if items > 100.0 { " (DW-1577's premise of 512 items; the byte cap stops a lane of 8 KB items near 16)" } else { "" },
            );
        }
    }
}
