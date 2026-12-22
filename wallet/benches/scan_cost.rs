//! Story 3.2's benchmark, on the pair-key format (Story 24.7a, D-848): what the wallet's scan costs per output and per block. Under the pair-key format the cost
//! driver is the HANDSHAKE, one per first payment: an ECDH on Grumpkin with the view key and one ML-KEM-512 decapsulation, on the trailer of the payment's slot 0
//! output; every output then costs a 4-byte tag compare against the watched tags and the wallet's own change tag (a keyed BLAKE2b of its commitment). Story 1.6's
//! measurement of the old format (`docs/note-encryption.md`, "Scanning cost": view-tag path 128.7 us an output in a short run, ~185 us once the laptop settles, on an
//! Intel i5-1135G7, one thread) is the reference for the ECDH alone. Run: `cargo bench -p wallet --bench scan_cost` (from `wallet/`: `cargo bench --bench scan_cost`).
//! Needs no prover and no `bb` (retired by Story 14.8): the scan is pure Rust. Prints the machine, so the numbers can be recorded with it.
//!
//! ⭐ **Story 24.7b (D-848, D-901 item 6): the cost of the persisted pair state**, the second half of this file (`pair_count_rows`): a wallet that holds 0, 100 and 10,000 pairs
//! scans one block of repeat payments, and what it costs is printed: the time of the scan, the time to load the pairs from the wallet file (every scan does it), the bytes
//! the node serves for the block (payload: a 4 B tag and, on a first payment, the 800 B trailer, and 72 B of commitment and ciphertext per encrypted output; gRPC framing
//! not counted), and the size of the wallet file. It asserts nothing about a threshold: the rulings give none, and the figures go to the report (Story 24.7b, G5).
//! The first half is the handshake trial and the merchant case (every payment a first payment).
//! `SCAN_BENCH_PAIRS` (default `0,100,10000`) and `SCAN_BENCH_BLOCK_PAYMENTS` (default 1000) change the second half.
//!
//! Not a criterion run: a fixed block, paired repetitions, min and median, the same shape as `bench/note_encryption`.
use std::time::Instant;
use wallet::enc::ScanKey;
use wallet::hash::Hasher;
use wallet::keys::Keys;
use wallet::pair::{handshake, seal_change_nobody_holds, seal_recipient, TRAILER_LEN};
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, SourceError, Tip};
use wallet::store::{Kdf, Store};

struct OneBlock {
    compact: Vec<CompactOutput>,
    full: Vec<FullOutput>,
}

impl ChainSource for OneBlock {
    fn tip(&mut self) -> Result<Tip, SourceError> {
        Ok(Tip { height: 1, hash: [1; 32] })
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        Ok(BlockMeta { height, hash: [1; 32], prev_hash: [0; 32], epoch: wallet::view::epoch_of_height(self.network(), height), first_index: 0, output_count: self.compact.len() as u32 })
    }
    fn compact_outputs(&mut self, _: u64) -> Result<Vec<CompactOutput>, SourceError> {
        Ok(self.compact.clone())
    }
    fn full_outputs(&mut self, _: u64, p: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Ok(p.iter().map(|&i| self.full[i as usize].clone()).collect())
    }
}

