// Copyright 2026. The AggoraCoin Project
//
// Story 21.13 (D-835): **the lying node**, a TEST TOOL. A real `agc_node` that tells a wallet one chosen lie through its own gRPC handlers, so a hostile
// answer has the real shape, the real size and the real timing. It also records every wallet request it served (Story 22.21 reads that file).
//
// ⛔ **This whole module exists only under the Cargo feature `localnet-lying-node`**, which is in no default feature set and no release profile. A
// build without the feature compiles none of it. A build with it starts on LocalNet alone ([`check_start`], before a database opens).
//
// ⛔ **A lie changes only what the node SAYS to a wallet.** Nothing here writes the chain state, touches the pool or the relay, or is read by consensus,
// by a peer service or by the HTTP service. Each lie is a function in the handler's own module (`grpc/agc_*.rs`, `mod lies`) that takes the true
// answer and returns the bent one; this module only picks which to apply.
use std::{
    collections::BTreeSet,
    fs::File,
    future::Future,
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use log::*;
use minotari_app_grpc::tari_rpc;
use prost::Message;
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_core::{chain_storage::chain_model_driver::ChainModelDriver, consensus::checkpoints::CheckpointStore};
use tonic::Status;

use crate::grpc::{agc_blocks, agc_encrypted_outputs, agc_founder_checkpoint, agc_header_range, agc_payments, agc_public_notes};

const LOG_TARGET: &str = "agc::lying_node";

/// Compiled only with the feature; `testnet/scripts/check_no_localnet_seed.sh` greps every release binary for it, with a positive control.
pub const LOCALNET_LYING_NODE_MARKER: &str = "AGC-LOCALNET-LYING-NODE-MARKER-9f3c1a7e5b2d4806";

/// `AGC_LOCALNET_LIE=<name>[,<name>...]`: which lies are armed. Unset or empty: none (the node answers truly and still records).
pub const LIE_ENV: &str = "AGC_LOCALNET_LIE";

/// The request record, one JSON object a line, in the node's data directory. Emptied at each start.
pub const REQUEST_LOG_FILE: &str = "lying_node_requests.jsonl";

/// The most requests one process records; later ones are served and not recorded (a line is under 300 B, so the file stays under 20 MB).
pub const MAX_RECORDED_REQUESTS: usize = 65_536;

/// One switch per lie, each armed on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lie {
    /// A public-note answer and an encrypted-output answer each lose one leaf; the tip's note root stays the true one.
    OmitOutput,
    /// One public note is served with a different `pk`, under the true root.
    ChangeNoteKey,
    /// One block is served with a wrong epoch.
    WrongEpoch,
    /// A payment-status answer says the payment is in a block it is not in, with evidence that is consistent with itself.
    FabricateEvidence,
    /// A submitted payment the node takes (and relays, and mines) is answered as refused.
    RefuseAndRelay,
    /// The tip and the status stay at the height the node had at the first wallet read that carries a tip.
    FreezeTip,
    /// Blocks above the genesis are named with other hashes.
    OtherBlockHashes,
    /// Story 21.31: the founder checkpoint is served for another block (its hash changed, its signatures kept).
    CheckpointOtherBlock,
    /// Story 21.31: the founder checkpoint is served with one byte of its Ed25519 signature half changed.
    CheckpointBadSignature,
    /// Story 21.31: the founder checkpoint is served over the longest a checkpoint can be.
    CheckpointOverLong,
    /// Story 21.31: the founder checkpoint is dropped: the node says it holds none.
    DropCheckpoint,
}

