// Copyright 2026. The AggoraCoin Project
//
// Story 9.5 (D-131): **the encrypted half of a wallet's scan, and the live view-tag read.** `GetAgcEncryptedOutputs` is pass 1 (the `epk` and
// view tag of each encrypted output of a range of blocks), `GetAgcCiphertexts` is pass 2 (the commitment and ciphertext of chosen outputs of one
// block), and `respond_view_tags` is `GetViewTags` answered from the model's own note tree (DW-340). ADDITIVE: served only through the driver in the
// `ChainModelHandle`, `Unimplemented` while the slot is empty. NO new node state: the bytes are the kept block bytes the node already holds for
// peer sync, checked against the chain index (`agc_selector.rs`).
//
// ⛔ **I-10 (D-26): one request cannot cost O(chain), and a response is bounded in BYTES as well as blocks** (DW-359's lesson). Each route checks
// its cap FIRST, by arithmetic and before anything is read or clamped, and refuses a request over it with `out_of_range` and the maximum in the
// message, never truncating (the `GetViewTags` pattern). Pass 1 additionally bounds each ANSWER in ENCODED BYTES (`MAX_PASS_ONE_ANSWER_BYTES`, 4 MiB; Story
// 24.7a, D-910), never in outputs: it holds a whole number of payments, at least one, and a block that does not fit is served over several answers, each
// continuing from the `next_cursor` of the one before.
// Each route has its OWN concurrency bound (DW-357): a flood of scans cannot starve status reads, nor one route another.
//
// Story 21.19 (D-835): pass 1 also carries each block's nullifiers, with the payments they belong to (a page never splits a payment). Story 24.7a (D-910):
// a first payment's 800 B handshake trailer rides with its first output, so a block of first payments at the block ceiling holds about 17 MB of pass-1
// data: the answer is cut at 4 MiB, inside this server's `MAX_GRPC_MESSAGE_SIZE` (8 MiB) and the wallet's decode limit (6 MiB), and the wallet follows
// the cursor.
use std::sync::Arc;

use minotari_app_grpc::tari_rpc;
use tari_core::chain_storage::{
    chain_model_driver::{
        ChainModelDriver,
        DriverError,
        OutputReadError,
        MAX_CIPHERTEXT_POSITIONS,
        DrivenPassOneCursor,
        MAX_ENCRYPTED_RANGE,
        MAX_PASS_ONE_ANSWER_BYTES,
    },
    notes::MAX_VIEW_TAG_RANGE,
};
use tonic::Status;

use super::agc_payments::{status_of, unimplemented};

/// How many reads of each kind may run at once. Past it the answer is a retryable `resource_exhausted`.
pub const MAX_CONCURRENT_OUTPUT_READS: usize = 4;

static OUTPUT_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_OUTPUT_READS);
static CIPHERTEXT_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_OUTPUT_READS);
static VIEW_TAG_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_OUTPUT_READS);

fn busy(bound: usize, what: &str) -> Status {
    Status::resource_exhausted(format!("the node is already answering {bound} {what} reads; ask again shortly"))
}

/// A refusal that is the caller's (a cap, a bad position) gets its own status; anything else from the model is this node's fault.
fn status_of_read(e: DriverError) -> Status {
    if let DriverError::Model(m) = &e {
        return match m.downcast_ref::<OutputReadError>() {
            Some(r @ (OutputReadError::Range { .. } | OutputReadError::Positions { .. } | OutputReadError::Page { .. } | OutputReadError::Cursor { .. })) => Status::out_of_range(r.to_string()),
            Some(r @ OutputReadError::NoSuchBlock(_)) => Status::not_found(r.to_string()),
            Some(r @ OutputReadError::NotEncrypted { .. }) => Status::invalid_argument(r.to_string()),
            None => Status::internal(format!("the AGC chain model failed: {m}")),
        };
    }
    status_of(e)
}

/// `GetAgcEncryptedOutputs` (pass 1).
pub async fn respond_outputs(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcEncryptedOutputsRequest,
) -> Result<tari_rpc::AgcEncryptedOutputsResponse, Status> {
    outputs_bounded(&OUTPUT_CALLS, MAX_CONCURRENT_OUTPUT_READS, driver, request).await
}

