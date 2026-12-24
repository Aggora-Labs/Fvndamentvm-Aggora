// Copyright 2026. The AggoraCoin Project
//
// Story 19.11 (D-834; AGC-07, package A-1, first half): **the RandomX solver of `agc_miner`.** The nonce loop starts from the one of
// `bench/block_timing/driver/src/main.rs`. It holds NO definition of a valid solution of its own: the RandomX key is
// `MoneroPowData::randomx_key`, the hashed bytes are `MoneroPowData::to_blockhashing_blob`, and the target test is
// `Difficulty::little_endian_difficulty(hash) >= target`, the three things the node verifies a block with
// (`tari_core::proof_of_work::monero_rx`). The library is the node's `randomx-rs`. The loop varies Monero's own 4-byte header nonce
// and nothing else; the AGC header, its body and the merge-mining tag are fixed before it starts.
//
// Two modes. LIGHT: a 256 MiB cache, shared by the threads. FAST: the dataset (about 2 GiB, plus the cache it is built from, which
// `randomx-rs` keeps alive beside it), many times quicker per hash; opt-in, refused by name when memory is short. `randomx-rs`
// builds the dataset on ONE thread, once per seed. Neither mode asks for huge pages.
//
// The one thing here the node does not have: threads that share a cache or a dataset. Nothing a node accepts depends on this file.
use std::{
    sync::{
        Barrier,
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use randomx_rs::{RandomXCache, RandomXDataset, RandomXFlag, RandomXVM};
use tari_core::{
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{MoneroBlock, MoneroPowData},
};
use tari_transaction_components::tari_proof_of_work::Difficulty;

use crate::miner_pow::{MoneroTemplate, build_pow_data, encode_pow_data};

const MIB: u64 = 1024 * 1024;
/// The dataset: `RANDOMX_DATASET_BASE_SIZE + RANDOMX_DATASET_EXTRA_SIZE` (2,181,038,016 B) in RandomX's `configuration.h`.
const DATASET_MIB: u64 = 2080;
/// The cache (`RANDOMX_ARGON_MEMORY` KiB), which stays allocated beside the dataset.
const CACHE_MIB: u64 = 256;
/// Each thread's VM: a 2 MiB scratchpad and its compiled code, rounded up.
const PER_THREAD_MIB: u64 = 3;
/// Left over for the rest of the process.
const MARGIN_MIB: u64 = 128;
/// The most threads the solver takes.
pub const MAX_THREADS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolveMode {
    Light,
    Fast,
}

impl SolveMode {
    /// The name the miner prints for this path.
    pub fn path_name(self) -> &'static str {
        match self {
            SolveMode::Light => "randomx-light",
            SolveMode::Fast => "randomx-fast",
        }
    }
}

/// What fast mode needs, with `threads` threads.
pub fn fast_mode_bytes(threads: usize) -> u64 {
    (DATASET_MIB + CACHE_MIB + MARGIN_MIB + PER_THREAD_MIB * threads as u64) * MIB
}

/// `MemAvailable` of a `/proc/meminfo` text, in bytes.
fn mem_available(meminfo: &str) -> Option<u64> {
    let line = meminfo.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
    line.split_whitespace().next()?.parse::<u64>().ok()?.checked_mul(1024)
}

/// Refuses fast mode by name when `available` is short. `None` (a system that does not say) is not refused here: the dataset's own
/// allocation error is then the message.
fn check_fast_memory(available: Option<u64>, threads: usize) -> Result<(), String> {
    let need = fast_mode_bytes(threads);
    match available {
        Some(have) if have < need => Err(format!(
            "fast mode needs about {} MiB of free memory with {threads} thread(s) (the 2 GiB RandomX dataset and its cache) and only \
             {} MiB is available; leave out --fast to mine in light mode (about {CACHE_MIB} MiB)",
            need / MIB,
            have / MIB
        )),
        _ => Ok(()),
    }
}

/// The memory a seed's VMs read. Read-only once built.
enum Memory {
    Light(RandomXCache),
    Fast(RandomXDataset),
}

struct Engine {
    key: Vec<u8>,
    flags: RandomXFlag,
    memory: Memory,
}

// SAFETY: `randomx-rs` marks its cache and dataset `!Send` because each holds a raw pointer. The RandomX library writes them only
// while they are built (`RandomXCache::new` and `RandomXDataset::new`, both finished before an `Engine` exists) and its API lets any
// number of VMs on different threads read one cache or dataset. Their reference counts are `Arc`s (atomic). No VM is shared: each
// thread makes its own and drops it before the scope ends.
unsafe impl Send for Engine {}
// SAFETY: as above; `&Engine` gives only reads of the built memory.
unsafe impl Sync for Engine {}

impl Engine {
    fn build(mode: SolveMode, threads: usize, key: &[u8]) -> Result<Self, String> {
        let flags = RandomXFlag::get_recommended_flags();
        if mode == SolveMode::Fast {
            let meminfo = std::fs::read_to_string("/proc/meminfo").ok();
            check_fast_memory(meminfo.as_deref().and_then(mem_available), threads)?;
        }
        let cache = RandomXCache::new(flags, key).map_err(|e| format!("RandomX cache ({CACHE_MIB} MiB): {e}"))?;
        let memory = match mode {
            SolveMode::Light => Memory::Light(cache),
            SolveMode::Fast => Memory::Fast(RandomXDataset::new(flags, cache, 0).map_err(|e| {
                format!("RandomX dataset ({DATASET_MIB} MiB, fast mode): {e}; leave out --fast to mine in light mode")
            })?),
        };
        Ok(Self { key: key.to_vec(), flags, memory })
    }

    fn vm(&self) -> Result<RandomXVM, String> {
        match &self.memory {
            Memory::Light(cache) => RandomXVM::new(self.flags, Some(cache.clone()), None),
            Memory::Fast(dataset) => RandomXVM::new(self.flags | RandomXFlag::FLAG_FULL_MEM, None, Some(dataset.clone())),
        }
        .map_err(|e| format!("RandomX VM: {e}"))
    }
}

/// A nonce that reached the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Solution {
    pub nonce: u32,
    /// The difficulty the nonce's hash achieves: at least the target.
    pub achieved: u64,
    /// Hashes computed by all threads in this search.
    pub hashes: u64,
}

