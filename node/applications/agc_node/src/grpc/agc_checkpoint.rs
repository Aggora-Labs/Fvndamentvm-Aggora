// Copyright 2026. The AggoraCoin Project
//
// Story 12.30 (D-231): **`SubmitAgcCheckpoint`, the operator's door for a founder checkpoint.** ADDITIVE, served only through the driver in
// the `ChainModelHandle` and answering `Unimplemented` while the slot is empty. Kept out of the server's trait impl so it can be tested without
// building a node (as `agc_payments` is).
//
// A founder checkpoint reaches a node in exactly two ways: this method and the node console's `submit-checkpoint` command (which calls the same
// driver verb). No peer, block or gossip carries one (D-231 §1). The method is NOT in any default allow list: an operator turns it on with
// `grpc_server_allow_methods`.
//
// ⛔ I-10 (D-26): a submission costs, at most, one HYBRID signature check for each signature it carries (Story 23.5), and only for a checkpoint that
// already passed the cheap chain checks (after retirement the advisory path verifies without them). It carries at most `MAX_CHECKPOINT_SIGNATURES` (4), each of a different founder key, so one under the 1-of-1
// set every network has, and no SLH-DSA is run unless every Ed25519 half passed. One valid hybrid check is a median 0.57 to 0.61 ms on a core with SHA
// instructions and 1.9 ms with software SHA-256 (`bench/hybrid-verify/README.md`), so four are about 2.4 ms and 7.7 ms. At most
// `MAX_CONCURRENT_CHECKPOINT_CALLS` are on the blocking pool at once; past that the call is refused at once, retryable.
use std::sync::Arc;

use minotari_app_grpc::tari_rpc;
use tari_core::{
    chain_storage::chain_model_driver::{ChainModelDriver, CheckpointSubmitError, DrivenCheckpoint, DrivenCheckpointState},
    consensus::checkpoints::MAX_CHECKPOINT_WIRE_BYTES,
};
use tonic::Status;

use super::agc_payments::{status_of, unimplemented};

/// How many checkpoint calls may be on the blocking pool at once.
pub const MAX_CONCURRENT_CHECKPOINT_CALLS: usize = 2;

static CHECKPOINT_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_CHECKPOINT_CALLS);

/// The protobuf state of a driver state. One match, so a state added to the driver cannot be left out here.
pub fn state_of(state: DrivenCheckpointState) -> tari_rpc::AgcCheckpointState {
    match state {
        DrivenCheckpointState::Accepted => tari_rpc::AgcCheckpointState::AgcCheckpointAccepted,
        DrivenCheckpointState::AlreadyHeld => tari_rpc::AgcCheckpointState::AgcCheckpointAlreadyHeld,
        DrivenCheckpointState::Pending => tari_rpc::AgcCheckpointState::AgcCheckpointPending,
        DrivenCheckpointState::AdvisoryAgrees => tari_rpc::AgcCheckpointState::AgcCheckpointAdvisoryAgrees,
        DrivenCheckpointState::AdvisoryDisagrees => tari_rpc::AgcCheckpointState::AgcCheckpointAdvisoryDisagrees,
    }
}

fn response_of(answer: DrivenCheckpoint) -> tari_rpc::SubmitAgcCheckpointResponse {
    tari_rpc::SubmitAgcCheckpointResponse {
        state: state_of(answer.state) as i32,
        persisted: answer.persisted,
        persist_error: answer.persist_error.unwrap_or_default(),
    }
}

fn submit_status(e: CheckpointSubmitError) -> Status {
    match e {
        // The model's reason, verbatim and nothing else: the operator reads it as it is.
        CheckpointSubmitError::Malformed(reason) | CheckpointSubmitError::Refused(reason) => Status::invalid_argument(reason),
        CheckpointSubmitError::Driver(e) => status_of(e),
    }
}

/// `SubmitAgcCheckpoint`.
pub async fn submit(
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::SubmitAgcCheckpointRequest,
) -> Result<tari_rpc::SubmitAgcCheckpointResponse, Status> {
    submit_bounded(&CHECKPOINT_CALLS, MAX_CONCURRENT_CHECKPOINT_CALLS, driver, request).await
}

