// Copyright 2026. The AggoraCoin Project
//
// Story 9.2 (D-131, option a): **the `GetAgcPublicNotes` answer**, kept out of the server's trait impl so it can be tested without building
// a node (as `view_tags` and `agc_payments` are). ADDITIVE: it sits beside the Tari methods and is served only through the driver in the
// `ChainModelHandle`; it answers `Unimplemented` while the slot is empty.
//
// A wallet's by-`pk` pass over PUBLIC notes (the matured coinbase, the Foundation's payments, the stage releases) needs, for each block,
// its hash and leaf span and the openings of those notes. `agc_pay` read them from the node's LMDB store; this is the route that replaces
// that for a wallet. It serves only what blocks already publish (no new state), and adds no link from a release to its award beyond the
// block body (I-7: the award-table read is Story 9.3's). ENCRYPTED outputs and a live view-tag source are NOT here (Story 9.5, DW-178).
//
// ⛔ **I-10 (D-26): one request cannot cost O(chain).** The range of blocks has a named maximum (`MAX_PUBLIC_NOTE_RANGE`) that is checked
// FIRST, by arithmetic alone and BEFORE the range is clamped to the chain, and a request over it is refused with `out_of_range` and the
// maximum in the message, never truncated (the `GetViewTags` pattern). A read draws on the same bound as status and counter reads, so a
// flood of them cannot queue the host thread without end.
use std::sync::Arc;

use minotari_app_grpc::tari_rpc;
use tari_core::chain_storage::chain_model_driver::{ChainModelDriver, DrivenPublicNotes, DriverError, MAX_PUBLIC_NOTE_RANGE};
use tonic::Status;

use super::agc_payments::{busy_reading, status_of, unimplemented, MAX_CONCURRENT_STATUS_CALLS, STATUS_CALLS};

fn too_wide(requested: u64) -> Status {
    Status::out_of_range(format!(
        "the range is {requested} blocks, over the {MAX_PUBLIC_NOTE_RANGE} a single public-note read may span: ask again in pieces"
    ))
}

/// `GetAgcPublicNotes`.
pub async fn respond(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcPublicNotesRequest,
) -> Result<tari_rpc::AgcPublicNotesResponse, Status> {
    respond_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, request).await
}

async fn respond_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcPublicNotesRequest,
) -> Result<tari_rpc::AgcPublicNotesResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let (start, end) = (request.start_height, request.end_height);
    if end < start {
        return Err(Status::invalid_argument(format!("the range is inverted: end {end} is below start {start}")));
    }
    // The cap, first, by arithmetic alone: a refusal never depends on the chain or on a permit, and says nothing about the chain.
    let requested = end.saturating_sub(start);
    if requested > MAX_PUBLIC_NOTE_RANGE {
        return Err(too_wide(requested));
    }
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    let read = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.public_notes(start, end)
    })
    .await
    .map_err(|e| Status::internal(format!("the public-notes task failed: {e}")))?
    .map_err(|e| match e {
        // The range refusal is made above, by arithmetic, from the one shared constant; the driver's own copy of that check can only agree.
        // So any model error that reaches here is NOT the caller's range: it is this node's fault, never `out_of_range`.
        DriverError::Model(why) => Status::internal(format!("the AGC chain model failed: {why}")),
        e => status_of(e),
    })?;
    Ok(to_proto(read))
}

fn to_proto(r: DrivenPublicNotes) -> tari_rpc::AgcPublicNotesResponse {
    tari_rpc::AgcPublicNotesResponse {
        tip_height: r.tip_height,
        tip_hash: r.tip_hash.to_vec(),
        tip_note_root: r.tip_note_root.to_vec(),
        max_range: MAX_PUBLIC_NOTE_RANGE,
        blocks: r
            .blocks
            .into_iter()
            .map(|b| tari_rpc::AgcPublicBlock {
                height: b.height,
                hash: b.hash.to_vec(),
                prev_hash: b.prev_hash.to_vec(),
                epoch: b.epoch,
                first_index: b.first_index,
                output_count: b.output_count,
                notes: b
                    .notes
                    .into_iter()
                    .map(|n| tari_rpc::AgcPublicNote {
                        leaf_index: n.leaf_index,
                        pk: n.pk.to_vec(),
                        amount: n.amount,
                        r: n.r.to_vec(),
                        stamp: n.stamp,
                        commitment: n.commitment.to_vec(),
                        tag_field: n.tag_field.to_vec(),
                    })
                    .collect(),
            })
            .collect(),
        synced: None,
        tip_age_secs: 0,
    }
}

/// Story 21.13 (D-835): what a lying node says on this route. Each takes the true answer and returns the bent one.
#[cfg(feature = "localnet-lying-node")]
pub mod lies {
    use minotari_app_grpc::tari_rpc::AgcPublicNotesResponse;

    use crate::lying_node::{other_block_hash, FrozenTip};