fn median(v: &mut Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

fn report(name: &str, n: usize, unit: &str, mut us: Vec<f64>) {
    let min = us.iter().cloned().fold(f64::MAX, f64::min);
    let med = median(&mut us);
    println!("{name:<46} min {:>8.1} us/{unit}   median {:>8.1} us/{unit}   ({} {unit}s, {} reps)", min / n as f64, med / n as f64, n, us.len());
}

fn main() {
    let n: usize = std::env::var("SCAN_BENCH_OUTPUTS").ok().and_then(|s| s.parse().ok()).unwrap_or(2000).max(8);
    let reps: usize = std::env::var("SCAN_BENCH_REPS").ok().and_then(|s| s.parse().ok()).unwrap_or(7).max(1);
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string()))
        .unwrap_or_else(|| "unknown".into());
    println!("machine: {cpu}; {} logical CPUs; one thread; release build", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0));

    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let key = ScanKey::from_keys(&me).unwrap();
    let others: Vec<Keys> = (0..8).map(|_| Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap().1).collect();
    let n = n & !1;
    println!("building a block of {n} outputs, {} first payments (8 of them to me)...", n / 2);
    // The pair-key layout: a payment is TWO outputs (slot 0 the recipient's, with the 800 B handshake trailer of a first payment; slot 1 the sender's change), so a block of
    // n outputs is n / 2 payments, each of them a first payment here (the worst case for a scan: every payment costs a handshake).
    let mut trailers: Vec<[u8; TRAILER_LEN]> = Vec::with_capacity(n / 2);
    let mut compact: Vec<CompactOutput> = Vec::with_capacity(n);
    let mut full: Vec<FullOutput> = Vec::with_capacity(n);
    for i in 0..n / 2 {
        let mine = i % (n / 16).max(1) == 0 && i / (n / 16).max(1) < 8;
        let to = if mine { &me } else { &others[i % others.len()] };
        let mut rs = [0u8; 32];
        rs[..8].copy_from_slice(&(i as u64).to_le_bytes());
        rs[8] = 0xA5;
        let hs = handshake(to.pair_address()).unwrap();
        // Epoch 0: the one block is height 1, and the scan holds its epoch to its height (Story 21.1).
        let main = seal_recipient(&mut h, &hs.pair_key, 0, &to.address().pk, 1 + i as u64, &rs, 0).unwrap();
        let change = seal_change_nobody_holds(&mut h, &others[0].address().pk, 1, &[7; 32], 0).unwrap();
        compact.push(CompactOutput { tag: main.tag, trailer: Some(Box::new(hs.trailer)), encrypted: true, slot: 0 });
        compact.push(CompactOutput { tag: change.tag, trailer: None, encrypted: true, slot: 1 });
        full.push(FullOutput { commitment: main.commitment, ciphertext: main.ciphertext });
        full.push(FullOutput { commitment: change.commitment, ciphertext: change.ciphertext });
        trailers.push(hs.trailer);
    }

    let mut t_handshake = vec![];
    let mut t_sync = vec![];
    let mut store_refused = false;
    let mut stats = None;
    for _ in 0..reps {
        // The reference: the handshake alone, one per payment (an ECDH and one decapsulation), as `Payee` does on each trailer.
        let t = Instant::now();
        for trailer in &trailers {
            let _ = std::hint::black_box(me.pair_keys().accept(trailer).unwrap());
        }
        t_handshake.push(t.elapsed().as_secs_f64() * 1e6);

        // Everything: both passes, the commitment checks, and the store write.
        let dir = std::env::temp_dir().join(format!("agc-scan-bench-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("w.agcw");
        let _ = std::fs::remove_file(&path);
        // Story 3.6 finding: `Store::create` publishes with `hard_link`, which Android's shell context refuses (EACCES). On the phone the
        // whole-scan row is skipped and says so; the handshake row above it does not touch the store.
        let mut store = match Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, me.address(), true) {
            Ok(s) => s,
            Err(e) => {
                if !store_refused {
                    println!("store create refused here ({e:?}): the whole-scan row is skipped");
                }
                store_refused = true;
                let _ = std::fs::remove_dir_all(&dir);
                continue;
            }
        };
        let mut src = OneBlock { compact: compact.clone(), full: full.clone() };
        let t = Instant::now();
        let rep = sync(&mut store, &key, &mut src, &mut h).unwrap();
        t_sync.push(t.elapsed().as_secs_f64() * 1e6);
        assert_eq!(rep.found.len(), 8, "all eight of my notes");
        stats = Some(rep.stats);
        let _ = std::fs::remove_dir_all(&dir);
    }
    if let Some(st) = stats {
        println!("handshakes tried {} (one per payment), tag matches {} (8 are mine), dropped {}", st.ecdh, st.tag_matches, st.dropped);
    }
    report("handshake (ECDH + decapsulation)", n / 2, "payment", t_handshake);
    if !t_sync.is_empty() {
        report("whole scan: both passes + commitments + save", n, "output", t_sync);
    }
    println!("Story 1.6 (bench/note_encryption, i5-1135G7): 128.7 us/output view-tag path in a short run; ~185 us once settled (the ECDH alone, the old format).");
    println!(
        "wire lengths (the builders' constants; the ten-process leg measures them on the chain): repeat {} B, first {} B, repeat two-input {} B, first two-input {} B",
        wallet::pair_pay::WIRE_LEN,
        wallet::pair_pay::WIRE_LEN_FIRST,
        wallet::pair_pay::WIRE_LEN_TWO,
        wallet::pair_pay::WIRE_LEN_TWO_FIRST
    );
    pair_count_rows(&mut h, reps);
}

