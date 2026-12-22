// Copyright 2026. The AggoraCoin Project
//
// Story 21.18: the header-range route's tests, in a file of their own so that only this `#[cfg(test)]` file (whose driver double must implement the trait's
// every verb) is exempt from the reachability guard, and the route itself is not.
use std::sync::atomic::{AtomicUsize, Ordering};

use tari_common_types::types::FixedHash;
use tari_core::chain_storage::chain_model_driver::{DrivenBlock, DrivenForkChoice, DrivenReorg, DrivenTemplate, DrivenTip, DriverError, DriverHealth};

use super::*;

const NET: Network = Network::LocalNet;

/// A whole header's canonical bytes: version 0, `height`, a parent of `height - 1`, time `1000 + height`, two roots, a RandomXM proof of work with no
/// data, a nonce.
fn header(height: u64) -> Vec<u8> {
    let mut h = 0u16.to_le_bytes().to_vec();
    h.extend_from_slice(&height.to_le_bytes());
    h.extend_from_slice(&[height.wrapping_sub(1) as u8; 32]);
    h.extend_from_slice(&(1_000 + height).to_le_bytes());
    h.extend_from_slice(&[0x11; 32]);
    h.extend_from_slice(&[0x22; 32]);
    h.push(0);
    h.extend_from_slice(&0u32.to_le_bytes());
    h.extend_from_slice(&7u64.to_le_bytes());
    h
}

/// A chain of heights 0..=tip whose every kept block costs `cost` bytes to read. Counts the reads.
struct Chain {
    tip: u64,
    floor: Option<u64>,
    cost: u64,
    reads: AtomicUsize,
}

impl Chain {
    fn new(tip: u64) -> Self {
        Chain { tip, floor: None, cost: 1_000, reads: AtomicUsize::new(0) }
    }
}

impl ChainModelDriver for Chain {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(Some(DrivenTip { height: self.tip, hash: FixedHash::from([self.tip as u8; 32]) }))
    }
    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        unreachable!()
    }
    fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        unreachable!()
    }
    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        unreachable!()
    }
    fn health(&self) -> Result<DriverHealth, DriverError> {
        unreachable!()
    }
    fn header_bytes_at(&self, h: u64) -> Result<Option<(Vec<u8>, u64)>, DriverError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok((h >= 1 && h <= self.tip && h >= self.floor.unwrap_or(0)).then(|| (header(h), self.cost)))
    }
    fn pruning_floor(&self) -> Result<Option<u64>, DriverError> {
        Ok(self.floor)
    }
}

fn driver(c: Chain) -> (Arc<Chain>, Option<Arc<dyn ChainModelDriver>>) {
    let c = Arc::new(c);
    let d: Arc<dyn ChainModelDriver> = c.clone();
    (c, Some(d))
}

fn ask(start_height: u64, end_height: u64) -> tari_rpc::AgcHeaderRangeRequest {
    tari_rpc::AgcHeaderRangeRequest { start_height, end_height }
}

/// The heights of the served headers, as the wallet reads them.
fn heights(r: &tari_rpc::AgcHeaderRangeResponse) -> Vec<u64> {
    let byte = wallet::evidence::network_byte(agc_constants::Network::LocalNet);
    r.headers.iter().map(|h| wallet::evidence::read_stripped_header(byte, h).expect("155 bytes").height).collect()
}

#[tokio::test]
async fn story_21_18_a_range_is_served_stripped_in_order_and_clamped_to_the_tip() {
    let (_, d) = driver(Chain::new(1_000));
    let r = respond(d.clone(), NET, ask(10, 13)).await.unwrap();
    assert_eq!((r.tip_height, r.max_range, heights(&r)), (1_000, MAX_AGC_HEADER_RANGE, vec![10, 11, 12]));
    assert!(r.headers.iter().all(|h| h.len() == wallet::evidence::STRIPPED_HEADER_BYTES));
    assert_eq!(heights(&respond(d.clone(), NET, ask(999, 1_050)).await.unwrap()), vec![999, 1_000]);
    assert!(respond(d.clone(), NET, ask(2_000, 2_010)).await.unwrap().headers.is_empty());
    assert_eq!(respond(d.clone(), NET, ask(0, 3)).await.unwrap_err().code(), tonic::Code::InvalidArgument, "the genesis is not served");
    assert_eq!(respond(d, NET, ask(9, 8)).await.unwrap_err().code(), tonic::Code::InvalidArgument);
    assert_eq!(respond(None, NET, ask(1, 2)).await.unwrap_err().code(), tonic::Code::Unimplemented);
}

/// I-10: exactly the cap is served; one more is refused by name and nothing is read.
#[tokio::test]
async fn story_21_18_a_range_over_the_budget_is_refused_without_a_read() {
    let (_, d) = driver(Chain::new(10_000));
    assert_eq!(respond(d, NET, ask(5, 5 + MAX_AGC_HEADER_RANGE)).await.unwrap().headers.len() as u64, MAX_AGC_HEADER_RANGE);
    let (c, d) = driver(Chain::new(10_000));
    for (start, end) in [(5, 5 + MAX_AGC_HEADER_RANGE + 1), (0, u64::MAX), (1, u64::MAX)] {
        let e = respond(d.clone(), NET, ask(start, end)).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::OutOfRange, "({start}, {end})");
        assert!(e.message().contains(&MAX_AGC_HEADER_RANGE.to_string()), "{}", e.message());
    }
    assert_eq!(c.reads.load(Ordering::SeqCst), 0);
    // The disk budget: big blocks give a short answer, never an empty one.
    let (c, d) = driver(Chain { cost: MAX_AGC_HEADER_READ_BYTES / 2, ..Chain::new(100) });
    assert_eq!(heights(&respond(d, NET, ask(1, 50)).await.unwrap()), vec![1, 2]);
    assert_eq!(c.reads.load(Ordering::SeqCst), 2);
    let (_, d) = driver(Chain { cost: MAX_AGC_HEADER_READ_BYTES * 3, ..Chain::new(100) });
    assert_eq!(heights(&respond(d, NET, ask(7, 9)).await.unwrap()), vec![7]);
    static NONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(0);
    let (_, d) = driver(Chain::new(5));
    assert_eq!(respond_bounded(&NONE, 0, d, NET, ask(1, 2)).await.unwrap_err().code(), tonic::Code::ResourceExhausted);
}

#[tokio::test]
async fn story_21_18_a_range_below_the_pruning_floor_names_the_floor() {
    let (c, d) = driver(Chain { floor: Some(500), ..Chain::new(1_000) });
    let e = respond(d.clone(), NET, ask(498, 502)).await.unwrap_err();
    assert_eq!(e.code(), tonic::Code::NotFound);
    assert!(e.message().starts_with("pruned below 500:"), "{}", e.message());
    assert_eq!(c.reads.load(Ordering::SeqCst), 0);
    assert_eq!(heights(&respond(d, NET, ask(500, 503)).await.unwrap()), vec![500, 501, 502]);
}

/// The wallet's compiled-in genesis hashes are what the NODE's own genesis function gives, on every network.
#[test]
fn story_21_18_the_wallets_genesis_hashes_are_the_nodes() {
    use tari_core::blocks::genesis_block::agc_genesis_id;
    for (mine, node) in [
        (agc_constants::Network::MainNet, Network::MainNet),
        (agc_constants::Network::TestNet, Network::TestNet),
        (agc_constants::Network::LocalNet, Network::LocalNet),
    ] {
        assert_eq!(wallet::chain::genesis_id(mine), agc_genesis_id(node), "{node:?}");
    }
}