impl Lie {
    pub const ALL: [Lie; 11] = [
        Lie::OmitOutput,
        Lie::ChangeNoteKey,
        Lie::WrongEpoch,
        Lie::FabricateEvidence,
        Lie::RefuseAndRelay,
        Lie::FreezeTip,
        Lie::OtherBlockHashes,
        Lie::CheckpointOtherBlock,
        Lie::CheckpointBadSignature,
        Lie::CheckpointOverLong,
        Lie::DropCheckpoint,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Lie::OmitOutput => "omit-output",
            Lie::ChangeNoteKey => "change-note-key",
            Lie::WrongEpoch => "wrong-epoch",
            Lie::FabricateEvidence => "fabricate-evidence",
            Lie::RefuseAndRelay => "refuse-and-relay",
            Lie::FreezeTip => "freeze-tip",
            Lie::OtherBlockHashes => "other-block-hashes",
            Lie::CheckpointOtherBlock => "checkpoint-other-block",
            Lie::CheckpointBadSignature => "checkpoint-bad-signature",
            Lie::CheckpointOverLong => "checkpoint-over-long",
            Lie::DropCheckpoint => "drop-checkpoint",
        }
    }
}

/// The lies a value of [`LIE_ENV`] names. A name that is no lie is an error, so a typo never runs an honest node that is believed to lie.
pub fn parse_lies(value: Option<&str>) -> Result<BTreeSet<Lie>, String> {
    value
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| {
            Lie::ALL.into_iter().find(|l| l.name() == n).ok_or_else(|| {
                let names: Vec<&str> = Lie::ALL.iter().map(|l| l.name()).collect();
                format!("{LIE_ENV} names no lie {n:?}; the lies are {}", names.join(", "))
            })
        })
        .collect()
}

/// **The start gate:** a build with the feature is refused on every network but LocalNet, armed or not, and a malformed [`LIE_ENV`] is refused.
/// Called before an identity is made or a database opens (`main.rs`, `run_base_node_with_cli`).
pub fn check_start(network: Network, lie_env: Option<&str>) -> Result<(), String> {
    if network != Network::LocalNet {
        return Err(format!(
            "this build carries the localnet-lying-node feature ({LOCALNET_LYING_NODE_MARKER}), which is honoured on LocalNet alone; refusing to start \
             on {network:?}"
        ));
    }
    let lies = parse_lies(lie_env)
        .map_err(|e| format!("this build carries the localnet-lying-node feature ({LOCALNET_LYING_NODE_MARKER}): {e}; refusing to start"))?;
    let armed: Vec<&str> = lies.iter().map(|l| l.name()).collect();
    warn!(
        target: LOG_TARGET,
        "THIS NODE IS BUILT TO LIE TO WALLETS (feature localnet-lying-node, {LOCALNET_LYING_NODE_MARKER}; LocalNet test tool). Armed: [{}]. Every \
         wallet request is recorded in {REQUEST_LOG_FILE}",
        armed.join(", ")
    );
    Ok(())
}

/// [`check_start`] with the process environment's [`LIE_ENV`].
pub fn check_start_env(network: Network) -> Result<(), String> {
    let value = std::env::var_os(LIE_ENV).map(|v| v.into_string().map_err(|v| format!("{LIE_ENV}={v:?} is not UTF-8"))).transpose()?;
    check_start(network, value.as_deref())
}

/// A request as it arrived. Holds nothing of its content but its length and its SHA-256.
pub struct Arrival {
    seq: u64,
    method: &'static str,
    mono_us: u64,
    wall_unix_ms: u64,
    request_bytes: usize,
    request_sha256: String,
}

struct Record {
    file: File,
    arrived: u64,
    written: usize,
}

/// **The recording node.** A file rather than a memory ring, because the reader (Story 22.21, driving the real wallet binary) is another process. For
/// each request: the method; its arrival on a monotonic clock (microseconds since the recorder started, for gaps) and on the wall clock (to line up with
/// a wallet's log); the sizes of the request and of the reply; the SHA-256 of the decoded request encoded again (not the wire bytes), so two wallets' requests can be compared without
/// keeping a nullifier or a payment; and the gRPC code (a refusal has no reply bytes). Lines are written when a request is answered, or, with the code
/// `Cancelled`, when its future is dropped first; `seq` is the order of arrival. The first `cap` lines written are kept.
pub struct Recorder {
    started: Instant,
    cap: usize,
    record: Mutex<Record>,
}