async fn submit_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    request: tari_rpc::SubmitAgcCheckpointRequest,
) -> Result<tari_rpc::SubmitAgcCheckpointResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let wire = request.checkpoint;
    // Checked first and by arithmetic alone, so an oversize body costs the node nothing beyond reading it.
    if wire.len() > MAX_CHECKPOINT_WIRE_BYTES {
        return Err(Status::invalid_argument(format!(
            "a founder checkpoint is at most {MAX_CHECKPOINT_WIRE_BYTES} bytes on the wire; this is {} bytes",
            wire.len()
        )));
    }
    let permit = calls.try_acquire().map_err(|_| {
        Status::resource_exhausted(format!("the node is already taking {bound} founder checkpoints; offer it again shortly"))
    })?;
    let answer = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.submit_checkpoint(wire)
    })
    .await
    .map_err(|e| Status::internal(format!("the checkpoint task failed: {e}")))?
    .map_err(submit_status)?;
    Ok(response_of(answer))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tari_core::chain_storage::chain_model_driver::{DriverError, DrivenTip};

    use super::*;

    /// A driver that answers a scripted verdict and records the bytes it was handed.
    struct Scripted {
        answer: Mutex<Option<Result<DrivenCheckpoint, CheckpointSubmitError>>>,
        seen: Mutex<Vec<Vec<u8>>>,
    }

    impl Scripted {
        fn new(answer: Result<DrivenCheckpoint, CheckpointSubmitError>) -> Arc<Self> {
            Arc::new(Self { answer: Mutex::new(Some(answer)), seen: Mutex::new(Vec::new()) })
        }
    }

    impl ChainModelDriver for Scripted {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            Ok(None)
        }

        fn apply_genesis(&self) -> Result<tari_core::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
            Err(DriverError::Unavailable("scripted".into()))
        }

        fn apply_block_bytes(&self, _bytes: Vec<u8>) -> Result<tari_core::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
            Err(DriverError::Unavailable("scripted".into()))
        }

        fn choose_fork_bytes(
            &self,
            _fork_height: u64,
            _new_branch: Vec<Vec<u8>>,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenForkChoice, DriverError> {
            Err(DriverError::Unavailable("scripted".into()))
        }

        fn reorg_or_restore_bytes(
            &self,
            _fork_height: u64,
            _new_branch: Vec<Vec<u8>>,
            _old_branch: Vec<Vec<u8>>,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenReorg, DriverError> {
            Err(DriverError::Unavailable("scripted".into()))
        }

        fn build_template(
            &self,
            _coinbase: Vec<u8>,
            _header_bytes: usize,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
            Err(DriverError::Unavailable("scripted".into()))
        }

        fn health(&self) -> Result<tari_core::chain_storage::chain_model_driver::DriverHealth, DriverError> {
            Err(DriverError::Unavailable("scripted".into()))
        }

        fn submit_checkpoint(&self, wire: Vec<u8>) -> Result<DrivenCheckpoint, CheckpointSubmitError> {
            self.seen.lock().unwrap().push(wire);
            self.answer.lock().unwrap().take().expect("one scripted answer per call")
        }
    }

    /// A driver that predates the door: it implements only the required verbs.
    struct Bare;

    impl ChainModelDriver for Bare {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            Ok(None)
        }

        fn apply_genesis(&self) -> Result<tari_core::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn apply_block_bytes(&self, _bytes: Vec<u8>) -> Result<tari_core::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn choose_fork_bytes(
            &self,
            _fork_height: u64,
            _new_branch: Vec<Vec<u8>>,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenForkChoice, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn reorg_or_restore_bytes(
            &self,
            _fork_height: u64,
            _new_branch: Vec<Vec<u8>>,
            _old_branch: Vec<Vec<u8>>,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenReorg, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn build_template(
            &self,
            _coinbase: Vec<u8>,
            _header_bytes: usize,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn health(&self) -> Result<tari_core::chain_storage::chain_model_driver::DriverHealth, DriverError> {
            Err(DriverError::NoChainModel)
        }
    }

    /// The default `ChainModelDriver::submit_checkpoint` says "not taken", never "accepted": a test double or a driver that predates the door
    /// cannot be mistaken for a node that holds the checkpoint, and over gRPC it is `unavailable`, which is not a verdict on the checkpoint.
    #[test]
    fn story_12_30_a_driver_without_the_door_does_not_take_a_checkpoint() {
        assert!(matches!(Bare.submit_checkpoint(vec![0; 137]), Err(CheckpointSubmitError::Driver(DriverError::Unavailable(_)))));
        let e = run(submit(Some(Arc::new(Bare)), request(137))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::Unavailable);
    }

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
    }

    fn request(n: usize) -> tari_rpc::SubmitAgcCheckpointRequest {
        tari_rpc::SubmitAgcCheckpointRequest { checkpoint: vec![7; n] }
    }

    /// Every driver state has its own protobuf state, and the answer carries `persisted` and the write's own error whole.
    #[test]
    fn story_12_30_every_driver_state_maps_to_its_own_rpc_state_and_the_answer_is_carried_whole() {
        let states = [
            (DrivenCheckpointState::Accepted, tari_rpc::AgcCheckpointState::AgcCheckpointAccepted),
            (DrivenCheckpointState::AlreadyHeld, tari_rpc::AgcCheckpointState::AgcCheckpointAlreadyHeld),
            (DrivenCheckpointState::Pending, tari_rpc::AgcCheckpointState::AgcCheckpointPending),
            (DrivenCheckpointState::AdvisoryAgrees, tari_rpc::AgcCheckpointState::AgcCheckpointAdvisoryAgrees),
            (DrivenCheckpointState::AdvisoryDisagrees, tari_rpc::AgcCheckpointState::AgcCheckpointAdvisoryDisagrees),
        ];
        let mut seen = std::collections::HashSet::new();
        for (driven, want) in states {
            assert_eq!(state_of(driven), want);
            assert!(seen.insert(want as i32), "two driver states share one RPC state");
            let driver = Scripted::new(Ok(DrivenCheckpoint { state: driven, persisted: false, persist_error: Some("disk full".into()) }));
            let r = run(submit(Some(driver.clone()), request(137))).unwrap();
            assert_eq!((r.state, r.persisted, r.persist_error.as_str()), (want as i32, false, "disk full"));
            assert_eq!(driver.seen.lock().unwrap().as_slice(), &[vec![7u8; 137]], "the bytes reach the driver untouched");
        }
    }

    /// A refusal is `invalid_argument` carrying the model's reason whole; a driver that cannot answer is not a verdict; an empty slot is
    /// `unimplemented`; an oversize body is refused by arithmetic before the driver is asked anything.
    #[test]
    fn story_12_30_the_status_of_every_refusal_is_the_models_own_and_an_oversize_body_never_reaches_the_driver() {
        let refused = Scripted::new(Err(CheckpointSubmitError::Refused("a signature does not verify over this (network, height, hash)".into())));
        let e = run(submit(Some(refused), request(137))).unwrap_err();
        assert_eq!((e.code(), e.message()), (tonic::Code::InvalidArgument, "a signature does not verify over this (network, height, hash)"));

        let malformed = Scripted::new(Err(CheckpointSubmitError::Malformed("a checkpoint is at least 41 bytes on the wire; this is 3".into())));
        assert_eq!(run(submit(Some(malformed), request(3))).unwrap_err().code(), tonic::Code::InvalidArgument);

        let gone = Scripted::new(Err(CheckpointSubmitError::Driver(DriverError::Unavailable("the thread is gone".into()))));
        assert_eq!(run(submit(Some(gone), request(137))).unwrap_err().code(), tonic::Code::Unavailable);

        assert_eq!(run(submit(None, request(137))).unwrap_err().code(), tonic::Code::Unimplemented);

        let never = Scripted::new(Ok(DrivenCheckpoint { state: DrivenCheckpointState::Accepted, persisted: true, persist_error: None }));
        let e = run(submit(Some(never.clone()), request(MAX_CHECKPOINT_WIRE_BYTES + 1))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument);
        assert!(never.seen.lock().unwrap().is_empty(), "an oversize body is refused before the driver is asked");
        // Exactly the limit is read.
        assert!(run(submit(Some(never.clone()), request(MAX_CHECKPOINT_WIRE_BYTES))).is_ok());
    }

    /// I-10: past the concurrency bound the call is refused at once and retryably, and the driver is not asked.
    #[test]
    fn story_12_30_past_the_concurrency_bound_a_call_is_refused_at_once_and_retryably() {
        static NONE_LEFT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(0);
        let never = Scripted::new(Ok(DrivenCheckpoint { state: DrivenCheckpointState::Accepted, persisted: true, persist_error: None }));
        let e = run(submit_bounded(&NONE_LEFT, 0, Some(never.clone()), request(137))).unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        assert!(never.seen.lock().unwrap().is_empty());
    }

    /// Story 16.36 (D-823), B7: the checkpoint door's cap, held full by one client, refuses the honest call at once and retryably (the driver is not asked)
    /// and serves it when one permit frees. Control: nothing held. Accepted limit: a global cap on an operator-only door (the founder key is needed to make a
    /// checkpoint worth submitting; trigger: the door opened to a remote listener).
    #[test]
    fn story_16_36_b7_a_held_checkpoint_cap_refuses_at_once_and_serves_when_a_permit_frees() {
        use futures::FutureExt as _;
        static CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_CHECKPOINT_CALLS);
        let accepted = || Scripted::new(Ok(DrivenCheckpoint { state: DrivenCheckpointState::Accepted, persisted: true, persist_error: None }));
        assert!(run(submit_bounded(&CALLS, MAX_CONCURRENT_CHECKPOINT_CALLS, Some(accepted()), request(137))).is_ok(), "control: served");
        let mut held: Vec<_> = (0..MAX_CONCURRENT_CHECKPOINT_CALLS).map(|_| CALLS.try_acquire().unwrap()).collect();
        let never = accepted();
        let e = submit_bounded(&CALLS, MAX_CONCURRENT_CHECKPOINT_CALLS, Some(never.clone()), request(137)).now_or_never().expect("refused at once").unwrap_err();
        assert_eq!(e.code(), tonic::Code::ResourceExhausted);
        assert!(never.seen.lock().unwrap().is_empty(), "the driver was not asked");
        held.pop();
        assert!(run(submit_bounded(&CALLS, MAX_CONCURRENT_CHECKPOINT_CALLS, Some(accepted()), request(137))).is_ok(), "served once a permit freed");
    }
}