async fn outputs_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcEncryptedOutputsRequest,
) -> Result<tari_rpc::AgcEncryptedOutputsResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let (start, end) = (request.start_height, request.end_height);
    if end < start {
        return Err(Status::invalid_argument(format!("the range is inverted: end {end} is below start {start}")));
    }
    // The cap, first, by arithmetic alone: a refusal never depends on the chain or on a permit, and says nothing about the chain.
    let requested = end.saturating_sub(start);
    if requested > MAX_ENCRYPTED_RANGE {
        return Err(Status::out_of_range(
            OutputReadError::Range { requested, max: MAX_ENCRYPTED_RANGE, unit: "blocks" }.to_string(),
        ));
    }
    let cursor = request.cursor.map(|c| DrivenPassOneCursor { height: c.height, payment_index: c.payment_index });
    let permit = calls.try_acquire().map_err(|_| busy(bound, "encrypted-output"))?;
    let r = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.encrypted_outputs(start, end, cursor)
    })
    .await
    .map_err(|e| Status::internal(format!("the encrypted-outputs task failed: {e}")))?
    .map_err(status_of_read)?;
    Ok(tari_rpc::AgcEncryptedOutputsResponse {
        tip_height: r.tip_height,
        tip_hash: r.tip_hash.to_vec(),
        max_range: MAX_ENCRYPTED_RANGE,
        // Story 24.7a (D-910): the bound is in bytes (`max_answer_bytes`); `max_outputs` is no longer set.
        max_outputs: 0,
        max_answer_bytes: MAX_PASS_ONE_ANSWER_BYTES,
        next_height: r.next_height,
        next_cursor: r.next_cursor.map(|c| tari_rpc::AgcPassOneCursor { height: c.height, payment_index: c.payment_index }),
        blocks: r
            .blocks
            .into_iter()
            .map(|b| tari_rpc::AgcEncryptedBlock {
                height: b.height,
                hash: b.hash.to_vec(),
                first_index: b.first_index,
                output_count: b.output_count,
                outputs: b
                    .outputs
                    .into_iter()
                    .map(|o| tari_rpc::AgcEncryptedOutput { offset: o.offset, tag: u32::from_be_bytes(o.tag), trailer: o.trailer.unwrap_or_default() })
                    .collect(),
                nullifiers: b.nullifiers.iter().map(|n| n.to_vec()).collect(),
            })
            .collect(),
        synced: None,
        tip_age_secs: 0,
    })
}

/// `GetAgcCiphertexts` (pass 2).
pub async fn respond_ciphertexts(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcCiphertextsRequest,
) -> Result<tari_rpc::AgcCiphertextsResponse, Status> {
    ciphertexts_bounded(&CIPHERTEXT_CALLS, MAX_CONCURRENT_OUTPUT_READS, driver, request).await
}

async fn ciphertexts_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::AgcCiphertextsRequest,
) -> Result<tari_rpc::AgcCiphertextsResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let requested = request.positions.len() as u64;
    if requested > MAX_CIPHERTEXT_POSITIONS {
        return Err(Status::out_of_range(OutputReadError::Positions { requested, max: MAX_CIPHERTEXT_POSITIONS }.to_string()));
    }
    let permit = calls.try_acquire().map_err(|_| busy(bound, "ciphertext"))?;
    let (height, positions) = (request.height, request.positions);
    let r = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.ciphertexts_at(height, positions)
    })
    .await
    .map_err(|e| Status::internal(format!("the ciphertexts task failed: {e}")))?
    .map_err(status_of_read)?;
    Ok(tari_rpc::AgcCiphertextsResponse {
        height: r.height,
        hash: r.hash.to_vec(),
        max_positions: MAX_CIPHERTEXT_POSITIONS,
        outputs: r
            .outputs
            .into_iter()
            .map(|o| tari_rpc::AgcCiphertext { offset: o.offset, commitment: o.commitment.to_vec(), ciphertext: o.ciphertext })
            .collect(),
        synced: None,
        tip_age_secs: 0,
    })
}

/// `GetViewTags` answered from the live note tree (DW-340). Same cap and statuses as the source-backed answer in `view_tags.rs`.
pub async fn respond_view_tags(
    driver: Option<Arc<dyn ChainModelDriver>>,
    start: u64,
    end: u64,
) -> Result<tari_rpc::GetViewTagsResponse, Status> {
    view_tags_bounded(&VIEW_TAG_CALLS, MAX_CONCURRENT_OUTPUT_READS, driver, start, end).await
}

async fn view_tags_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    start: u64,
    end: u64,
) -> Result<tari_rpc::GetViewTagsResponse, Status> {
    let driver = driver.ok_or_else(|| {
        Status::failed_precondition("this node serves no view tags: it has no AGC chain model")
    })?;
    if end < start {
        return Err(Status::invalid_argument(format!("the range is inverted: end {end} is below start {start}")));
    }
    let requested = end.saturating_sub(start);
    if requested > MAX_VIEW_TAG_RANGE {
        return Err(Status::out_of_range(OutputReadError::Range { requested, max: MAX_VIEW_TAG_RANGE, unit: "outputs" }.to_string()));
    }
    let permit = calls.try_acquire().map_err(|_| busy(bound, "view-tag"))?;
    let t = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.view_tags(start, end)
    })
    .await
    .map_err(|e| Status::internal(format!("the view-tags task failed: {e}")))?
    .map_err(status_of_read)?;
    Ok(tari_rpc::GetViewTagsResponse { start: t.start, tags: t.tags, next_index: t.next_index, max_range: MAX_VIEW_TAG_RANGE })
}

/// Story 21.13 (D-835): what a lying node says on these two routes. Each takes the true answer and returns the bent one.
#[cfg(feature = "localnet-lying-node")]
pub mod lies {
    use minotari_app_grpc::tari_rpc::{AgcCiphertextsResponse, AgcEncryptedOutputsResponse};
    use tari_core::chain_storage::chain_model_driver::OutputReadError;
    use tonic::Status;

    use crate::lying_node::{other_block_hash, FrozenTip};

    /// The first encrypted output of the first block that has one is gone; the block's leaf count and nullifiers stay.
    pub fn omit_output(mut r: AgcEncryptedOutputsResponse) -> AgcEncryptedOutputsResponse {
        if let Some(b) = r.blocks.iter_mut().find(|b| !b.outputs.is_empty()) {
            b.outputs.remove(0);
        }
        r
    }