impl Recorder {
    pub fn create(path: &Path, cap: usize) -> std::io::Result<Self> {
        Ok(Self { started: Instant::now(), cap, record: Mutex::new(Record { file: File::create(path)?, arrived: 0, written: 0 }) })
    }

    fn arrived<Q: Message>(&self, method: &'static str, request: &Q) -> Arrival {
        // The order and the times are taken together, so `seq` and `mono_us` agree between concurrent requests.
        let (seq, mono_us, wall_unix_ms) = {
            let mut record = self.record.lock().unwrap_or_else(|e| e.into_inner());
            let seq = record.arrived;
            record.arrived += 1;
            let mono_us = u64::try_from(self.started.elapsed().as_micros()).unwrap_or(u64::MAX);
            let wall_unix_ms =
                SystemTime::now().duration_since(UNIX_EPOCH).map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)).unwrap_or_default();
            (seq, mono_us, wall_unix_ms)
        };
        let bytes = request.encode_to_vec();
        let request_sha256 = hex::encode(Sha256::digest(&bytes));
        Arrival { seq, method, mono_us, wall_unix_ms, request_bytes: bytes.len(), request_sha256 }
    }

    fn write(&self, a: &Arrival, reply_bytes: usize, code: &str) {
        let mut record = self.record.lock().unwrap_or_else(|e| e.into_inner());
        if record.written >= self.cap {
            return;
        }
        let mut line = serde_json::json!({
            "seq": a.seq,
            "method": a.method,
            "mono_us": a.mono_us,
            "wall_unix_ms": a.wall_unix_ms,
            "request_bytes": a.request_bytes,
            "request_sha256": a.request_sha256,
            "reply_bytes": reply_bytes,
            "code": code,
        })
        .to_string();
        line.push('\n');
        // One write a line, so a reader never meets a line without its end.
        if let Err(e) = record.file.write_all(line.as_bytes()) {
            // A part of the line may be on disk: nothing is written after it.
            warn!(target: LOG_TARGET, "recording stops here, a request could not be recorded: {e}");
            record.written = self.cap;
            return;
        }
        record.written += 1;
        if record.written == self.cap {
            warn!(target: LOG_TARGET, "the request record is full ({} requests): later requests are not recorded", self.cap);
        }
    }
}

/// A request being served: its line is written when it is answered, or when this is dropped unanswered.
struct InFlight<'a> {
    recorder: &'a Recorder,
    arrival: Option<Arrival>,
}

impl InFlight<'_> {
    fn served<R: Message>(mut self, answer: &Result<R, Status>) {
        if let Some(a) = self.arrival.take() {
            match answer {
                Ok(r) => self.recorder.write(&a, r.encoded_len(), "Ok"),
                Err(s) => self.recorder.write(&a, 0, &format!("{:?}", s.code())),
            }
        }
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        if let Some(a) = self.arrival.take() {
            self.recorder.write(&a, 0, "Cancelled");
        }
    }
}

/// The height a fabricated claim names first: as deep below the tip as a wallet needs, never the genesis.
pub fn claimed_height(tip: u64, safe_depth: u64) -> u64 {
    tip.saturating_sub(safe_depth).max(1)
}

fn could_not_apply(lie: Lie, why: &str) {
    warn!(target: LOG_TARGET, "the armed lie {} could not apply to this answer: {why}", lie.name());
}

/// The tip a frozen node keeps answering with: all three read in one command to the chain model.
#[derive(Clone, Copy, Debug)]
pub struct FrozenTip {
    pub height: u64,
    pub hash: [u8; 32],
    pub note_root: [u8; 32],
}

