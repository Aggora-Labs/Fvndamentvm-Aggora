// Copyright 2026. The AggoraCoin Project
//
// Story 2.6e (D-87 §1, D-93): the adapter that opens AGC's chain state beside `BlockchainDatabase`. Story 2.6u removed the
// `agc_note_model` flag this module used to branch on: AGC's note model is the only model on every network (Stories 2.6h and
// 2.6l made it so), `ChainModel::select` opens it unconditionally, and the legacy arm and its stale-state refusal are gone.
//
// `ChainModel::select` sits BESIDE `BlockchainDatabase`, not inside it (the halt clause: Story 4.3's founder-checkpoint lines
// in the reorg path are not this story's to edit), so `BlockchainDatabase` learns none of AGC's types.
//
// **The adapter.** `AgcChainState::open` takes a `Box<dyn AtomicStore>` (`atomic.rs`), not a `BlockchainBackend`, and a
// `BlockchainBackend` offers no environment to share. So the adapter does what `agc_node --repair-agc-state` already does: it
// opens the AGC store in its OWN directory beside the legacy `db` (`agc_state_dir`), never inside it, as one LMDB
// environment per path.
//
// ⛔ `[CANDIDATE]` and nothing here clears I-9. Story 2.6e's second pass (D-94): `agc_node`'s builder calls `select` at start-up
// and parks the driver in a `ChainModelHandle` (Story 2.6n moved it out of `BlockchainDatabase`); Story 2.6f drives it through `chain_model_driver::ChainModelDriver` (apply, fork choice,
// reorg, health), served on the host's own thread by `HostCommand`. Sizing (DW-226): the second
// environment is opened with the node's own `LMDBConfig`.
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_storage::lmdb_store::LMDBConfig;

use super::{
    agc_state::{AgcChainState, AgcStateError, AppliedBlock, PaymentCheck, ReorgOutcome, StateHealth},
    atomic::LmdbAtomicStore,
    city_counters::CityError,
    chain_model_driver::{
        BusyTip,
        ChainModelDriver,
        HeaderTrail,
        ChainModelFatal,
        UnwindGuard,
        DrivenBlock,
        CheckpointSubmitError,
        DrivenCheckpoint,
        DrivenCheckpointState,
        DrivenCityCounter,
        DrivenCityCountersPage,
        CITY_COUNTERS_PAGE,
        DrivenAwardTable,
        DrivenFoundation,
        DrivenForkChoice,
        DrivenKept,
        DrivenPaymentState,
        DrivenPaymentStatus,
        DrivenPooled,
        DrivenPendingDetail,
        DrivenPendingIs,
        DrivenCiphertext,
        DrivenCiphertexts,
        DrivenEncryptedOutputs,
        DrivenPassOneCursor,
        PassOneBlockRead,
        page_pass_one,
        DrivenPublicBlock,
        DrivenPublicNote,
        DrivenJunkCounters,
        DrivenPublicNotes,
        DrivenReorg,
        DrivenRateSource,
        DrivenTemplate,
        DrivenCityKey,
        DrivenRekeyRecord,
        DrivenTerm,
        DrivenTermCity,
        DrivenTermRemoval,
        DrivenTermSeal,
        DrivenTip,
        DrivenViewTags,
        OutputReadError,
        MAX_CIPHERTEXT_POSITIONS,
        MAX_ENCRYPTED_RANGE,
        DriverError,
        DriverHealth,
        DrivenItemKind,
        PaymentSubmitError,
        HEALTH_BUSY_PREFIX,
        HEALTH_TIMEOUT,
    },
    chain_model_watchdog::{self, Heartbeat},
    agc_block_store::{describe_io_error, Failpoint, FailpointName, Kept, KeptBlockStore, StageKey},
    kv::{io_error_is_disk_full, StoreError},
};
use crate::{
    consensus::{
        checkpoint_file::CheckpointFile,
        checkpoints::{self, Checkpoint, CheckpointOutcome, CheckpointStore},
    },
    proof_of_work::randomx_factory::RandomXFactory,
    base_node::sync::agc_sync::ExtensionCredit,
    agc_service::{
        ban_policy::BanPolicy,
        build_template_bytes,
        header_gate::{apply_after_gate, block_header_gate, branch_passes_header_gate, BlockGate},
        item_relay::{
            KIND_AWARD,
            KIND_CANCEL,
            KIND_FOUNDATION,
            KIND_PAYMENT,
            KIND_STAGE_ACTION,
            KIND_TERM_CHUNK,
            KIND_TERM_REKEY,
            KIND_TERM_SEAL,
            KIND_TWO_INPUT_PAYMENT,
        },
        AgcMempool,
        AgcMempoolError,
        Origin,
        BlockRelayQueue,
        RelayBlock,
        RelayItem,
        RelayQueue,
        TemplateError,
    },
    consensus::BaseNodeConsensusManager,
    validation::payment::{AnyPayment, PaymentTransaction, PaymentValidator, TwoInputPayment},
};

/// The directory of the AGC chain state's store: `<data_dir>/agc_state`, beside the legacy `db`, never inside it.
/// ⛔ Pass the node's `data_dir`, NOT its `lmdb_path` (which is `<data_dir>/db`): the offline repair command resolves the
/// same directory through this function (`agc_node::agc_state_ops::agc_state_dir`), so this is the one definition site.
pub fn agc_state_dir_in(data_dir: &Path) -> PathBuf {
    data_dir.join("agc_state")
}

/// **Story 2.6e second pass (D-94): the owner of a selected `ChainModel`, safe to hold in `BlockchainDatabase`'s opaque slot.**
///
/// `AgcChainState` is not `Send` (its tables are `Box<dyn KvStore>`, and `KvStore` carries no `Send` bound because several test
/// stores are `Rc`-based), while `BlockchainDatabase` is shared across tasks. Rather than assert `Send` with `unsafe`, the model
/// is built ON a dedicated thread and never leaves it; this handle is the thread's lifetime: dropping it releases the thread, which
/// drops the model and with it the LMDB environment. Nothing drives the model yet (Story 2.6f will add the command channel this
/// thread will serve).
pub struct ChainModelHost {
    // The command channel (Story 2.6i: `Health`; Story 2.6f EXTENDS it with the driving verbs, D-101). Dropping the sender
    // wakes the thread, which then exits and drops the model. A `Sender` is wrapped in a `Mutex` so the handle is `Sync`
    // whatever the toolchain's `Sender` guarantees: the host is shared as a `dyn ChainModelDriver` across tasks.
    commands: std::sync::Mutex<Option<std::sync::mpsc::Sender<HostCommand>>>,
    // Joined in `Drop`, so the LMDB environment is released before the drop returns.
    thread: Option<std::thread::JoinHandle<()>>,
    /// `true` while a Health request is queued and not yet served: repeated polls behind a long command do not pile up Health
    /// commands (each would be answered into a dropped receiver); they return `Unavailable` at once.
    health_in_flight: Arc<AtomicBool>,
    /// How long `health` waits for the thread (DW-228). `HEALTH_TIMEOUT` in production.
    health_timeout: Duration,
    /// Story 2.10 (D-115, Jean): `Some(why)` while this node holds heights it cannot serve (or could not heal a hole). The driver's
    /// `health` never answers `Healthy` while it is set. Written by the host's thread; read by the handle.
    unservable_note: Arc<std::sync::Mutex<Option<String>>>,
    /// **Story 25.11:** `Some` while the host's thread is in a branch command: what a status report is told meanwhile. Written by the
    /// host's thread ([`ShowWhileBusy`]); read by the handle, which never waits on the thread for it.
    busy_tip: BusyTipSlot,
    /// **Story 9.9 (D-138):** the items this host admitted, queued for the relay task to send on. Bounded, drops the oldest, never blocks.
    relay: Arc<RelayQueue>,
    /// **Story 9.10 (D-139):** the blocks this host applied as its tip (a miner's submit, a peer's push, a sync), for the block relay.
    block_relay: Arc<BlockRelayQueue>,
    /// **Story 12.4:** the ban policy: the junk defence's drop and the item lane's malformed items report to it on the host's thread; the RPC
    /// services consult it; the node installs the sink that carries a ban out at the connection.
    bans: Arc<BanPolicy>,
    /// How many more blocks this node takes from peers before it asks the others which chain they are on.
    extension_credit: Arc<ExtensionCredit>,
    /// **Story 12.17 (DW-576):** fired when the chain-model thread dies by panic; the node exits on it.
    fatal: Arc<ChainModelFatal>,
    /// **Story 12.27 (D-219):** the chain-model thread's progress, judged by the watchdog.
    heartbeat: Arc<Heartbeat>,
}

type Reply<T> = std::sync::mpsc::Sender<T>;

type BusyTipSlot = Arc<std::sync::Mutex<Option<BusyTip>>>;

/// **Story 25.11:** shows the tip and health the state holds NOW for as long as this value lives, so a status report is answered while
/// the thread is in a command that can take minutes. A drop guard: an unwind clears it too, and a dead thread is then asked and says so.
/// Nothing is shown if the tip cannot be read (a poisoned state): the report then asks the thread. Reads only.
struct ShowWhileBusy<'a>(&'a BusyTipSlot);

impl<'a> ShowWhileBusy<'a> {
    fn new(
        slot: &'a BusyTipSlot,
        state: &AgcChainState<PaymentValidator>,
        unservable_note: &std::sync::Mutex<Option<String>>,
        switching: bool,
    ) -> Self {
        let shown = state.tip().ok().map(|tip| BusyTip {
            tip: tip.map(|t| DrivenTip { height: t.height, hash: t.hash }),
            health: driver_health(state.health(), unservable_note),
            switching,
        });
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = shown;
        Self(slot)
    }
}

impl Drop for ShowWhileBusy<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// What a driver says of an engine's health. Story 2.10 (Jean): a node that holds heights it cannot serve is not healthy, whatever
/// its engine says.
fn driver_health(engine: StateHealth, unservable_note: &std::sync::Mutex<Option<String>>) -> DriverHealth {
    match engine {
        StateHealth::Healthy => match unservable_note.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            Some(note) => DriverHealth::Stuck(note),
            None => DriverHealth::Healthy,
        },
        StateHealth::Stuck(report) => DriverHealth::Stuck(format!("{report:?}")),
        StateHealth::Poisoned(why) => DriverHealth::Poisoned(why),
    }
}

/// What the host's thread can be asked. Every variant is a verb of [`ChainModelDriver`]; bytes in, outcome out.
enum HostCommand {
    /// Reply with `AgcChainState::health()`.
    Health(Reply<StateHealth>),
    Tip(Reply<Result<Option<DrivenTip>, AgcStateError>>),
    Genesis(Reply<Result<DrivenBlock, DriverError>>),
    /// Story 2.6k (DW-245): what the startup check of the kept blocks found (and rebuilt).
    KeptBlockReport(Reply<KeptBlockReport>),
    /// The block's bytes, the peer it came from (Story 9.10), and the reply.
    Apply(Vec<u8>, Option<Vec<u8>>, Reply<Result<DrivenBlock, AgcStateError>>),
    /// Story 12.26: this node dialled the peer (its node id): it takes a reserved seed-credit slot.
    MarkOutbound(Vec<u8>, Reply<()>),
    /// Story 27.8: the node ids of the peers the operator named.
    SetNamedPeers(Vec<Vec<u8>>, Reply<()>),
    /// Story 9.10: `max_block_bytes` at the next height.
    MaxBlockBytes(Reply<Result<u128, AgcStateError>>),
    ChooseFork(u64, Vec<Vec<u8>>, Reply<Result<DrivenForkChoice, AgcStateError>>),
    Reorg(u64, Vec<Vec<u8>>, Vec<Vec<u8>>, Reply<Result<ReorgOutcome, AgcStateError>>),
    /// Story 2.6g: a template for `(coinbase bytes, header length)` from the host's own (empty) mempool and the engine.
    BuildTemplate(Vec<u8>, usize, Reply<Result<DrivenTemplate, TemplateError>>),
    /// Story 12.3: the tip and its accumulated work, in one read.
    TipClaim(Reply<Result<Option<(DrivenTip, u128)>, AgcStateError>>),
    /// Story 12.3: the accumulated work up to a height.
    WorkAt(u64, Reply<Result<Option<u128>, AgcStateError>>),
    /// Story 2.6j: the model's hash at a height.
    HashAt(u64, Reply<Result<Option<FixedHash>, AgcStateError>>),
    /// Story 2.6j: the kept bytes of the model's block at a height, checked against the chain index.
    BlockBytesAt(u64, Reply<Result<Option<Vec<u8>>, AgcStateError>>),
    /// Story 21.8: what a payment status reads for a height: the whole block, or the pruned record, checked against the chain index.
    StatusKeptAt(u64, Reply<Result<DrivenKept, AgcStateError>>),
    /// Story 6.4: the canonical header bytes kept for a height, whether the node holds the whole block or its pruned record, and how many
    /// bytes of disk that read cost (the meter a header stream is held to).
    HeaderBytesAt(u64, Reply<Result<Option<(Vec<u8>, u64)>, AgcStateError>>),
    /// Story 6.4: the height below which this node holds no whole block (`None` while it does not prune).
    PruningFloor(Reply<Result<Option<u64>, AgcStateError>>),
    /// Story 2.6j: the header-first gate (chain + proof of work, no payment read).
    CheckHeaders(u64, Vec<Vec<u8>>, Option<Vec<u8>>, Reply<Result<(), AgcStateError>>),
    /// The same checks, for headers that go on from a trail.
    ExtendTrail(HeaderTrail, Vec<Vec<u8>>, Option<Vec<u8>>, Reply<(HeaderTrail, Result<(), AgcStateError>)>),
    /// Weigh the headers of a branch this node will not switch to, for its stuck report (`longer`: the peer's chain goes on).
    ReportUnfollowable(u64, Vec<Vec<u8>>, bool, Option<Vec<u8>>, Reply<Result<(), AgcStateError>>),
    /// Story 3.3c: offer a payment (wire bytes) from `sender` to the host's mempool, under the junk-proof defence (JR-9). Story 14.8a: the
    /// `bool` says the bytes are a TWO-input payment (the caller's shape, from the relay's kind or the gRPC route's exact length): they are
    /// decoded as that shape only, never reinterpreted.
    SubmitPayment(bool, Vec<u8>, Vec<u8>, Reply<Result<(), PaymentSubmitError>>),
    /// Story 2.20: offer a Mechanism 3 item (its list, its wire bytes) from `sender` to the host's item lane.
    SubmitItem(DrivenItemKind, Vec<u8>, Vec<u8>, Reply<Result<(), PaymentSubmitError>>),
    /// **Story 12.30 (D-231): the operator's founder checkpoint** (its wire bytes), judged cheap-first against the followed chain, held or kept
    /// pending, and written to the node's checkpoint file before the reply.
    SubmitCheckpoint(Vec<u8>, Reply<Result<DrivenCheckpoint, CheckpointSubmitError>>),
    /// ⭐ **Story 4.7 (DW-518): the pool's payments for a batch of salted short ids, as ONE snapshot** (clones; nothing is held after the reply): the
    /// network, the announcement's key (header hash, nonce) and the 8-byte ids wanted.
    PooledByShortIds(Network, [u8; 32], u64, Vec<[u8; 8]>, Reply<Result<DrivenPooled, DriverError>>),
    /// Story 3.3c: where the payment with this nullifier is.
    PaymentStatus([u8; 32], Reply<Result<DrivenPaymentStatus, AgcStateError>>),
    /// Story 16.22: for a pending nullifier, whether the pool holds the asked payment and whether a conflict was seen.
    PendingDetail([u8; 32], Vec<u8>, Reply<DrivenPendingDetail>),
    /// Story 3.3c: a city's public counters.
    CityCounter(u32, Reply<Result<DrivenCityCounter, AgcStateError>>),
    /// **Story 16.9 (DW-522): one page of every live city's counters**, read at one tip.
    CityCountersPage(u32, Reply<Result<DrivenCityCountersPage, DriverError>>),
    /// Story 8.7c: the Foundation's public state.
    Foundation(Reply<Result<DrivenFoundation, AgcStateError>>),
    /// Story 10.6: a term decision as a city can see it coming (the optional city is the one whose standing is asked).
    Term(Option<u32>, Reply<Result<DrivenTerm, AgcStateError>>),
    /// Story 18.19: a city's signing-key record.
    CityKey(u32, Reply<Result<DrivenCityKey, AgcStateError>>),
    /// Story 9.3: the award table's counts and digest.
    AwardTable(Reply<Result<DrivenAwardTable, AgcStateError>>),
    /// Story 9.2 (D-131): the public notes of the blocks in `[start, end)`.
    PublicNotes(u64, u64, Reply<Result<DrivenPublicNotes, AgcStateError>>),
    /// ⭐ Story 16.26: the junk-proof defence's counters, for the chain-health report (read-only).
    JunkCounters(Reply<Result<DrivenJunkCounters, DriverError>>),
    /// Story 9.5: pass 1 (`epk` and view tag of the encrypted outputs of `[start, end)`).
    EncryptedOutputs(u64, u64, Option<DrivenPassOneCursor>, Reply<Result<DrivenEncryptedOutputs, DriverError>>),
    /// Story 9.5: pass 2 (the commitments and ciphertexts at positions of one block).
    Ciphertexts(u64, Vec<u32>, Reply<Result<DrivenCiphertexts, DriverError>>),
    /// Story 9.5: byte 0 of each output's tag field in `[start, end)`, from the live note tree.
    ViewTags(u64, u64, Reply<Result<DrivenViewTags, DriverError>>),
    /// **Tests only (Story 2.6g):** put payments straight into the host's mempool, past admission, and reply with how many it holds.
    #[cfg(test)]
    SeedPool(Vec<crate::validation::payment::PaymentTransaction>, Reply<usize>),
    /// **Tests only (Story 12.26):** how many peers hold a reserved outbound seed-credit slot in the host's state.
    #[cfg(test)]
    OutboundSlots(Reply<usize>),
    /// **Tests only:** occupy the thread for `Duration` (a long apply, as far as a queued `Health` can tell).
    #[cfg(test)]
    Sleep(Duration, Reply<()>),
    /// **Tests only (Story 25.11):** hold the next reorg after the chain has moved and before the command ends: say so, then wait.
    #[cfg(test)]
    HoldNextReorg(Reply<()>, std::sync::mpsc::Receiver<()>),
    /// **Tests only:** panic the thread while it serves a command (an apply that dies with a Health queued behind it).
    #[cfg(test)]
    Panic,
    /// **Tests only (Story 12.28):** poison the hosted state, as a failed commit or rebuild would.
    #[cfg(test)]
    PoisonState(String, Reply<()>),
}

