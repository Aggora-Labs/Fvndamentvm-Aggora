// Copyright 2026. The AggoraCoin Project
//
// Story 4.8 (T3): **the load generator of the two-machine measurement.** An EXAMPLE, test tooling, never shipped with the node; localnet only; `[CANDIDATE]` (I-9). One JSON line on
// stdout per call, everything else on stderr (as `agc_pay` does). It builds many REAL 1,551 B (first-payment) PLONK payments a block from ONE scan of the chain (DW-635: `agc_pay build`
// builds one note's payments per call and re-reads the kept chain each time), and offers them at a stated rate. No stand-in proof, no padding.
//
//   scan     the wallet's own scan of a live node (`GrpcChainSource`): the notes the wallet holds, each with its path in the wallet's tree (checked against the node's root)
//   build    `scan`, then N payments from N DISTINCT unspent, mature notes (each pays `--amount` atoms to the wallet's own address, or half the note with `--half`: two
//            outputs, so a mined payment nets one more note). Writes `payment-NNNNNN.agcpay` and `index.json` (each payment's nullifier, bytes and proving time; the tip height and
//            hash, the epoch and the root window it needs). Refuses N above the notes held, by name. `--kept-blocks <dir>` adds the coinbases of a node's kept chain
//            (DW-1034: only their spent nullifiers are read, hash-chain checked, so a chain that holds payments never fails the build; without it the node's payment-status route says which notes are spent. Either way a spent or pending note is never picked.)
//   fanout   `build --half --payments k`: spends k notes to self, two outputs each, so that after it is mined the wallet holds at least 2k distinct notes of their value
//   stock    the index's facts: how many payments, the tip they need, the epoch, the last block height they can be mined at; with `--current-height H` (or `--node`),
//            `fresh` and, if not, the refusal by name
//   submit   offers the stock at `--rate` a second round-robin over `--node` (repeat it), `--workers` threads; REFUSES a stale stock before the first offer;
//            records offered, accepted, each refusal by its verbatim reason, and how many offers started in each second
//
// ⚠️ A stock is valid only for blocks of ONE epoch (the claimed epoch must be the mining block's) and only while its root is in the node's 200-block window.
// On LocalNet an epoch is 10 blocks, so a stock for a long run is built per epoch. The harness checks `stock --node` before every `submit`.
use std::{path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use tari_transaction_components::consensus::ConsensusConstants;
use wallet::{
    enc::ScanKey,
    grpc::GrpcChainSource,
    hash::Hasher,
    scan::{self, ChainSource},
    store::Store,
};

#[path = "agc_chain/mod.rs"]
mod agc_chain;
use agc_chain::{
    hex, keys_of, load, open, read_spent,
    load::{Amount, ChainNullifiers, OnChain, StockIndex, StockSpec},
    NET,
};

#[derive(Parser)]
#[clap(about = "The Story 4.8 load generator: many real 1,551 B payments from one scan, offered at a stated rate (localnet only)")]
struct Cli {
    #[clap(subcommand)]
    cmd: Cmd,
}

#[derive(clap::Args, Clone)]
struct BuildArgs {
    #[clap(long)] wallet: PathBuf,
    /// The node the wallet scans (its gRPC address), which also names the tip the stock is built against.
    #[clap(long)] node: String,
    /// Optional: a node's `<data>/agc_blocks` on THIS host; its coinbases and spent nullifiers join the wallet's notes and its tree gives the paths.
    #[clap(long)] kept_blocks: Option<PathBuf>,
    #[clap(long)] out_dir: PathBuf,
    #[clap(long, default_value_t = 7)] city: u32,
    /// Prover threads (each loads its own pinned prover).
    #[clap(long, default_value_t = 1)] threads: usize,
}

#[derive(Subcommand)]
enum Cmd {
    Scan { #[clap(long)] wallet: PathBuf, #[clap(long)] node: String },
    Build {
        #[clap(flatten)] common: BuildArgs,
        #[clap(long)] payments: usize,
        /// Atoms each payment pays the wallet's own address (ignored with `--half`).
        /// Must leave re-spendable outputs (DW-1035): `build` refuses, with the number, an amount or a note that cannot.
        #[clap(long, default_value_t = 10_000_000)] amount: u64,
        /// Pay half of each note instead of `--amount`.
        #[clap(long)] half: bool,
    },
    Fanout {
        #[clap(flatten)] common: BuildArgs,
        /// How many notes to spend (each becomes two).
        #[clap(long)] notes: usize,
    },
    Stock {
        #[clap(long)] index: PathBuf,
        #[clap(long)] current_height: Option<u64>,
        #[clap(long)] node: Option<String>,
    },
    Submit {
        #[clap(long)] index: PathBuf,
        /// A node to offer to (repeat for several: offers are round-robin).
        #[clap(long = "node", required = true)] nodes: Vec<String>,
        /// Payments a second.
        #[clap(long)] rate: f64,
        #[clap(long, default_value_t = 4)] workers: usize,
        #[clap(long)] limit: Option<usize>,
        /// Offer even if the stock is stale (to SEE a node's refusal); the staleness is still printed.
        #[clap(long)] no_check: bool,
    },
}

fn chain_tip(node: &str) -> Result<(u64, String), String> {
    let mut src = GrpcChainSource::new(node).map_err(|e| format!("{e:?}"))?;
    let t = src.tip().map_err(|e| e.to_string())?;
    Ok((t.height, hex(&t.hash)))
}

fn scan_wallet(h: &mut Hasher, store: &mut Store, node: &str) -> Result<Value, String> {
    let keys = keys_of(store, h)?;
    let key = ScanKey::from_keys(&keys).ok_or("the wallet's view key is not usable")?;
    // Story 16.38: the load harness scans LocalNet nodes, so the wallet's tree starts with LocalNet's first leaf.
    let mut source = GrpcChainSource::new(node).map_err(|e| format!("{e:?}"))?.with_network(agc_constants::Network::LocalNet);
    let report = scan::sync(store, &key, &mut source, h).map_err(|f| f.to_string())?;
    let notes = store.notes().map_err(|e| e.to_string())?.len();
    Ok(json!({"blocks_scanned": report.blocks_scanned, "found": report.found.len(), "notes_held": notes, "last_scanned_height": store.last_scanned_height()}))
}

/// DW-1034: the node's own payment-status route as a [`ChainNullifiers`]. A probe carries only the nullifier (bytes 32..64 of a 64 byte stand-in; the node reads the
/// nullifier and compares it, nothing is submitted): `Included` means the chain spent it, `Pending` that the pool holds it.
struct NodeNullifiers(wallet::grpc::GrpcTransport);

impl ChainNullifiers for NodeNullifiers {
    fn nullifier(&self, nf: &[u8; 32]) -> Result<OnChain, String> {
        let mut probe = [0u8; 64];
        probe[32..].copy_from_slice(nf);
        Ok(match self.0.status(&probe).map_err(|e| format!("the node's status of a nullifier: {e:?}"))?.state {
            wallet::grpc::PaymentState::Unknown => OnChain::Unseen,
            wallet::grpc::PaymentState::Pending => OnChain::Pending,
            wallet::grpc::PaymentState::Included { .. } => OnChain::Spent,
        })
    }
}

fn build(c: BuildArgs, payments: usize, amount: Amount) -> Result<Value, String> {
    let epoch_len = ConsensusConstants::agc_blocks_per_epoch(NET);
    let maturity = ConsensusConstants::agc_coinbase_maturity(NET);
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let mut store = open(&c.wallet)?;
    // ONE scan of the chain: the wallet's own, against a live node.
    let scanned = scan_wallet(&mut h, &mut store, &c.node)?;
    let (tip_height, tip_hash) = chain_tip(&c.node)?;
    let keys = keys_of(&store, &mut h)?;
    // DW-1034: the notes and their paths are the wallet's own (scanned, root-checked); the spent set comes from the kept blocks when given (the blocks the node holds,
    // checked link by link) and else from the node's status route, so a spent note is never picked whether or not `agc_pay confirm` ran.
    let cands = load::candidates(&mut h, &keys, &store, None, epoch_len, maturity, tip_height)?;
    let (cands, dropped) = match &c.kept_blocks {
        Some(dir) => load::drop_spent_on_chain(&mut h, &keys, cands, &read_spent(dir, tip_height, &tip_hash)?)?,
        None => load::drop_spent_on_chain(&mut h, &keys, cands, &NodeNullifiers(wallet::grpc::GrpcTransport::new(&c.node).map_err(|e| format!("{e:?}"))?))?,
    };
    for nf in &dropped.spent {
        store.mark_spent(nf).map_err(|e| e.to_string())?;
    }
    let epoch = u32::try_from((tip_height + 1) / epoch_len).map_err(|_| "epoch")?;
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    let spec = StockSpec { payments, amount, city: c.city, epoch, threads: c.threads };
    let index = load::build_stock(&entropy, keys.pair_address().clone(), &cands, &spec, tip_height, &tip_hash, epoch_len, &c.out_dir)?;
    // Story 21.26a: every payment of the stock is recorded, in one save, before the index that `submit` offers them from is written.
    let sent: Vec<_> = index.payments.iter().filter_map(|p| p.sent.clone()).collect();
    store.record_sent(&sent).map_err(|e| e.to_string())?;
    let index_path = c.out_dir.join("index.json");
    std::fs::write(&index_path, serde_json::to_vec_pretty(&index).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", index_path.display()))?;
    let total_prove: u64 = index.payments.iter().map(|p| p.prove_ms).sum();
    Ok(json!({
        "index": index_path, "payments": index.payments.len(), "distinct_notes_held": cands.len(), "tip_height": tip_height, "epoch": epoch,
        "wire_bytes": index.payments.first().map(|p| p.wire_bytes), "threads": index.threads, "wall_ms": index.wall_ms,
        "mean_prove_ms": total_prove / index.payments.len().max(1) as u64, "scan": scanned,
        "dropped_spent_on_chain": dropped.spent.len(), "dropped_pending_on_chain": dropped.pending,
        "valid_block_heights": index.valid_block_heights(),
    }))
}

fn read_index(path: &PathBuf) -> Result<StockIndex, String> {
    serde_json::from_slice(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(cmd: Cmd) -> Result<Value, String> {
    match cmd {
        Cmd::Scan { wallet, node } => {
            let mut h = Hasher::new().map_err(|e| e.to_string())?;
            let mut store = open(&wallet)?;
            scan_wallet(&mut h, &mut store, &node)
        },
        Cmd::Build { common, payments, amount, half } => build(common, payments, if half { Amount::HalfOfNote } else { Amount::Fixed(amount) }),
        Cmd::Fanout { common, notes } => build(common, notes, Amount::HalfOfNote),
        Cmd::Stock { index, current_height, node } => {
            let idx = read_index(&index)?;
            let tip = match (current_height, node) {
                (Some(h), _) => Some(h),
                (None, Some(n)) => Some(chain_tip(&n)?.0),
                (None, None) => None,
            };
            let (first, last) = idx.valid_block_heights();
            let mut v = json!({
                "payments": idx.payments.len(), "built_at_tip": idx.tip_height, "tip_hash": idx.tip_hash, "epoch": idx.epoch, "epoch_len": idx.epoch_len,
                "root_window_len": idx.root_window_len, "last_valid_tip": idx.last_valid_tip(), "mineable_in_blocks": [first, last],
            });
            if let Some(t) = tip {
                match load::check_fresh(&idx, t) {
                    Ok(()) => v["fresh"] = json!(true),
                    Err(why) => {
                        v["fresh"] = json!(false);
                        v["why"] = json!(why);
                    },
                }
                v["current_tip"] = json!(t);
            }
            Ok(v)
        },
        Cmd::Submit { index, nodes, rate, workers, limit, no_check } => {
            let idx = read_index(&index)?;
            let tip = chain_tip(&nodes[0])?.0;
            let stale = load::check_fresh(&idx, tip).err();
            if let (Some(why), false) = (&stale, no_check) {
                return Err(why.clone());
            }
            let started = std::time::Instant::now();
            let summary = load::paced_submit(&idx, &nodes, rate, workers, limit)?;
            let secs = started.elapsed().as_secs_f64();
            Ok(json!({
                "rate_asked": rate, "achieved_per_second_overall": summary.offered as f64 / secs.max(1e-9), "seconds": secs, "stale_but_offered": stale,
                "summary": serde_json::to_value(&summary).map_err(|e| e.to_string())?,
            }))
        },
    }
}

fn main() -> ExitCode {
    match run(Cli::parse().cmd) {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        },
        Err(e) => {
            eprintln!("agc_load: {e}");
            ExitCode::FAILURE
        },
    }
}

#[cfg(test)]
mod tests {
    use super::agc_chain::load::*;
    use super::agc_chain::{load, read_spent};
    use super::{ChainNullifiers, OnChain};
    use wallet::hash::Hasher;
    use std::collections::HashSet;
    use wallet::{keys::Keys, note::Note};

    fn wallet_keys(h: &mut Hasher) -> Keys {
        Keys::from_entropy(&[9u8; 16], agc_constants::Network::LocalNet, h).unwrap()
    }

    fn prepared(h: &mut Hasher, keys: &Keys, amount: u64, stamp: u32, r: u8) -> load::Prepared {
        let mut note = Note::new(h, keys.address().pk, amount, [r; 32], stamp).unwrap();
        note.leaf_index = Some(u64::from(r));
        load::Prepared { note, membership: wallet::send::Membership { root: [0; 32], index: u64::from(r), path: Vec::new() } }
    }

    /// DW-1034: a note whose nullifier the chain holds spent (or pending) is dropped without any `confirm`, and the spent nullifiers come back for the wallet to record.
    #[test]
    fn a_note_the_chain_spent_is_never_picked_without_a_confirm() {
        let mut h = Hasher::new().unwrap();
        let keys = wallet_keys(&mut h);
        let cands: Vec<_> = (1..=4).map(|r| prepared(&mut h, &keys, 5_000_000_000, 0, r)).collect();
        let nf = |c: &load::Prepared, h: &mut Hasher| c.note.nullifier(h, keys.spend_key()).unwrap();
        struct Chain(HashSet<[u8; 32]>, HashSet<[u8; 32]>);
        impl ChainNullifiers for Chain {
            fn nullifier(&self, n: &[u8; 32]) -> Result<OnChain, String> {
                Ok(if self.0.contains(n) { OnChain::Spent } else if self.1.contains(n) { OnChain::Pending } else { OnChain::Unseen })
            }
        }
        let chain = Chain(HashSet::from([nf(&cands[0], &mut h), nf(&cands[1], &mut h)]), HashSet::from([nf(&cands[2], &mut h)]));
        let want_kept = cands[3].note.commitment;
        let want_spent = [nf(&cands[0], &mut h), nf(&cands[1], &mut h)];
        let (kept, dropped) = load::drop_spent_on_chain(&mut h, &keys, cands, &chain).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].note.commitment, want_kept);
        assert_eq!(dropped.spent, want_spent.to_vec());
        assert_eq!(dropped.pending, 1);
        // a nullifier set (what the kept-blocks reader returns) is a chain source too
        let set: HashSet<[u8; 32]> = HashSet::from([want_spent[0]]);
        assert_eq!(set.nullifier(&want_spent[0]), Ok(OnChain::Spent));
        assert_eq!(set.nullifier(&want_spent[1]), Ok(OnChain::Unseen));
    }

    /// DW-1034: the kept-blocks spent reader does not rebuild the tree, so an empty directory fails by name (a missing block) and never with a `note_root` message.
    #[test]
    fn the_spent_reader_names_a_missing_block_and_never_a_note_root() {
        let dir = std::env::temp_dir().join(format!("agc-load-spent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let e = read_spent(&dir, 3, &"00".repeat(32)).unwrap_err();
        assert!(e.contains("00000000000000000001.agcblock") && !e.contains("note_root"), "{e}");
        assert!(read_spent(&dir, 0, &"00".repeat(32)).unwrap_err().contains("kept chain ends at"), "height 0 is the genesis, not the tip");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// DW-1035: the minimum note is `amount + owed + fee` by the wallet's rule: with no age (owed 0) it is exactly `amount + fee`, and at age 1 it covers its own `owed`.
    #[test]
    fn the_least_note_for_an_amount_is_amount_plus_owed_plus_fee() {
        let table = wallet::view::k_table().unwrap();
        let fee = u128::from(wallet::send::fee_for_size(wallet::pair_pay::WIRE_LEN_FIRST));
        assert_eq!(load::min_note_to_spend(&table, 10_000_000, 0), 10_000_000 + fee);
        let v = load::min_note_to_spend(&table, 10_000_000, 1);
        assert!(v > 10_000_000 + fee, "age 1 owes something");
        assert!(v - phase1_math::owed(v, table.k(1)) >= 10_000_000 + fee, "it covers the amount and the fee");
        assert!(v - 1 - phase1_math::owed(v - 1, table.k(1)) < 10_000_000 + fee, "and is the least that does");
    }

    /// DW-1035: the 10,000,000-atom output of a mined payment is refused as an input for the same amount, with the numbers; a big note passes; a note whose change is dust is refused.
    #[test]
    fn a_dust_output_is_refused_with_the_number_and_a_big_note_passes() {
        let mut h = Hasher::new().unwrap();
        let keys = wallet_keys(&mut h);
        let table = wallet::view::k_table().unwrap();
        let small = prepared(&mut h, &keys, 10_000_000, 0, 1).note;
        let e = load::check_note_for_amount(&table, &small, 1, 10_000_000).unwrap_err();
        assert!(e.contains("10000000") && e.contains("cannot pay") && e.contains("the least note is"), "{e}");
        let big = prepared(&mut h, &keys, 8_796_000_000_000, 0, 2).note;
        assert!(load::check_note_for_amount(&table, &big, 1, 10_000_000).is_ok());
        assert!(load::check_note_for_amount(&table, &big, 1, big.amount / 2).is_ok());
        // the payment's own output below the floor: refused with the floor
        let e = load::check_note_for_amount(&table, &big, 1, 5).unwrap_err();
        assert!(e.contains("the payment's own output") && e.contains("a later stock needs to re-spend"), "{e}");
        // change that is dust: a note that barely covers the payment
        let barely = prepared(&mut h, &keys, 10_000_000 + 695_532 + 1_000_000, 0, 3).note;
        let e = load::check_note_for_amount(&table, &barely, 0, 10_000_000).unwrap_err();
        assert!(e.contains("its change"), "{e}");
    }

    /// DW-1035: a stock with too few notes that can fund it is refused by name before any prover starts, naming how many qualify and why the first did not.
    #[test]
    fn fanout_over_notes_too_small_to_respend_is_refused_with_the_number() {
        let mut h = Hasher::new().unwrap();
        let keys = wallet_keys(&mut h);
        let cands = vec![prepared(&mut h, &keys, 3_000_000, 0, 1), prepared(&mut h, &keys, 3_000_000, 0, 2)];
        let spec = StockSpec { payments: 2, amount: Amount::HalfOfNote, city: 7, epoch: 1, threads: 1 };
        let e = load::build_stock(&[9u8; 16], keys.pair_address().clone(), &cands, &spec, 5, &"00".repeat(32), 10, std::path::Path::new("/nonexistent-never-created")).unwrap_err();
        assert!(e.contains("refusing --payments 2") && e.contains("only 0 distinct unspent") && e.contains("re-spendable"), "{e}");
    }


    fn index(tip: u64, epoch: u32) -> StockIndex {
        StockIndex { tip_height: tip, tip_hash: "ab".repeat(32), epoch, epoch_len: 10, root_window_len: 200, threads: 1, wall_ms: 0, payments: Vec::new() }
    }

    /// A stock built at tip 12 (epoch of block 13 is 1) is fresh for the rest of epoch 1 and refused, by name, from block 20 on and once its root left the window.
    #[test]
    fn a_stock_past_its_epoch_or_its_window_is_refused_by_name() {
        let i = index(12, 1);
        assert_eq!(i.valid_block_heights(), (13, 19));
        for tip in 12..=18 {
            assert!(check_fresh(&i, tip).is_ok(), "tip {tip}");
        }
        let e = check_fresh(&i, 19).unwrap_err();
        assert!(e.starts_with("stale stock") && e.contains("epoch 1"), "{e}");
        // an epoch long enough that the window is what runs out: built at tip 12 with a 10_000-block epoch, the root leaves at tip 212
        let mut long = index(12, 0);
        long.epoch_len = 10_000;
        assert!(check_fresh(&long, 211).is_ok());
        let e = check_fresh(&long, 212).unwrap_err();
        assert!(e.starts_with("stale stock") && e.contains("window"), "{e}");
        // and a stock cannot be offered before the tip it was built against
        assert!(check_fresh(&i, 5).is_err());
    }

    #[test]
    fn the_index_round_trips_and_names_the_root_window() {
        let mut i = index(40, 4);
        i.payments.push(StockEntry { file: "p/payment-000000.agcpay".into(), nullifier: "cd".repeat(32), wire_bytes: 1_551, prove_ms: 4100, note_amount: 5, sent: None });
        let back: StockIndex = serde_json::from_slice(&serde_json::to_vec(&i).unwrap()).unwrap();
        assert_eq!(back, i);
        assert_eq!(StockIndex { root_window_len: 200, ..back }.root_window_len, tari_core::chain_storage::roots::ROOT_WINDOW_LEN, "the index records the node's own constant");
    }

    /// The pacing schedule: payment `i` is due at `i / rate` seconds after the start, so 386 a second means one every 2.59 ms and 3.86 a second one every 259 ms.
    #[test]
    fn the_schedule_is_i_over_rate_and_never_drifts() {
        assert!((due_offset_secs(386, 386.0) - 1.0).abs() < 1e-12);
        assert!((due_offset_secs(1, 3.86) - 0.259_067).abs() < 1e-5);
        assert_eq!(due_offset_secs(0, 10.0), 0.0);
    }

    #[test]
    fn a_run_counts_each_refusal_by_its_verbatim_reason_and_each_second() {
        let mut s = SubmitSummary::default();
        s.record(0, Offer::Accepted);
        s.record(0, Offer::Refused("NullifierConflict".into()));
        s.record(2, Offer::Refused("NullifierConflict".into()));
        s.record(2, Offer::Unreachable("connection refused".into()));
        let mut t = SubmitSummary::default();
        t.record(1, Offer::Accepted);
        s.merge(t);
        assert_eq!((s.offered, s.accepted, s.unreachable), (5, 2, 1));
        assert_eq!(s.refused.get("NullifierConflict"), Some(&2));
        assert_eq!(s.per_second, vec![2, 1, 2]);
        assert_eq!(s.unreachable_detail.as_deref(), Some("connection refused"));
    }

    /// `--payments` above the notes held is refused by name before any prover starts (no assets needed).
    #[test]
    fn building_more_payments_than_distinct_notes_is_refused_by_name() {
        let spec = StockSpec { payments: 3, amount: Amount::Fixed(1), city: 7, epoch: 0, threads: 1 };
        let mut h = wallet::hash::Hasher::new().unwrap();
        let addr = wallet::keys::Keys::from_entropy(&[7u8; 16], agc_constants::Network::LocalNet, &mut h).unwrap().pair_address().clone();
        let e = build_stock(&[7u8; 16], addr, &[], &spec, 5, &"00".repeat(32), 10, std::path::Path::new("/nonexistent-never-created")).unwrap_err();
        assert!(e.contains("refusing --payments 3") && e.contains("only 0 distinct unspent"), "{e}");
    }
}