/// A hashrate measured with the mining loop itself.
#[derive(Debug, Clone, Copy)]
pub struct Rate {
    pub hashes: u64,
    /// The longest thread's measured time.
    pub seconds: f64,
    /// The sum of each thread's own rate.
    pub hashes_per_second: f64,
}

struct ThreadRun {
    hashes: u64,
    elapsed: Duration,
}

struct Search {
    found: Option<(u32, u64)>,
    runs: Vec<ThreadRun>,
}

/// The solver: a mode, a thread count and the memory of the last seed it was asked for.
pub struct Solver {
    mode: SolveMode,
    threads: usize,
    engine: Option<Engine>,
}

impl Solver {
    pub fn new(mode: SolveMode, threads: usize) -> Result<Self, String> {
        if threads == 0 || threads > MAX_THREADS {
            return Err(format!("the thread count must be 1 to {MAX_THREADS}, not {threads}"));
        }
        Ok(Self { mode, threads, engine: None })
    }

    pub fn mode(&self) -> SolveMode {
        self.mode
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Builds the cache (and, in fast mode, the dataset) for `key`, unless it is the one already built. Returns the time a build
    /// took.
    pub fn prepare(&mut self, key: &[u8]) -> Result<Option<Duration>, String> {
        if self.engine.as_ref().is_some_and(|e| e.key == key) {
            return Ok(None);
        }
        // The old seed's memory goes first: two datasets are never held at once.
        self.engine = None;
        let started = Instant::now();
        self.engine = Some(Engine::build(self.mode, self.threads, key)?);
        Ok(Some(started.elapsed()))
    }

    fn engine(&mut self, key: &[u8]) -> Result<&Engine, String> {
        self.prepare(key)?;
        self.engine.as_ref().ok_or_else(|| "no RandomX engine".to_string())
    }

    /// Thread `t` of `n` tries `start + t`, `start + t + n`, ... up to `u32::MAX`, until any thread reaches `target`, its own
    /// `limit` has passed, or its nonces are used up.
    fn search(
        &mut self,
        data: &MoneroPowData,
        target: Option<u64>,
        start: u32,
        limit: Option<Duration>,
        cancel: Option<&AtomicBool>,
    ) -> Result<Search, String> {
        let threads = self.threads;
        let engine = self.engine(data.randomx_key())?;
        let stop = AtomicBool::new(false);
        let found: Mutex<Option<(u32, u64)>> = Mutex::new(None);
        let ready = Barrier::new(threads);
        let (stop_ref, found_ref, ready_ref) = (&stop, &found, &ready);
        let runs = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..threads)
                .map(|t| {
                    let mut data = data.clone();
                    scope.spawn(move || -> Result<ThreadRun, String> {
                        let vm = engine.vm();
                        if vm.is_err() {
                            stop_ref.store(true, Ordering::Relaxed);
                        }
                        // Every thread reaches the barrier, so the time measured holds no VM's creation.
                        ready_ref.wait();
                        let vm = vm?;
                        let began = Instant::now();
                        let mut hashes = 0u64;
                        let mut nonce = u64::from(start) + t as u64;
                        while !stop_ref.load(Ordering::Relaxed)
                            && !cancel.is_some_and(|c| c.load(Ordering::Relaxed))
                            && limit.is_none_or(|l| began.elapsed() < l)
                        {
                            let Ok(candidate) = u32::try_from(nonce) else {
                                break;
                            };
                            data.header.nonce = candidate;
                            let achieved = vm
                                .calculate_hash(&data.to_blockhashing_blob())
                                .map_err(|e| e.to_string())
                                .and_then(|h| Difficulty::little_endian_difficulty(&h).map_err(|e| e.to_string()))
                                .inspect_err(|_| stop_ref.store(true, Ordering::Relaxed))?
                                .as_u64();
                            hashes += 1;
                            if target.is_some_and(|target| achieved >= target) {
                                found_ref.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert((candidate, achieved));
                                stop_ref.store(true, Ordering::Relaxed);
                            }
                            nonce += threads as u64;
                        }
                        Ok(ThreadRun { hashes, elapsed: began.elapsed() })
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().map_err(|_| "a solver thread panicked".to_string())?)
                .collect::<Result<Vec<_>, String>>()
        })?;
        Ok(Search { found: found.into_inner().unwrap_or_else(|e| e.into_inner()), runs })
    }

    /// The first nonce found from `start` whose hash reaches `target`; it is written into `data`'s Monero header. With one thread
    /// it is the lowest such nonce; with more, whichever a thread reaches first.
    pub fn solve(&mut self, data: &mut MoneroPowData, target: u64, start: u32) -> Result<Solution, String> {
        self.solve_until(data, target, start, None)?.ok_or_else(|| "the search was cancelled".to_string())
    }

    /// As [`Solver::solve`], but `None` as soon as `cancel` is set and no nonce was found: the work is no longer wanted (DW-1393).
    pub fn solve_until(
        &mut self,
        data: &mut MoneroPowData,
        target: u64,
        start: u32,
        cancel: Option<&AtomicBool>,
    ) -> Result<Option<Solution>, String> {
        let search = self.search(data, Some(target), start, None, cancel)?;
        if search.found.is_none() && cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Ok(None);
        }
        let hashes = search.runs.iter().map(|r| r.hashes).sum();
        let (nonce, achieved) = search.found.ok_or_else(|| {
            format!("no nonce from {start} to {} reaches difficulty {target} ({hashes} hashes): ask for a new template", u32::MAX)
        })?;
        data.header.nonce = nonce;
        Ok(Some(Solution { nonce, achieved, hashes }))
    }