impl Drop for ChainModelHost {
    fn drop(&mut self) {
        drop(self.commands.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// **Story 6.4 (D-224): the host's local policy.** Nothing here is consensus; none of it is ever set by a peer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostOptions {
    /// Keep a pruned record (no proofs) of every block below the rewind floor, and drop the undo journals below it. **OFF by default** (D-224:
    /// the archive role is the default until 6.4b rules otherwise). An operator turns it on with `base_node.prune_proofs`.
    pub prune_proofs: bool,
    /// **Story 4.8 (T3): the payment pool's byte limit** (`base_node.mempool_max_bytes`). `None` is `DEFAULT_MEMPOOL_MAX_BYTES` (2^24 B), the pool every node had before. LOCAL POLICY: nothing a
    /// peer or a block can observe, no validity rule reads it; it only decides how many pending payments this node keeps (a measurement of a 1B-rate block needs a pool above the default,
    /// which holds fewer payments than one such block).
    pub mempool_max_bytes: Option<u128>,
}

impl ChainModelHost {
    /// Run `ChainModel::select` and keep the AGC model it opens alive on its own thread.
    pub fn start(
        network: Network,
        rules: BaseNodeConsensusManager,
        data_dir: &Path,
        config: LMDBConfig,
        randomx: RandomXFactory,
    ) -> Result<Self, ChainModelError> {
        Self::start_with_options(network, rules, data_dir, config, randomx, HostOptions::default())
    }

    /// [`ChainModelHost::start`] with the host's local policy (Story 6.4).
    pub fn start_with_options(
        network: Network,
        rules: BaseNodeConsensusManager,
        data_dir: &Path,
        config: LMDBConfig,
        randomx: RandomXFactory,
        options: HostOptions,
    ) -> Result<Self, ChainModelError> {
        // Story 8.7d (D-206): a build carrying the LocalNet Foundation signer refuses any other network FIRST, before a directory is
        // made or a database is opened.
        check_start_network(network)?;
        let data_dir = data_dir.to_path_buf();
        let state_dir = agc_state_dir_in(&data_dir);
        let blocks_dir = KeptBlockStore::dir_in(&data_dir);
        // Story 12.30: the founder checkpoints this node was handed are kept in a file beside its state and put back at start-up.
        let checkpoint_file = CheckpointFile::in_data_dir(&data_dir, network);
        Self::start_full(state_dir, Some(blocks_dir), failpoint_for(network), options, Some(checkpoint_file), move || {
            ChainModel::select(network, rules, &data_dir, config, randomx)
        })
    }

    /// **Tests only (Story 2.10):** `start`, with a kill point armed.
    #[cfg(test)]
    pub(crate) fn start_with_failpoint(
        network: Network,
        rules: BaseNodeConsensusManager,
        data_dir: &Path,
        config: LMDBConfig,
        failpoint: Failpoint,
        randomx: RandomXFactory,
    ) -> Result<Self, ChainModelError> {
        let data_dir = data_dir.to_path_buf();
        let state_dir = agc_state_dir_in(&data_dir);
        let blocks_dir = KeptBlockStore::dir_in(&data_dir);
        Self::start_with_blocks(state_dir, Some(blocks_dir), failpoint, move || {
            ChainModel::select(network, rules, &data_dir, config, randomx)
        })
    }

    /// `start`, with the model's construction supplied by the caller (it still runs ON the host's thread). Tests use it to host
    /// an engine in a chosen state.
    #[cfg(test)]
    pub(crate) fn start_with(
        state_dir: PathBuf,
        build: impl FnOnce() -> Result<ChainModel, ChainModelError> + Send + 'static,
    ) -> Result<Self, ChainModelError> {
        Self::start_with_blocks(state_dir, None, Failpoint::default(), build)
    }

    /// `start_with`, plus where the served blocks are kept (Story 2.6j): `Some(dir)` keeps them as files there (created on start), `None` keeps them in memory.
    #[cfg(test)]
    pub(crate) fn start_with_blocks(
        state_dir: PathBuf,
        blocks_dir: Option<PathBuf>,
        failpoint: Failpoint,
        build: impl FnOnce() -> Result<ChainModel, ChainModelError> + Send + 'static,
    ) -> Result<Self, ChainModelError> {
        Self::start_with_blocks_options(state_dir, blocks_dir, failpoint, HostOptions::default(), build)
    }

    /// [`ChainModelHost::start_with_blocks`] with the host's local policy (Story 6.4).
    #[cfg(test)]
    pub(crate) fn start_with_blocks_options(
        state_dir: PathBuf,
        blocks_dir: Option<PathBuf>,
        failpoint: Failpoint,
        options: HostOptions,
        build: impl FnOnce() -> Result<ChainModel, ChainModelError> + Send + 'static,
    ) -> Result<Self, ChainModelError> {
        Self::start_full(state_dir, blocks_dir, failpoint, options, None, build)
    }

    /// Everything [`start_with_blocks_options`](Self::start_with_blocks_options) takes, plus **Story 12.30:** the file the founder checkpoints are kept
    /// in (`None`: this host keeps them in memory only, which a test host that has no data directory does).
    pub(crate) fn start_full(
        state_dir: PathBuf,
        blocks_dir: Option<PathBuf>,
        failpoint: Failpoint,
        options: HostOptions,
        checkpoint_file: Option<CheckpointFile>,
        build: impl FnOnce() -> Result<ChainModel, ChainModelError> + Send + 'static,
    ) -> Result<Self, ChainModelError> {
        let (opened_tx, opened_rx) = std::sync::mpsc::channel::<Result<(), ChainModelError>>();
        let (command_tx, command_rx) = std::sync::mpsc::channel::<HostCommand>();
        let health_in_flight = Arc::new(AtomicBool::new(false));
        let served = health_in_flight.clone();
        let unservable_note = Arc::new(std::sync::Mutex::new(None::<String>));
        let note_for_thread = unservable_note.clone();
        let busy_tip = BusyTipSlot::default();
        let busy_tip_for_thread = busy_tip.clone();
        let relay = Arc::new(RelayQueue::new());
        let relay_for_thread = relay.clone();
        let block_relay = Arc::new(BlockRelayQueue::new_blocks());
        let block_relay_for_thread = block_relay.clone();
        let bans = Arc::new(BanPolicy::new());
        let bans_for_thread = bans.clone();
        let fatal = Arc::new(ChainModelFatal::new());
        let fatal_for_thread = fatal.clone();
        // Story 12.27: the progress the watchdog judges.
        let heartbeat = Arc::new(Heartbeat::new());
        let heartbeat_for_thread = heartbeat.clone();
        let thread = std::thread::Builder::new()
            .name("agc-chain-model".into())
            .spawn(move || {
                // Story 12.17: fires only if this closure unwinds from a panic.
                let _unwind_guard = UnwindGuard::new(fatal_for_thread.clone());
                // Story 12.27: `beat()` on this thread (a block applied, a VM built, a `bb` call) reaches the watchdog.
                let _installed = chain_model_watchdog::install(heartbeat_for_thread.clone());
                let model = match build() {
                    Ok(m) => m,
                    Err(e) => {
                        let _ = opened_tx.send(Err(e));
                        return;
                    },
                };
                let _ = opened_tx.send(Ok(()));
                let mut model = model;
                {
                    let ChainModel::Agc(state) = &mut model;
                    // Story 12.28 (V12.17-2): a runtime poison of this state ends the node (exit 115), after its sidecar is down.
                    state.set_fatal_signal(fatal_for_thread.clone());
                    // Story 6.4 (D-224): local policy, off unless the operator asked. The journals below the floor go with the engine's own
                    // batches; the kept blocks below it are pruned by `prune_kept_blocks` after each commit.
                    state.set_prune_journals(options.prune_proofs);
                    let mut pruner = Pruner::new(options.prune_proofs);
                    let mut blocks = match blocks_dir {
                        Some(dir) => KeptBlockStore::in_directory(&dir).unwrap_or_else(|e| {
                            log::warn!(
                                target: "agc::host",
                                "the block store at {} could not be created ({e}); blocks are kept in memory and will not be served after a restart",
                                dir.display()
                            );
                            KeptBlockStore::in_memory()
                        }),
                        None => KeptBlockStore::in_memory(),
                    };
                    // Story 2.6k (DW-245), Story 2.10 (D-115): before anything is served, compare what is kept with the chain index.
                    // A staged file whose header hash IS the index's record is adopted; every other is dropped; a hole that remains is
                    // healed by rewinding the engine to the last servable height, or refused loudly (and the node is not `healthy`).
                    // Story 12.28 (V12.17-4, M6): a kill point INSIDE the recovery, which runs after `start` has returned `Ok`, so a test
                    // can prove the unwind guard covers it. Compiled only under `cfg(test)` or the `failpoints` feature.
                    failpoint.hit(FailpointName::InKeptBlockRecovery);
                    let kept_report = recover_kept_blocks(&mut blocks, state);
                    kept_report.log();
                    // Story 6.4: a store that already holds pruned records cannot serve a whole block below its floor, whatever the policy now
                    // says: it keeps saying "pruned below F" (and the operator is told, since the policy and the store disagree).
                    if !options.prune_proofs && blocks.has_pruned_records().unwrap_or(false) {
                        log::warn!(
                            target: "agc::host",
                            "prune_proofs is off but the kept block store holds pruned records: this node still holds no whole block below its \
                             rewind floor and answers a request for one `not_found(\"pruned below F\")`; it will not prune further"
                        );
                        pruner.serves_floor = true;
                    }
                    prune_kept_blocks(&mut blocks, state, &mut pruner);
                    // Story 12.30 (D-231 §2 (1), (2)): the chain is open; now put back the founder checkpoints this node was handed, every
                    // signature verified again, held ones HELD. Then judge the pending ones against the chain as it is: their block may
                    // already be here. Never fails the start: a file that cannot be read means the compiled-in list and a resubmission.
                    if let Some(file) = &checkpoint_file {
                        let rules = state.rules().clone();
                        file.load_and_log(rules.checkpoint_policy(), rules.checkpoint_store());
                        judge_pending_checkpoints(state, &checkpoint_file);
                    }
                    // Story 12.27 (D-219): the watchdog starts HERE, after the kept-block recovery, so a replay is not watched. It judges
                    // only a command in flight. If it cannot start, the node runs unwatched and says so.
                    if let Err(e) = chain_model_watchdog::spawn_watchdog(&heartbeat_for_thread, fatal_for_thread.clone()) {
                        log::error!(target: "agc::host", "the chain-model watchdog could not start ({e}); a hung chain-model thread will not stop this node");
                    }
                    let mut unservable = Unservable::from_report(&kept_report, note_for_thread.clone());
                    let mut genesis_applied = false;
                    #[cfg(test)]
                    let mut hold_reorg: Option<(Reply<()>, std::sync::mpsc::Receiver<()>)> = None;
                    // Story 2.6g (D-103): the host OWNS the node's AGC mempool, on this thread (it is not `Send`). Story 3.3c: a payment
                    // reaches it only through `HostCommand::SubmitPayment`, i.e. `submit_from` under the junk-proof defence, and it
                    // leaves it when a block or a reorg makes it stale. If the payment validator cannot be built the engine could not have been opened either, so the pool is only a
                    // template's input and its absence degrades to "no template", never to a wrong one.
                    let mut mempool = match PaymentValidator::new() {
                        Ok(v) => {
                            Ok(pool_on_states_memory(v, &state, options.mempool_max_bytes))
                        },
                        Err(e) => {
                            log::warn!(
                                target: "agc::host",
                                "the payment validator could not be built ({e:?}); the host has no mempool and will answer every \
                                 template request with an error"
                            );
                            Err(format!("{e:?}"))
                        },
                    };
                    // Story 9.3: the last award-table digest, with the tip it was read at.
                    let mut award_cache: Option<(u64, FixedHash, DrivenAwardTable)> = None;
                    // Story 16.26: when this process began counting (the junk counters are cumulative since here).
                    let counted_since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    // `recv` returns Err when the handle drops, which ends the loop and releases the model.
                    while let Ok(command) = command_rx.recv() {
                        // Story 12.27: in flight for exactly this command; a drop guard, so no arm can skip clearing it.
                        let _in_flight = heartbeat_for_thread.command();
                        match command {
                            HostCommand::Health(reply) => {
                                served.store(false, Ordering::SeqCst);
                                let _ = reply.send(state.health());
                            },
                            HostCommand::Tip(reply) => {
                                let _ = reply.send(state.tip().map(|t| t.map(|t| DrivenTip { height: t.height, hash: t.hash })));
                            },
                            HostCommand::MaxBlockBytes(reply) => {
                                let _ = reply.send(state.max_block_bytes());
                            },
                            HostCommand::Apply(bytes, from_peer, reply) => {
                                // Story 12.2: a pushed block's never-seen RandomX seed is charged to the sending peer, by the gate AND the
                                // engine (one push costs one token: the budget remembers its refusal within the command).
                                let _origin = state.origin_scope(from_peer.clone());
                                // Story 2.10 (D-115): WRITE-AHEAD. Bytes that pass the engine's header-first gate (chain + proof of
                                // work, no payment read) are staged and fsynced BEFORE the engine commits; a block that fails the gate
                                // costs no disk write (I-10) and goes to the engine, which refuses it exactly as before.
                                let tip_height = match state.tip() {
                                    Ok(t) => t.map(|t| t.height),
                                    Err(e) => {
                                        log::warn!(target: "agc::host", "the chain tip could not be read before staging a block: {e}");
                                        None
                                    },
                                };
                                let key = tip_height.map(|h| StageKey::Height(h.saturating_add(1)));
                                let gate = match (tip_height, key) {
                                    (Some(h), Some(_)) => block_header_gate(state, h, &bytes),
                                    _ => BlockGate::Refused,
                                };
                                let staged = match (&gate, key) {
                                    (BlockGate::Pass, Some(key)) => match stage_or_warn(&mut blocks, key, &bytes) {
                                        StageOutcome::Staged => true,
                                        StageOutcome::Refused => false,
                                        // Story 16.12: a FULL DISK at the write-ahead stage is a refusal with a name BEFORE the engine
                                        // commits: the block is not applied, the engine and the disk still agree, and nothing is
                                        // half-written. The node is not told the block was bad (a `MachineFault`, never a verdict).
                                        StageOutcome::DiskFull(e) => {
                                            let _ = reply.send(Err(AgcStateError::Store(e)));
                                            continue;
                                        },
                                    },
                                    _ => false,
                                };
                                if staged {
                                    failpoint.hit(FailpointName::AfterStage);
                                }
                                // Story 12.18 (V12.2-2): a header whose proof of work failed at the gate is not measured a second time by the engine
                                // (a failed verdict is never cached, so it would cost a second RandomX hash, and again on every resend). The gate's
                                // error is the engine's own, so the reply, and the sender's ban class decided on it, are the same.
                                let applied = apply_after_gate(state, gate, &bytes);
                                if let (Err(_), true, Some(key)) = (&applied, staged, key) {
                                    if let Err(e) = blocks.discard(key) {
                                        log::warn!(target: "agc::host", "could not delete the staged block {key:?}: {e}");
                                    }
                                }
                                if let Ok(a) = &applied {
                                    // Story 9.10 (D-139): a block this host APPLIED as its tip, from whatever source, is offered to the peers.
                                    // Published only here, after the engine committed: a refused block is never relayed. Never blocks.
                                    let source = if from_peer.is_some() { TipSource::Peer } else { TipSource::Local };
                                    publish_applied_block(&block_relay_for_thread, a.height, a.hash.as_slice(), &bytes, from_peer, source);
                                    failpoint.hit(FailpointName::AfterEngineCommit);
                                    keep_applied(&mut blocks, &mut unservable, a.height, key.filter(|_| staged), &bytes, &failpoint);
                                    prune_kept_blocks(&mut blocks, state, &mut pruner);
                                    // Story 12.30 (closes DW-213): a new tip, so a founder checkpoint that was waiting for a block is judged again.
                                    judge_pending_checkpoints(state, &checkpoint_file);
                                    // Story 3.3c: a payment this block mined (or made stale) leaves the pool NOW, not at the next template.
                                    if let Ok(pool) = &mut mempool {
                                        if let Err(e) = pool.on_block_applied(state) {
                                            log::warn!(target: "agc::host", "the mempool could not be revalidated after block {}: {e}", a.height);
                                        }
                                        // Story 2.20: and so do the items this block mined or made stale.
                                        if let Err(e) = pool.revalidate_items(state) {
                                            log::warn!(target: "agc::host", "the item lane could not be revalidated after block {}: {e}", a.height);
                                        }
                                        // Story 8.7d: and the Foundation's payments this block mined (their `seq` is now below `paid`).
                                        if let Err(e) = pool.revalidate_foundation(state) {
                                            log::warn!(target: "agc::host", "the Foundation's pending payments could not be revalidated after block {}: {e}", a.height);
                                        }
                                        // Story 10.2: and the term decision's items this block mined or made stale.
                                        if let Err(e) = pool.revalidate_term(state) {
                                            log::warn!(target: "agc::host", "the pending term-decision items could not be revalidated after block {}: {e}", a.height);
                                        }
                                    }
                                }
                                let _ = reply.send(applied.map(driven));
                            },
                            HostCommand::Genesis(reply) => {
                                let _ = reply.send(guarded_genesis(state, &mut blocks, &mut genesis_applied));
                            },
                            HostCommand::KeptBlockReport(reply) => {
                                let _ = reply.send(kept_report.clone());
                            },
                            HostCommand::ChooseFork(fork_height, branch, reply) => {
                                // Story 25.11: every block of the branch is authenticated here; reports are answered meanwhile.
                                let shown = ShowWhileBusy::new(&busy_tip_for_thread, state, &note_for_thread, false);
                                let choice = state.choose_fork_bytes(fork_height, &branch).map(|c| DrivenForkChoice {
                                    fork_height: c.fork_height(),
                                    branch_len: branch.len(),
                                    replaced_work: c.replaced_work(),
                                    replacing_work: c.replacing_work(),
                                });
                                drop(shown);
                                let _ = reply.send(choice);
                            },
                            HostCommand::Reorg(fork_height, new_branch, old_branch, reply) => {
                                // Story 25.11: until this command ends, a status report is told the tip held now, with `switching`.
                                let shown = ShowWhileBusy::new(&busy_tip_for_thread, state, &note_for_thread, true);
                                // Story 2.10 (D-115): the new branch's bodies are staged BY HASH (never over the old copies, which the
                                // restore path needs) before the engine commits, and promoted after.
                                let staged = stage_branch(&mut blocks, state, fork_height, &new_branch);
                                if staged.iter().any(Option::is_some) {
                                    failpoint.hit(FailpointName::AfterStage);
                                }
                                let outcome = state.reorg_or_restore_bytes(fork_height, &new_branch, &old_branch);
                                #[cfg(test)]
                                if let Some((held, release)) = hold_reorg.take() {
                                    let _ = held.send(());
                                    let _ = release.recv();
                                }
                                let switched = matches!(outcome, Ok(ReorgOutcome::Switched(_)));
                                // Story 9.10: a reorg this host took makes the new branch's last block its tip; that one is offered.
                                // `Switched` holds the new branch's blocks in order, so the last of each is the new tip; the length is checked,
                                // and `block_to_offer` reads the height back from the bytes.
                                // DW-2388: it is logged here, at the switch, and queued only before the reply. The relay reads the tip before it
                                // pushes, and that read waits behind this command: after a deep reorg the rest of it took up to 44 s and the
                                // read gave up at 10 s.
                                let mut offer = None;
                                if let (Ok(ReorgOutcome::Switched(done)), Some(last)) = (&outcome, new_branch.last()) {
                                    if let (Some(a), true) = (done.last(), done.len() == new_branch.len()) {
                                        offer = block_to_offer(a.height, a.hash.as_slice(), last, None, TipSource::Reorg);
                                    } else {
                                        log::warn!(target: "agc::host", "a reorg switched but its new tip is not offered to peers: {} blocks applied for {} offered", done.len(), new_branch.len());
                                    }
                                }
                                if switched {
                                    failpoint.hit(FailpointName::MidReorgAfterCommit);
                                }
                                resync_blocks(&mut blocks, state, fork_height, &new_branch, &staged, switched, &mut unservable, &failpoint);
                                prune_kept_blocks(&mut blocks, state, &mut pruner);
                                if switched {
                                    // Story 12.30: the followed chain changed, so a pending founder checkpoint may now match it.
                                    judge_pending_checkpoints(state, &checkpoint_file);
                                }
                                if let Ok(pool) = &mut mempool {
                                    revalidate_after_reorg(pool, state, &outcome, &old_branch);
                                }
                                if let Some(block) = offer {
                                    block_relay_for_thread.push(block);
                                }
                                // Story 25.11: cleared before the reply, so the caller of this reorg reads the new tip.
                                drop(shown);
                                let _ = reply.send(outcome);
                            },
                            HostCommand::TipClaim(reply) => {
                                let _ = reply.send(state.tip_claim().map(|t| t.map(|(t, w)| (DrivenTip { height: t.height, hash: t.hash }, w))));
                            },
                            HostCommand::WorkAt(height, reply) => {
                                let _ = reply.send(state.record(height).map(|r| r.map(|r| r.accumulated_difficulty)));
                            },
                            HostCommand::HashAt(height, reply) => {
                                let _ = reply.send(state.record(height).map(|r| r.map(|r| FixedHash::from(r.hash))));
                            },
                            HostCommand::BlockBytesAt(height, reply) => {
                                // Story 6.4: a pruning node holds no whole block below its floor, and says "not held" without reading a file.
                                let answer = if pruner.serves_floor && height < state.rewind_floor() {
                                    Ok(None)
                                } else {
                                    kept_block_checked(state, &mut blocks, height)
                                };
                                let _ = reply.send(answer);
                            },
                            HostCommand::StatusKeptAt(height, reply) => {
                                let below_floor = pruner.serves_floor && height < state.rewind_floor();
                                let _ = reply.send(status_kept_checked(state, &mut blocks, height, below_floor));
                            },
                            HostCommand::HeaderBytesAt(height, reply) => {
                                let _ = reply.send(kept_header_checked(state, &mut blocks, height));
                            },
                            HostCommand::PruningFloor(reply) => {
                                let _ = reply.send(Ok(pruner.serves_floor.then(|| state.rewind_floor())));
                            },
                            HostCommand::EncryptedOutputs(start, end, cursor, reply) => {
                                let _ = reply.send(read_encrypted_outputs(state, &mut blocks, start, end, cursor));
                            },
                            HostCommand::Ciphertexts(height, positions, reply) => {
                                let _ = reply.send(read_ciphertexts(state, &mut blocks, height, &positions));
                            },
                            HostCommand::ViewTags(start, end, reply) => {
                                let _ = reply.send(read_view_tags(state, start, end));
                            },
                            HostCommand::MarkOutbound(peer, reply) => {
                                state.mark_outbound_peer(&peer);
                                let _ = reply.send(());
                            },
                            HostCommand::SetNamedPeers(peers, reply) => {
                                state.set_named_peers(peers);
                                let _ = reply.send(());
                            },
                            HostCommand::CheckHeaders(fork_height, headers, from_peer, reply) => {
                                // Story 12.2: a never-seen RandomX seed is charged to the sending peer's budget.
                                let _origin = state.origin_scope(from_peer);
                                // Story 25.11: up to a whole branch of proofs of work.
                                let shown = ShowWhileBusy::new(&busy_tip_for_thread, state, &note_for_thread, false);
                                let checked = state.check_headers_bytes(fork_height, &headers);
                                drop(shown);
                                let _ = reply.send(checked);
                            },
                            HostCommand::ExtendTrail(mut trail, headers, from_peer, reply) => {
                                let _origin = state.origin_scope(from_peer);
                                let shown = ShowWhileBusy::new(&busy_tip_for_thread, state, &note_for_thread, false);
                                let judged = state.extend_header_trail(&mut trail, &headers);
                                drop(shown);
                                let _ = reply.send((trail, judged));
                            },
                            HostCommand::ReportUnfollowable(fork_height, headers, longer, from_peer, reply) => {
                                let _origin = state.origin_scope(from_peer);
                                // The same proofs of work as the header check above, so the tip is shown meanwhile too.
                                let shown = ShowWhileBusy::new(&busy_tip_for_thread, state, &note_for_thread, false);
                                let weighed = state.report_unfollowable_headers(fork_height, &headers, longer);
                                drop(shown);
                                let _ = reply.send(weighed);
                            },
                            HostCommand::BuildTemplate(coinbase, header_bytes, reply) => {
                                let now = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_secs())
                                    .unwrap_or_default();
                                let answer = match &mempool {
                                    Ok(pool) => build_template_bytes(pool, state, &coinbase, header_bytes, now),
                                    Err(why) => Err(TemplateError::MempoolUnavailable(why.clone())),
                                };
                                let _ = reply.send(answer);
                            },
                            HostCommand::SubmitPayment(two_input, wire, sender, reply) => {
                                let from = sender.clone();
                                let (answer, held_conflict) = submit_payment(&mut mempool, state, two_input, &wire, sender, &bans_for_thread);
                                // Story 9.9: forwarded only AFTER this node admitted it, from the gRPC route and from a peer alike. A refusal
                                // (a known nullifier included) publishes nothing, so a known payment is never re-sent. Story 14.8a: under
                                // its own shape's kind.
                                // Story 16.22: and a CONFLICT this node verified and now holds beside its pool is relayed once, under the same kind (a
                                // receiver treats it as any payment of that shape: it holds it as a conflict if it pools the other, takes it if it
                                // pools nothing); it is still an answer of `Refused` to the caller, because it is NOT in the pool.
                                if answer.is_ok() || held_conflict {
                                    let kind = if two_input { KIND_TWO_INPUT_PAYMENT } else { KIND_PAYMENT };
                                    relay_for_thread.push(RelayItem { kind, wire, from_peer: Some(from) });
                                }
                                let _ = reply.send(answer);
                            },
                            HostCommand::SubmitItem(kind, wire, sender, reply) => {
                                let from = sender.clone();
                                let answer = submit_item(&mut mempool, state, kind, &wire, sender, &bans_for_thread);
                                if answer.is_ok() {
                                    let kind = match kind {
                                        DrivenItemKind::Award => KIND_AWARD,
                                        DrivenItemKind::StageAction => KIND_STAGE_ACTION,
                                        DrivenItemKind::Cancel => KIND_CANCEL,
                                        DrivenItemKind::Foundation => KIND_FOUNDATION,
                                        DrivenItemKind::TermSeal => KIND_TERM_SEAL,
                                        DrivenItemKind::TermChunk => KIND_TERM_CHUNK,
                                        DrivenItemKind::TermRekey => KIND_TERM_REKEY,
                                    };
                                    relay_for_thread.push(RelayItem { kind, wire, from_peer: Some(from) });
                                }
                                let _ = reply.send(answer);
                            },
                            HostCommand::SubmitCheckpoint(wire, reply) => {
                                let _ = reply.send(submit_founder_checkpoint(state, &checkpoint_file, &wire));
                            },
                            HostCommand::PendingDetail(nullifier, payment, reply) => {
                                let _ = reply.send(pending_detail(mempool.as_ref().ok(), &nullifier, &payment));
                            },
                            HostCommand::PooledByShortIds(net, header_hash, nonce, wanted, reply) => {
                                let answer = match &mempool {
                                    Ok(pool) => {
                                        let key = crate::agc_service::ShortIdKey { header_hash, nonce };
                                        Ok(DrivenPooled {
                                            held: crate::agc_service::pool_held_by_short_ids(pool, net, &key, &wanted).into_iter().collect(),
                                        })
                                    },
                                    Err(why) => Err(DriverError::Unavailable(why.clone())),
                                };
                                let _ = reply.send(answer);
                            },
                            HostCommand::PaymentStatus(nullifier, reply) => {
                                // Story 14.8a: a nullifier pending in a payment of either shape (either of a two-input payment's two).
                                let pending = mempool.as_ref().is_ok_and(|p| p.pool().get_any(&nullifier).is_some());
                                let _ = reply.send(payment_status(state, &nullifier, pending));
                            },
                            HostCommand::CityCounter(city, reply) => {
                                let _ = reply.send(state.cities().and_then(|c| {
                                    let row = c.state(city)?;
                                    // Story 11.3: the node's own figures for the award tools (reads only; no consensus rule).
                                    let tip_epoch = phase1_math::epoch_at_height_in(state.tip_height()?.unwrap_or(0), state.blocks_per_epoch());
                                    let available = c.available(city, tip_epoch)?;
                                    Ok(DrivenCityCounter {
                                        demurrage_in: row.demurrage_in,
                                        outflow: row.outflow,
                                        epoch_cap: row.epoch_cap,
                                        claimed_in_epoch: row.claimed_in_epoch,
                                        cap_epoch: row.cap_epoch,
                                        available,
                                    })
                                }));
                            },
                            HostCommand::CityCountersPage(page, reply) => {
                                let _ = reply.send(read_city_counters_page(state, page));
                            },
                            HostCommand::Foundation(reply) => {
                                let _ = reply.send(read_foundation(state));
                            },
                            HostCommand::Term(city, reply) => {
                                let _ = reply.send(read_term(state, city));
                            },
                            HostCommand::CityKey(city, reply) => {
                                let _ = reply.send(read_city_key(state, city));
                            },
                            HostCommand::AwardTable(reply) => {
                                // Cached per tip (height and hash): the scan runs once per block however often it is asked (I-10).
                                let answer = (|| -> Result<DrivenAwardTable, AgcStateError> {
                                    let tip = state.tip()?.ok_or(AgcStateError::NotInitialised)?;
                                    if let Some((h, hash, t)) = &award_cache {
                                        if *h == tip.height && *hash == tip.hash {
                                            return Ok(*t);
                                        }
                                    }
                                    let t = state.awards()?.public_table()?;
                                    let driven = DrivenAwardTable {
                                        tip_height: Some(tip.height),
                                        live: t.live,
                                        settled: t.settled,
                                        tombstones: t.tombstones,
                                        releases_made: t.releases_made,
                                        digest: t.digest,
                                    };
                                    award_cache = Some((tip.height, tip.hash, driven));
                                    Ok(driven)
                                })();
                                let _ = reply.send(answer);
                            },
                            HostCommand::PublicNotes(start, end, reply) => {
                                let _ = reply.send(state.public_notes_range(start, end).map(driven_public_notes));
                            },
                            HostCommand::JunkCounters(reply) => {
                                let _ = reply.send(match &mempool {
                                    Ok(pool) => Ok(DrivenJunkCounters {
                                        failed_proofs: pool.defence().failed_proofs,
                                        payments_dropped_without_verification: pool.defence().payments_dropped_without_verification,
                                        dropped_peer_over_quota: pool.defence().dropped_peer_over_quota,
                                        dropped_node_budget: pool.defence().dropped_node_budget,
                                        dropped_contended_share: pool.defence().dropped_contended_share,
                                        counted_since,
                                    }),
                                    Err(why) => Err(DriverError::Unavailable(why.clone())),
                                });
                            },
                            #[cfg(test)]
                            HostCommand::SeedPool(payments, reply) => {
                                let pool = mempool.as_mut().ok().expect("a mempool").pool_mut_for_test();
                                for p in payments {
                                    pool.insert(p).expect("seeded");
                                }
                                let _ = reply.send(mempool.as_ref().map_or(0, |m| m.len()));
                            },
                            #[cfg(test)]
                            HostCommand::OutboundSlots(reply) => {
                                let _ = reply.send(state.outbound_slots_for_test());
                            },
                            #[cfg(test)]
                            HostCommand::Sleep(d, reply) => {
                                std::thread::sleep(d);
                                let _ = reply.send(());
                            },
                            #[cfg(test)]
                            HostCommand::HoldNextReorg(held, release) => hold_reorg = Some((held, release)),
                            #[cfg(test)]
                            HostCommand::Panic => panic!("the host thread panicked serving a command (test hook)"),
                            #[cfg(test)]
                            HostCommand::PoisonState(why, reply) => {
                                state.poison_for_test(why);
                                let _ = reply.send(());
                            },
                        }
                    }
                }
                drop(model);
            })
            .map_err(|e| ChainModelError::Store {
                path: state_dir.clone(),
                source: StoreError::Backend(e.to_string()),
            })?;
        match opened_rx.recv() {
            Ok(Ok(())) => Ok(ChainModelHost {
                commands: std::sync::Mutex::new(Some(command_tx)),
                thread: Some(thread),
                health_in_flight,
                health_timeout: HEALTH_TIMEOUT,
                unservable_note,
                busy_tip,
                relay,
                block_relay,
                bans,
                extension_credit: Default::default(),
                fatal,
                heartbeat,
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            },
            Err(_) => Err(ChainModelError::Store {
                path: state_dir,
                source: StoreError::Backend("the chain-model thread died while opening".into()),
            }),
        }
    }

    /// **Story 2.6k (DW-245): what the start-up check of the kept blocks found.** Not clean means a height this node cannot serve
    /// (and cannot give back to a reorg that needs it): the operator's signal, beside `health`.
    pub fn kept_block_report(&self) -> Result<KeptBlockReport, DriverError> {
        self.ask(HostCommand::KeptBlockReport)
    }

    /// **Story 2.6i (DW-165's remainder): what the running engine says about itself**, asked on its own thread. Read-only: it
    /// changes nothing. `Stuck` is the one the readiness status could not say before.
    ///
    /// Story 2.6f (DW-228): the thread being gone, or no answer within `health_timeout`, is `ChainModelError::Unavailable`, NOT a
    /// store failure with an empty path; another caller's Health already in flight on a live thread is `ChainModelError::Busy`
    /// (Story 2.17), and the wait is bounded (`health_timeout`), so a Health request queued behind a long apply returns instead of
    /// wedging its caller. ⛔ A caller maps `Err` to UNHEALTHY, never to healthy.
    pub fn health(&self) -> Result<StateHealth, ChainModelError> {
        if self.health_in_flight.swap(true, Ordering::SeqCst) {
            // A queued Health dies with the thread unanswered, so the flag can outlive it: a dead thread is "gone", not "busy".
            if self.thread.as_ref().is_none_or(|t| t.is_finished()) {
                return Err(gone());
            }
            // Story 2.17 (DW-330): ANOTHER caller's Health is in flight on a live thread. That is "busy", not "unavailable": the
            // engine has said nothing wrong, and a caller that must have its own answer (the start-up gate) may wait and ask again.
            // ⛔ Busy is NEVER healthy.
            return Err(ChainModelError::Busy("a Health request is already queued behind a long command".into()));
        }
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        if let Err(e) = self.send(HostCommand::Health(reply_tx)) {
            self.health_in_flight.store(false, Ordering::SeqCst);
            return Err(e);
        }
        reply_rx.recv_timeout(self.health_timeout).map_err(|e| match e {
            std::sync::mpsc::RecvTimeoutError::Timeout => {
                ChainModelError::Unavailable(format!("no answer to Health within {:?}", self.health_timeout))
            },
            std::sync::mpsc::RecvTimeoutError::Disconnected => {
                self.health_in_flight.store(false, Ordering::SeqCst);
                gone()
            },
        })
    }

    fn send(&self, command: HostCommand) -> Result<(), ChainModelError> {
        let guard = self.commands.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().ok_or_else(gone)?.send(command).map_err(|_| gone())
    }

    /// Ask and wait without a bound: the driving verbs take as long as the work takes.
    fn ask<T>(&self, make: impl FnOnce(Reply<T>) -> HostCommand) -> Result<T, DriverError> {
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        self.send(make(reply_tx)).map_err(|e| DriverError::Unavailable(e.to_string()))?;
        reply_rx.recv().map_err(|_| DriverError::Unavailable(gone().to_string()))
    }

    /// Tests only (Story 2.6g): seed the host's mempool past admission; returns the pool's size.
    #[cfg(test)]
    pub(crate) fn seed_pool_for_test(&self, payments: Vec<crate::validation::payment::PaymentTransaction>) -> usize {
        self.ask(|r| HostCommand::SeedPool(payments, r)).expect("seed")
    }

    /// Tests only (Story 12.26): the number of reserved outbound seed-credit slots the host's state holds.
    #[cfg(test)]
    pub(crate) fn outbound_slots_for_test(&self) -> usize {
        self.ask(HostCommand::OutboundSlots).expect("outbound slots")
    }

    /// Tests only: whether a Health request is queued or being served.
    #[cfg(test)]
    pub(crate) fn health_in_flight_for_test(&self) -> bool {
        self.health_in_flight.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn occupy_for_test(&self, d: Duration) -> std::sync::mpsc::Receiver<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.send(HostCommand::Sleep(d, tx)).expect("send");
        rx
    }

    /// Tests only (Story 25.11): the next reorg signals on the first channel once the chain has moved, then waits for the second.
    #[cfg(test)]
    pub(crate) fn hold_next_reorg_for_test(&self) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        self.send(HostCommand::HoldNextReorg(held_tx, release_rx)).expect("send");
        (held_rx, release_tx)
    }

    /// Tests only: queue a command that panics the host thread when it is served.
    #[cfg(test)]
    pub(crate) fn panic_for_test(&self) {
        self.send(HostCommand::Panic).expect("send");
    }

    /// Tests only (Story 12.28): poison the hosted state and wait until the host has done it.
    #[cfg(test)]
    pub(crate) fn poison_for_test(&self, why: &str) {
        self.ask(|r| HostCommand::PoisonState(why.to_string(), r)).expect("poison");
    }

    /// Tests only: whether the host thread has ended.
    #[cfg(test)]
    pub(crate) fn thread_finished_for_test(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Tests only (Story 12.27): shorten the stall bound the watchdog judges by.
    #[cfg(test)]
    pub(crate) fn set_stall_for_test(&self, d: Duration) {
        self.heartbeat.set_stall_for_test(d);
    }

    #[cfg(test)]
    pub(crate) fn set_health_timeout_for_test(&mut self, d: Duration) {
        self.health_timeout = d;
    }
}

/// Story 3.3c: one payment from a sender, through `submit_from`. A payment that arrived over a connection is never `Local`, so the
/// junk-proof defence (JR-9) applies to it: a sender's budget is spent before its proof is verified.
///
/// ⭐ Story 14.8a: `two_input` names the shape (the relay's kind 8, or the gRPC route's exact 793 or 1,593 B), and the bytes are decoded as THAT shape only,
/// by its one codec: a one-input submission of 793 B, or a two-input one of 751 B, is refused by length, never reinterpreted.
pub(crate) fn submit_payment(
    mempool: &mut Result<AgcMempool<PaymentValidator>, String>,
    state: &AgcChainState<PaymentValidator>,
    two_input: bool,
    wire: &[u8],
    sender: Vec<u8>,
    bans: &BanPolicy,
) -> (Result<(), PaymentSubmitError>, bool) {
    let pool = match mempool.as_mut() {
        Ok(p) => p,
        Err(why) => return (Err(PaymentSubmitError::Driver(DriverError::ModelFault(why.clone().into()))), false),
    };
    // The bytes are refused by the one codec of their shape before anything is spent on them, but WITHOUT the proof's own codec check (DW-2111, Story 24.7a P7b): byte
    // 0, the flag, the length and the field elements are judged here; the 512 B proof is decoded by the validator AFTER the fee floor, the epoch, the root window, the
    // nullifier and the junk gate have agreed, so a junk proof under a bad fee costs no proof decode, and one under a good fee is scored as a bad proof.
    let decoded = if two_input {
        TwoInputPayment::from_wire_bytes_deferring_proof(wire).map(AnyPayment::Two)
    } else {
        PaymentTransaction::from_wire_bytes_deferring_proof(wire).map(AnyPayment::One)
    };
    let tx: AnyPayment = match decoded {
        Ok(tx) => tx,
        Err(e) => return (Err(PaymentSubmitError::Refused(e.to_string())), false),
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default();
    // Story 16.22: a payment of a pooled note that is a conflict (not a proof variant) is verified once and held beside the pool.
    let submitted = pool.submit_or_hold_conflict(&Origin::Peer(sender.clone()), tx, state, now_ms);
    let held = submitted.held;
    // Story 12.4 (DW-387): `submitted.action` says to drop and ban a CONNECTION, and it now reaches the ban policy, which bans the sender at
    // the comms layer if it is a node (a wallet keyed by its address is not: the defence's own list is all there is for it).
    // A `SenderBanned` answer is the old ban still running: reporting it would restart a full ban period. Only a fresh, scored drop reports.
    if !matches!(submitted.result, Err(AgcMempoolError::SenderBanned)) {
        bans.apply_junk_action(&sender, &submitted.action);
    }
    if held {
        return (
            Err(PaymentSubmitError::Refused(HELD_BESIDE_REASON.into())),
            true,
        );
    }
    (submitted.result.map(|_| ()).map_err(payment_submit_error), false)
}

/// **Story 16.22: for a pending nullifier, which payment the pool holds and whether a conflict was seen** (read-only; no proof, no store read).
pub(crate) fn pending_detail(pool: Option<&AgcMempool<PaymentValidator>>, nullifier: &[u8; 32], payment: &[u8]) -> DrivenPendingDetail {
    let Some(pool) = pool else { return DrivenPendingDetail::default() };
    let conflict_seen = pool.conflicts().holds(nullifier);
    let pending_is = match (pool.pool().get_any(nullifier), (!payment.is_empty()).then(|| AnyPayment::from_wire_bytes(payment))) {
        (Some(pooled), Some(Ok(asked))) => {
            if crate::agc_service::same_payment_by_fields(pooled, &asked) {
                DrivenPendingIs::This
            } else {
                DrivenPendingIs::Other
            }
        },
        _ => DrivenPendingIs::NotAsked,
    };
    DrivenPendingDetail { pending_is, conflict_seen }
}

/// Story 2.20: one Mechanism 3 item from a sender, through the lane. The bytes are refused by the one wire decode (`WireItem`) before
/// anything is spent on them: the item must read whole and leave no byte over, as a block's item must.
fn submit_item(
    mempool: &mut Result<AgcMempool<PaymentValidator>, String>,
    state: &mut AgcChainState<PaymentValidator>,
    kind: DrivenItemKind,
    wire: &[u8],
    sender: Vec<u8>,
    bans: &BanPolicy,
) -> Result<(), PaymentSubmitError> {
    use crate::{
        agc_service::LaneItem,
        blocks::agc_block::{decode_message_items, StageAction},
        chain_storage::{
            awards::{SignedAward, SignedCancel},
            foundation::FoundationPayment,
        },
    };
    let pool = mempool
        .as_mut()
        .map_err(|why| PaymentSubmitError::Driver(DriverError::ModelFault(why.clone().into())))?;
    let one = [wire.to_vec()];
    // Story 12.4: an item that does not decode is something no honest node relays; it is scored (the junk defence's own constants), and a
    // sender past the score is banned. A budget refusal and a rule's refusal (a stale item) are NOT scored: honest nodes cause them.
    let refuse = |e: String| PaymentSubmitError::Refused(e);
    // Scored ONLY where the wire failed to decode (never for a lane/budget/stale/rule refusal, or an internal consistency check).
    let malformed = |e: String| {
        bans.note_malformed_item(&sender);
        PaymentSubmitError::Refused(e)
    };
    // `decode_message_items` yields exactly one item for one input, but a refusal, not a panic, if it ever does not.
    let none = || refuse("the item did not decode to exactly one item".into());
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default();
    // Story 8.7d (D-206): kind 5 is a Foundation payment, in its own quota of the lane, through the same decode and the same budget.
    if kind == DrivenItemKind::Foundation {
        let payment = decode_message_items::<FoundationPayment>(&one)
            .map_err(|e| malformed(e.to_string()))?
            .into_iter()
            .next()
            .ok_or_else(none)?;
        return pool.submit_foundation_from(&Origin::Peer(sender.clone()), payment, state, now_ms).map_err(payment_submit_error);
    }
    // Story 10.2 (D-215): kinds 6 and 7 are the Foundation's term decision (a seal, a chunk), in the lane's term quota, through the same decode
    // and the same budget. The kind must name what the bytes are: a chunk sent as a seal is something no honest node relays.
    if matches!(kind, DrivenItemKind::TermSeal | DrivenItemKind::TermChunk | DrivenItemKind::TermRekey) {
        use crate::chain_storage::foundation::term::TermItem;
        let item = decode_message_items::<TermItem>(&one)
            .map_err(|e| malformed(e.to_string()))?
            .into_iter()
            .next()
            .ok_or_else(none)?;
        let kind_matches = matches!((&item, kind), (TermItem::Seal(_), DrivenItemKind::TermSeal) |
                (TermItem::Chunk(_), DrivenItemKind::TermChunk) |
                (TermItem::Rekey(_), DrivenItemKind::TermRekey)
        );
        if !kind_matches {
            return Err(malformed("the item's tag does not match the kind it was submitted as".into()));
        }
        return pool.submit_term_from(&Origin::Peer(sender.clone()), item, state, now_ms).map_err(payment_submit_error);
    }
    let item = match kind {
        DrivenItemKind::Foundation => return Err(refuse("a Foundation payment is handled above".into())),
        DrivenItemKind::TermSeal | DrivenItemKind::TermChunk | DrivenItemKind::TermRekey => {
            return Err(refuse("a term-decision item is handled above".into()))
        },
        DrivenItemKind::Award => LaneItem::Award(
            decode_message_items::<SignedAward>(&one).map_err(|e| malformed(e.to_string()))?.into_iter().next().ok_or_else(none)?,
        ),
        DrivenItemKind::StageAction => LaneItem::Stage(
            decode_message_items::<StageAction>(&one).map_err(|e| malformed(e.to_string()))?.into_iter().next().ok_or_else(none)?,
        ),
        DrivenItemKind::Cancel => LaneItem::Cancel(
            decode_message_items::<SignedCancel>(&one).map_err(|e| malformed(e.to_string()))?.into_iter().next().ok_or_else(none)?,
        ),
    };
    pool.submit_item_from(&Origin::Peer(sender.clone()), item, state, now_ms).map(|_| ()).map_err(payment_submit_error)
}

/// Story 14.12: the host's pool, built on the memory of passed proofs the chain state's validator keeps: the pool and the state check on the one host thread, so they
/// share ONE memory and a payment admitted to the pool is a hit at the template and at its block. The host and a behavioural test both call this.
///
/// Story 4.8 (T3): `max_bytes` is the operator's byte limit (`None`: `DEFAULT_MEMPOOL_MAX_BYTES`).
pub(crate) fn pool_on_states_memory(v: PaymentValidator, state: &AgcChainState<PaymentValidator>, max_bytes: Option<u128>) -> AgcMempool<PaymentValidator> {
    let v = v.with_memory(state.proof_memory());
    match max_bytes {
        Some(n) => AgcMempool::with_byte_limit(v, n),
        None => AgcMempool::new(v),
    }
    .with_network(state.network())
}

/// Story 16.22: the reason a relayed conflict that is held beside the pool gets. Named because Story 22.17 folds it into the one class a peer is told
/// (`peer_refusal_reason`, by its `NullifierConflict` prefix), and its test reads this very text.
pub(crate) const HELD_BESIDE_REASON: &str =
    "NullifierConflict: this node's pool holds a different payment of this coin; yours was verified and is held beside it, relayed once, and never put in a block by this node's template";

/// Story 3.3c: what a pool refusal is to the caller. A verdict on the payment is `Refused`; the sender's spent budget (the proof was NOT
/// checked) and a ban are NOT verdicts, so they are `Busy` / `Banned` and a wallet may offer the bytes again; a failure of the node's
/// own state is the node's (`Driver`).
pub(crate) fn payment_submit_error(e: AgcMempoolError) -> PaymentSubmitError {
    match e {
        e @ (AgcMempoolError::OverBudget | AgcMempoolError::ItemOverBudget) => PaymentSubmitError::Busy(e.to_string()),
        e @ AgcMempoolError::SenderBanned => PaymentSubmitError::Banned(e.to_string()),
        AgcMempoolError::State(e) => PaymentSubmitError::Driver(classify_state(e)),
        e => PaymentSubmitError::Refused(e.to_string()),
    }
}

/// **Story 18.19: a city's signing-key record as anyone may read it.** The key in force at the tip's epoch (`CityKeys::key_at`, the read every
/// signature check makes) and the latest re-key's row: two or three row reads, no sweep, bounded whatever the caller asks (I-10). Writes nothing.
pub(crate) fn read_city_key<V: PaymentCheck>(state: &AgcChainState<V>, city: u32) -> Result<DrivenCityKey, AgcStateError> {
    let tip_height = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?;
    let tip_epoch = phase1_math::epoch_at_height_in(tip_height, state.blocks_per_epoch());
    let key_in_force = match state.city_keys()?.key_at(city, tip_epoch)? {
        Some(key) => key,
        None => return Err(AgcStateError::Cities(CityError::CityNotInRoster { city, len: state.cities()?.live_len()? })),
    };
    let stored = state.foundation()?.rekey_record(city)?;
    Ok(DrivenCityKey {
        tip_height,
        tip_epoch,
        city,
        revision_in_force: phase1_math::rekey::revision_at(stored.as_ref().map(|s| &s.record), tip_epoch),
        key_in_force,
        latest: stored.map(|s| DrivenRekeyRecord {
            revision: s.record.latest.revision,
            new_key: s.record.latest.key,
            seal_height: s.seal_height,
            switch_epoch: s.record.latest.switch_epoch,
            pending: s.record.pending_at(tip_epoch),
        }),
    })
}

/// **Story 10.6 (I22): a term decision as a city can see it coming.** Reads only what is stored (the seal row, its progress counter, the
/// seal's own removal list, the city rows the decisions' removal lists name): never a sweep of the roster, and no computed "eligible for
/// removal" list. Bounded by the decisions the Foundation has paid to store (I-10), not by usage or by the caller.
pub(crate) fn read_term<V: PaymentCheck>(state: &AgcChainState<V>, city: Option<u32>) -> Result<DrivenTerm, AgcStateError> {
    let tip_height = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?;
    let tip_epoch = phase1_math::epoch_at_height_in(tip_height, state.blocks_per_epoch());
    let term = phase1_math::term_of(tip_epoch);
    let t = u64::from(phase1_math::DECISION_TERM_EPOCHS);
    let this_boundary = u64::from(term) * t;
    let next_boundary = this_boundary + t;
    let cities = state.cities()?;
    let foundation = state.foundation()?;
    // The seal for the next boundary: a seal may name only the next boundary (D-211), so this is the one row that matters.
    let stored = match u32::try_from(next_boundary) {
        Ok(b) => foundation.term_seal(b)?.map(|s| (b, s)),
        Err(_) => None,
    };
    let (seal, named_for_removal) = match &stored {
        Some((b, s)) => {
            let received = foundation.term_chunks_received(*b)?;
            let driven = DrivenTermSeal {
                revision: s.seal.revision,
                chunk_count: s.seal.chunk_count,
                chunks_received: received,
                complete: received == s.seal.chunk_count,
                merkle_root: s.seal.merkle_root,
                total: s.seal.total,
                seal_height: s.height,
            };
            let named = s
                .seal
                .removals
                .iter()
                .map(|r| DrivenTermRemoval { city: r.city, reason_code: r.reason_code, reason_text: r.reason_text.clone() })
                .collect();
            (Some(driven), named)
        },
        None => (None, Vec::new()),
    };
    let tables = cities.term_tables()?;
    // The removed list: only the cities the complete decisions named, and only those whose row carries the flag from that boundary. (The flag
    // is written by the LAST block of the epoch before the boundary, so for one block's length `removed_epoch` is one epoch ahead of the tip.)
    let mut removed = Vec::new();
    for (boundary, list) in tables.removal_lists() {
        for r in list {
            match cities.removed_epoch(r.city) {
                Ok(Some(e)) if e == boundary => removed.push((r.city, e)),
                Ok(_) => {},
                Err(CityError::CityNotInRoster { .. }) => {},
                Err(e) => return Err(e.into()),
            }
        }
    }
    removed.sort_by_key(|(c, e)| (*e, *c));
    removed.dedup();
    let city_view = match city {
        None => None,
        Some(c) => {
            let row = cities.state(c)?;
            let record = cities.record_with(c, &tables)?;
            let schedule = super::term_resolver::TermResolver::schedule_in(&tables, c)?;
            let decided = schedule.entries().iter().find(|(t, _)| *t == term).map(|(_, a)| *a);
            let (rate, source) = match (decided, schedule.is_added()) {
                (Some(a), _) => (a, DrivenRateSource::Decision),
                (None, true) => (0, DrivenRateSource::AddedUndecided),
                // Story 1.24: the city's own frozen genesis amount (it was its zone's).
                (None, false) => (record.genesis_rate(), DrivenRateSource::Genesis),
            };
            let removed_now = row.removed_epoch.is_some_and(|e| e <= tip_epoch);
            Some(DrivenTermCity {
                city: c,
                annual_rate: if removed_now { 0 } else { rate },
                source,
                removed_epoch: row.removed_epoch,
                named_for_removal: named_for_removal.iter().any(|r: &DrivenTermRemoval| r.city == c),
            })
        },
    };
    Ok(DrivenTerm {
        tip_height,
        tip_epoch,
        term,
        next_boundary,
        epochs_to_boundary: next_boundary - u64::from(tip_epoch),
        seal,
        named_for_removal,
        removed,
        city: city_view,
    })
}

/// Story 8.7c: the Foundation's public state and the digest over it. `NotInitialised` before the genesis wrote the account.
fn read_foundation(state: &AgcChainState<PaymentValidator>) -> Result<DrivenFoundation, AgcStateError> {
    let f = state.foundation()?;
    let (balance, set) = match (f.balance(), f.signer_set()) {
        (Some(b), Some(s)) => (b, s),
        _ => return Err(AgcStateError::NotInitialised),
    };
    let signers = set.signers().to_vec();
    let threshold = set.threshold();
    let paid = f.paid();
    let cumulative_issuance = f.cumulative_issuance();
    let tip_height = state.tip_height()?;
    // The wrappers document that a successful read always carries issuance and a tip; refuse here rather than serve them empty.
    if cumulative_issuance.is_none() || tip_height.is_none() {
        return Err(AgcStateError::NotInitialised);
    }
    let digest = DrivenFoundation::compute_digest(balance, &signers, threshold, paid, cumulative_issuance, tip_height);
    Ok(DrivenFoundation { balance, signers, threshold, paid, cumulative_issuance, tip_height, digest })
}

/// The kept bytes of block `height`, **checked against the chain index** (the hash of the bytes must be the record's); `None` if there
/// is none or the copy is not the chain's block. Shared by `BlockBytesAt` and Story 9.5's output reads.
fn kept_block_checked(
    state: &AgcChainState<PaymentValidator>,
    blocks: &mut KeptBlockStore,
    height: u64,
) -> Result<Option<Vec<u8>>, AgcStateError> {
    state.record(height).map(|r| {
        let want = r?.hash;
        let bytes = match blocks.get(height) {
            Ok(bytes) => bytes?,
            // This node's own disk, not the requester's doing: served as "not held", but said.
            Err(e) => {
                log::warn!(target: "agc::host", "could not read the kept block at height {height}: {e}");
                return None;
            },
        };
        (state.hash_of_block_bytes(&bytes)?.as_slice() == want.as_slice()).then_some(bytes)
    })
}

/// **Story 6.4: what is kept at `height`, whichever kind, checked against the chain index** (the header's hash must be the record's).
/// `Kept::Absent` if there is none or the copy is not the chain's block. A pruned record is accepted ONLY by readers that ask for this and
/// handle both kinds; [`kept_block_checked`] is the reader that wants a whole block.
pub(crate) fn kept_checked<V: PaymentCheck>(state: &AgcChainState<V>, blocks: &mut KeptBlockStore, height: u64) -> Result<Kept, AgcStateError> {
    state.record(height).map(|r| {
        let Some(r) = r else { return Kept::Absent };
        let kept = match blocks.get_kept(height) {
            Ok(kept) => kept,
            Err(e) => {
                log::warn!(target: "agc::host", "could not read the kept block at height {height}: {e}");
                return Kept::Absent;
            },
        };
        match state.hash_of_kept(&kept) {
            Some(h) if h.as_slice() == r.hash.as_slice() => kept,
            _ => Kept::Absent,
        }
    })
}

/// **Story 21.8: what a payment status reads for `height`** ([`kept_checked`]: one kept item, its header's hash the chain index's). A record is
/// handed out as a record. A whole block left below a pruning node's floor (a backlog the pruner has not reached, or one applied after pruning was
/// turned off) is handed out as the record it would become, made in memory and written nowhere; that making checks the body against the header, so a
/// copy the pruner would refuse is `NotHeld`. At and above the floor, and on a node that does not prune, the whole block as before.
pub(crate) fn status_kept_checked<V: PaymentCheck>(
    state: &AgcChainState<V>,
    blocks: &mut KeptBlockStore,
    height: u64,
    below_floor: bool,
) -> Result<DrivenKept, AgcStateError> {
    Ok(match kept_checked(state, blocks, height)? {
        Kept::Full(bytes) if !below_floor => DrivenKept::Whole(bytes),
        Kept::Full(bytes) => state.prune_block_bytes(&bytes).map_or(DrivenKept::NotHeld, DrivenKept::Pruned),
        Kept::Pruned(record) => DrivenKept::Pruned(record),
        Kept::Absent => DrivenKept::NotHeld,
    })
}

/// How much of a kept block is read first for its header: more than a header with no or little proof-of-work data takes.
pub(crate) const HEADER_FRONT_BYTES: usize = 4 * 1024;
/// How much is read when that was not enough: the most proof-of-work data a header can carry (65,535 B) and its fixed fields.
const HEADER_FRONT_MAX_BYTES: usize = 66 * 1024;

/// The front of the block kept at `height`, long enough to hold its header, and the bytes read to get it; `None` if no whole block is kept. A
/// header is about 130 B and its proof-of-work data; the block behind it may be 2^25 B, and this runs on the host thread.
pub(crate) fn kept_header_front(blocks: &KeptBlockStore, height: u64) -> std::io::Result<Option<(Vec<u8>, u64)>> {
    let Some(front) = blocks.get_front(height, HEADER_FRONT_BYTES)? else { return Ok(None) };
    let cost = front.len() as u64;
    if front.len() < HEADER_FRONT_BYTES || crate::agc_service::header_gate::header_bytes_of(&front).is_some() {
        return Ok(Some((front, cost)));
    }
    Ok(blocks.get_front(height, HEADER_FRONT_MAX_BYTES)?.map(|longer| {
        let cost = cost + longer.len() as u64;
        (longer, cost)
    }))
}

/// **Story 6.4: the header kept for `height`**, canonical and alone, from the whole block, with the number of bytes the read cost. Its hash is
/// checked against the chain index, as [`kept_checked`] checks it. ⭐ Story 15.2: a pruned record holds no `pow_data`, so a header below the floor
/// is `None` (the service answers `pruned below F`).
pub(crate) fn kept_header_checked<V: PaymentCheck>(
    state: &AgcChainState<V>,
    blocks: &mut KeptBlockStore,
    height: u64,
) -> Result<Option<(Vec<u8>, u64)>, AgcStateError> {
    let Some(record) = state.record(height)? else { return Ok(None) };
    let (front, cost) = match kept_header_front(blocks, height) {
        Ok(Some(read)) => read,
        Ok(None) => return Ok(None),
        Err(e) => {
            log::warn!(target: "agc::host", "could not read the kept block at height {height}: {e}");
            return Ok(None);
        },
    };
    let kept = Kept::Full(front);
    if !state.hash_of_kept(&kept).is_some_and(|h| h.as_slice() == record.hash.as_slice()) {
        return Ok(None);
    }
    Ok(state.header_bytes_of_kept(&kept).map(|h| (h, cost)))
}

/// **Story 6.4: the host's pruning state.** `enabled` is the operator's opt-in. `cursor` is the next height whose whole block may still need
/// pruning: found once (the lowest whole block on disk) and then only moved forward, since nothing below the floor ever changes.
pub(crate) struct Pruner {
    /// The operator's opt-in: this node prunes.
    pub(crate) enabled: bool,
    /// This node holds no whole block below its floor and says so to a peer: it prunes, or it did once (its store holds pruned records).
    pub(crate) serves_floor: bool,
    cursor: Option<u64>,
}

impl Pruner {
    pub(crate) fn new(enabled: bool) -> Self {
        Pruner { enabled, serves_floor: enabled, cursor: None }
    }
}

/// The most blocks one call prunes (Story 6.4; I-10: a number this node chose). A node pruning from the start prunes one a block, except
/// when the floor first leaves 0 and jumps by the root window at once (so this is at least that, as the journal eviction's allowance is);
/// the rest is the catch-up of a node that began late.
const MAX_PRUNES_PER_CALL: u64 = 256;
const _: () = assert!(MAX_PRUNES_PER_CALL >= super::roots::ROOT_WINDOW_LEN, "the floor's first jump must clear in one call");

/// **Story 6.4 (D-224): replaces each whole block strictly below `state.rewind_floor()` with its pruned record.** The floor is the ONE line
/// (`AgcChainState::rewind_floor`): never at it, never above it. Local policy: only this node's own disk is touched, only by this node's own
/// commits (a peer can neither start nor widen it, I-10), the work a call may do is bounded, and a failure leaves the whole block in place.
/// A block that does not match the chain index, or whose payments do not hash to its header's `body_root`, is left as it is (pruning would
/// make the damage permanent) and the walk goes on.
pub(crate) fn prune_kept_blocks<V: PaymentCheck>(blocks: &mut KeptBlockStore, state: &AgcChainState<V>, pruner: &mut Pruner) {
    if !pruner.enabled {
        return;
    }
    let floor = state.rewind_floor();
    if floor == 0 {
        return;
    }
    let mut cursor = *pruner.cursor.get_or_insert_with(|| match blocks.lowest_full_height() {
        Ok(Some(h)) => h,
        Ok(None) => floor,
        Err(e) => {
            log::warn!(target: "agc::host", "could not list the kept blocks to find what to prune: {e}");
            floor
        },
    });
    // The genesis is never kept.
    cursor = cursor.max(1);
    let (mut done, mut steps) = (0, 0u64);
    while cursor < floor && done < MAX_PRUNES_PER_CALL && steps < 4 * MAX_PRUNES_PER_CALL {
        steps += 1;
        let height = cursor;
        match blocks.get_kept(height) {
            Ok(Kept::Full(bytes)) => {
                done += 1;
                let want = state.record(height).ok().flatten().map(|r| r.hash);
                let matches = state.hash_of_block_bytes(&bytes).zip(want).is_some_and(|(h, w)| h.as_slice() == w.as_slice());
                if !matches {
                    log::warn!(target: "agc::host", "the kept block at height {height} is not the chain's block; it is left as it is, not pruned");
                } else {
                    match state.prune_block_bytes(&bytes) {
                        Ok(record) => {
                            if let Err(e) = blocks.replace_with_pruned(height, &record) {
                                // The disk refused: the whole block is still there. Try again at the next commit.
                                log::warn!(target: "agc::host", "could not prune the kept block at height {height}: {}", describe_io_error(&e));
                                break;
                            }
                        },
                        Err(why) => {
                            log::warn!(target: "agc::host", "the kept block at height {height} is not pruned ({why}); it is left whole");
                        },
                    }
                }
            },
            Ok(Kept::Pruned(_)) | Ok(Kept::Absent) => {},
            Err(e) => {
                log::warn!(target: "agc::host", "could not read the kept block at height {height} to prune it: {e}");
                break;
            },
        }
        cursor += 1;
        chain_model_watchdog::beat();
    }
    pruner.cursor = Some(cursor);
}

fn fault(why: String) -> DriverError {
    DriverError::ModelFault(why.into())
}

/// A block's payments and the offset of the first payment leaf among its leaves, from the kept bytes checked against the chain index.
/// ⛔ A node that cannot read a block it has indexed is at fault (`ModelFault`), never the caller.
pub(crate) fn payments_of_block<V: PaymentCheck>(
    state: &AgcChainState<V>,
    blocks: &mut KeptBlockStore,
    height: u64,
    record: &super::agc_state::ChainRecord,
) -> Result<(Vec<crate::validation::payment::PaymentOutputs>, u32), DriverError> {
    let lead = u32::from(state.block_has_matured_leaf(height));
    // Room for a payment? A block whose leaves are all public (genesis, a coinbase-only block) has no payments to read and, for genesis,
    // no kept bytes: its record settles it.
    if (record.leaf_count as usize) <= record.public_notes.len() + lead as usize {
        if record.leaf_count as usize != record.public_notes.len() + lead as usize {
            return Err(fault(format!("block {height}'s record counts fewer leaves than its public notes")));
        }
        return Ok((Vec::new(), lead));
    }
    // Story 6.4: a block below a pruning node's floor is kept as a pruned record; its statements carry every ciphertext, commitment and tag a
    // wallet reads, so the answer is the same (the proof is the only thing missing, and no wallet read uses it).
    let kept = kept_checked(state, blocks, height).map_err(classify_state)?;
    if matches!(kept, Kept::Absent) {
        return Err(fault(format!("block {height} is indexed but this node does not hold its bytes")));
    }
    let payments = state
        .payments_of_kept(&kept)
        .map_err(|e| fault(format!("the kept block {height} does not decode: {e}")))?;
    let expected = u64::from(lead) + 2 * payments.len() as u64 + record.public_notes.len() as u64;
    if expected != u64::from(record.leaf_count) {
        return Err(fault(format!(
            "block {height} holds {} payments and {} public notes, which do not add up to the {} leaves its record says",
            payments.len(),
            record.public_notes.len(),
            record.leaf_count
        )));
    }
    Ok((payments, lead))
}

/// **Story 16.9 (DW-522): page `page` of every live city's counters at ONE tip** (the host thread owns the state, so no block lands between the
/// rows). The page index is checked against the live roster's length BEFORE any counter row is read; a page past the last is the caller's
/// question ([`OutputReadError::Page`]). Each row is exactly what `HostCommand::CityCounter` answers for that city.
pub(crate) fn read_city_counters_page<V: PaymentCheck>(state: &AgcChainState<V>, page: u32) -> Result<DrivenCityCountersPage, DriverError> {
    let tip = state.tip().map_err(classify_state)?.ok_or_else(|| DriverError::Unavailable("the chain has no genesis yet".into()))?;
    let cities = state.cities().map_err(classify_state)?;
    let total = cities.live_len().map_err(|e| classify_state(AgcStateError::Cities(e)))?;
    let too_big = || DriverError::Unavailable("the roster is longer than a page index can name".into());
    let total32 = u32::try_from(total).map_err(|_| too_big())?;
    let size = u64::from(CITY_COUNTERS_PAGE);
    let pages = u32::try_from(total.div_ceil(CITY_COUNTERS_PAGE as usize)).map_err(|_| too_big())?;
    if page >= pages {
        return Err(DriverError::Model(Box::new(OutputReadError::Page { page, pages })));
    }
    let start = u64::from(page) * size;
    let end = (start + size).min(total as u64);
    let tip_epoch = phase1_math::epoch_at_height_in(tip.height, state.blocks_per_epoch());
    let mut rows = Vec::with_capacity((end - start) as usize);
    for city in u32::try_from(start).map_err(|_| too_big())?..u32::try_from(end).map_err(|_| too_big())? {
        let row = cities.state(city).map_err(|e| classify_state(AgcStateError::Cities(e)))?;
        let available = cities.available(city, tip_epoch).map_err(|e| classify_state(AgcStateError::Cities(e)))?;
        rows.push(DrivenCityCounter {
            demurrage_in: row.demurrage_in,
            outflow: row.outflow,
            epoch_cap: row.epoch_cap,
            claimed_in_epoch: row.claimed_in_epoch,
            cap_epoch: row.cap_epoch,
            available,
        });
    }
    Ok(DrivenCityCountersPage { tip_height: tip.height, tip_hash: *tip.hash, total_cities: total32, page_size: CITY_COUNTERS_PAGE, page, cities: rows })
}

/// Story 9.5, pass 1. See [`ChainModelDriver::encrypted_outputs`]. ⭐ Story 24.7a (D-910): one answer is a page of whole payments under
/// [`MAX_PASS_ONE_ANSWER_BYTES`](super::chain_model_driver::MAX_PASS_ONE_ANSWER_BYTES) encoded bytes, from `cursor` or the first payment of `start`
/// (the rule is [`page_pass_one`]); each block is read whole from its kept bytes, checked against the chain index, then cut.
pub(crate) fn read_encrypted_outputs<V: PaymentCheck>(
    state: &AgcChainState<V>,
    blocks: &mut KeptBlockStore,
    start: u64,
    end: u64,
    cursor: Option<DrivenPassOneCursor>,
) -> Result<DrivenEncryptedOutputs, DriverError> {
    let requested = end.saturating_sub(start);
    if requested > MAX_ENCRYPTED_RANGE {
        return Err(DriverError::Model(Box::new(OutputReadError::Range { requested, max: MAX_ENCRYPTED_RANGE, unit: "blocks" })));
    }
    let tip = state.tip().map_err(classify_state)?.ok_or_else(|| DriverError::Unavailable("the chain has no genesis yet".into()))?;
    let stop = end.min(tip.height.saturating_add(1));
    let (served, next_height, next_cursor) = page_pass_one(start, stop, cursor, |height| {
        let record = state.record(height).map_err(classify_state)?.ok_or_else(|| fault(format!("block {height} has no record")))?;
        let (payments, lead) = payments_of_block(state, blocks, height, &record)?;
        // Story 14.8a: `payments` is both lists' output pairs in leaf order, so offset `lead + 2j + which` is the leaf. (Story 21.19: the nullifiers
        // come from the same payments, and a pruned record's statements carry them too.)
        Ok(PassOneBlockRead { height, hash: record.hash, first_index: record.first_index, leaf_count: record.leaf_count, lead, payments })
    })?;
    Ok(DrivenEncryptedOutputs { tip_height: tip.height, tip_hash: fixed_hash(&tip.hash), blocks: served, next_height, next_cursor })
}

/// Story 9.5, pass 2. See [`ChainModelDriver::ciphertexts_at`].
pub(crate) fn read_ciphertexts<V: PaymentCheck>(
    state: &AgcChainState<V>,
    blocks: &mut KeptBlockStore,
    height: u64,
    positions: &[u32],
) -> Result<DrivenCiphertexts, DriverError> {
    use crate::validation::payment::CT_LEN;
    let requested = positions.len() as u64;
    if requested > MAX_CIPHERTEXT_POSITIONS {
        return Err(DriverError::Model(Box::new(OutputReadError::Positions { requested, max: MAX_CIPHERTEXT_POSITIONS })));
    }
    let tip = state.tip().map_err(classify_state)?.ok_or_else(|| DriverError::Unavailable("the chain has no genesis yet".into()))?;
    if height > tip.height {
        return Err(DriverError::Model(Box::new(OutputReadError::NoSuchBlock(height))));
    }
    let record = state.record(height).map_err(classify_state)?.ok_or_else(|| fault(format!("block {height} has no record")))?;
    let (payments, lead) =
        if positions.is_empty() { (Vec::new(), 0) } else { payments_of_block(state, blocks, height, &record)? };
    let mut outputs = Vec::with_capacity(positions.len());
    for &position in positions {
        let not_encrypted = || DriverError::Model(Box::new(OutputReadError::NotEncrypted { height, position }));
        let rel = position.checked_sub(lead).ok_or_else(not_encrypted)? as usize;
        let p = payments.get(rel / 2).ok_or_else(not_encrypted)?;
        let (commitment, ct, _) = &p.outputs[rel % 2];
        let commitment = *commitment;
        if ct.len() != CT_LEN {
            return Err(fault(format!("block {height}: the ciphertext at position {position} is {} bytes", ct.len())));
        }
        outputs.push(DrivenCiphertext { offset: position, commitment, ciphertext: ct.clone() });
    }
    Ok(DrivenCiphertexts { height, hash: record.hash, outputs })
}

/// Story 9.5 (DW-340): the live view-tag read, from the model's own note tree.
fn read_view_tags(state: &AgcChainState<PaymentValidator>, start: u64, end: u64) -> Result<DrivenViewTags, DriverError> {
    use crate::agc_service::{view_tags_of, ViewTagError};
    let notes = state.notes().map_err(classify_state)?;
    match view_tags_of(notes, start, end) {
        Ok(t) => Ok(DrivenViewTags { start: t.start, tags: t.tags, next_index: t.next_index }),
        Err(ViewTagError::RangeTooLarge { requested, max }) => {
            Err(DriverError::Model(Box::new(OutputReadError::Range { requested, max, unit: "outputs" })))
        },
        Err(e) => Err(fault(format!("the note tree could not answer: {e}"))),
    }
}

fn fixed_hash(h: &FixedHash) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(h.as_slice());
    out
}

/// Story 9.2: the state's public-note read as the driver's plain types (no model type crosses the driver).
fn driven_public_notes(r: super::agc_state::PublicNotesRead) -> DrivenPublicNotes {
    DrivenPublicNotes {
        tip_height: r.tip_height,
        tip_hash: r.tip_hash,
        tip_note_root: r.tip_note_root,
        blocks: r
            .blocks
            .into_iter()
            .map(|b| DrivenPublicBlock {
                height: b.height,
                hash: b.hash,
                prev_hash: b.prev_hash,
                epoch: b.epoch,
                first_index: b.first_index,
                output_count: b.output_count,
                notes: b
                    .notes
                    .into_iter()
                    .map(|n| DrivenPublicNote {
                        leaf_index: n.leaf_index,
                        pk: n.opening.pk,
                        amount: n.opening.amount,
                        r: n.opening.r,
                        stamp: n.opening.stamp,
                        commitment: n.opening.commitment,
                        tag_field: n.opening.tag_field,
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// Story 3.3c: where a payment is. `pending` says whether the pool holds it; the spent set says whether, and at what height, a block
/// mined a payment with this nullifier (it may not be the same bytes: the nullifier is the note's, and only the note's owner can
/// make one, so a different payment of the same note being mined means the note is spent either way).
fn payment_status(state: &AgcChainState<PaymentValidator>, nullifier: &[u8; 32], pending: bool) -> Result<DrivenPaymentStatus, AgcStateError> {
    let tip_height = state.tip_height()?;
    let spent = state.nullifiers()?.spent_at(nullifier)?;
    let state = match (spent, pending) {
        (Some(height), _) => DrivenPaymentState::Included { height },
        (None, true) => DrivenPaymentState::Pending,
        (None, false) => DrivenPaymentState::Unknown,
    };
    Ok(DrivenPaymentStatus { state, tip_height, safe_depth: super::agc_state::MAX_REWIND_DEPTH })
}

/// Story 3.3c: after a reorg attempt, the pool is made true to the chain the engine now holds, and a switched-away branch's payments
/// are offered back (bounded).
fn revalidate_after_reorg(
    pool: &mut AgcMempool<PaymentValidator>,
    state: &mut AgcChainState<PaymentValidator>,
    outcome: &Result<ReorgOutcome, AgcStateError>,
    old_branch: &[Vec<u8>],
) {
    let result = match outcome {
        Ok(ReorgOutcome::Switched(_)) => pool.on_reorg_bytes(state, old_branch).map(|_| ()),
        _ => pool.on_block_applied(state).map(|_| ()),
    };
    if let Err(e) = result {
        log::warn!(target: "agc::host", "the mempool could not be revalidated after a reorg: {e}");
    }
    // Story 2.20: the item lane is made true to the chain the engine now holds, and a switched-away branch's items are offered back.
    // The two are independent: a node-side failure in one is logged and does not skip the other.
    if let Err(e) = pool.revalidate_items(state) {
        log::warn!(target: "agc::host", "the item lane could not be revalidated after a reorg: {e}");
    }
    // Story 8.7d: a reorg that moves `paid` drops the Foundation payments that no longer follow (dropped, not held); the abandoned
    // branch's are offered back below, with the other items.
    if let Err(e) = pool.revalidate_foundation(state) {
        log::warn!(target: "agc::host", "the Foundation's pending payments could not be revalidated after a reorg: {e}");
    }
    // Story 10.2: and the term decision's pending items (a reorg can move the seal they follow).
    if let Err(e) = pool.revalidate_term(state) {
        log::warn!(target: "agc::host", "the pending term-decision items could not be revalidated after a reorg: {e}");
    }
    if let Ok(ReorgOutcome::Switched(_)) = outcome {
        if let Err(e) = pool.readd_items_bytes(state, old_branch) {
            log::warn!(target: "agc::host", "the abandoned branch's Mechanism 3 items could not be offered back: {e}");
        }
    }
}

/// Writes the node's checkpoint file if the store changed since the last write. `Ok(true)` if it wrote, `Ok(false)` if there was nothing to
/// write (or no file: a host with no data directory keeps its checkpoints in memory). An `Err` is the write's own; the store keeps the change
/// in memory either way (a checkpoint that failed to reach the disk still binds until the node stops), and stays marked changed, so the
/// next call tries the write again.
fn persist_checkpoints_if_changed(store: &CheckpointStore, file: &Option<CheckpointFile>) -> Result<bool, String> {
    let Some(file) = file else {
        return Ok(false);
    };
    if !store.take_changed() {
        return Ok(false);
    }
    match file.save(store) {
        Ok(()) => Ok(true),
        Err(e) => {
            store.mark_changed();
            Err(format!("{}: {e}", file.path().display()))
        },
    }
}

/// **Story 12.30 (closes DW-213): judge the pending founder checkpoints again against the chain as it is now**, once per new tip, and
/// write the file if that changed what it holds. Free when nothing is pending. Never fails the caller: a read that fails is logged, and the
/// checkpoints keep waiting.
fn judge_pending_checkpoints(state: &AgcChainState<PaymentValidator>, file: &Option<CheckpointFile>) {
    let rules = state.rules();
    let (policy, store) = (rules.checkpoint_policy(), rules.checkpoint_store());
    match checkpoints::retry_pending(state, policy, store) {
        Ok(done) if done.resolved + done.dropped > 0 => log::info!(
            target: "agc::host",
            "pending founder checkpoints judged on a new tip: {} resolved, {} dropped, {} still waiting",
            done.resolved, done.dropped, done.waiting
        ),
        Ok(_) => {},
        Err(e) => log::warn!(target: "agc::host", "the pending founder checkpoints could not be judged on a new tip: {e}"),
    }
    if let Err(e) = persist_checkpoints_if_changed(store, file) {
        log::error!(target: "agc::host", "the founder checkpoint file could not be written ({e}): what it holds is held in memory until this node stops");
    }
}

/// **Story 12.30 (D-231): one founder checkpoint from the operator** (its wire bytes). Decoded, judged cheap-first against the followed chain
/// (`checkpoints::submit_checkpoint`), held, kept pending or refused with the reason, and the file written BEFORE the answer, so an answer of
/// "accepted" with `persisted: true` is a checkpoint that survives the node being killed the next instant.
fn submit_founder_checkpoint(
    state: &AgcChainState<PaymentValidator>,
    file: &Option<CheckpointFile>,
    wire: &[u8],
) -> Result<DrivenCheckpoint, CheckpointSubmitError> {
    let checkpoint = Checkpoint::from_wire(wire).map_err(|e| CheckpointSubmitError::Malformed(e.to_string()))?;
    let rules = state.rules();
    let (policy, store) = (rules.checkpoint_policy(), rules.checkpoint_store());
    let outcome = checkpoints::submit_checkpoint(state, policy, store, &checkpoint).map_err(|e| {
        CheckpointSubmitError::Driver(DriverError::ModelFault(Box::new(std::io::Error::other(format!("founder checkpoint: {e}")))))
    })?;
    let driven_state = match outcome {
        CheckpointOutcome::Accepted => DrivenCheckpointState::Accepted,
        CheckpointOutcome::AlreadyHeld => DrivenCheckpointState::AlreadyHeld,
        CheckpointOutcome::Pending => DrivenCheckpointState::Pending,
        CheckpointOutcome::Advisory { agrees_with_followed_chain: true } => DrivenCheckpointState::AdvisoryAgrees,
        CheckpointOutcome::Advisory { agrees_with_followed_chain: false } => DrivenCheckpointState::AdvisoryDisagrees,
        CheckpointOutcome::Ignored(why) => return Err(CheckpointSubmitError::Refused(why.to_string())),
    };
    // `persisted` is true when the file now holds this node's checkpoints as they are. A host with no file keeps them in memory only, and
    // says so: nothing it holds survives a restart.
    let (persisted, persist_error) = match file {
        None => (false, None),
        Some(_) => match persist_checkpoints_if_changed(store, file) {
            Ok(_) => (true, None),
            Err(e) => {
                log::error!(target: "agc::host", "the founder checkpoint file could not be written ({e}): the checkpoint is held in memory until this node stops");
                (false, Some(e))
            },
        },
    };
    Ok(DrivenCheckpoint { state: driven_state, persisted, persist_error })
}

/// **Story 8.7d (D-206): the start-up gate for the LocalNet Foundation signer.** A build compiled with the `localnet-foundation-signer`
/// feature (a PUBLISHED, worthless key, off in every release profile) is honoured on LocalNet alone: on any other network this is an
/// error, and the node calls it before a directory is made or a database opens. Without the feature it is always `Ok`. With it on LocalNet
/// it says so in the log, so a run that used the worthless key never does so silently.
pub fn check_start_network(network: Network) -> Result<(), ChainModelError> {
    crate::chain_storage::foundation::check_signer_feature_network(network).map_err(|e| ChainModelError::State(e.into()))?;
    // Story 18.15 (D-828): the supply-check feature is honoured on LocalNet and TestNet alone; MainNet refuses it before a database opens.
    crate::chain_storage::agc_state::supply_check::check_feature_network(network).map_err(ChainModelError::State)?;
    // Story 12.30 (D-231 §2 (5)): and the same refusal for the LocalNet founder checkpoint key's feature, before any database opens.
    checkpoints::check_checkpoint_feature_network(network).map_err(|e| ChainModelError::CheckpointKey(e.to_string()))?;
    // Story 16.25 (T8), re-armed by Story 4.8 (D-826 §1 (i), the T7 pattern): the same refusal for the LocalNet small-sync-message feature, before
    // any database opens (a pure function in `agc_sync::pieces`, so a build without the feature can test it); and the start-up line that says a set
    // AGC_LOCALNET_ONE_MESSAGE_LIMIT is ignored by a build without the feature, or that a feature build without it runs at the real limits.
    {
        use crate::base_node::sync::agc_sync::{check_small_sync_network, check_small_sync_piece_env, small_sync_env_note, ONE_MESSAGE_LIMIT_ENV, PIECE_BYTES_ENV};
        let feature = cfg!(feature = "localnet-small-sync-message");
        let limit_env = std::env::var(ONE_MESSAGE_LIMIT_ENV).ok();
        check_small_sync_network(feature, network, limit_env.as_deref()).map_err(ChainModelError::SmallSyncMessage)?;
        check_small_sync_piece_env(feature, limit_env.as_deref(), std::env::var(PIECE_BYTES_ENV).ok().as_deref()).map_err(ChainModelError::SmallSyncMessage)?;
        if let Some(note) = small_sync_env_note(feature, limit_env.as_deref()) {
            log::warn!(target: "agc::host", "{note} ({network:?})");
        }
    }
    // Story 4.8 (T7, D-822 Q-1 condition 2): and for the LocalNet width preset's feature, before any database opens (the rule is a pure function
    // in `block_width`, so a build without the feature can test it).
    crate::chain_storage::block_width::check_width_preset_network(cfg!(feature = "localnet-width-preset"), network)
        .map_err(ChainModelError::WidthPreset)?;
    // Story 17.21 (D-828, the T7 pattern): and for the test-only seventh list's feature, before any database opens; a set height that is not a height of at
    // least 1 is refused with it. A pure function in `blocks::agc_block::lists`, so a build without the feature can test it.
    {
        let feature = cfg!(feature = "test-list7");
        #[cfg(feature = "test-list7")]
        let height_env = std::env::var(tari_transaction_components::consensus::ConsensusConstants::test_list7_height_env()).ok();
        #[cfg(not(feature = "test-list7"))]
        let height_env: Option<String> = None;
        crate::blocks::agc_block::lists::check_test_list7_network(feature, network, height_env.as_deref()).map_err(ChainModelError::TestList7)?;
    }
    // Story 19.13b (D-834): and for the free-difficulty profile's feature, before any database opens; a set value that is not exactly 1 is refused with it. A pure function in
    // `chain_storage::free_difficulty`, so a build without the feature can test it (and never reads the variable).
    {
        let feature = cfg!(feature = "localnet-free-difficulty");
        #[cfg(feature = "localnet-free-difficulty")]
        // `var_os`, lossy: a value that is not UTF-8 becomes a string that is not `1`, so the gate refuses it (`var(..).ok()` would read it as unset).
        let value = std::env::var_os(tari_transaction_components::consensus::ConsensusConstants::free_difficulty_env()).map(|v| v.to_string_lossy().into_owned());
        #[cfg(not(feature = "localnet-free-difficulty"))]
        let value: Option<String> = None;
        crate::chain_storage::free_difficulty::check_free_difficulty_network(feature, network, value.as_deref()).map_err(ChainModelError::FreeDifficulty)?;
        #[cfg(feature = "localnet-free-difficulty")]
        if value.as_deref() == Some("1") {
            log::warn!(
                target: "agc::host",
                "THE LOCALNET FREE-DIFFICULTY PROFILE IS ON ({}, {}=1): LocalNet's difficulty may rise from 1 to u64::MAX (the LWMA is free to move). This chain has its own \
                 genesis and no peer on another build can join it. Honoured on LocalNet alone ({network:?})",
                crate::chain_storage::free_difficulty::FREE_DIFFICULTY_MARKER,
                tari_transaction_components::consensus::ConsensusConstants::free_difficulty_env()
            );
        }
    }
    #[cfg(feature = "localnet-width-preset")]
    if crate::chain_storage::block_width::active_prefill() != phase1_math::MEDIAN_FLOOR_BYTES {
        log::warn!(
            target: "agc::host",
            "THE LOCALNET WIDTH PRESET IS ON ({}, {}=1): both width windows are prefilled with {} B instead of {} B, so this chain can carry blocks of \
             a mature one. Prefilled chain; transport and verify only; the width rule was not exercised. Honoured on LocalNet alone ({network:?})",
            crate::chain_storage::block_width::LOCALNET_WIDTH_PRESET_MARKER,
            crate::chain_storage::block_width::WIDTH_PRESET_ENV,
            crate::chain_storage::block_width::LOCALNET_WIDTH_PRESET_PREFILL,
            phase1_math::MEDIAN_FLOOR_BYTES
        );
    }
    #[cfg(feature = "localnet-checkpoint-signer")]
    log::warn!(
        target: "agc::host",
        "THE LOCALNET FOUNDER CHECKPOINT KEY IS ON in this build (feature localnet-checkpoint-signer): the founder checkpoint key is a \
         PUBLISHED, worthless key, honoured on LocalNet alone ({network:?})"
    );
    #[cfg(all(feature = "localnet-foundation-signer", not(feature = "localnet-foundation-multisig")))]
    log::warn!(
        target: "agc::host",
        "THE LOCALNET FOUNDATION SIGNER IS ON in this build (feature localnet-foundation-signer): the Foundation's genesis signer is a \
         PUBLISHED, worthless key, honoured on LocalNet alone ({network:?})"
    );
    // Story 16.7: the 2-of-3 test set says so, so a run that used it never does so silently.
    #[cfg(feature = "localnet-foundation-multisig")]
    log::warn!(
        target: "agc::host",
        "THE LOCALNET FOUNDATION 2-OF-3 SIGNER SET IS ON in this build (feature localnet-foundation-multisig): the Foundation's genesis signers \
         are THREE PUBLISHED, worthless keys at threshold 2, honoured on LocalNet alone ({network:?})"
    );
    Ok(())
}

/// Story 2.10: a kill point is armed only in a build with the `failpoints` feature, only from the environment, and only on LocalNet.
#[cfg(any(test, feature = "failpoints"))]
pub(crate) fn failpoint_for(network: Network) -> Failpoint {
    failpoint_from(network, Failpoint::from_env())
}

/// `failpoint_for` without the environment read, so a test can check the rule without mutating the process environment (which the
/// other tests' hosts read at their start).
#[cfg(any(test, feature = "failpoints"))]
pub(crate) fn failpoint_from(network: Network, parsed: Result<Failpoint, String>) -> Failpoint {
    match parsed {
        Ok(fp) if fp.is_armed() && network != Network::LocalNet => {
            log::error!(target: "agc::host", "AGC_FAILPOINT is set but this is not LocalNet: ignored");
            Failpoint::default()
        },
        Ok(fp) => fp,
        Err(e) => {
            log::error!(target: "agc::host", "{e}: no failpoint armed");
            Failpoint::default()
        },
    }
}

#[cfg(not(any(test, feature = "failpoints")))]
fn failpoint_for(_network: Network) -> Failpoint {
    Failpoint::default()
}

/// The heights this node holds in its chain but cannot serve, and why it could not fix that. Its note is what `health` reports.
struct Unservable {
    heights: BTreeSet<u64>,
    heal_refused: Option<String>,
    /// Whether the start-up comparison read its whole range ([`KeptBlockReport::scan_complete`]). A note from a scan a read failure
    /// stopped early is about heights nobody checked, so emptying `heights` is no evidence against it and it never clears itself.
    note_clears: bool,
    shared: Arc<std::sync::Mutex<Option<String>>>,
}

impl Unservable {
    fn from_report(report: &KeptBlockReport, shared: Arc<std::sync::Mutex<Option<String>>>) -> Self {
        let u = Unservable {
            heights: report.unservable().into_iter().collect(),
            heal_refused: report.refused.clone(),
            note_clears: report.scan_complete,
            shared,
        };
        u.publish();
        u
    }

    fn publish(&self) {
        let note = if self.heights.is_empty() && self.heal_refused.is_none() {
            None
        } else {
            let mut s = format!("this node holds heights it cannot serve to a peer: {:?}", self.heights.iter().collect::<Vec<_>>());
            if let Some(why) = &self.heal_refused {
                s.push_str("; it could not heal them: ");
                s.push_str(why);
            }
            Some(s)
        };
        *self.shared.lock().unwrap_or_else(|e| e.into_inner()) = note;
    }

    fn mark(&mut self, height: u64) {
        self.heights.insert(height);
        self.publish();
    }

    fn clear(&mut self, height: u64) {
        if self.heights.remove(&height) {
            // DW-308: a heal note is cleared only when the set goes non-empty -> empty (the node can serve everything again), and
            // never when the scan that wrote it stopped early (`note_clears`).
            if self.heights.is_empty() && self.note_clears {
                self.heal_refused = None;
            }
            self.publish();
        }
    }

    fn forget_above(&mut self, tip: u64) {
        let before = self.heights.len();
        self.heights.retain(|h| *h <= tip);
        if self.heights.len() != before {
            if self.heights.is_empty() && self.note_clears {
                self.heal_refused = None;
            }
            self.publish();
        }
    }
}

/// What staging a block did.
enum StageOutcome {
    Staged,
    /// The disk refused for another reason (logged): the block is kept the old way, after the commit.
    Refused,
    /// The disk is full (logged with the token `AGC_STORAGE_DISK_FULL`): the block must not be applied.
    DiskFull(StoreError),
}

/// Stages `bytes` (logged if the disk refused).
fn stage_or_warn(blocks: &mut KeptBlockStore, key: StageKey, bytes: &[u8]) -> StageOutcome {
    match blocks.stage(key, bytes) {
        Ok(()) => StageOutcome::Staged,
        Err(e) if io_error_is_disk_full(&e) => {
            let why = describe_io_error(&e);
            log::error!(target: "agc::host", "could not stage the block {key:?} before its commit: {why}; the block is not applied");
            StageOutcome::DiskFull(StoreError::DiskFull(e.to_string()))
        },
        Err(e) => {
            log::warn!(target: "agc::host", "could not stage the block {key:?} before its commit: {e}");
            StageOutcome::Refused
        },
    }
}

/// After the engine committed `height`: promote the staged copy into its final name, or (nothing was staged, or the promote failed)
/// write it the old way. A copy that cannot be kept is recorded as unservable, so `health` says so.
fn keep_applied(
    blocks: &mut KeptBlockStore,
    unservable: &mut Unservable,
    height: u64,
    staged: Option<StageKey>,
    bytes: &[u8],
    failpoint: &Failpoint,
) {
    let promoted = match staged {
        Some(key) => match blocks.promote(key, height, failpoint) {
            Ok(()) => true,
            Err(e) => {
                log::warn!(target: "agc::host", "could not promote the staged block {height}: {}", describe_io_error(&e));
                false
            },
        },
        None => false,
    };
    if promoted {
        unservable.clear(height);
    } else if let Err(e) = blocks.put(height, bytes) {
        log::warn!(target: "agc::host", "could not keep block {height} for serving: {}", describe_io_error(&e));
        unservable.mark(height);
    } else {
        unservable.clear(height);
    }
}

/// Story 2.10: stage a reorg's new branch by hash, if every header passes the gate (chain + proof of work). One entry per block: the
/// key it was staged under, or `None` (gate failed or the disk refused).
fn stage_branch(
    blocks: &mut KeptBlockStore,
    state: &AgcChainState<PaymentValidator>,
    fork_height: u64,
    new_branch: &[Vec<u8>],
) -> Vec<Option<StageKey>> {
    if !branch_passes_header_gate(state, fork_height, new_branch) {
        return vec![None; new_branch.len()];
    }
    new_branch
        .iter()
        .map(|bytes| {
            let hash = state.hash_of_block_bytes(bytes)?;
            let key = StageKey::Hash(hash.as_slice().try_into().ok()?);
            let staged = matches!(stage_or_warn(blocks, key, bytes), StageOutcome::Staged);
            // Story 25.4 (DW-2380): a block written and synced is progress.
            chain_model_watchdog::beat();
            staged.then_some(key)
        })
        .collect()
}

/// After a reorg attempt, whatever its outcome: make the served copies match the engine's chain. Everything above the engine's tip
/// is forgotten, and each block of `new_branch` the engine now holds at its height is promoted from its staged copy (or, if it was
/// not staged, kept the old way); a staged copy of a block the engine does not hold is deleted. (A refused reorg that restored the old
/// chain keeps the old copies, which were never overwritten.) A kill anywhere in here leaves staged files that startup adopts by hash.
#[allow(clippy::too_many_arguments)]
fn resync_blocks(
    blocks: &mut KeptBlockStore,
    state: &AgcChainState<PaymentValidator>,
    fork_height: u64,
    new_branch: &[Vec<u8>],
    staged: &[Option<StageKey>],
    switched: bool,
    unservable: &mut Unservable,
    failpoint: &Failpoint,
) {
    let Ok(Some(tip)) = state.tip() else { return };
    if let Err(e) = blocks.truncate_above(tip.height) {
        log::warn!(target: "agc::host", "could not forget blocks above {}: {e}", tip.height);
    }
    unservable.forget_above(tip.height);
    if switched {
        failpoint.hit(FailpointName::MidReorgAfterTruncate);
    }
    for (i, bytes) in new_branch.iter().enumerate() {
        let height = fork_height.saturating_add(1).saturating_add(i as u64);
        let key = staged.get(i).copied().flatten();
        let held = height <= tip.height && {
            let held = state.record(height).ok().flatten().map(|r| r.hash);
            held.is_some_and(|h| state.hash_of_block_bytes(bytes).is_some_and(|b| b.as_slice() == h.as_slice()))
        };
        match (held, key) {
            (true, key) => keep_applied(blocks, unservable, height, key, bytes, failpoint),
            (false, Some(key)) => {
                if let Err(e) = blocks.discard(key) {
                    log::warn!(target: "agc::host", "could not delete the staged block {key:?}: {e}");
                }
            },
            (false, None) => {},
        }
        // Story 25.4 (DW-2380): a block's served copy settled is progress.
        chain_model_watchdog::beat();
    }
}

/// Why the host refused to apply a genesis (DW-237). The engine refuses a second genesis over its own tip; the driver adds what the
/// engine cannot see: that THIS host already applied one, and that the block directory it serves from already holds blocks.
#[derive(Debug, thiserror::Error)]
pub enum GenesisRefused {
    #[error("this host already applied a genesis")]
    SecondCall,
    #[error("the chain state already has a tip: a genesis is written once, to an empty store")]
    StateNotEmpty,
    #[error("the block store already holds blocks (or cannot be read): a genesis is written to an empty node only")]
    StoreNotEmpty,
}

/// DW-237: the one door to `apply_genesis`. A second call, a non-empty chain state and a non-empty block store are each refused
/// BEFORE the engine is asked, and a refusal writes nothing.
fn guarded_genesis(
    state: &mut AgcChainState<PaymentValidator>,
    blocks: &mut KeptBlockStore,
    applied_before: &mut bool,
) -> Result<DrivenBlock, DriverError> {
    if *applied_before {
        return Err(DriverError::Model(Box::new(GenesisRefused::SecondCall)));
    }
    match state.tip() {
        Ok(None) => {},
        Ok(Some(_)) => return Err(DriverError::Model(Box::new(GenesisRefused::StateNotEmpty))),
        Err(e) => return Err(classify_state(e)),
    }
    if !blocks.is_empty().unwrap_or(false) {
        return Err(DriverError::Model(Box::new(GenesisRefused::StoreNotEmpty)));
    }
    let applied = state.apply_genesis().map_err(model_err)?;
    *applied_before = true;
    Ok(driven(applied))
}

/// **Story 2.6k (DW-245), Story 2.10 (D-115): what the start-up comparison of the kept blocks with the chain index found, and did.**
/// Heights are those from the engine's retention floor to its tip.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptBlockReport {
    /// How many heights were compared.
    pub checked: u64,
    /// No file (or an unreadable one) at a height the chain index has, and no staged file that could stand in for it.
    pub missing: Vec<u64>,
    /// A file whose header is not the chain index's block at its height: torn (zero-length, short), stale, or the wrong block.
    pub mismatched: Vec<u64>,
    /// Heights that were missing or mismatched and were rebuilt from the engine. ⚠️ Always empty today: the engine keeps a chain INDEX,
    /// not bodies (Change Log, Story 2.6k), and the one body it could rebuild, the genesis, is never kept or served by design. The
    /// field exists so a future engine that can supply a body has a place to say so.
    pub rebuilt: Vec<u64>,
    /// Story 2.10: heights whose final file was missing or wrong and which were restored from a STAGED file whose header hash is the
    /// chain index's record (a crash between the stage and the promote).
    pub adopted: Vec<u64>,
    /// Story 2.10: staged files that matched no record and were deleted.
    pub dropped_staged: usize,
    /// Story 2.10: a hole remained, and the engine was rewound to this height (the last servable one), so the node is a prefix of its
    /// own chain and a peer's sync re-applies the rest. The heights in `missing` / `mismatched` are the ones that were above it.
    pub rewound_to: Option<u64>,
    /// Story 2.10: a hole remained and the rewind was refused (depth cap, retention floor, or a failing engine): what to run.
    pub refused: Option<String>,
    /// **Story 6.4: heights from the rewind floor up that hold a PRUNED record instead of the whole block.** A pruning node writes those only
    /// below its floor, so this is damage or a store from another node. They cannot be served and cannot be given back to a reorg, and they are
    /// ⛔ NEVER healed by rewinding the engine (a rewind cannot make a block this node no longer has): they are `unservable` and the node says so.
    pub pruned_inside: Vec<u64>,
    /// Story 2.15 (DW-308): every height from the floor to the tip was read. `false` when a read failure stopped the comparison early
    /// (then `refused` says so, and the heights above the failure were never checked).
    pub scan_complete: bool,
}

impl KeptBlockReport {
    /// Nothing is left that this node cannot serve (a hole that was healed by a rewind no longer counts: the heights are gone from the
    /// chain). A refused heal is NOT clean.
    pub fn is_clean(&self) -> bool {
        self.unservable().is_empty() && self.refused.is_none()
    }

    /// The heights still unservable after any rebuild or heal.
    pub fn unservable(&self) -> Vec<u64> {
        let top = self.rewound_to.unwrap_or(u64::MAX);
        let mut v: Vec<u64> = self
            .missing
            .iter()
            .chain(&self.mismatched)
            .copied()
            .filter(|h| !self.rebuilt.contains(h) && *h <= top)
            .chain(self.pruned_inside.iter().copied())
            .collect();
        v.sort_unstable();
        v
    }

    fn log(&self) {
        if !self.adopted.is_empty() {
            log::warn!(
                target: "agc::host",
                "adopted the staged (write-ahead) copies of blocks {:?}: the last run ended between the stage and the promote",
                self.adopted
            );
        }
        if self.dropped_staged > 0 {
            log::info!(target: "agc::host", "dropped {} staged block(s) that match no record of the chain", self.dropped_staged);
        }
        if let Some(to) = self.rewound_to {
            log::warn!(
                target: "agc::host",
                "the kept block store was missing or wrong at {:?} / {:?}; the chain state was rewound to height {to}, the last height this \
                 node can serve, and a peer's sync will re-apply the rest",
                self.missing,
                self.mismatched
            );
        }
        if self.is_clean() {
            return;
        }
        log::error!(
            target: "agc::host",
            "the kept block store does not match the chain index: unservable heights {:?} (missing {:?}, mismatched {:?}, rebuilt {:?}, \
             pruned inside the rewind window {:?}); this node cannot serve them to a peer and cannot reorganise away from them until it \
             applies them again. {}",
            self.unservable(),
            self.missing,
            self.mismatched,
            self.rebuilt,
            self.pruned_inside,
            self.refused.as_deref().unwrap_or("")
        );
    }
}

/// DW-245, Story 2.10: every height from the engine's retention floor to its tip must have a kept block whose header hashes to the
/// chain index's record.
/// 1. A height whose final file is missing or wrong is restored from a STAGED file (`<height>.staged` or `h-<hash>.staged`) **only if
///    its header hash equals the record**; a staged file is never adopted by name alone.
/// 2. Every other staged file is deleted (it matched nothing, or sits above the tip).
/// 3. A hole that remains is HEALED: the engine is rewound (`rewind_to`, within `MAX_REWIND_DEPTH` and above the retention floor) to the
///    last servable height, and the block files above it are forgotten. If the rewind is refused, the report says which command to run
///    and the node is not `healthy`.
/// Height 0 is not checked: the genesis is a constant of the network, never kept and never served.
pub(crate) fn recover_kept_blocks<V: PaymentCheck>(blocks: &mut KeptBlockStore, state: &mut AgcChainState<V>) -> KeptBlockReport {
    let mut report = KeptBlockReport::default();
    // A chain index that cannot be read is not an empty one: nothing staged is swept (it may be the only copy of a committed block) and
    // nothing is rewound; the node reports it cannot vouch for what it serves.
    let unreadable = |what: String| {
        format!("{what}; no staged copy was deleted and nothing was rewound. Restart the node; if this persists, {}.", super::agc_state::RESYNC_FROM_SCRATCH)
    };
    let tip = match state.tip() {
        Ok(Some(tip)) => tip,
        Ok(None) => {
            report.dropped_staged = blocks.discard_all_staged().unwrap_or(0);
            return report;
        },
        Err(e) => {
            report.refused = Some(unreadable(format!("the chain index's tip could not be read at startup ({e})")));
            return report;
        },
    };
    // An in-memory store holds nothing from before this start (no directory was configured, or it could not be created): its
    // emptiness is not evidence of a hole, so it is never a reason to rewind committed history. The heights are reported, not healed.
    let may_heal = matches!(blocks, KeptBlockStore::Directory(_));
    let floor = state.roots().map(|r| r.rewind_floor()).unwrap_or(0).min(tip.height);
    // `missing`/`mismatched` can only hold heights in `floor..=tip` (this loop's range), so a file above the tip never drives a heal or
    // a rewind; those files are forgotten by the `truncate_above(tip)` after the loop (DW-307).
    for height in floor.max(1)..=tip.height {
        let want = match state.record(height) {
            Ok(Some(r)) => r.hash,
            Ok(None) => {
                report.refused = Some(unreadable(format!("the chain index has no record at height {height}, below its tip {}", tip.height)));
                return report;
            },
            Err(e) => {
                report.refused = Some(unreadable(format!("the chain index's record at height {height} could not be read ({e})")));
                return report;
            },
        };
        report.checked += 1;
        let matches_index = |bytes: &[u8]| state.hash_of_block_bytes(bytes).is_some_and(|h| h.as_slice() == want.as_slice());
        let found = match blocks.get_kept(height) {
            Ok(Kept::Full(bytes)) if matches_index(&bytes) => continue,
            Ok(Kept::Full(_)) => Found::Mismatched,
            // Story 6.4: a pruned record INSIDE the floor. Unservable, and not a hole a rewind can fill: the block's proofs are gone, and
            // rewinding the engine would only forget a block this node still has the record of.
            Ok(Kept::Pruned(_)) => {
                report.pruned_inside.push(height);
                continue;
            },
            Ok(Kept::Absent) => Found::Missing,
            // A read error is not a hole: the file may be good (a transient EIO, a permission). Nothing is swept or rewound.
            Err(e) => {
                report.refused = Some(unreadable(format!("the kept block at height {height} could not be read ({e})")));
                return report;
            },
        };
        let mut adopted = false;
        for key in [StageKey::Height(height), StageKey::Hash(want)] {
            let bytes = match blocks.get_staged(&key) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(e) => {
                    report.refused = Some(unreadable(format!("the staged block {key:?} could not be read ({e})")));
                    return report;
                },
            };
            if !matches_index(&bytes) {
                continue;
            }
            // The staged copy IS the committed block: if it cannot be promoted it may be the only copy, so it is neither swept nor
            // replaced by a rewind.
            if let Err(e) = blocks.promote(key, height, &Failpoint::default()) {
                report.refused =
                    Some(unreadable(format!("the staged copy of height {height} matches the chain index but could not be adopted ({e})")));
                return report;
            }
            adopted = true;
            break;
        }
        if adopted {
            report.adopted.push(height);
            continue;
        }
        match found {
            Found::Mismatched => report.mismatched.push(height),
            Found::Missing => report.missing.push(height),
        }
    }
    report.scan_complete = true;
    report.dropped_staged = blocks.discard_all_staged().unwrap_or_else(|e| {
        log::warn!(target: "agc::host", "could not sweep the staged blocks: {e}");
        0
    });
    // DW-307: the whole index read cleanly, so files above the tip (a kill between a reorg's commit and its `truncate_above`) are not
    // evidence of anything and would be served by height; forget them.
    if let Err(e) = blocks.truncate_above(tip.height) {
        log::warn!(target: "agc::host", "could not forget the kept blocks above the tip {}: {e}", tip.height);
    }
    if let Some(first) = report.missing.iter().chain(&report.mismatched).copied().min() {
        let target = first.saturating_sub(1);
        if !may_heal {
            report.refused = Some(format!(
                "the kept blocks are held in memory only (no block directory), so heights from {first} were never kept by this process; \
                 nothing was rewound"
            ));
            return report;
        }
        match state.rewind_to(target) {
            Ok(()) => {
                if let Err(e) = blocks.truncate_above(target) {
                    log::warn!(target: "agc::host", "could not forget the kept blocks above {target}: {e}");
                }
                report.rewound_to = Some(target);
            },
            Err(e) => {
                report.refused = Some(format!(
                    "the rewind to height {target} was refused ({e}). {}",
                    super::agc_state::resync_instruction(target, floor)
                ));
            },
        }
    }
    report
}

enum Found {
    Missing,
    Mismatched,
}

fn gone() -> ChainModelError {
    ChainModelError::Unavailable("the chain-model thread is gone".into())
}

fn driven(a: AppliedBlock) -> DrivenBlock {
    DrivenBlock {
        height: a.height,
        hash: a.hash,
        note_root: a.note_root,
        leaves_appended: a.leaves_appended,
        coinbase_amount: a.coinbase_amount,
        width_penalty: a.width_penalty,
        writes: a.writes,
    }
}

/// Story 2.6g: is this engine error the engine's OWN failure (storage, a poisoned or uninitialised state, a verifier outage), as
/// opposed to a refusal of what the caller sent? A caller that serves requests answers the first `internal` and the second
/// `invalid_argument`. Decided by [`AgcStateError::is_this_nodes_fault`], which derives it from the exhaustive `disposition()`.
fn is_server_side(e: &AgcStateError) -> bool {
    e.is_this_nodes_fault()
}

/// **Story 4.8 (T2): where a block that became this node's tip came from, as far as the one place that sees every tip move can tell.** The host knows
/// only whether a peer handed the block over (`Peer`: a pushed block, method 8 or 9), whether it arrived without a peer (`Local`: the miner's own submit,
/// and the synchronizer's apply, which is the poll's and the pieces' path), or whether a reorganisation made it the tip (`Reorg`). It cannot tell `mined`
/// from `poll` from `pieces`, nor method 8 from method 9: the harness separates those with the miner's own output and the `AGC_COMPACT_RELAY` lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TipSource {
    Peer,
    Local,
    Reorg,
}

impl TipSource {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            TipSource::Peer => "peer",
            TipSource::Local => "local",
            TipSource::Reorg => "reorg",
        }
    }
}

/// The log target of the tip line (Story 4.8).
pub(crate) const TIP_LOG_TARGET: &str = "agc::tip";

/// **Story 4.8 (T2): the one structured line a harness reads propagation from.** `AGC_BLOCK_TIP height=.. hash=.. bytes=.. payments=.. source=..`. Node-local: it
/// is a log line, no peer and no block can observe it, and nothing about validation changes. The time is the log's own timestamp.
pub(crate) fn tip_line(height: u64, hash: &[u8; 32], bytes: usize, payments: Option<usize>, source: TipSource) -> String {
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    let payments = payments.map_or_else(|| "?".to_string(), |n| n.to_string());
    format!("AGC_BLOCK_TIP height={height} hash={hex} bytes={bytes} payments={payments} source={}", source.as_str())
}

/// **Story 9.10 (D-139):** put a block the host just applied on the bounded block queue (drops the oldest, never blocks).
///
/// The bytes and the `(height, hash)` must be the same block: the header's height is read back from the bytes and must equal `height`, and a
/// hash that is not 32 bytes is logged. Either mismatch publishes nothing (the poll still heals the peers).
///
/// **Story 4.8 (T2): and it is the one place that sees every block that becomes this node's tip** (an `Apply` and a `Reorg` both end here, only after the
/// engine committed), so the tip line is logged here, once per tip change.
fn publish_applied_block(queue: &BlockRelayQueue, height: u64, hash: &[u8], bytes: &[u8], from_peer: Option<Vec<u8>>, source: TipSource) {
    if let Some(block) = block_to_offer(height, hash, bytes, from_peer, source) {
        queue.push(block);
    }
}

/// The applied block as the relay takes it, with its tip line logged; `None` (warned) if the hash or the bytes are not that block's.
fn block_to_offer(height: u64, hash: &[u8], bytes: &[u8], from_peer: Option<Vec<u8>>, source: TipSource) -> Option<RelayBlock> {
    let Ok(hash) = <[u8; 32]>::try_from(hash) else {
        log::warn!(target: "agc::host", "block {height} was applied but its hash is {} bytes, not 32: it is not offered to peers", hash.len());
        return None;
    };
    match AgcChainState::block_bytes_height(bytes) {
        Some(h) if h == height => {},
        _ => {
            log::warn!(target: "agc::host", "block {height} was applied but the bytes to publish are not that block's: it is not offered to peers");
            return None;
        },
    }
    if log::log_enabled!(target: TIP_LOG_TARGET, log::Level::Info) {
        let payments = AgcChainState::block_bytes_payments(bytes);
        log::info!(target: TIP_LOG_TARGET, "{}", tip_line(height, &hash, bytes.len(), payments, source));
    }
    Some(RelayBlock { height, hash, bytes: Arc::new(bytes.to_vec()), from_peer })
}

pub(crate) fn classify_state(e: AgcStateError) -> DriverError {
    if is_server_side(&e) {
        DriverError::ModelFault(Box::new(e))
    } else {
        DriverError::Model(Box::new(e))
    }
}

pub(crate) fn classify_template(e: TemplateError) -> DriverError {
    match e {
        TemplateError::State(s) => classify_state(s),
        // The miner's coinbase bytes are the realistic cause of a block error here.
        e @ (TemplateError::Block(_) | TemplateError::HeaderLongerThanDeclared { .. } | TemplateError::HeaderDeclarationRefused { .. }) => DriverError::Model(Box::new(e)),
        e @ (TemplateError::MempoolUnavailable(_) | TemplateError::TooManyDrops { .. }) => DriverError::ModelFault(Box::new(e)),
    }
}

fn model_err(e: AgcStateError) -> DriverError {
    DriverError::Model(Box::new(e))
}

impl ChainModelDriver for ChainModelHost {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        self.ask(HostCommand::Tip)?.map_err(model_err)
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        self.ask(HostCommand::Genesis)?
    }

    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        self.apply_block_bytes_from(bytes, None)
    }

    fn apply_block_bytes_from(&self, bytes: Vec<u8>, from_peer: Option<Vec<u8>>) -> Result<DrivenBlock, DriverError> {
        self.ask(|r| HostCommand::Apply(bytes, from_peer, r))?.map_err(classify_state)
    }

    fn max_block_bytes(&self) -> Result<u128, DriverError> {
        self.ask(HostCommand::MaxBlockBytes)?.map_err(classify_state)
    }

    fn block_relay_queue(&self) -> Option<Arc<BlockRelayQueue>> {
        Some(self.block_relay.clone())
    }

    fn choose_fork_bytes(&self, fork_height: u64, new_branch: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        // Story 2.6j: classified, so a failure of this node's own engine (a store read, a poisoned state) arrives as `ModelFault`
        // and a sync never reports it as the peer's fault.
        self.ask(|r| HostCommand::ChooseFork(fork_height, new_branch, r))?.map_err(classify_state)
    }

    fn reorg_or_restore_bytes(
        &self,
        fork_height: u64,
        new_branch: Vec<Vec<u8>>,
        old_branch: Vec<Vec<u8>>,
    ) -> Result<DrivenReorg, DriverError> {
        let outcome = self.ask(|r| HostCommand::Reorg(fork_height, new_branch, old_branch, r))?.map_err(classify_state)?;
        Ok(match outcome {
            ReorgOutcome::Switched(applied) => DrivenReorg::Switched(applied.into_iter().map(driven).collect()),
            ReorgOutcome::Refused { cause, restored } => DrivenReorg::Refused { cause: classify_state(cause), restored },
        })
    }

    fn build_template(&self, coinbase: Vec<u8>, header_bytes: usize) -> Result<DrivenTemplate, DriverError> {
        self.ask(|r| HostCommand::BuildTemplate(coinbase, header_bytes, r))?.map_err(classify_template)
    }

    fn relay_queue(&self) -> Option<Arc<RelayQueue>> {
        Some(self.relay.clone())
    }

    fn ban_policy(&self) -> Option<Arc<BanPolicy>> {
        Some(self.bans.clone())
    }

    fn extension_credit(&self) -> Option<Arc<ExtensionCredit>> {
        Some(self.extension_credit.clone())
    }

    fn fatal_signal(&self) -> Option<Arc<ChainModelFatal>> {
        Some(self.fatal.clone())
    }

    fn submit_payment(&self, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        self.ask(|r| HostCommand::SubmitPayment(false, wire, sender, r))?
    }

    fn submit_two_input_payment(&self, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        self.ask(|r| HostCommand::SubmitPayment(true, wire, sender, r))?
    }

    fn submit_item(&self, kind: DrivenItemKind, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        self.ask(|r| HostCommand::SubmitItem(kind, wire, sender, r))?
    }

    fn submit_checkpoint(&self, wire: Vec<u8>) -> Result<DrivenCheckpoint, CheckpointSubmitError> {
        self.ask(|r| HostCommand::SubmitCheckpoint(wire, r))?
    }

    fn payment_status(&self, nullifier: [u8; 32]) -> Result<DrivenPaymentStatus, DriverError> {
        self.ask(|r| HostCommand::PaymentStatus(nullifier, r))?.map_err(classify_state)
    }

    fn pooled_by_short_ids(&self, network: Network, header_hash: [u8; 32], nonce: u64, wanted: Vec<[u8; 8]>) -> Result<DrivenPooled, DriverError> {
        self.ask(|r| HostCommand::PooledByShortIds(network, header_hash, nonce, wanted, r))?
    }

    fn pending_detail(&self, nullifier: [u8; 32], payment: Vec<u8>) -> Result<DrivenPendingDetail, DriverError> {
        self.ask(|r| HostCommand::PendingDetail(nullifier, payment, r))
    }

    fn city_counter(&self, city: u32) -> Result<DrivenCityCounter, DriverError> {
        // Off the roster is the caller's question; anything else (an unreadable state, a failed counter read) is this node's.
        self.ask(|r| HostCommand::CityCounter(city, r))?.map_err(|e| match e {
            AgcStateError::Cities(CityError::CityNotInRoster { .. }) => model_err(e),
            e => classify_state(e),
        })
    }

    fn city_counters_page(&self, page: u32) -> Result<DrivenCityCountersPage, DriverError> {
        self.ask(|r| HostCommand::CityCountersPage(page, r))?
    }

    fn foundation_state(&self) -> Result<DrivenFoundation, DriverError> {
        self.ask(|r| HostCommand::Foundation(r))?.map_err(|e| match e {
            // Not a fault and not the caller's question: the account does not exist until the genesis block is applied.
            AgcStateError::NotInitialised => DriverError::Unavailable("the Foundation account is not written until the genesis is applied".into()),
            e => classify_state(e),
        })
    }

    fn term_state(&self, city: Option<u32>) -> Result<DrivenTerm, DriverError> {
        self.ask(|r| HostCommand::Term(city, r))?.map_err(|e| match e {
            AgcStateError::NotInitialised => DriverError::Unavailable("the chain has no genesis yet".into()),
            // Off the roster is the caller's question; anything else (an unreadable store) is this node's.
            AgcStateError::Cities(CityError::CityNotInRoster { .. }) => model_err(e),
            e => classify_state(e),
        })
    }

    fn city_key_state(&self, city: u32) -> Result<DrivenCityKey, DriverError> {
        self.ask(|r| HostCommand::CityKey(city, r))?.map_err(|e| match e {
            AgcStateError::NotInitialised => DriverError::Unavailable("the chain has no genesis yet".into()),
            // Off the roster is the caller's question; anything else (an unreadable store) is this node's.
            AgcStateError::Cities(CityError::CityNotInRoster { .. }) => model_err(e),
            e => classify_state(e),
        })
    }

    fn award_table(&self) -> Result<DrivenAwardTable, DriverError> {
        self.ask(|r| HostCommand::AwardTable(r))?.map_err(|e| match e {
            AgcStateError::NotInitialised => DriverError::Unavailable("the chain has no genesis yet".into()),
            e => classify_state(e),
        })
    }

    fn public_notes(&self, start: u64, end: u64) -> Result<DrivenPublicNotes, DriverError> {
        // ⛔ I-10: the cap is checked HERE too, by arithmetic and before the host thread is asked anything (the state checks it again).
        let requested = end.saturating_sub(start);
        if requested > super::agc_state::MAX_PUBLIC_NOTE_RANGE {
            return Err(model_err(AgcStateError::PublicNotesRange { requested, max: super::agc_state::MAX_PUBLIC_NOTE_RANGE }));
        }
        self.ask(|r| HostCommand::PublicNotes(start, end, r))?.map_err(|e| match e {
            AgcStateError::NotInitialised => DriverError::Unavailable("the chain has no genesis yet".into()),
            e => classify_state(e),
        })
    }

    fn junk_counters(&self) -> Result<DrivenJunkCounters, DriverError> {
        self.ask(HostCommand::JunkCounters)?
    }

    fn encrypted_outputs(&self, start: u64, end: u64, cursor: Option<DrivenPassOneCursor>) -> Result<DrivenEncryptedOutputs, DriverError> {
        // ⛔ I-10: the cap is checked HERE too, by arithmetic and before the host thread is asked anything.
        let requested = end.saturating_sub(start);
        if requested > MAX_ENCRYPTED_RANGE {
            return Err(DriverError::Model(Box::new(OutputReadError::Range { requested, max: MAX_ENCRYPTED_RANGE, unit: "blocks" })));
        }
        self.ask(|r| HostCommand::EncryptedOutputs(start, end, cursor, r))?
    }

    fn ciphertexts_at(&self, height: u64, positions: Vec<u32>) -> Result<DrivenCiphertexts, DriverError> {
        let requested = positions.len() as u64;
        if requested > MAX_CIPHERTEXT_POSITIONS {
            return Err(DriverError::Model(Box::new(OutputReadError::Positions { requested, max: MAX_CIPHERTEXT_POSITIONS })));
        }
        self.ask(|r| HostCommand::Ciphertexts(height, positions, r))?
    }

    fn view_tags(&self, start: u64, end: u64) -> Result<DrivenViewTags, DriverError> {
        let requested = end.saturating_sub(start);
        if requested > super::notes::MAX_VIEW_TAG_RANGE {
            return Err(DriverError::Model(Box::new(OutputReadError::Range {
                requested,
                max: super::notes::MAX_VIEW_TAG_RANGE,
                unit: "outputs",
            })));
        }
        self.ask(|r| HostCommand::ViewTags(start, end, r))?
    }

    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        Ok(self.ask(HostCommand::TipClaim)?.map_err(model_err)?.map(|(t, w)| (t, Some(w))))
    }