    /// The chain ends at the frozen tip.
    pub fn freeze_tip(mut r: AgcEncryptedOutputsResponse, start_height: u64, tip: FrozenTip) -> AgcEncryptedOutputsResponse {
        r.tip_height = tip.height;
        r.tip_hash = tip.hash.to_vec();
        r.blocks.retain(|b| b.height <= tip.height);
        r.next_height = r.next_height.min(tip.height.saturating_add(1)).max(start_height);
        // A cursor into a block above the frozen tip goes with it.
        r.next_cursor = r.next_cursor.filter(|c| c.height <= tip.height);
        r
    }

    pub fn other_block_hashes(mut r: AgcEncryptedOutputsResponse) -> AgcEncryptedOutputsResponse {
        other_block_hash(r.tip_height, &mut r.tip_hash);
        for b in &mut r.blocks {
            other_block_hash(b.height, &mut b.hash);
        }
        r
    }

    pub fn other_ciphertext_hash(mut r: AgcCiphertextsResponse) -> AgcCiphertextsResponse {
        other_block_hash(r.height, &mut r.hash);
        r
    }

    /// A frozen node has no block above its tip: the refusal an honest node gives for one it does not have.
    pub fn no_block_above_the_frozen_tip(height: u64, _tip: FrozenTip) -> Status {
        Status::not_found(OutputReadError::NoSuchBlock(height).to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tari_core::chain_storage::chain_model_driver::{
        DrivenBlock,
        DrivenCiphertext,
        DrivenCiphertexts,
        DrivenEncryptedBlock,
        DrivenEncryptedOutput,
        DrivenEncryptedOutputs,
        DrivenForkChoice,
        DrivenReorg,
        DrivenTemplate,
        DrivenTip,
        DrivenViewTags,
        DriverHealth,
    };

    use super::*;

    /// A chain of `tip + 1` blocks, each with one payment (two encrypted outputs at offsets 0 and 1); counts the reads it served.
    struct Chain {
        tip: u64,
        served: AtomicUsize,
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
        fn encrypted_outputs(&self, start: u64, end: u64, _cursor: Option<DrivenPassOneCursor>) -> Result<DrivenEncryptedOutputs, DriverError> {
            self.served.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                return Err(DriverError::Model("a record is corrupt".into()));
            }
            let stop = end.min(self.tip + 1);
            let blocks = (start..stop)
                .map(|h| DrivenEncryptedBlock {
                    height: h,
                    hash: [h as u8; 32],
                    first_index: 2 * h,
                    output_count: 2,
                    outputs: (0..2u32).map(|o| DrivenEncryptedOutput { offset: o, tag: [0, 0, 0, 7], trailer: None }).collect(),
                    nullifiers: vec![[0x4E ^ h as u8; 32]],
                })
                .collect();
            Ok(DrivenEncryptedOutputs { tip_height: self.tip, tip_hash: [9; 32], blocks, next_height: stop.max(start), next_cursor: None })
        }
        fn ciphertexts_at(&self, height: u64, positions: Vec<u32>) -> Result<DrivenCiphertexts, DriverError> {
            self.served.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                return Err(DriverError::ModelFault("a record is corrupt".into()));
            }
            if height > self.tip {
                return Err(DriverError::Model(Box::new(OutputReadError::NoSuchBlock(height))));
            }
            let mut outputs = Vec::new();
            for p in positions {
                if p > 1 {
                    return Err(DriverError::Model(Box::new(OutputReadError::NotEncrypted { height, position: p })));
                }
                outputs.push(DrivenCiphertext { offset: p, commitment: [p as u8; 32], ciphertext: vec![5; 40] });
            }
            Ok(DrivenCiphertexts { height, hash: [height as u8; 32], outputs })
        }
        fn view_tags(&self, start: u64, end: u64) -> Result<DrivenViewTags, DriverError> {
            self.served.fetch_add(1, Ordering::SeqCst);
            let end = end.min(100);
            Ok(DrivenViewTags { start, tags: (start..end.max(start)).map(|i| i as u8).collect(), next_index: 100 })
        }
    }

    fn chain(tip: u64) -> Option<Arc<dyn ChainModelDriver>> {
        Some(Arc::new(Chain { tip, served: AtomicUsize::new(0), fail: false }))
    }

    fn asks(start_height: u64, end_height: u64) -> tari_rpc::AgcEncryptedOutputsRequest {
        tari_rpc::AgcEncryptedOutputsRequest { start_height, end_height, cursor: None }
    }

    /// Story 21.13: over a chain with payments, `omit-output` loses exactly one encrypted output of one block and `other-block-hashes` renames the blocks
    /// of both reads; an honest liar answers as the handler does.
    #[cfg(feature = "localnet-lying-node")]
    #[tokio::test]
    async fn story_21_13_encrypted_output_lies_bend_one_thing_and_the_honest_control_is_the_handlers_answer() {
        use crate::lying_node::{Liar, Lie};
        let honest = respond_outputs(chain(100), asks(10, 13)).await.unwrap();
        assert_eq!(Liar::default().encrypted_outputs(chain(100), asks(10, 13)).await.unwrap(), honest);

        let bent = Liar::new([Lie::OmitOutput], None).encrypted_outputs(chain(100), asks(10, 13)).await.unwrap();
        let mut want = honest.clone();
        want.blocks[0].outputs.remove(0);
        assert_eq!(bent, want, "one output of one block is gone, and nothing else changed");

        let renamed = Liar::new([Lie::OtherBlockHashes], None);
        let bent = renamed.encrypted_outputs(chain(100), asks(10, 13)).await.unwrap();
        let mut want = honest.clone();
        want.tip_hash[31] ^= 1;
        want.blocks.iter_mut().for_each(|b| b.hash[31] ^= 1);
        assert_eq!(bent, want);
        let ask = tari_rpc::AgcCiphertextsRequest { height: 11, positions: vec![0, 1] };
        let honest = respond_ciphertexts(chain(100), ask.clone()).await.unwrap();
        let bent = renamed.ciphertexts(chain(100), ask).await.unwrap();
        assert_eq!(bent.hash, want.blocks[1].hash, "the two reads name the block alike");
        assert_eq!((bent.height, bent.outputs), (honest.height, honest.outputs));
    }