    /// The hashrate of the mining loop over `data` for `duration`. The memory is built first and is not timed.
    pub fn hashrate(&mut self, data: &MoneroPowData, duration: Duration) -> Result<Rate, String> {
        let search = self.search(data, None, 0, Some(duration), None)?;
        Ok(Rate {
            hashes: search.runs.iter().map(|r| r.hashes).sum(),
            seconds: search.runs.iter().map(|r| r.elapsed.as_secs_f64()).fold(0.0, f64::max),
            hashes_per_second: search.runs.iter().map(|r| r.hashes as f64 / r.elapsed.as_secs_f64()).sum(),
        })
    }

    /// The RandomX hash of `data` as it stands: light and fast mode must give the same bytes.
    pub fn hash_of(&mut self, data: &MoneroPowData) -> Result<Vec<u8>, String> {
        self.engine(data.randomx_key())?.vm()?.calculate_hash(&data.to_blockhashing_blob()).map_err(|e| e.to_string())
    }
}

/// Which proof of work the miner makes.
pub enum Work<'a> {
    /// No hashing: right only where the target difficulty is 1, because any hash reaches it.
    NoHashing,
    /// Solve with `solver` until a hash reaches `difficulty`.
    RandomX { solver: &'a mut Solver, difficulty: u64 },
}

/// A block's proof of work and the Monero block that carries its tag.
pub struct MinedPow {
    pub pow_data: Vec<u8>,
    pub monero_block: MoneroBlock,
    /// `None` on the no-hashing path.
    pub solution: Option<Solution>,
}