    /// The first public note of the first block that has one is gone. The tip's note root is the true one.
    pub fn omit_output(mut r: AgcPublicNotesResponse) -> AgcPublicNotesResponse {
        if let Some(b) = r.blocks.iter_mut().find(|b| !b.notes.is_empty()) {
            b.notes.remove(0);
        }
        r
    }

    /// The first public note of the first block that has one carries another `pk`; its commitment, and so the root, are the true ones.
    pub fn change_note_key(mut r: AgcPublicNotesResponse) -> AgcPublicNotesResponse {
        if let Some(byte) = r.blocks.iter_mut().find_map(|b| b.notes.first_mut()).and_then(|n| n.pk.last_mut()) {
            *byte ^= 1;
        }
        r
    }

    /// The first block above the genesis is served with the next epoch.
    pub fn wrong_epoch(mut r: AgcPublicNotesResponse) -> AgcPublicNotesResponse {
        if let Some(b) = r.blocks.iter_mut().find(|b| b.height > 0) {
            b.epoch = b.epoch.wrapping_add(1);
        }
        r
    }

    /// The chain ends at the frozen tip.
    pub fn freeze_tip(mut r: AgcPublicNotesResponse, tip: FrozenTip) -> AgcPublicNotesResponse {
        r.tip_height = tip.height;
        r.tip_hash = tip.hash.to_vec();
        r.tip_note_root = tip.note_root.to_vec();
        r.blocks.retain(|b| b.height <= tip.height);
        r
    }