    #[tokio::test]
    async fn pass_one_serves_a_range_within_the_cap_and_clamps_to_the_chain() {
        let r = respond_outputs(chain(100), asks(10, 13)).await.unwrap();
        assert_eq!((r.tip_height, r.max_range, r.max_answer_bytes, r.next_height), (100, MAX_ENCRYPTED_RANGE, MAX_PASS_ONE_ANSWER_BYTES, 13));
        assert_eq!(r.blocks.len(), 3);
        assert_eq!((r.blocks[0].height, r.blocks[0].first_index, r.blocks[0].outputs[1].offset, r.blocks[0].outputs[1].tag), (10, 20, 1, 7));
        // Story 21.19: the block's nullifiers reach the answer, block for block.
        assert_eq!(r.blocks.iter().map(|b| b.nullifiers.clone()).collect::<Vec<_>>(), [10u8, 11, 12].map(|h| vec![vec![0x4E ^ h; 32]]).to_vec());
        let past = respond_outputs(chain(100), asks(99, 120)).await.unwrap();
        assert_eq!((past.blocks.len(), past.next_height), (2, 101), "clamped to where the chain ends");
    }

    #[tokio::test]
    async fn pass_one_cap_is_served_and_cap_plus_one_is_refused_without_asking_the_chain() {
        let at_cap = respond_outputs(chain(1_000), asks(5, 5 + MAX_ENCRYPTED_RANGE)).await.unwrap();
        assert_eq!(at_cap.blocks.len() as u64, MAX_ENCRYPTED_RANGE);
        let driver = Arc::new(Chain { tip: 1_000, served: AtomicUsize::new(0), fail: false });
        for (start, end) in [(5, 5 + MAX_ENCRYPTED_RANGE + 1), (0, u64::MAX), (u64::MAX - MAX_ENCRYPTED_RANGE - 1, u64::MAX)] {
            let as_dyn: Arc<dyn ChainModelDriver> = driver.clone();
            let e = respond_outputs(Some(as_dyn), asks(start, end)).await.unwrap_err();
            assert_eq!(e.code(), tonic::Code::OutOfRange, "({start}, {end})");
            assert!(e.message().contains(&MAX_ENCRYPTED_RANGE.to_string()), "{}", e.message());
        }
        assert_eq!(driver.served.load(Ordering::SeqCst), 0, "a refused range never reaches the chain");
    }

    #[tokio::test]
    async fn pass_two_cap_is_served_and_cap_plus_one_is_refused_without_asking_the_chain() {
        let ask = |n: u64| tari_rpc::AgcCiphertextsRequest { height: 3, positions: (0..n).map(|i| (i % 2) as u32).collect() };
        let ok = respond_ciphertexts(chain(10), ask(MAX_CIPHERTEXT_POSITIONS)).await.unwrap();
        assert_eq!((ok.outputs.len() as u64, ok.max_positions), (MAX_CIPHERTEXT_POSITIONS, MAX_CIPHERTEXT_POSITIONS));
        assert_eq!((ok.outputs[1].offset, ok.outputs[1].ciphertext.len()), (1, 40), "in the order asked: a 40 B ciphertext (D-234)");
        let driver = Arc::new(Chain { tip: 10, served: AtomicUsize::new(0), fail: false });
        let as_dyn: Arc<dyn ChainModelDriver> = driver.clone();
        let e = respond_ciphertexts(Some(as_dyn), ask(MAX_CIPHERTEXT_POSITIONS + 1)).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::OutOfRange);
        assert!(e.message().contains(&MAX_CIPHERTEXT_POSITIONS.to_string()));
        assert_eq!(driver.served.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn view_tag_cap_is_served_and_cap_plus_one_is_refused() {
        assert!(respond_view_tags(chain(1), 0, MAX_VIEW_TAG_RANGE).await.is_ok());
        let e = respond_view_tags(chain(1), 0, MAX_VIEW_TAG_RANGE + 1).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::OutOfRange);
        assert_eq!(respond_view_tags(chain(1), 5, 4).await.unwrap_err().code(), tonic::Code::InvalidArgument);
        assert_eq!(respond_view_tags(None, 0, 1).await.unwrap_err().code(), tonic::Code::FailedPrecondition);
        let ok = respond_view_tags(chain(1), 10, 13).await.unwrap();
        assert_eq!((ok.start, ok.tags, ok.next_index, ok.max_range), (10, vec![10, 11, 12], 100, MAX_VIEW_TAG_RANGE));
    }