/// The proof of work for a template whose merge-mining hash is `mm_hash`, at `height`, by the path `work` names. A solved nonce is
/// in both the proof of work and the returned Monero block.
pub fn mine_pow(
    rules: &BaseNodeConsensusManager,
    height: u64,
    mm_hash: [u8; 32],
    template: MoneroTemplate,
    work: Work<'_>,
) -> Result<MinedPow, String> {
    mine_pow_until(rules, height, mm_hash, template, work, None)?.ok_or_else(|| "the search was cancelled".to_string())
}

/// As [`mine_pow`], but `None` when `cancel` was set before a nonce was found.
pub fn mine_pow_until(
    rules: &BaseNodeConsensusManager,
    height: u64,
    mm_hash: [u8; 32],
    template: MoneroTemplate,
    work: Work<'_>,
    cancel: Option<&AtomicBool>,
) -> Result<Option<MinedPow>, String> {
    let (mut data, mut monero_block) = build_pow_data(rules, height, mm_hash, template)?;
    let solution = match work {
        Work::NoHashing => None,
        Work::RandomX { solver, difficulty } => {
            let Some(solution) = solver.solve_until(&mut data, difficulty, 0, cancel)? else {
                return Ok(None);
            };
            monero_block.header.nonce = solution.nonce;
            Some(solution)
        },
    };
    Ok(Some(MinedPow { pow_data: encode_pow_data(&data)?, monero_block, solution }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tari_common::configuration::Network;
    use tari_core::chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver};
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::{
        consensus::{ConsensusConstantsBuilder, consensus_constants::PowAlgorithmConstants},
        tari_proof_of_work::{PowAlgorithm, PowError},
    };

    use super::*;
    use crate::grpc::agc_blocks::{ProtoCoinbase, submit, template};

    const NET: Network = Network::LocalNet;
    /// The target of every block here (`min == max`, so the retarget cannot move it). About `D` light-mode hashes a block.
    const D: u64 = 100;
    /// The low target the refused block is solved to.
    const LOW: u64 = 2;

    fn rules_at(difficulty: u64) -> BaseNodeConsensusManager {
        let constants = ConsensusConstantsBuilder::new(NET)
            .clear_proof_of_work()
            .add_proof_of_work(PowAlgorithm::RandomXM, PowAlgorithmConstants {
                min_difficulty: Difficulty::from_u64(difficulty).unwrap(),
                max_difficulty: Difficulty::from_u64(difficulty).unwrap(),
                target_time: 60,
            })
            .build();
        BaseNodeConsensusManager::builder(NET).add_consensus_constants(constants).build().unwrap()
    }

    /// The node's own template for height `n`, given the proof of work `pow(height, merge-mining hash)` returns and submitted to
    /// the node. A closure, so that this file names none of the node's block types (the reachability guards, D-852).
    async fn mine_and_submit(
        driver: &Arc<dyn ChainModelDriver>,
        n: u8,
        pow: impl FnOnce(u64, [u8; 32]) -> Vec<u8>,
    ) -> Result<minotari_app_grpc::tari_rpc::AgcSubmitResponse, tonic::Status> {
        let mut pk = vec![0u8; 32];
        pk[31] = n;
        let answer = template(Some(driver.clone()), ProtoCoinbase { pk, tag_field: vec![n; 32] }).await.expect("template");
        let block = answer.block.expect("block");
        let height = block.header.as_ref().unwrap().height;
        assert_eq!(height, driver.tip().unwrap().unwrap().height + 1);
        let mm = crate::merge_mining_hash_of(&block, NET).expect("merge-mining hash");
        let pow_data = pow(height, mm);
        submit(Some(driver.clone()), crate::with_pow_data(block, pow_data).expect("with pow")).await
    }

    /// ⭐ Story 19.11's criterion. A real node (`SubmitAgcBlock`'s handler over the chain-model host on LMDB: the real engine, its
    /// real apply of the block's bytes and its real RandomX check, no double of the proof of work) whose target is `D`: a block solved only to a lower target is refused
    /// `AchievedDifficultyTooLow` and changes nothing, then three blocks the miner solves to `D` are applied one after another.
    /// Light mode, 2 threads: 256 MiB for the solver and 256 MiB for the node; about 300 to 400 hashes.
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_11_three_blocks_mined_above_difficulty_one_are_accepted_and_one_below_the_target_is_refused() {
        let rules = rules_at(D);
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(
            NET,
            rules.clone(),
            dir.path(),
            LMDBConfig::default(),
            tari_core::proof_of_work::randomx_factory::RandomXFactory::default(),
        )
        .unwrap();
        ChainModelDriver::apply_genesis(&host).unwrap();
        let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
        let mut solver = Solver::new(SolveMode::Light, 2).unwrap();

        // The refused block first. Solved to `LOW`; a hash that happens to reach `D` as well is passed over (1 in 50).
        let mut low = None;
        let status = mine_and_submit(&driver, 1, |height, mm| {
            let (mut data, _) = build_pow_data(&rules, height, mm, MoneroTemplate::canned().unwrap()).unwrap();
            let mut start = 0;
            loop {
                let s = solver.solve(&mut data, LOW, start).expect("a low solution");
                if s.achieved < D {
                    low = Some(s);
                    break;
                }
                start = s.nonce + 1;
            }
            encode_pow_data(&data).unwrap()
        })
        .await
        .expect_err("a block below the target");
        let low = low.expect("solved");
        assert!(low.achieved >= LOW && low.achieved < D, "{low:?}");
        assert_eq!(status.code(), tonic::Code::InvalidArgument, "the block's fault, not the node's: {status:?}");
        // The named error, with both numbers: the node measures what the solver measured, against `D`.
        let named = PowError::AchievedDifficultyTooLow {
            achieved: Difficulty::from_u64(low.achieved).unwrap(),
            target: Difficulty::from_u64(D).unwrap(),
        }
        .to_string();
        assert!(status.message().contains(&named), "want `{named}`, got `{}`", status.message());
        assert_eq!(driver.tip().unwrap().unwrap().height, 0, "a refused block changes nothing");

        for n in 1..=3u8 {
            let applied = mine_and_submit(&driver, n, |height, mm| {
                let mined = mine_pow(&rules, height, mm, MoneroTemplate::canned().unwrap(), Work::RandomX {
                    solver: &mut solver,
                    difficulty: D,
                })
                .expect("mined");
                let solution = mined.solution.expect("a solved block");
                assert!(solution.achieved >= D, "{solution:?}");
                assert!(solution.hashes >= 1);
                assert_eq!(mined.monero_block.header.nonce, solution.nonce, "the Monero block carries the solved nonce");
                mined.pow_data
            })
            .await
            .expect("the node accepts the block");
            assert_eq!(applied.height, u64::from(n));
            let tip = driver.tip().unwrap().unwrap();
            assert_eq!((tip.height, tip.hash.to_vec()), (applied.height, applied.block_hash));
        }
    }

    /// The loop ends by name when the 4-byte nonce is used up, and a thread count of 0 is refused.
    #[test]
    fn story_19_11_a_used_up_nonce_space_is_an_error_and_not_a_wrap() {
        let rules = rules_at(D);
        let (mut data, _) = build_pow_data(&rules, 1, [7u8; 32], MoneroTemplate::canned().unwrap()).unwrap();
        let before = data.header.nonce;
        let mut solver = Solver::new(SolveMode::Light, 2).unwrap();
        let error = solver.solve(&mut data, u64::MAX, u32::MAX - 2).unwrap_err();
        assert!(error.contains("(3 hashes)"), "exactly the last three nonces were tried: {error}");
        assert_eq!(data.header.nonce, before);
        assert!(Solver::new(SolveMode::Light, 0).is_err());
        assert!(Solver::new(SolveMode::Light, MAX_THREADS + 1).is_err());
    }

    /// Fast mode's memory refusal names what it needs and what there is. No dataset is built: this test takes no memory.
    #[test]
    fn story_19_11_fast_mode_is_refused_by_name_when_memory_is_short() {
        let info = "MemTotal:       15000000 kB\nMemAvailable:    1048576 kB\nSwapFree: 0 kB\n";
        assert_eq!(mem_available(info), Some(1024 * MIB));
        assert_eq!(mem_available("MemTotal: 1 kB\n"), None);
        let need = fast_mode_bytes(4);
        let error = check_fast_memory(mem_available(info), 4).unwrap_err();
        assert!(error.contains("fast mode needs about 2476 MiB") && error.contains("only 1024 MiB"), "{error}");
        assert!(check_fast_memory(Some(need - 1), 4).is_err());
        assert!(check_fast_memory(Some(need), 4).is_ok());
        assert!(check_fast_memory(None, 4).is_ok());
    }
}