    /// Other names for the blocks above the genesis, with each parent link and the tip naming them too.
    pub fn other_block_hashes(mut r: AgcPublicNotesResponse) -> AgcPublicNotesResponse {
        other_block_hash(r.tip_height, &mut r.tip_hash);
        for b in &mut r.blocks {
            other_block_hash(b.height, &mut b.hash);
            other_block_hash(b.height.saturating_sub(1), &mut b.prev_hash);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tari_core::chain_storage::chain_model_driver::{
        DrivenBlock,
        DrivenForkChoice,
        DrivenPublicBlock,
        DrivenPublicNote,
        DrivenReorg,
        DrivenTemplate,
        DrivenTip,
        DriverHealth,
    };

    use super::*;

    /// A chain of `tip + 1` blocks (heights 0..=tip), each with one public note at `leaf_index = height`; counts the reads it served.
    struct Chain {
        tip: u64,
        served: AtomicUsize,
        /// Answer every read with a model error that is not a range refusal.
        fail: bool,
    }

    impl ChainModelDriver for Chain {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            unreachable!()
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
        fn public_notes(&self, start: u64, end: u64) -> Result<DrivenPublicNotes, DriverError> {
            self.served.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                return Err(DriverError::Model("a record is corrupt".into()));
            }
            let blocks = (start..end.min(self.tip + 1))
                .map(|h| DrivenPublicBlock {
                    height: h,
                    hash: [h as u8; 32],
                    prev_hash: [h.wrapping_sub(1) as u8; 32],
                    epoch: 0,
                    first_index: h,
                    output_count: 1,
                    notes: vec![DrivenPublicNote {
                        leaf_index: h,
                        pk: [7; 32],
                        amount: 5,
                        r: [h as u8; 32],
                        stamp: 0,
                        commitment: [9; 32],
                        tag_field: [0; 32],
                    }],
                })
                .collect();
            Ok(DrivenPublicNotes { tip_height: self.tip, tip_hash: [self.tip as u8; 32], tip_note_root: [0xAB; 32], blocks })
        }
    }

    fn chain(tip: u64) -> Option<Arc<dyn ChainModelDriver>> {
        Some(Arc::new(Chain { tip, served: AtomicUsize::new(0), fail: false }))
    }

    fn ask(start_height: u64, end_height: u64) -> tari_rpc::AgcPublicNotesRequest {
        tari_rpc::AgcPublicNotesRequest { start_height, end_height }
    }

    #[tokio::test]
    async fn a_range_within_the_cap_returns_the_blocks_that_exist_and_the_tip() {
        let r = respond(chain(1_000), ask(10, 13)).await.unwrap();
        assert_eq!((r.tip_height, r.max_range, r.blocks.len()), (1_000, MAX_PUBLIC_NOTE_RANGE, 3));
        assert_eq!(r.blocks[0].height, 10);
        assert_eq!(r.blocks[2].notes[0].leaf_index, 12);
        assert_eq!(r.tip_note_root, vec![0xAB; 32], "Story 3.7: the tip's note root rides every answer");
        let past = respond(chain(1_000), ask(999, 1_100)).await.unwrap();
        assert_eq!(past.blocks.len(), 2, "clamped to where the chain ends");
        let tip_only = respond(chain(1_000), ask(0, 0)).await.unwrap();
        assert!(tip_only.blocks.is_empty() && tip_only.tip_height == 1_000, "an empty range is the tip read");
    }

    /// I-10: exactly the cap is served; one block more is refused with its own status and the maximum in the message, never
    /// truncated, and the driver is not asked at all (the check is arithmetic).
    #[tokio::test]
    async fn the_cap_is_served_and_the_cap_plus_one_is_refused_without_asking_the_chain() {
        let at_cap = respond(chain(10_000), ask(5, 5 + MAX_PUBLIC_NOTE_RANGE)).await.unwrap();
        assert_eq!(at_cap.blocks.len() as u64, MAX_PUBLIC_NOTE_RANGE);

        let driver = Arc::new(Chain { tip: 10_000, served: AtomicUsize::new(0), fail: false });
        for (start, end) in [(5, 5 + MAX_PUBLIC_NOTE_RANGE + 1), (0, u64::MAX), (u64::MAX - MAX_PUBLIC_NOTE_RANGE - 1, u64::MAX)] {
            let as_dyn: Arc<dyn ChainModelDriver> = driver.clone();
            let e = respond(Some(as_dyn), ask(start, end)).await.unwrap_err();
            assert_eq!(e.code(), tonic::Code::OutOfRange, "({start}, {end})");
            assert!(e.message().contains(&MAX_PUBLIC_NOTE_RANGE.to_string()), "{}", e.message());
        }
        assert_eq!(driver.served.load(Ordering::SeqCst), 0, "a refused range never reaches the chain");
    }

    #[tokio::test]
    async fn an_inverted_range_is_invalid_and_a_node_without_the_model_serves_nothing() {
        assert_eq!(respond(chain(5), ask(10, 9)).await.unwrap_err().code(), tonic::Code::InvalidArgument);
        assert_eq!(respond(None, ask(0, 1)).await.unwrap_err().code(), tonic::Code::Unimplemented);
    }

    /// ⭐ **Story 21.1 (D-835): the `epoch` this route serves is `epoch_at_height_in(h, network)`**, which a wallet computes for itself and holds every served
    /// block to (`wallet/src/scan.rs`). Asked of a REAL LocalNet chain model, not of the scripted driver above (which could only show that a field is copied):
    /// blocks mined as a miner mines them, across two epoch boundaries, and read through `respond`.
    #[tokio::test]
    async fn story_21_1_the_served_epoch_is_the_heights() {
        use tari_common::configuration::Network;
        use tari_core::{chain_storage::agc_selector::ChainModelHost, consensus::BaseNodeConsensusManager};
        use tari_storage::lmdb_store::LMDBConfig;
        use tari_transaction_components::consensus::ConsensusConstantsBuilder;

        use crate::{
            grpc::agc_blocks::{merge_mining_hash_of, submit, template, with_pow_data, ProtoCoinbase},
            miner_pow::{build_pow, MoneroTemplate},
        };

        const NET: Network = Network::LocalNet;
        let blocks_per_epoch = agc_constants::agc_blocks_per_epoch(agc_constants::Network::LocalNet);
        let tip = 2 * blocks_per_epoch + 1;
        let rules = BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .build()
            .expect("rules");
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(NET, rules.clone(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default())
            .expect("the chain model");
        ChainModelDriver::apply_genesis(&host).expect("genesis");
        let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
        for height in 1..=tip {
            let mut pk = vec![0u8; 32];
            pk[31] = u8::try_from(height).unwrap();
            let t = template(Some(driver.clone()), ProtoCoinbase { pk, tag_field: vec![1; 32] }).await.expect("a template");
            let block = t.block.expect("a block");
            let mm_hash = merge_mining_hash_of(&block, NET).expect("the merge-mining hash");
            let (pow, _) = build_pow(&rules, height, mm_hash, MoneroTemplate::canned().unwrap()).expect("a proof of work");
            submit(Some(driver.clone()), with_pow_data(block, pow).unwrap()).await.expect("the mined block is applied");
        }

        let r = respond(Some(driver), ask(0, tip + 1)).await.expect("the route");
        assert_eq!((r.tip_height, r.blocks.len() as u64), (tip, tip + 1));
        for (height, b) in (0..).zip(&r.blocks) {
            assert_eq!(b.height, height);
            assert_eq!(b.epoch, phase1_math::epoch_at_height_in(height, blocks_per_epoch), "block {height}");
        }
        // The figures themselves on both sides of both boundaries, so the loop above cannot pass on a constant.
        let at = |height: u64| r.blocks[usize::try_from(height).unwrap()].epoch;
        let around = [blocks_per_epoch - 1, blocks_per_epoch, 2 * blocks_per_epoch - 1, 2 * blocks_per_epoch].map(at);
        assert_eq!(around, [0, 1, 1, 2]);
    }

    /// A model error that is not the range refusal is the node's fault (`internal`), never the caller's `out_of_range`.
    #[tokio::test]
    async fn a_model_error_other_than_the_range_is_a_node_fault_not_out_of_range() {
        let d: Arc<dyn ChainModelDriver> = Arc::new(Chain { tip: 5, served: AtomicUsize::new(0), fail: true });
        let e = respond(Some(d), ask(0, 3)).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::Internal, "{e:?}");
    }

    #[tokio::test]
    async fn past_the_read_bound_the_answer_is_retryable_not_a_verdict() {
        static NONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(0);
        let e = respond_bounded(&NONE, 0, chain(5), ask(0, 1)).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
    }
}