/// A chain of blocks, served from memory, that counts the payload bytes it serves.
struct Blocks {
    blocks: Vec<(Vec<CompactOutput>, Vec<FullOutput>)>,
    compact_bytes: usize,
    full_bytes: usize,
}

/// A block hash that is different at every height (the height's full eight bytes, then a fixed fill), so no two blocks of a long chain look alike.
fn hash_of(height: u64) -> [u8; 32] {
    let mut h = [0xA7u8; 32];
    h[..8].copy_from_slice(&height.to_le_bytes());
    h
}

impl ChainSource for Blocks {
    fn tip(&mut self) -> Result<Tip, SourceError> {
        let n = self.blocks.len() as u64;
        Ok(Tip { height: n, hash: hash_of(n) })
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        let first: usize = self.blocks[..height as usize - 1].iter().map(|b| b.0.len()).sum();
        Ok(BlockMeta {
            height,
            hash: hash_of(height),
            prev_hash: if height == 1 { [0; 32] } else { hash_of(height - 1) },
            epoch: wallet::view::epoch_of_height(self.network(), height),
            first_index: first as u64,
            output_count: self.blocks[height as usize - 1].0.len() as u32,
        })
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        let c = self.blocks[height as usize - 1].0.clone();
        self.compact_bytes += c.iter().map(|o| 4 + o.trailer.as_ref().map_or(0, |t| t.len())).sum::<usize>();
        Ok(c)
    }
    fn full_outputs(&mut self, height: u64, p: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        self.full_bytes += p.len() * (32 + 40);
        Ok(p.iter().map(|&i| self.blocks[height as usize - 1].1[i as usize].clone()).collect())
    }
}