    #[tokio::test]
    async fn the_callers_refusals_have_their_own_statuses_and_a_node_fault_is_internal() {
        let ask = |height, positions| tari_rpc::AgcCiphertextsRequest { height, positions };
        assert_eq!(respond_ciphertexts(chain(5), ask(9, vec![0])).await.unwrap_err().code(), tonic::Code::NotFound);
        assert_eq!(respond_ciphertexts(chain(5), ask(2, vec![7])).await.unwrap_err().code(), tonic::Code::InvalidArgument);
        let bad: Option<Arc<dyn ChainModelDriver>> = Some(Arc::new(Chain { tip: 5, served: AtomicUsize::new(0), fail: true }));
        assert_eq!(respond_outputs(bad.clone(), asks(0, 1)).await.unwrap_err().code(), tonic::Code::Internal);
        assert_eq!(respond_ciphertexts(bad, ask(1, vec![0])).await.unwrap_err().code(), tonic::Code::Internal);
        assert_eq!(respond_outputs(chain(5), asks(3, 2)).await.unwrap_err().code(), tonic::Code::InvalidArgument);
        assert_eq!(respond_outputs(None, asks(0, 1)).await.unwrap_err().code(), tonic::Code::Unimplemented);
        assert_eq!(respond_ciphertexts(None, ask(0, vec![])).await.unwrap_err().code(), tonic::Code::Unimplemented);
    }

    #[tokio::test]
    async fn past_the_read_bound_the_answer_is_retryable_not_a_verdict() {
        static NONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(0);
        assert_eq!(outputs_bounded(&NONE, 0, chain(5), asks(0, 1)).await.unwrap_err().code(), tonic::Code::ResourceExhausted);
        let req = tari_rpc::AgcCiphertextsRequest { height: 0, positions: vec![] };
        assert_eq!(ciphertexts_bounded(&NONE, 0, chain(5), req).await.unwrap_err().code(), tonic::Code::ResourceExhausted);
        assert_eq!(view_tags_bounded(&NONE, 0, chain(5), 0, 1).await.unwrap_err().code(), tonic::Code::ResourceExhausted);
    }
    /// A chain whose block 1 holds `n` encrypted outputs, every one of them readable at pass 2.
    struct Wide {
        n: u32,
    }

    impl ChainModelDriver for Wide {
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
        fn encrypted_outputs(&self, start: u64, _end: u64, _cursor: Option<DrivenPassOneCursor>) -> Result<DrivenEncryptedOutputs, DriverError> {
            let block = DrivenEncryptedBlock {
                height: start,
                hash: [0xAB; 32],
                first_index: 1_000_000,
                output_count: self.n,
                outputs: (0..self.n).map(|o| DrivenEncryptedOutput { offset: o, tag: [0, 0, 0, 200], trailer: None }).collect(),
                // One-input payments: one nullifier for each pair of outputs.
                nullifiers: vec![[0x4E; 32]; self.n as usize / 2],
            };
            Ok(DrivenEncryptedOutputs { tip_height: start, tip_hash: [0xAB; 32], blocks: vec![block], next_height: start + 1, next_cursor: None })
        }
        fn ciphertexts_at(&self, height: u64, positions: Vec<u32>) -> Result<DrivenCiphertexts, DriverError> {
            let outputs = positions.into_iter().map(|p| DrivenCiphertext { offset: p, commitment: [0xEF; 32], ciphertext: vec![0x55; 40] }).collect();
            Ok(DrivenCiphertexts { height, hash: [0xAB; 32], outputs })
        }
    }

    /// **Story 16.9 (T5): what asking for a whole block costs in bytes**, measured as `encoded_len` of every request and response of a scan of one block,
    /// through the real handlers. BEFORE: pass 2 asks for the tag survivors (about 1 in 256 of the outputs, plus one of the wallet's own); AFTER: pass 2 asks
    /// for every encrypted output, in chunks of the wallet's batch (1,024). Run `cargo test --release -p agc_node --no-default-features --lib story_16_9_the_cost -- --nocapture`
    /// for the table; the assertions are the arithmetic that must hold whatever the figures are.
    #[tokio::test]
    async fn story_16_9_the_cost_in_bytes_of_asking_for_a_whole_block_is_measured_through_the_real_handlers() {
        use prost::Message;
        const BATCH: usize = 1_024;
        println!("n_outputs | pass1 req+resp | before: reqs, bytes | after: reqs, bytes | extra bytes | extra per output");
        for n in [2u32, 100, 2_000] {
            let driver: Option<Arc<dyn ChainModelDriver>> = Some(Arc::new(Wide { n }));
            let p1_req = tari_rpc::AgcEncryptedOutputsRequest { start_height: 1, end_height: 17, cursor: None };
            let p1_resp = respond_outputs(driver.clone(), p1_req.clone()).await.unwrap();
            let pass_one = p1_req.encoded_len() + p1_resp.encoded_len();
            assert_eq!(p1_resp.blocks[0].outputs.len(), n as usize);

            // The two shapes of pass 2 over the same block: the cost is the sum of the encoded requests and responses.
            let measure = |positions: Vec<u32>| {
                let driver = driver.clone();
                async move {
                    let (mut reqs, mut bytes) = (0usize, 0usize);
                    for chunk in positions.chunks(BATCH) {
                        let req = tari_rpc::AgcCiphertextsRequest { height: 1, positions: chunk.to_vec() };
                        let resp = respond_ciphertexts(driver.clone(), req.clone()).await.unwrap();
                        assert_eq!(resp.outputs.len(), chunk.len());
                        reqs += 1;
                        bytes += req.encoded_len() + resp.encoded_len();
                    }
                    (reqs, bytes)
                }
            };
            let survivors = (n as usize).div_ceil(256) + 1;
            let (b_reqs, before) = measure((0..survivors.min(n as usize) as u32).collect()).await;
            let (a_reqs, after) = measure((0..n).collect()).await;
            println!(
                "{n:>9} | {pass_one:>14} | {b_reqs:>3}, {before:>9} | {a_reqs:>3}, {after:>9} | {:>11} | {:>5.1}",
                after - before,
                (after - before) as f64 / f64::from(n)
            );
            assert!(after >= before);
            assert_eq!(a_reqs, (n as usize).div_ceil(BATCH));
            // The marginal output is a position in the request and a 72 B payload in the response, about 80 B of wire: never near 1 KB.
            let more = (n as usize).saturating_sub(survivors);
            if more > 0 {
                assert!(((after - before) as f64 / more as f64) < 100.0, "{} bytes for {more} more outputs", after - before);
            }
        }
    }