/// One server's armed lies and its record. The default is an honest server that records nothing (the test fixtures).
#[derive(Default)]
pub struct Liar {
    armed: BTreeSet<Lie>,
    frozen: Mutex<Option<FrozenTip>>,
    recorder: Option<Recorder>,
}

/// A block's other name: its hash with one bit flipped. The genesis (height 0), which every wallet derives for itself, keeps its own.
pub fn other_block_hash(height: u64, hash: &mut [u8]) {
    if height > 0 {
        if let Some(last) = hash.last_mut() {
            *last ^= 1;
        }
    }
}

impl Liar {
    pub fn new(lies: impl IntoIterator<Item = Lie>, recorder: Option<Recorder>) -> Self {
        Self { armed: lies.into_iter().collect(), frozen: Mutex::new(None), recorder }
    }

    /// A node's liar: the lies of [`LIE_ENV`] and a record in `data_dir`. Honest and silent off LocalNet (where the node has already refused to start).
    pub fn from_env(data_dir: &Path, network: Network) -> Self {
        Self::from_value(std::env::var(LIE_ENV).ok().as_deref(), data_dir, network)
    }

    /// [`Self::from_env`] with the variable's value given.
    pub fn from_value(lie_env: Option<&str>, data_dir: &Path, network: Network) -> Self {
        if network != Network::LocalNet {
            return Self::default();
        }
        let lies = parse_lies(lie_env).unwrap_or_else(|e| {
            error!(target: LOG_TARGET, "{e}: no lie is armed");
            BTreeSet::new()
        });
        let path = data_dir.join(REQUEST_LOG_FILE);
        let recorder = Recorder::create(&path, MAX_RECORDED_REQUESTS)
            .inspect_err(|e| {
                error!(target: LOG_TARGET, "no request will be recorded, {} cannot be written: {e}", path.display());
                // An earlier run's record must not be read as this one's.
                match std::fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        error!(target: LOG_TARGET, "the stale {} could not be removed either: {e}", path.display())
                    },
                    _ => {},
                }
            })
            .ok();
        Self::new(lies, recorder)
    }

    fn tells(&self, lie: Lie) -> bool {
        self.armed.contains(&lie)
    }

    /// Serves `request` through `handler`, and records it.
    pub async fn recorded<Q, R, F>(&self, method: &'static str, request: Q, handler: impl FnOnce(Q) -> F) -> Result<R, Status>
    where
        Q: Message,
        R: Message,
        F: Future<Output = Result<R, Status>>,
    {
        let in_flight = self.recorder.as_ref().map(|r| InFlight { recorder: r, arrival: Some(r.arrived(method, &request)) });
        let answer = handler(request).await;
        if let Some(in_flight) = in_flight {
            in_flight.served(&answer);
        }
        answer
    }

    /// The frozen tip, taken at the first call and kept. `None` when `freeze-tip` is not armed, or there is no chain model (the true handler says so).
    /// A tip that cannot be read is an `unavailable` answer: never a current one served as if frozen.
    async fn frozen(&self, driver: &Option<Arc<dyn ChainModelDriver>>) -> Result<Option<FrozenTip>, Status> {
        if !self.tells(Lie::FreezeTip) {
            return Ok(None);
        }
        if let Some(f) = *self.frozen.lock().unwrap_or_else(|e| e.into_inner()) {
            return Ok(Some(f));
        }
        let Some(driver) = driver.clone() else { return Ok(None) };
        let unread = |e: String| Status::unavailable(format!("the armed lie freeze-tip could not read the tip to freeze: {e}"));
        let now = tokio::task::spawn_blocking(move || driver.public_notes(0, 0))
            .await
            .map_err(|e| unread(e.to_string()))?
            .map_err(|e| unread(e.to_string()))?;
        let tip = FrozenTip { height: now.tip_height, hash: now.tip_hash, note_root: now.tip_note_root };
        Ok(Some(*self.frozen.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(tip)))
    }

    /// `r` bent by `f` if `lie` is armed; says so in the log if the lie found nothing to bend.
    fn bend<R: Clone + PartialEq>(&self, lie: Lie, r: R, f: impl FnOnce(R) -> R) -> R {
        if !self.tells(lie) {
            return r;
        }
        let bent = f(r.clone());
        if bent == r {
            could_not_apply(lie, "there is nothing in it for this lie to change");
        }
        bent
    }

    pub async fn public_notes(
        &self,
        driver: Option<Arc<dyn ChainModelDriver>>,
        request: tari_rpc::AgcPublicNotesRequest,
    ) -> Result<tari_rpc::AgcPublicNotesResponse, Status> {
        use agc_public_notes::lies;
        self.recorded("GetAgcPublicNotes", request, |request| async move {
            let frozen = self.frozen(&driver).await?;
            let mut r = agc_public_notes::respond(driver, request).await?;
            if let Some(f) = frozen {
                r = lies::freeze_tip(r, f);
            }
            r = self.bend(Lie::OmitOutput, r, lies::omit_output);
            r = self.bend(Lie::ChangeNoteKey, r, lies::change_note_key);
            r = self.bend(Lie::WrongEpoch, r, lies::wrong_epoch);
            r = self.bend(Lie::OtherBlockHashes, r, lies::other_block_hashes);
            Ok(r)
        })
        .await
    }

    pub async fn encrypted_outputs(
        &self,
        driver: Option<Arc<dyn ChainModelDriver>>,
        request: tari_rpc::AgcEncryptedOutputsRequest,
    ) -> Result<tari_rpc::AgcEncryptedOutputsResponse, Status> {
        use agc_encrypted_outputs::lies;
        self.recorded("GetAgcEncryptedOutputs", request, |request| async move {
            let frozen = self.frozen(&driver).await?;
            let start = request.start_height;
            let mut r = agc_encrypted_outputs::respond_outputs(driver, request).await?;
            if let Some(f) = frozen {
                r = lies::freeze_tip(r, start, f);
            }
            r = self.bend(Lie::OmitOutput, r, lies::omit_output);
            r = self.bend(Lie::OtherBlockHashes, r, lies::other_block_hashes);
            Ok(r)
        })
        .await
    }

    pub async fn ciphertexts(
        &self,
        driver: Option<Arc<dyn ChainModelDriver>>,
        request: tari_rpc::AgcCiphertextsRequest,
    ) -> Result<tari_rpc::AgcCiphertextsResponse, Status> {
        use agc_encrypted_outputs::lies;
        self.recorded("GetAgcCiphertexts", request, |request| async move {
            let frozen = self.frozen(&driver).await?;
            // A request over the position cap goes to the true handler, which refuses it before it reads anything.
            let within_the_cap = request.positions.len() as u64 <= tari_core::chain_storage::chain_model_driver::MAX_CIPHERTEXT_POSITIONS;
            if let Some(f) = frozen.filter(|f| within_the_cap && request.height > f.height) {
                return Err(lies::no_block_above_the_frozen_tip(request.height, f));
            }
            let mut r = agc_encrypted_outputs::respond_ciphertexts(driver, request).await?;
            r = self.bend(Lie::OtherBlockHashes, r, lies::other_ciphertext_hash);
            Ok(r)
        })
        .await
    }

    /// Under `other-block-hashes` the tip is renamed as in the other reads; the headers stay true, as a header cannot be made to hash to a chosen name.
    pub async fn header_range(
        &self,
        driver: Option<Arc<dyn ChainModelDriver>>,
        network: Network,
        request: tari_rpc::AgcHeaderRangeRequest,
    ) -> Result<tari_rpc::AgcHeaderRangeResponse, Status> {
        self.recorded("GetAgcHeaderRange", request, |request| async move {
            let frozen = self.frozen(&driver).await?;
            let start = request.start_height;
            let mut r = agc_header_range::respond(driver, network, request).await?;
            if let Some(f) = frozen {
                r = agc_header_range::lies::freeze_tip(r, start, f);
            }
            r = self.bend(Lie::OtherBlockHashes, r, agc_header_range::lies::other_tip_hash);
            Ok(r)
        })
        .await
    }

    /// Story 21.31: the four checkpoint lies, each on its own; armed together, they apply in this order.
    pub async fn founder_checkpoint(
        &self,
        driver: Option<Arc<dyn ChainModelDriver>>,
        store: &CheckpointStore,
        request: tari_rpc::GetAgcFounderCheckpointRequest,
    ) -> Result<tari_rpc::GetAgcFounderCheckpointResponse, Status> {
        use agc_founder_checkpoint::lies;
        self.recorded("GetAgcFounderCheckpoint", request, |_| async move {
            let mut r = agc_founder_checkpoint::respond(driver, store).await?;
            r = self.bend(Lie::CheckpointOtherBlock, r, lies::other_block);
            r = self.bend(Lie::CheckpointBadSignature, r, lies::bad_signature);
            r = self.bend(Lie::CheckpointOverLong, r, lies::over_long);
            r = self.bend(Lie::DropCheckpoint, r, lies::drop_checkpoint);
            Ok(r)
        })
        .await
    }

    pub async fn payment_status(
        &self,
        network: Network,
        driver: Option<Arc<dyn ChainModelDriver>>,
        request: tari_rpc::AgcPaymentStatusRequest,
    ) -> Result<tari_rpc::AgcPaymentStatusResponse, Status> {
        use agc_payments::lies;
        self.recorded("GetAgcPaymentStatus", request, |request| async move {
            let frozen = self.frozen(&driver).await?;
            let (payment, with_evidence) = (request.payment.clone(), request.with_evidence);
            let mut r = agc_payments::status(network, driver.clone(), request).await?;
            if let Some(f) = frozen {
                r = lies::freeze_status(r, f);
            }
            if self.tells(Lie::FabricateEvidence) {
                if payment.is_empty() {
                    could_not_apply(Lie::FabricateEvidence, "the request carries no payment");
                } else if let Some(driver) = driver {
                    // As deep as a wallet needs, where the node holds a header there; else the tip.
                    let (tip, depth, length) = (r.tip_height, r.safe_depth, payment.len());
                    let forged = tokio::task::spawn_blocking(move || {
                        [claimed_height(tip, depth), tip].into_iter().filter(|h| *h > 0).find_map(|height| {
                            let (header, _) = driver.header_bytes_at(height).ok()??;
                            Some((height, agc_blocks::fabricated_evidence(network, &header, &payment)?))
                        })
                    })
                    .await
                    .map_err(|e| Status::internal(format!("the status task failed: {e}")))?;
                    match forged {
                        Some((height, evidence)) => r = lies::fabricate_evidence(r, height, evidence, with_evidence),
                        None => could_not_apply(
                            Lie::FabricateEvidence,
                            &format!("no header is held at the claimed height or the tip {tip}, or {length} bytes is no payment length"),
                        ),
                    }
                }
            }
            Ok(r)
        })
        .await
    }

    /// The payment is offered to the pool exactly as ever; only the answer is bent.
    pub async fn submit_payment(
        &self,
        driver: Option<Arc<dyn ChainModelDriver>>,
        sender: Vec<u8>,
        request: tari_rpc::SubmitAgcPaymentRequest,
    ) -> Result<tari_rpc::SubmitAgcPaymentResponse, Status> {
        self.recorded("SubmitAgcPayment", request, |request| async move {
            let answer = agc_payments::submit(driver, sender, request).await;
            if self.tells(Lie::RefuseAndRelay) {
                if answer.is_err() {
                    could_not_apply(Lie::RefuseAndRelay, "the node did not take the payment");
                }
                agc_payments::lies::refuse_and_relay(answer)
            } else {
                answer
            }
        })
        .await
    }

    pub async fn city_counters(
        &self,
        driver: Option<Arc<dyn ChainModelDriver>>,
        request: tari_rpc::AgcCityCountersRequest,
    ) -> Result<tari_rpc::AgcCityCountersResponse, Status> {
        self.recorded("GetAgcCityCounters", request, |request| async move {
            let frozen = self.frozen(&driver).await?;
            let mut r = agc_payments::city_counters(driver, request).await?;
            if let Some(f) = frozen {
                r = agc_payments::lies::freeze_counters(r, f);
            }
            r = self.bend(Lie::OtherBlockHashes, r, agc_payments::lies::other_counter_tip);
            Ok(r)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn story_21_13_the_feature_build_is_refused_off_localnet_before_anything_opens() {
        for network in [Network::MainNet, Network::TestNet] {
            for env in [None, Some(""), Some("freeze-tip"), Some("no-such-lie")] {
                let e = check_start(network, env).expect_err("refused on every other network, armed or not");
                assert!(e.contains("localnet-lying-node") && e.contains("refusing to start") && e.contains(LOCALNET_LYING_NODE_MARKER), "{e}");
            }
        }
        check_start(Network::LocalNet, None).expect("LocalNet, unarmed");
        check_start(Network::LocalNet, Some("omit-output, freeze-tip")).expect("LocalNet, armed");
        let e = check_start(Network::LocalNet, Some("freeze-tip,freze-tip")).expect_err("a typo is refused");
        assert!(e.contains("freze-tip") && e.contains("localnet-lying-node"), "{e}");
        // The node calls the gate before it makes an identity or opens a store, and its refusal ends the start (both callers).
        let main = include_str!("main.rs");
        let refusing = "lying_node::check_start_env(config.base_node.network).map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;";
        assert!(main.contains(&format!("agc_node::{refusing}")), "main.rs returns the refusal");
        assert!(include_str!("lib.rs").contains(refusing), "run_base_node_with_cli returns it too");
        let gate = main.find("lying_node::check_start_env(").expect("main.rs calls the gate");
        for later in ["run_repair_command(", "Load or create the Node identity"] {
            assert!(gate < main.find(later).expect(later), "the gate comes before {later}");
        }
    }

    #[test]
    fn story_21_13_each_lie_has_its_own_name_and_is_armed_alone() {
        assert_eq!(Lie::ALL.len(), 11);
        for lie in Lie::ALL {
            assert_eq!(parse_lies(Some(lie.name())).unwrap(), BTreeSet::from([lie]));
        }
        let all: Vec<&str> = Lie::ALL.iter().map(|l| l.name()).collect();
        assert_eq!(parse_lies(Some(&all.join(","))).unwrap().len(), 11);
        assert!(parse_lies(None).unwrap().is_empty() && parse_lies(Some(" , ")).unwrap().is_empty());
    }

    #[test]
    fn story_21_13_the_variables_value_arms_those_lies_and_makes_the_record() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(REQUEST_LOG_FILE);
        std::fs::write(&path, "an earlier run\n").unwrap();
        let liar = Liar::from_value(Some("freeze-tip,wrong-epoch"), dir.path(), Network::LocalNet);
        assert_eq!(liar.armed, BTreeSet::from([Lie::WrongEpoch, Lie::FreezeTip]));
        assert!(liar.recorder.is_some());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "", "the record is emptied at start");
        let unarmed = Liar::from_value(None, dir.path(), Network::LocalNet);
        assert!(unarmed.armed.is_empty() && unarmed.recorder.is_some(), "unarmed, it still records");
        let other = tempfile::tempdir().unwrap();
        let off = Liar::from_value(Some("freeze-tip"), other.path(), Network::TestNet);
        assert!(off.armed.is_empty() && off.recorder.is_none() && !other.path().join(REQUEST_LOG_FILE).exists());
    }

    #[cfg(unix)]
    #[test]
    fn story_21_13_a_record_that_cannot_be_created_leaves_no_stale_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(REQUEST_LOG_FILE);
        std::fs::write(&path, "an earlier run\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
        if std::fs::OpenOptions::new().write(true).open(&path).is_ok() {
            return; // This user writes a read-only file (root): the failure cannot be made.
        }
        let liar = Liar::from_value(None, dir.path(), Network::LocalNet);
        assert!(liar.recorder.is_none() && !path.exists());
    }

    #[test]
    fn story_21_13_a_request_dropped_before_its_answer_is_recorded_as_cancelled() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(REQUEST_LOG_FILE);
        let liar = Liar::new([], Some(Recorder::create(&path, 3).unwrap()));
        rt.block_on(async {
            let request = tari_rpc::AgcPublicNotesRequest { start_height: 1, end_height: 2 };
            let never = liar.recorded("A", request, |_| std::future::pending::<Result<tari_rpc::AgcPublicNotesRequest, Status>>());
            tokio::time::timeout(std::time::Duration::from_millis(10), never).await.expect_err("dropped unanswered");
        });
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with('\n') && text.lines().count() == 1, "{text}");
        let row: serde_json::Value = serde_json::from_str(text.trim_end()).unwrap();
        assert_eq!((&row["method"], &row["code"], &row["reply_bytes"]), (&"A".into(), &"Cancelled".into(), &0.into()));
    }

    #[test]
    fn story_21_13_a_fabricated_claim_is_as_deep_as_a_wallet_needs() {
        assert_eq!(claimed_height(100, 6), 94);
        assert_eq!(claimed_height(8, 6), 2);
        assert_eq!(claimed_height(7, 6), 1);
        assert_eq!(claimed_height(3, 6), 1, "a chain shorter than the depth: the lowest block");
    }

    #[test]
    fn story_21_13_the_record_holds_three_requests_in_order_with_their_times_and_the_cap_holds() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(REQUEST_LOG_FILE);
        let liar = Liar::new([], Some(Recorder::create(&path, 3).unwrap()));
        let ask = |method: &'static str, start_height: u64, refuse: bool| {
            let request = tari_rpc::AgcPublicNotesRequest { start_height, end_height: 9 };
            rt.block_on(liar.recorded(method, request, |q| async move {
                if refuse {
                    Err(Status::out_of_range("no"))
                } else {
                    Ok(q)
                }
            }))
        };
        ask("A", 1, false).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        ask("B", 1, true).unwrap_err();
        ask("C", 2, false).unwrap();
        ask("D", 3, false).expect("past the cap a request is still served");
        let text = std::fs::read_to_string(&path).unwrap();
        let rows: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(rows.len(), 3, "the cap holds: {text}");
        let field = |k: &str| rows.iter().map(|r| r[k].clone()).collect::<Vec<_>>();
        assert_eq!(field("method"), ["A", "B", "C"]);
        assert_eq!(field("seq"), [0, 1, 2]);
        assert_eq!(field("code"), ["Ok", "OutOfRange", "Ok"]);
        let size = tari_rpc::AgcPublicNotesRequest { start_height: 1, end_height: 9 }.encoded_len();
        assert_eq!(rows[0]["request_bytes"], size);
        assert_eq!((&rows[0]["reply_bytes"], &rows[1]["reply_bytes"]), (&serde_json::json!(size), &serde_json::json!(0)));
        assert_eq!(rows[0]["request_sha256"], rows[1]["request_sha256"], "the same bytes");
        assert_ne!(rows[0]["request_sha256"], rows[2]["request_sha256"], "other bytes");
        let mono: Vec<u64> = rows.iter().map(|r| r["mono_us"].as_u64().unwrap()).collect();
        assert!(mono[1] >= mono[0] + 20_000 && mono[2] >= mono[1], "{mono:?}");
        assert!(rows.iter().all(|r| r["wall_unix_ms"].as_u64().unwrap() > 1_700_000_000_000));
    }
}