/// A wallet that holds `pairs` pairs scans one block of `payments` repeat payments (8 of them to it, the rest to others): the time, the pairs' load, the bytes, the file.
fn pair_count_rows(h: &mut Hasher, reps: usize) {
    let counts: Vec<usize> = std::env::var("SCAN_BENCH_PAIRS")
        .ok()
        .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![0, 100, 10_000]);
    assert!(!counts.is_empty(), "SCAN_BENCH_PAIRS gave no pair counts: write it as a comma-separated list of whole numbers, e.g. 0,100,10000");
    let payments: usize = std::env::var("SCAN_BENCH_BLOCK_PAYMENTS").ok().and_then(|s| s.parse().ok()).unwrap_or(1000).max(8);
    println!("\n-- the persisted pair state: one block of {payments} repeat payments (8 to me) scanned by a wallet that holds N pairs --");
    for pairs in counts {
        let (entropy, me) = Keys::generate(agc_constants::Network::MainNet, h).unwrap();
        let key = ScanKey::from_keys(&me).unwrap();
        let other = Keys::generate(agc_constants::Network::MainNet, h).unwrap().1;
        // Block 1: `pairs` first payments to me, each a pair (the cost of building them is not measured).
        let (mut c1, mut f1, mut keys) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..pairs {
            let hs = handshake(me.pair_address()).unwrap();
            let main = seal_recipient(h, &hs.pair_key, 0, &me.address().pk, 1 + i as u64, &[i as u8; 32], 0).unwrap();
            let change = seal_change_nobody_holds(h, &other.address().pk, 1, &[7; 32], 0).unwrap();
            c1.push(CompactOutput { tag: main.tag, trailer: Some(Box::new(hs.trailer)), encrypted: true, slot: 0 });
            c1.push(CompactOutput { tag: change.tag, trailer: None, encrypted: true, slot: 1 });
            f1.push(FullOutput { commitment: main.commitment, ciphertext: main.ciphertext });
            f1.push(FullOutput { commitment: change.commitment, ciphertext: change.ciphertext });
            keys.push(hs.pair_key);
        }
        // Block 2: repeat payments (counter 1, no trailer): the first 8 under my pairs when I hold that many, the rest under a pair of someone else's.
        let (mut c2, mut f2) = (Vec::new(), Vec::new());
        let stranger = handshake(other.pair_address()).unwrap();
        for i in 0..payments {
            let (to, k) = if i < 8 && i < keys.len() { (&me, &keys[i]) } else { (&other, &stranger.pair_key) };
            let main = seal_recipient(h, k, 1 + i as u64, &to.address().pk, 100 + i as u64, &[(i + 1) as u8; 32], 0).unwrap();
            let change = seal_change_nobody_holds(h, &other.address().pk, 1, &[9; 32], 0).unwrap();
            c2.push(CompactOutput { tag: main.tag, trailer: None, encrypted: true, slot: 0 });
            c2.push(CompactOutput { tag: change.tag, trailer: None, encrypted: true, slot: 1 });
            f2.push(FullOutput { commitment: main.commitment, ciphertext: main.ciphertext });
            f2.push(FullOutput { commitment: change.commitment, ciphertext: change.ciphertext });
        }
        let dir = std::env::temp_dir().join(format!("agc-scan-bench-pairs-{}-{pairs}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("base.agcw");
        let mut src = Blocks { blocks: vec![(c1, f1)], compact_bytes: 0, full_bytes: 0 };
        {
            let mut store = Store::create(&base, "pw", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, me.address(), true).unwrap();
            sync(&mut store, &key, &mut src, h).unwrap();
        }
        let file_bytes = std::fs::metadata(&base).map(|m| m.len()).unwrap_or(0);
        src.blocks.push((c2, f2));
        let (mut t_scan, mut t_load, mut served) = (vec![], vec![], (0, 0));
        for r in 0..reps {
            let copy = dir.join(format!("rep{r}.agcw"));
            std::fs::copy(&base, &copy).unwrap();
            let mut store = Store::open(&copy, "pw").unwrap();
            let t = Instant::now();
            let _ = std::hint::black_box(store.payee(me.pair_keys().clone()).unwrap());
            t_load.push(t.elapsed().as_secs_f64() * 1e6);
            let before = (src.compact_bytes, src.full_bytes);
            let t = Instant::now();
            let rep = sync(&mut store, &key, &mut src, h).unwrap();
            t_scan.push(t.elapsed().as_secs_f64() * 1e6);
            served = (src.compact_bytes - before.0, src.full_bytes - before.1);
            assert_eq!(rep.found.len(), 8.min(pairs), "my repeats are found under the pairs the file kept");
            let _ = std::fs::remove_file(&copy);
        }
        println!("N = {pairs:>6} pairs: wallet file {file_bytes} B; block served {} B compact + {} B full for {} outputs", served.0, served.1, 2 * payments);
        report("  load the pairs from the file", pairs.max(1), "pair", t_load);
        report("  scan the block", 2 * payments, "output", t_scan);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