    /// Story 16.36 (D-823), B7: each of the three read caps, held full by one client, refuses the honest read at once (`ResourceExhausted`, never queued) and
    /// serves it when one permit frees. Control: nothing held. The caps are separate semaphores, so a held output cap never refuses a view-tag read. Accepted
    /// limit: a global cap with no per-client share on a local operator surface (D-803; trigger: one node serving many users' wallets).
    #[test]
    fn story_16_36_b7_a_held_read_cap_refuses_the_honest_read_at_once_and_serves_it_when_a_permit_frees() {
        use futures::FutureExt as _;
        static OUTPUTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_OUTPUT_READS);
        static CIPHERTEXTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_OUTPUT_READS);
        static TAGS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_OUTPUT_READS);
        let n = MAX_CONCURRENT_OUTPUT_READS;
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let cts = || tari_rpc::AgcCiphertextsRequest { height: 1, positions: vec![0] };
        let ok = |code: Option<tonic::Code>| code.is_none();
        // Control.
        assert!(ok(rt.block_on(outputs_bounded(&OUTPUTS, n, chain(5), asks(1, 2))).err().map(|e| e.code())));
        assert!(ok(rt.block_on(ciphertexts_bounded(&CIPHERTEXTS, n, chain(5), cts())).err().map(|e| e.code())));
        assert!(ok(rt.block_on(view_tags_bounded(&TAGS, n, chain(5), 0, 1)).err().map(|e| e.code())));
        let mut a: Vec<_> = (0..n).map(|_| OUTPUTS.try_acquire().unwrap()).collect();
        let mut b: Vec<_> = (0..n).map(|_| CIPHERTEXTS.try_acquire().unwrap()).collect();
        let mut c: Vec<_> = (0..n).map(|_| TAGS.try_acquire().unwrap()).collect();
        assert_eq!(outputs_bounded(&OUTPUTS, n, chain(5), asks(1, 2)).now_or_never().expect("at once").unwrap_err().code(), tonic::Code::ResourceExhausted);
        assert_eq!(ciphertexts_bounded(&CIPHERTEXTS, n, chain(5), cts()).now_or_never().expect("at once").unwrap_err().code(), tonic::Code::ResourceExhausted);
        assert_eq!(view_tags_bounded(&TAGS, n, chain(5), 0, 1).now_or_never().expect("at once").unwrap_err().code(), tonic::Code::ResourceExhausted);
        a.pop();
        b.pop();
        c.pop();
        assert!(ok(rt.block_on(outputs_bounded(&OUTPUTS, n, chain(5), asks(1, 2))).err().map(|e| e.code())));
        assert!(ok(rt.block_on(ciphertexts_bounded(&CIPHERTEXTS, n, chain(5), cts())).err().map(|e| e.code())));
        assert!(ok(rt.block_on(view_tags_bounded(&TAGS, n, chain(5), 0, 1)).err().map(|e| e.code())));
        drop((a, b, c));
    }

    // ---- Story 24.7a (D-910): a pass-1 answer is paged by a byte budget, through the real handler ----------------------------------------------------

    use tari_core::{chain_storage::chain_model_driver::{page_pass_one, PassOneBlockRead}, validation::payment::PaymentOutputs};

    /// A chain of synthetic blocks of first payments (no proof needed: the answer is a function of the kept payments): block `h` holds `per[h]` of them.
    struct Synthetic {
        blocks: Vec<PassOneBlockRead>,
    }

    impl Synthetic {
        fn new(per: &[usize]) -> Synthetic {
            let mut first_index = 0u64;
            let blocks = per
                .iter()
                .enumerate()
                .map(|(h, &n)| {
                    let word = |tag: u8, i: u32| {
                        let mut f = [tag; 32];
                        f[..4].copy_from_slice(&i.to_be_bytes());
                        f[4] = h as u8;
                        f
                    };
                    let payments = (0..n as u32)
                        .map(|i| PaymentOutputs {
                            outputs: [(word(1, i), vec![0xAA; 40], i.to_be_bytes().to_vec()), (word(2, i), vec![0xBB; 40], (!i).to_be_bytes().to_vec())],
                            trailer: Some({
                                let mut t = vec![0xCC; 800];
                                t[..4].copy_from_slice(&i.to_be_bytes());
                                t
                            }),
                            nullifiers: vec![word(3, i)],
                        })
                        .collect();
                    let b = PassOneBlockRead { height: h as u64, hash: [h as u8 + 1; 32], first_index, leaf_count: 2 * n as u32, lead: 0, payments };
                    first_index += u64::from(b.leaf_count);
                    b
                })
                .collect();
            Synthetic { blocks }
        }
    }

    impl ChainModelDriver for Synthetic {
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
        fn encrypted_outputs(&self, start: u64, end: u64, cursor: Option<DrivenPassOneCursor>) -> Result<DrivenEncryptedOutputs, DriverError> {
            let tip = self.blocks.len() as u64 - 1;
            let stop = end.min(tip + 1);
            let (blocks, next_height, next_cursor) = page_pass_one(start, stop, cursor, |h| Ok(self.blocks[h as usize].clone()))?;
            Ok(DrivenEncryptedOutputs { tip_height: tip, tip_hash: [9; 32], blocks, next_height, next_cursor })
        }
    }

    /// The wallet's walk: follow `next_cursor` from `start` to `stop`, collecting every answer through the real handler.
    async fn walk_through_the_handler(driver: &Arc<dyn ChainModelDriver>, start: u64, stop: u64) -> Vec<tari_rpc::AgcEncryptedOutputsResponse> {
        let (mut at, mut cursor, mut answers) = (start, None, Vec::new());
        while at < stop {
            let ask = tari_rpc::AgcEncryptedOutputsRequest { start_height: at, end_height: stop, cursor };
            let r = respond_outputs(Some(driver.clone()), ask).await.unwrap();
            assert!(r.next_height > at || r.next_cursor.is_some(), "an answer advances");
            at = r.next_height;
            cursor = r.next_cursor.clone();
            answers.push(r);
        }
        answers
    }

    /// ⭐ **D-910 §1, the main test, through the real handler.** A kept block of 21,063 first payments (the 2^25 B ceiling over a first payment's 1,593 B), the
    /// finding of phase P5: one answer would be about 17 MB, over the node's 8 MiB encoding limit and the wallet's 6 MiB decode limit. Served in pages: every
    /// answer's REAL `encoded_len` is under 4 MiB, the union is the block's outputs and nullifiers in order, none repeated or skipped, and the walk reaches
    /// the next height.
    #[tokio::test]
    async fn story_24_7a_a_block_of_first_payments_at_the_ceiling_is_served_in_pages_each_under_the_bound() {
        use prost::Message;
        let n = (phase1_math::BLOCK_CEILING_BYTES / 1_593) as usize;
        assert_eq!(n, 21_063);
        let chain = Synthetic::new(&[0, n, 3]);
        let one_piece = tari_rpc::AgcEncryptedBlock {
            height: 1,
            hash: vec![2; 32],
            first_index: 0,
            output_count: 2 * n as u32,
            outputs: chain.blocks[1].payments.iter().enumerate().flat_map(|(j, p)| {
                [0usize, 1].map(|w| tari_rpc::AgcEncryptedOutput { offset: (2 * j + w) as u32, tag: u32::from_be_bytes(p.outputs[w].2.clone().try_into().unwrap()), trailer: if w == 0 { p.trailer.clone().unwrap() } else { vec![] } })
            }).collect(),
            nullifiers: chain.blocks[1].payments.iter().flat_map(|p| p.nullifiers.iter().map(|x| x.to_vec())).collect(),
        };
        let unpaged = one_piece.encoded_len();
        assert!(unpaged > 17_000_000, "the block in one piece is {unpaged} B");
        assert!(unpaged > tari_common::MAX_GRPC_MESSAGE_SIZE, "over the node's own encoding limit: no node could serve it");

        let driver: Arc<dyn ChainModelDriver> = Arc::new(chain);
        let answers = walk_through_the_handler(&driver, 0, 3).await;
        assert!(answers.len() >= 5);
        let (mut outputs, mut nullifiers, mut last_cursor) = (Vec::new(), Vec::new(), 0u32);
        for (i, r) in answers.iter().enumerate() {
            let size = r.encoded_len() as u64;
            assert!(size <= MAX_PASS_ONE_ANSWER_BYTES, "answer {i} is {size} B");
            assert!(size < tari_common::MAX_GRPC_MESSAGE_SIZE as u64 && (size as usize) < 6 * 1024 * 1024, "inside both limits");
            assert_eq!(r.max_answer_bytes, MAX_PASS_ONE_ANSWER_BYTES);
            for b in r.blocks.iter().filter(|b| b.height == 1) {
                assert_eq!((b.first_index, b.output_count, b.hash.clone()), (0, 2 * n as u32, vec![2; 32]), "the block's own facts are equal on every page");
                outputs.extend(b.outputs.clone());
                nullifiers.extend(b.nullifiers.clone());
            }
            if let Some(c) = &r.next_cursor {
                assert_eq!((c.height, r.next_height), (1, 1));
                assert!(c.payment_index > last_cursor, "the cursor advances");
                assert_eq!(c.payment_index as usize, outputs.len() / 2, "and is exactly the payments served so far");
                last_cursor = c.payment_index;
            }
        }
        assert_eq!(answers.last().unwrap().next_cursor, None);
        assert_eq!(answers.last().unwrap().next_height, 3, "the walk reaches the end of the range");
        assert_eq!(outputs, one_piece.outputs, "the union of the pages is the block's outputs, in order, none repeated or skipped");
        assert_eq!(nullifiers, one_piece.nullifiers, "and its nullifiers");
    }

    /// The rule's byte sum is an upper bound on the real encoding, for first payments and for repeats with one nullifier and with two.
    #[tokio::test]
    async fn story_24_7a_the_byte_sum_is_never_under_the_real_encoding() {
        use prost::Message;
        let chain = Synthetic::new(&[40]);
        let mut p = chain.blocks[0].payments.clone();
        p[1].trailer = None;
        p[2].nullifiers.push([0xFF; 32]);
        p[3].outputs[0].2 = vec![0xFF; 4];
        let bound: u64 = p.iter().map(tari_core::chain_storage::chain_model_driver::pass_one_payment_bytes).sum();
        let driver: Arc<dyn ChainModelDriver> = Arc::new(Synthetic { blocks: vec![PassOneBlockRead { payments: p, ..chain.blocks[0].clone() }] });
        let r = respond_outputs(Some(driver), asks(0, 1)).await.unwrap();
        let real: usize = r.blocks[0].outputs.iter().map(|o| 1 + prost::length_delimiter_len(o.encoded_len()) + o.encoded_len()).sum::<usize>()
            + r.blocks[0].nullifiers.iter().map(|n| 1 + prost::length_delimiter_len(n.len()) + n.len()).sum::<usize>();
        assert!(real as u64 <= bound, "{real} B encoded, {bound} B counted");
        assert!(bound - real as u64 <= 40 * 16, "and not by much (the slack is the 5-byte worst case of two varints): {} B over", bound - real as u64);
    }

    /// A cursor past the end is refused (out of range, with its place named), a replayed cursor answers the same, and the I-10 range check stays first.
    #[tokio::test]
    async fn story_24_7a_a_cursor_past_the_end_is_refused_and_a_replayed_cursor_is_harmless() {
        let driver: Arc<dyn ChainModelDriver> = Arc::new(Synthetic::new(&[10, 12_000, 2]));
        let with = |start: u64, end: u64, h: u64, i: u32| tari_rpc::AgcEncryptedOutputsRequest { start_height: start, end_height: end, cursor: Some(tari_rpc::AgcPassOneCursor { height: h, payment_index: i }) };
        for (ask, why) in [
            (with(1, 3, 1, 12_000), "the payment after the last"),
            (with(1, 3, 1, 99_999), "far past it"),
            (with(1, 3, 2, 2), "the block after the first asked"),
            (with(1, 3, 7, 0), "a block past the end of the chain"),
            (with(1, 2, 2, 0), "a block outside the range"),
        ] {
            let e = respond_outputs(Some(driver.clone()), ask).await.unwrap_err();
            assert_eq!(e.code(), tonic::Code::OutOfRange, "{why}: {}", e.message());
            assert!(e.message().contains("cursor"), "{why}: {}", e.message());
        }
        // The range is judged first, by arithmetic, before the cursor is looked at.
        let wide = with(0, MAX_ENCRYPTED_RANGE + 1, 99, 99);
        let e = respond_outputs(Some(driver.clone()), wide).await.unwrap_err();
        assert!(e.message().contains(&MAX_ENCRYPTED_RANGE.to_string()) && !e.message().contains("cursor"), "{}", e.message());
        // A replay is a read of the same place: the same answer twice, and walking on from either gives the same rest.
        let first = respond_outputs(Some(driver.clone()), asks(1, 3)).await.unwrap();
        let c = first.next_cursor.clone().expect("12,000 first payments do not fit one answer");
        let again = with(1, 3, c.height, c.payment_index);
        let (a, b) = (respond_outputs(Some(driver.clone()), again.clone()).await.unwrap(), respond_outputs(Some(driver.clone()), again).await.unwrap());
        assert_eq!(a, b);
        assert_eq!(respond_outputs(Some(driver.clone()), asks(1, 3)).await.unwrap(), first, "and a request with no cursor is the same read as ever");
        assert_eq!(a.blocks[0].outputs[0].offset, 2 * c.payment_index);
    }

    /// A 32-block range of mid-sized blocks of first payments: the first block of a range is no longer served whole, every answer is under the bound, and a
    /// walk through the handler visits every block's payments once.
    #[tokio::test]
    async fn story_24_7a_a_range_of_32_mid_sized_first_payment_blocks_is_served_in_order() {
        use prost::Message;
        let driver: Arc<dyn ChainModelDriver> = Arc::new(Synthetic::new(&[1_500; 32]));
        let answers = walk_through_the_handler(&driver, 0, 32).await;
        assert!(answers.len() >= 10, "about 42 MB in answers of 4 MiB: {}", answers.len());
        let mut seen = Vec::new();
        for r in &answers {
            assert!(r.encoded_len() as u64 <= MAX_PASS_ONE_ANSWER_BYTES);
            for b in &r.blocks {
                seen.extend(b.outputs.chunks(2).map(|p| (b.height, p[0].offset)));
            }
        }
        let want: Vec<(u64, u32)> = (0..32u64).flat_map(|h| (0..1_500u32).map(move |j| (h, 2 * j))).collect();
        assert_eq!(seen, want);
    }
}