    fn work_at(&self, height: u64) -> Result<Option<u128>, DriverError> {
        self.ask(|r| HostCommand::WorkAt(height, r))?.map_err(classify_state)
    }

    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        self.ask(|r| HostCommand::HashAt(height, r))?.map_err(classify_state)
    }

    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        self.ask(|r| HostCommand::BlockBytesAt(height, r))?.map_err(classify_state)
    }

    fn status_kept_at(&self, height: u64) -> Result<DrivenKept, DriverError> {
        self.ask(|r| HostCommand::StatusKeptAt(height, r))?.map_err(classify_state)
    }

    fn header_bytes_at(&self, height: u64) -> Result<Option<(Vec<u8>, u64)>, DriverError> {
        self.ask(|r| HostCommand::HeaderBytesAt(height, r))?.map_err(classify_state)
    }

    fn pruning_floor(&self) -> Result<Option<u64>, DriverError> {
        self.ask(HostCommand::PruningFloor)?.map_err(classify_state)
    }

    fn check_headers_bytes(&self, fork_height: u64, headers: Vec<Vec<u8>>) -> Result<(), DriverError> {
        self.check_headers_bytes_from(fork_height, headers, None)
    }

    fn mark_outbound_peer(&self, peer: Vec<u8>) -> Result<(), DriverError> {
        self.ask(|r| HostCommand::MarkOutbound(peer, r))
    }

    fn set_named_peers(&self, peers: Vec<Vec<u8>>) -> Result<(), DriverError> {
        self.ask(|r| HostCommand::SetNamedPeers(peers, r))
    }

    fn check_headers_bytes_from(&self, fork_height: u64, headers: Vec<Vec<u8>>, from_peer: Option<Vec<u8>>) -> Result<(), DriverError> {
        self.ask(|r| HostCommand::CheckHeaders(fork_height, headers, from_peer, r))?.map_err(classify_state)
    }

    fn extend_trail(
        &self,
        trail: HeaderTrail,
        headers: Vec<Vec<u8>>,
        from_peer: Option<Vec<u8>>,
    ) -> Result<Option<(HeaderTrail, Option<DriverError>)>, DriverError> {
        let (trail, judged) = self.ask(|r| HostCommand::ExtendTrail(trail, headers, from_peer, r))?;
        Ok(Some((trail, judged.err().map(classify_state))))
    }

    fn report_tip_while_busy(&self) -> Option<BusyTip> {
        self.busy_tip.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn report_unfollowable(&self, fork_height: u64, headers: Vec<Vec<u8>>, longer: bool, from_peer: Option<Vec<u8>>) -> Result<(), DriverError> {
        self.ask(|r| HostCommand::ReportUnfollowable(fork_height, headers, longer, from_peer, r))?.map_err(classify_state)
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        match ChainModelHost::health(self) {
            Ok(engine) => Ok(driver_health(engine, &self.unservable_note)),
            Err(ChainModelError::Busy(why)) => Err(DriverError::Unavailable(format!("{HEALTH_BUSY_PREFIX}{why}"))),
            Err(e) => Err(DriverError::Unavailable(e.to_string())),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ChainModelError {
    #[error("could not open the AGC store at {path}: {source}")]
    Store { path: PathBuf, source: StoreError },
    #[error("could not open the AGC chain state: {0}")]
    State(#[from] AgcStateError),
    /// Story 2.6f (DW-228): the host's thread is gone (it panicked or was dropped) or did not answer in time. NOT a store
    /// failure: a caller must be able to tell a dead engine from a store that would not open.
    #[error("the AGC chain model is unavailable: {0}")]
    Unavailable(String),
    /// **Story 12.30 (D-231 §2 (5)):** a build carrying the LocalNet founder checkpoint key was pointed at a network other than LocalNet.
    #[error("{0}")]
    CheckpointKey(String),
    /// **Story 16.25 (T8):** a build carrying the LocalNet small-sync-message feature was pointed at a network other than LocalNet.
    #[error("{0}")]
    SmallSyncMessage(String),
    /// **Story 4.8 (T7):** a build carrying the LocalNet width-preset feature was pointed at a network other than LocalNet.
    #[error("{0}")]
    WidthPreset(String),
    /// **Story 17.21 (D-828):** a build carrying the test-only seventh list's feature was pointed at a network other than LocalNet, or its activation height is not valid.
    #[error("{0}")]
    TestList7(String),
    /// **Story 19.13b (D-834):** a build carrying the LocalNet free-difficulty profile's feature was pointed at a network other than LocalNet, or its switch is not exactly 1.
    #[error("{0}")]
    FreeDifficulty(String),
    /// Story 2.17 (DW-330): the thread is ALIVE and another caller's Health request is already in flight. Not an answer about the
    /// engine's health, and not "unavailable" either: a caller may wait for its own answer. ⛔ Never read as healthy.
    #[error("the AGC chain model is busy: {0}")]
    Busy(String),
}

/// Which transaction model this node runs. Story 2.6u: AGC's note model is the only one, on every network; the enum keeps its
/// single variant so the host's thread can match the engine by name, and there is no `Legacy` arm to default to "healthy".
pub enum ChainModel {
    /// AGC's note model: the engine, opened over its own store.
    Agc(Box<AgcChainState<PaymentValidator>>),
}

impl ChainModel {
    /// Open AGC's chain state over its own store beside the legacy `db`. No flag is read: there is no other model.
    pub fn select(
        network: Network,
        rules: BaseNodeConsensusManager,
        data_dir: &Path,
        config: LMDBConfig,
        randomx: RandomXFactory,
    ) -> Result<Self, ChainModelError> {
        // Story 8.7d (D-206): the same refusal, for a caller that selects without the host (before `open_agc` opens a store).
        check_start_network(network)?;
        Self::open_agc(network, rules, data_dir, config, randomx).map(|s| ChainModel::Agc(Box::new(s)))
    }

    /// The engine's health.
    pub fn health(&self) -> StateHealth {
        match self {
            ChainModel::Agc(s) => s.health(),
        }
    }

    fn open_agc(
        network: Network,
        rules: BaseNodeConsensusManager,
        data_dir: &Path,
        config: LMDBConfig,
        randomx: RandomXFactory,
    ) -> Result<AgcChainState<PaymentValidator>, ChainModelError> {
        let store = Self::open_agc_store(data_dir, config)?;
        // Story 12.2 (O-8): the verifier gets the node's own factory, the one `max_randomx_vms` sizes and the status reads, not a default
        // of two VMs it builds for itself.
        let validator = PaymentValidator::new().map_err(|reason| AgcStateError::Payment { index: 0, reason })?;
        Ok(AgcChainState::open_with(network, rules, Box::new(store), validator, randomx)?)
    }

    /// The store alone, so a test can ask it what the node's `LMDBConfig` did to it (Story 2.6f, D-95 (c)).
    fn open_agc_store(data_dir: &Path, config: LMDBConfig) -> Result<LmdbAtomicStore, ChainModelError> {
        let path = agc_state_dir_in(data_dir);
        std::fs::create_dir_all(&path).map_err(|e| ChainModelError::Store {
            path: path.clone(),
            source: StoreError::Backend(e.to_string()),
        })?;
        LmdbAtomicStore::open(&path, config).map_err(|source| ChainModelError::Store { path, source })
    }
}

#[cfg(test)]
mod tests {
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;

    use super::*;
    use crate::chain_storage::chain_model_driver::leaf_offset_of;

    const NET: Network = Network::LocalNet;

    fn rules() -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .build()
            .expect("rules")
    }

    /// Story 2.6l: the SHIPPED constants of every network (no builder override) select the AGC model and open their own store.
    #[test]
    fn the_shipped_rules_of_every_network_select_the_agc_model() {
        for net in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let rules = BaseNodeConsensusManager::builder(net).build().expect("shipped rules");
            let dir = tempfile::tempdir().unwrap();
            let m = ChainModel::select(net, rules, dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap_or_else(|e| panic!("{net}: {e}"));
            drop(m);
            assert!(agc_state_dir_in(dir.path()).exists(), "{net}: the AGC store is opened in its own directory");
        }
    }

    /// DW-226 (b), negative path: one LMDB path is never opened twice in a process.
    #[test]
    fn a_second_open_of_the_same_agc_state_path_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let first = ChainModel::select(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("first");
        let second = ChainModel::select(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default());
        assert!(matches!(second, Err(ChainModelError::Store { .. })), "dual-open must be refused");
        drop(first);
        assert!(ChainModel::select(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).is_ok(), "released path reopens");
    }

    /// DW-226 sizing, **proved (D-95 (c))**: the second environment is opened with the node's own `LMDBConfig`, so two configs give
    /// two different map sizes, read back from the environment itself; and a restart under a different config reopens the same store.
    #[test]
    fn the_second_environment_honours_the_nodes_lmdb_config() {
        let small = LMDBConfig::new_from_mb(16, 16, 4, false, 10_000_000_000);
        let big = LMDBConfig::new_from_mb(64, 16, 4, false, 10_000_000_000);
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let on_small = ChainModel::open_agc_store(a.path(), small.clone()).expect("small");
        let on_big = ChainModel::open_agc_store(b.path(), big.clone()).expect("big");
        let (ms, mb) = (on_small.map_size_bytes().unwrap(), on_big.map_size_bytes().unwrap());
        assert_eq!(ms, small.init_size_bytes(), "the map is the config's initial size");
        assert_eq!(mb, big.init_size_bytes());
        assert!(ms < mb, "and a different config gives a different environment");
        drop((on_small, on_big));

        let dir = tempfile::tempdir().unwrap();
        let m = ChainModel::select(NET, rules(), dir.path(), small, crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("small");
        drop(m);
        assert!(ChainModel::select(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).is_ok());
    }

    /// The host (what the node holds) holds the AGC environment until the handle drops; a second open of the same path is refused.
    #[test]
    fn the_host_holds_the_model_until_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let h = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        let held = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default());
        assert!(matches!(held, Err(ChainModelError::Store { .. })), "held: dual-open refused");
        drop(h);
        // `Drop` joins the thread, so the environment is already released.
        assert!(
            ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).is_ok(),
            "the environment must be released once the handle drops"
        );
    }

    /// The engine is opened over a real store in its own directory, and a restart reopens it.
    #[test]
    fn select_opens_an_agc_chain_state_beside_the_legacy_db() {
        let dir = tempfile::tempdir().unwrap();
        let m = ChainModel::select(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("select");
        assert!(agc_state_dir_in(dir.path()).is_dir());
        drop(m);
        let again = ChainModel::select(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("reopen");
        drop(again);
    }

    /// Story 9.5 (I-10): the three wallet-facing output reads refuse a request over their cap BEFORE the host thread is asked anything, with
    /// the caller's own error (`OutputReadError`, in `DriverError::Model`); exactly the cap is served. At genesis there are no outputs to
    /// serve and no encrypted output at any position (a refusal that names the caller's position, never a fault of the node).
    #[test]
    fn story_9_5_the_output_reads_are_capped_and_genesis_holds_no_encrypted_output() {
        use crate::chain_storage::{chain_model_driver::OutputReadError, notes::MAX_VIEW_TAG_RANGE};
        let dir = tempfile::tempdir().unwrap();
        let h = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        ChainModelDriver::apply_genesis(&h).unwrap();
        let read_err = |e: DriverError| -> OutputReadError {
            match e {
                DriverError::Model(m) => *m.downcast::<OutputReadError>().expect("the caller's own refusal"),
                other => panic!("expected a refusal by the caller's request, got {other:?}"),
            }
        };

        let at_cap = h.encrypted_outputs(0, MAX_ENCRYPTED_RANGE, None).unwrap();
        assert_eq!((at_cap.blocks.len(), at_cap.next_height, at_cap.blocks[0].output_count), (1, 1, 0), "clamped to the chain; genesis has no leaves");
        for (s, e) in [(0, MAX_ENCRYPTED_RANGE + 1), (0, u64::MAX)] {
            assert_eq!(
                read_err(h.encrypted_outputs(s, e, None).unwrap_err()),
                OutputReadError::Range { requested: e - s, max: MAX_ENCRYPTED_RANGE, unit: "blocks" }
            );
        }
        assert!(h.encrypted_outputs(5, 9, None).unwrap().blocks.is_empty(), "above the tip nothing is served, and nothing fails");

        assert!(h.ciphertexts_at(0, vec![]).unwrap().outputs.is_empty());
        assert_eq!(read_err(h.ciphertexts_at(0, vec![0]).unwrap_err()), OutputReadError::NotEncrypted { height: 0, position: 0 });
        assert_eq!(read_err(h.ciphertexts_at(3, vec![0]).unwrap_err()), OutputReadError::NoSuchBlock(3));
        assert_eq!(
            read_err(h.ciphertexts_at(0, vec![0; MAX_CIPHERTEXT_POSITIONS as usize + 1]).unwrap_err()),
            OutputReadError::Positions { requested: MAX_CIPHERTEXT_POSITIONS + 1, max: MAX_CIPHERTEXT_POSITIONS }
        );

        let tags = h.view_tags(0, MAX_VIEW_TAG_RANGE).unwrap();
        // Story 16.38: the tree's index 0 is the network's first leaf (a zero tag field), which `GetViewTags` serves like any leaf; the genesis BLOCK holds no leaves.
        assert_eq!((tags.tags.clone(), tags.next_index), (vec![0u8], 1));
        assert_eq!(
            read_err(h.view_tags(0, MAX_VIEW_TAG_RANGE + 1).unwrap_err()),
            OutputReadError::Range { requested: MAX_VIEW_TAG_RANGE + 1, max: MAX_VIEW_TAG_RANGE, unit: "outputs" }
        );
    }

    /// **Story 24.7a (D-910): the host refuses a cursor that names no place**, before it reads a block's bytes, with the caller's own refusal; the
    /// range check stays first; a cursor at the start of a block of no payment (genesis) is served.
    #[test]
    fn story_24_7a_the_host_refuses_a_cursor_past_the_end_and_the_range_check_stays_first() {
        use crate::chain_storage::chain_model_driver::{DrivenPassOneCursor, OutputReadError};
        let dir = tempfile::tempdir().unwrap();
        let h = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        ChainModelDriver::apply_genesis(&h).unwrap();
        let at = |height, payment_index| Some(DrivenPassOneCursor { height, payment_index });
        let refusal = |e: DriverError| match e {
            DriverError::Model(m) => *m.downcast::<OutputReadError>().expect("the caller's own refusal"),
            other => panic!("expected a refusal by the caller's request, got {other:?}"),
        };
        let served = h.encrypted_outputs(0, 1, at(0, 0)).unwrap();
        assert_eq!((served.blocks.len(), served.next_height, served.next_cursor), (1, 1, None));
        assert!(matches!(refusal(h.encrypted_outputs(0, 1, at(0, 1)).unwrap_err()), OutputReadError::Cursor { height: 0, payment_index: 1, .. }), "genesis has no payment 1");
        assert!(matches!(refusal(h.encrypted_outputs(0, 9, at(5, 0)).unwrap_err()), OutputReadError::Cursor { height: 5, .. }), "another block than the first asked");
        assert!(matches!(refusal(h.encrypted_outputs(5, 9, at(5, 0)).unwrap_err()), OutputReadError::Cursor { height: 5, .. }), "a block past the end of the chain");
        assert_eq!(
            refusal(h.encrypted_outputs(0, MAX_ENCRYPTED_RANGE + 1, at(5, 0)).unwrap_err()),
            OutputReadError::Range { requested: MAX_ENCRYPTED_RANGE + 1, max: MAX_ENCRYPTED_RANGE, unit: "blocks" },
            "the range is judged before the cursor"
        );
    }

    /// Story 9.5 review: a leaf offset that cannot fit a `u32` is refused, not wrapped. (Story 24.7a: the byte bound and the cursor are
    /// `story_24_7a_` tests of `chain_model_driver`; the bound was a count of outputs and whole blocks only until D-910.)
    #[test]
    fn story_9_5_a_leaf_offset_that_does_not_fit_is_refused_not_wrapped() {
        assert_eq!(leaf_offset_of(1, 3, 1), Some(8));
        assert_eq!(leaf_offset_of(0, u32::MAX as usize, 0), None);
        assert_eq!(leaf_offset_of(1, (u32::MAX as usize - 1) / 2, 1), None);
        assert_eq!(leaf_offset_of(0, usize::MAX, 1), None);
    }

    /// Story 2.6i: the host answers `Health` from its own thread, and a stuck engine says `Stuck` (DW-165).
    #[test]
    fn the_host_reports_a_healthy_then_a_stuck_engine() {
        use crate::chain_storage::agc_state::StuckReport;
        let dir = tempfile::tempdir().unwrap();
        let h = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        assert_eq!(h.health().unwrap(), StateHealth::Healthy);
        // Asked twice: the thread SERVES requests until the handle drops, it does not answer one and exit (hand-run review).
        assert_eq!(h.health().unwrap(), StateHealth::Healthy, "the host answers a second request");
        drop(h);

        let report = StuckReport {
            tip_height: 9,
            fork_height: 3,
            branch_len: 8,
            floor: 0,
            reason: "rewind too deep".into(),
            refusals: 1,
            branch_work: 77,
            branch_tip_height: 11,
            branch_tip_hash: [1; 32],
            fork_hash: [2; 32],
        };
        let want = report.clone();
        let (r, d) = (rules(), dir.path().to_path_buf());
        let h = ChainModelHost::start_with(agc_state_dir_in(dir.path()), move || {
            let mut m = ChainModel::select(NET, r, &d, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())?;
            {
                let ChainModel::Agc(s) = &mut m;
                s.mark_stuck_for_test(report);
            }
            Ok(m)
        })
        .unwrap();
        assert_eq!(h.health().unwrap(), StateHealth::Stuck(want));
    }

    /// DW-308: a heal note is cleared only when the unservable set goes non-empty -> empty, and never while a height remains.
    #[test]
    fn agc_2_15_the_heal_note_clears_only_when_the_last_unservable_height_does() {
        let shared = Arc::new(std::sync::Mutex::new(None));
        let mut u = Unservable {
            heights: BTreeSet::new(),
            heal_refused: Some("no rewind".into()),
            note_clears: true,
            shared: shared.clone(),
        };
        u.mark(3);
        u.mark(4);
        u.clear(3);
        assert!(u.heal_refused.is_some() && shared.lock().unwrap().is_some());
        u.clear(4);
        assert!(u.heal_refused.is_none());
        assert!(shared.lock().unwrap().is_none(), "the note is gone");
    }

    /// DW-308: `forget_above` (the retain path) clears the heal note only when the set empties.
    #[test]
    fn agc_2_15_forget_above_clears_the_heal_note_only_when_the_set_empties() {
        let shared = Arc::new(std::sync::Mutex::new(None));
        let mut u = Unservable {
            heights: BTreeSet::new(),
            heal_refused: Some("no rewind".into()),
            note_clears: true,
            shared: shared.clone(),
        };
        u.mark(3);
        u.mark(8);
        u.forget_above(5);
        assert!(u.heal_refused.is_some() && shared.lock().unwrap().is_some(), "3 remains");
        u.forget_above(2);
        assert!(u.heal_refused.is_none() && shared.lock().unwrap().is_none());
    }

    /// DW-308: a note from a start-up scan that a read failure stopped early never clears itself, even when every height it had
    /// already marked is kept again: the heights above the failure were never checked.
    #[test]
    fn agc_2_15_a_note_from_a_scan_that_stopped_early_never_clears_itself() {
        let shared = Arc::new(std::sync::Mutex::new(None));
        let report = KeptBlockReport {
            missing: vec![3],
            refused: Some("the kept block at height 5 could not be read".into()),
            scan_complete: false,
            ..KeptBlockReport::default()
        };
        let mut u = Unservable::from_report(&report, shared.clone());
        u.clear(3);
        assert!(u.heights.is_empty());
        assert!(u.heal_refused.is_some() && shared.lock().unwrap().is_some(), "the read failure is still reported");
        u.mark(2);
        u.forget_above(1);
        assert!(u.heal_refused.is_some() && shared.lock().unwrap().is_some());
    }
}
