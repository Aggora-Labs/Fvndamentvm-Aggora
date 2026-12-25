// Copyright 2026. The AggoraCoin Project
//
// Story 2.6: the block-width consensus state (D-25, D-30, D-31, D-34) — the short (100-block) and long-term
// (525,600-block at 60 s) windows `reference/phase1-math`'s `effective_median`/`clamp_long_term_weight`/
// `width_penalty` need. Kept per height exactly the way `roots.rs` keeps the root-history window: a height is
// written once, by the block that reaches it, and never overwritten, so a reorg is simply forgetting heights
// above the rollback target — no undo log is needed, unlike the note tree.
//
// **The genesis prefill (D-30 item 1: "both windows prefilled with 300,000-byte entries at genesis")** is
// represented implicitly rather than by writing 525,600 real rows: any height at or before genesis (0, and
// everything "before" the first committed height) reads as `phase1_math::MEDIAN_FLOOR_BYTES`. A window that
// spans back past height 1 is padded with that phantom value rather than shrinking, which is exactly "both
// windows already full of floor-width entries before the first real block" — without spending a single byte
// of storage recording it. `docs/design.md` I-10: a majority miner cannot reach the size ceiling on day one,
// because the long-term median starts already `MEDIAN_FLOOR_BYTES`, not zero.
//
// ⛔ **Live wiring into `BlockchainBackend`/`ConsensusManager` is a follow-up**, the same "Task 3" this
// module's sibling (`kv.rs`) already names for the note/root/nullifier engine: nothing here is yet called
// from real block acceptance. This module is additive and fully tested standalone (Story 2.5's own pattern).
use serde::{Deserialize, Serialize};

#[cfg(any(test, feature = "fault-injection"))]
use crate::chain_storage::kv::ChainStateLmdb;
use crate::chain_storage::kv::{KvOp, KvStore, MemKvStore, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum BlockWidthError {
    #[error("push({got}) is not sequential after the current tip ({expected})")]
    NonSequentialHeight { expected: u64, got: u64 },
    #[error("the tip height is already u64::MAX; there is no next height to push a width at")]
    HeightOverflow,
    #[error("rollback_to called before any width was ever pushed")]
    NoHistory,
    #[error("rollback_to({0}) is at or after the current tip; that is not a rollback")]
    CannotRollForward(u64),
    #[error("no width recorded for height {0}, but it is at or below the tip ({1}): a bug, not a gap")]
    MissingEntry(u64, u64),
    #[error("a width of {0} is past what a window holds (2^32 - 1); the ceiling is 2^29")]
    WidthOutOfRange(u128),
    #[error("storage error: {0}")]
    Store(#[from] StoreError),
    #[error("(de)serialisation error: {0}")]
    Serde(String),
    /// The order-statistic structure was asked to remove a value it does not hold: the windows and the store disagree.
    #[error("the width window holds no entry of {0} to remove: the in-memory window and the store have diverged")]
    ValueNotInWindow(u32),
    /// A rank at or past the number of values held.
    #[error("rank {rank} is out of range for a window of {total} values")]
    RankOutOfRange { rank: u64, total: u64 },
    /// A median of nothing.
    #[error("the median of an empty width window is undefined")]
    EmptyWindow,
    /// The trie broke its own invariant (see `OrderStat`): `kth` was asked for a rank that the counts below a node say it
    /// holds, and the child that should hold it is missing or too small. A silently wrong median is a fork, so it is an
    /// error and never an answer.
    #[error("the width window's trie is inconsistent: {0}")]
    InconsistentTrie(&'static str),
    /// More trie nodes than a `u32` index can name: a window of 525,600 values never gets near it.
    #[error("the width window's trie outgrew its u32 node index")]
    TrieFull,
    /// Story 4.8 (T7, D-822 Q-1 condition 4): the width database carries the LocalNet width-preset sentinel, and this build or run does not
    /// have the preset on (or has it on with a different prefill). Never read as a plain chain.
    #[error("this width database was written under the LocalNet width preset (a prefilled chain, for transport and verify measurements only), and this node is not running that preset; refusing to open it as a plain chain")]
    PresetDatabaseOpenedPlain,
    /// The other direction: the preset is on but the database holds a plain chain's history (or a plain genesis).
    #[error("the LocalNet width preset is on, but this width database holds a plain chain ({0}); a plain chain is never reinterpreted under a prefill")]
    PlainDatabaseOpenedUnderPreset(String),
}

// ---- Story 4.8 (T7, D-822 Q-1): the LocalNet-only width preset -------------------------------------------------------------------------
//
// MEASUREMENT TOOLING for a transport and verify question, NOT a way to pass the width rule. Every figure measured under it is labelled
// "prefilled chain; transport and verify only; the width rule was not exercised" and never "a young mainnet". It changes no `phase1_math`
// code, no `docs/mechanisms.md` §2 constant, no MainNet or TestNet behaviour and no consensus byte of any network that does not run it: the
// rule is the same rule, `max_block_bytes(M) = min(2M, ceiling)`; only the value both windows are prefilled with at height 0 differs.
//
// Armed only when ALL of: the Cargo feature `localnet-width-preset` is compiled in (it is in no default or workspace feature set and in no
// release profile), the environment variable `AGC_LOCALNET_WIDTH_PRESET=1` is set (so `--all-features` or feature unification changes nothing
// by itself), and the network is LocalNet (a feature build on any other network refuses to start, before a database opens:
// `check_width_preset_network`, called by `agc_selector::check_start_network`).

/// The environment variable that arms the preset in a build that carries the feature. Compiled only under the feature, so a default binary does not
/// even name it.
#[cfg(feature = "localnet-width-preset")]
pub const WIDTH_PRESET_ENV: &str = "AGC_LOCALNET_WIDTH_PRESET";

/// The marker string compiled ONLY under `localnet-width-preset` (CI greps the release binaries for it, with a positive control: a width preset has
/// no seed to grep for). It is part of the sentinel's value too, so it cannot be optimised out of a feature build.
#[cfg(feature = "localnet-width-preset")]
pub const LOCALNET_WIDTH_PRESET_MARKER: &str = "AGC-LOCALNET-WIDTH-PRESET-v1-NOT-FOR-RELEASE";

/// **The one prefill the preset uses: 20,971,520 B (20 MiB), for every height at or before 0, in both windows.**
///
/// Derivation: a 1B-wallet-load block is 386 payments/s x 60 s = 23,148 payments x 778 B (`transaction_wire_bytes`, one input; the payment is 751 B since Story 24.7a, which makes the block 17,384,148 B, still under this prefill) = 18,009,144 B of
/// payments, plus the coinbase and header (a few hundred bytes); the spec's loads table. With both windows full of `P`, `Ml = Ms = P`, so
/// `M = max(FLOOR, min(max(P, P), SURGE_FACTOR P)) = P` (at any factor) and a block may weigh up to `min(2P, BLOCK_CEILING_BYTES)`. We want `M >= 18.1 MB`, so a 1B block pays
/// NO width penalty (nothing in the figures then depends on the penalty), and a cap well above one such block: `P = 20 MiB` gives
/// `M = 20,971,520 >= 18.1 MB` and `2P = 41.9 MB`, which the ceiling caps at 33,554,432 B (2^25). It is NOT `ceiling / 2` (16,777,216 B), which is
/// below one 1B block and would charge a width penalty. (For comparison the plain young-chain value is `MEDIAN_FLOOR_BYTES` = 27,230 B, whose first
/// maximum is 54,460 B; the surge-reached maximum is `2 x 3 x floor` = 163,380 B (544,600 B at the factor 10 before Story 17.28, the figure the spec of
/// Story 4.8 quotes).) 20 MiB is far inside `MAX_WIDTH_VALUE`.
pub const LOCALNET_WIDTH_PRESET_PREFILL: u128 = 20 * 1024 * 1024;

/// The 1-byte meta key of the sentinel row, distinct from every 8-byte height key and from the tip's `0xFF`.
const META_PRESET: [u8; 1] = [0xFE];

/// The prefill a build and an environment give: the preset's when (and only when) the feature is compiled in AND `env` is `1`, else the floor.
/// A pure function so a test can check each combination without touching the process environment.
pub fn width_prefill_for(feature_compiled: bool, env: Option<&str>) -> u128 {
    if feature_compiled && env == Some("1") {
        LOCALNET_WIDTH_PRESET_PREFILL
    } else {
        phase1_math::MEDIAN_FLOOR_BYTES
    }
}

/// **The prefill this process uses, read once** (named in this one place; every public constructor below takes it through here, the audit replays
/// included). Without the feature it is the floor, always, and no environment variable is read.
pub fn active_prefill() -> u128 {
    #[cfg(feature = "localnet-width-preset")]
    {
        static ACTIVE: std::sync::OnceLock<u128> = std::sync::OnceLock::new();
        *ACTIVE.get_or_init(|| width_prefill_for(true, std::env::var(WIDTH_PRESET_ENV).ok().as_deref()))
    }
    #[cfg(not(feature = "localnet-width-preset"))]
    {
        phase1_math::MEDIAN_FLOOR_BYTES
    }
}

/// **Condition 2: a build that carries the feature is refused on any network but LocalNet**, whatever the environment says, and BEFORE any database
/// opens (called from `agc_selector::check_start_network`). `feature_compiled` is passed so the rule is testable in a build without the feature.
/// The message names the marker only in a build that carries it (a default binary must not contain the marker string).
pub fn check_width_preset_network(feature_compiled: bool, network: tari_common::configuration::Network) -> Result<(), String> {
    if feature_compiled && network != tari_common::configuration::Network::LocalNet {
        #[cfg(feature = "localnet-width-preset")]
        let marker = LOCALNET_WIDTH_PRESET_MARKER;
        #[cfg(not(feature = "localnet-width-preset"))]
        let marker = "";
        return Err(format!(
            "this build carries the localnet-width-preset feature ({marker}), which is honoured on LocalNet alone; refusing to start on {network:?}"
        ));
    }
    Ok(())
}

/// The sentinel row's value for a prefill: the prefill's 16 bytes, and under the feature the marker too.
fn sentinel_value(prefill: u128) -> Vec<u8> {
    #[allow(unused_mut)]
    let mut v = prefill.to_be_bytes().to_vec();
    #[cfg(feature = "localnet-width-preset")]
    v.extend_from_slice(LOCALNET_WIDTH_PRESET_MARKER.as_bytes());
    v
}

/// **Condition 4, the rule, pure:** a database that carries the sentinel is opened only by a run whose prefill is the one the sentinel records; a
/// preset run never opens a plain database that holds history. `has_history` is "the tip pointer exists".
fn check_sentinel(prefill: u128, sentinel: Option<&[u8]>, has_history: bool) -> Result<(), BlockWidthError> {
    let preset_on = prefill != phase1_math::MEDIAN_FLOOR_BYTES;
    match (sentinel, preset_on) {
        (Some(_), false) => Err(BlockWidthError::PresetDatabaseOpenedPlain),
        (Some(found), true) if found != sentinel_value(prefill).as_slice() => Err(BlockWidthError::PresetDatabaseOpenedPlain),
        (None, true) if has_history => {
            Err(BlockWidthError::PlainDatabaseOpenedUnderPreset("it has a tip pointer and no preset sentinel".into()))
        },
        _ => Ok(()),
    }
}

fn height_key(h: u64) -> [u8; 8] {
    h.to_be_bytes()
}

/// A 1-byte key, distinct from every real 8-byte height key: the current tip, so a reopened store (a node
/// restart) restores it instead of starting `None` (which would wrongly treat every already-committed height
/// as absent).
const META_TIP_HEIGHT: [u8; 1] = [0xFF];

fn ser<T: Serialize>(v: &T) -> Result<Vec<u8>, BlockWidthError> {
    bincode::serialize(v).map_err(|e| BlockWidthError::Serde(e.to_string()))
}

fn de<T: for<'a> Deserialize<'a>>(b: &[u8]) -> Result<T, BlockWidthError> {
    bincode::deserialize(b).map_err(|e| BlockWidthError::Serde(e.to_string()))
}

/// One height's recorded widths: the raw block weight (what the short window tracks) and the already-clamped
/// long-term weight (`phase1_math::clamp_long_term_weight`, computed once at push time against the long-term
/// median as it stood immediately before this height — never recomputed later, since the clamp is itself a
/// function of history that would otherwise have to be replayed from genesis on every read).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Entry {
    raw: u128,
    long_term: u128,
}

/// The widest value either window can hold: the order-statistic structure below keys on the value's 32 bits. A raw width
/// is bounded by `BLOCK_CEILING_BYTES` (2^29) and a clamped long-term weight by 1.7 times a median that is itself
/// bounded by it, so no honest value comes near; a value past this is a caller bug and is refused by name.
pub const MAX_WIDTH_VALUE: u128 = u32::MAX as u128;

/// **DW-71: an order-statistic multiset of `u32` values** (a sparse binary trie of counts): `insert`, `remove` and
/// `kth` each walk 32 nodes, whatever the window's length. This is what makes the width windows incremental: a block
/// adds one value and removes the one that left the window, and the median is read by rank, so **per-block work is
/// bounded by the block, never by the window** (I-10, D-26: a miner sustaining wide blocks cannot make every honest node
/// re-read 525,600 heights).
///
/// **The invariant every method assumes and nothing else states** (D-55): for every node below the root, `count` is the
/// number of values stored beneath it, and for every node *with* children `count == left.count + right.count` (a node with
/// a zero-count child has no such child: `remove` unlinks it). `total` equals the sum of the root's two children's counts.
/// `kth` descends on exactly this, and **checks it at every step**: a trie that violates it would otherwise answer with a
/// wrong rank, and this structure computes `M`, which feeds `max_block_bytes`, the width penalty and the coinbase amount.
///
/// It computes exactly what `phase1_math::monero_median` computes over the same multiset (a property test holds it to
/// the naive form on random and adversarial sequences, across rollbacks): the integer is the consensus rule, so this
/// changes how the median is *found*, never what it *is*.
#[derive(Debug, Clone)]
struct OrderStat {
    /// Node 0 is the root and is never a child, so `0` doubles as "no child".
    nodes: Vec<TrieNode>,
    free: Vec<u32>,
    total: u64,
}

#[derive(Debug, Clone, Copy, Default)]
struct TrieNode {
    child: [u32; 2],
    count: u64,
}

impl OrderStat {
    fn new() -> Self {
        OrderStat { nodes: vec![TrieNode::default()], free: Vec::new(), total: 0 }
    }

    fn alloc(&mut self) -> Result<u32, BlockWidthError> {
        match self.free.pop() {
            Some(i) => {
                self.nodes[i as usize] = TrieNode::default();
                Ok(i)
            },
            None => {
                self.nodes.push(TrieNode::default());
                u32::try_from(self.nodes.len() - 1).map_err(|_| BlockWidthError::TrieFull)
            },
        }
    }

    /// `total` is the one live counter: `kth` bounds its rank by it and `monero_median` takes `n` from it. (Node 0, the
    /// root, once kept a second count of the same thing that nothing read: two authorities over one number, D-38. It is
    /// gone; a node's `count` is meaningful only for the nodes below the root.)
    fn insert(&mut self, v: u32) -> Result<(), BlockWidthError> {
        self.insert_times(v, 1)
    }

    /// `times` inserts of `v` in one walk. The genesis prefill is half a million equal entries (Story 26.10: the manifest opens a chain).
    fn insert_times(&mut self, v: u32, times: u64) -> Result<(), BlockWidthError> {
        if times == 0 {
            return Ok(());
        }
        let mut node = 0usize;
        for bit in (0..32).rev() {
            let b = ((v >> bit) & 1) as usize;
            let mut next = self.nodes[node].child[b];
            if next == 0 {
                next = self.alloc()?;
                self.nodes[node].child[b] = next;
            }
            node = next as usize;
            self.nodes[node].count += times;
        }
        self.total += times;
        Ok(())
    }

    /// Removes one occurrence of `v`, or refuses by name if `v` is not there (nothing is changed then: the check walks the
    /// whole path before the first decrement). Consensus code returns an error; it does not abort the process.
    fn remove(&mut self, v: u32) -> Result<(), BlockWidthError> {
        let mut path: Vec<(usize, usize)> = Vec::with_capacity(32);
        let mut node = 0usize;
        for bit in (0..32).rev() {
            let b = ((v >> bit) & 1) as usize;
            let next = self.nodes[node].child[b];
            if next == 0 || self.nodes[next as usize].count == 0 {
                return Err(BlockWidthError::ValueNotInWindow(v));
            }
            path.push((node, b));
            node = next as usize;
        }
        for (parent, b) in path {
            let child = self.nodes[parent].child[b] as usize;
            self.nodes[child].count -= 1;
            if self.nodes[child].count == 0 {
                self.nodes[parent].child[b] = 0;
                self.free.push(u32::try_from(child).map_err(|_| BlockWidthError::TrieFull)?);
            }
        }
        self.total -= 1;
        Ok(())
    }

    /// The `k`-th smallest (0-based) value, or `RankOutOfRange` if `k` is not below `total`.
    fn kth(&self, mut k: u64) -> Result<u32, BlockWidthError> {
        if k >= self.total {
            return Err(BlockWidthError::RankOutOfRange { rank: k, total: self.total });
        }
        let mut node = 0usize;
        let mut value = 0u32;
        for bit in (0..32).rev() {
            let left = self.nodes[node].child[0];
            let left_count = if left == 0 { 0 } else { self.nodes[left as usize].count };
            if k < left_count {
                node = left as usize;
            } else {
                k -= left_count;
                value |= 1 << bit;
                let right = self.nodes[node].child[1];
                // The invariant, checked where it is used: the rank must fit under the child it descends into.
                let right_count = if right == 0 { 0 } else { self.nodes[right as usize].count };
                if k >= right_count {
                    return Err(BlockWidthError::InconsistentTrie(
                        "a rank below a node is larger than the values its children hold",
                    ));
                }
                node = right as usize;
            }
        }
        Ok(value)
    }

    /// `phase1_math::monero_median` of the multiset: the middle value for an odd count, the floor of the mean of the two
    /// middle values for an even one.
    fn monero_median(&self) -> Result<u128, BlockWidthError> {
        let n = self.total;
        if n == 0 {
            return Err(BlockWidthError::EmptyWindow);
        }
        if n % 2 == 1 {
            Ok(u128::from(self.kth(n / 2)?))
        } else {
            Ok((u128::from(self.kth(n / 2 - 1)?) + u128::from(self.kth(n / 2)?)) / 2)
        }
    }
}

/// One value entering or leaving a window, collected before anything is written so that a store failure cannot leave the
/// in-memory structure ahead of the store.
#[derive(Debug, Clone, Copy)]
struct Swap {
    out_short: u32,
    in_short: u32,
    out_long: u32,
    in_long: u32,
}

impl Swap {
    /// Inserts before removing, so the only step that can fail (a value the window does not hold) comes last. An error
    /// here means the in-memory windows and the store have diverged: the owner discards its staging and reloads from the
    /// store (`AgcChainState` does), it does not carry on.
    fn apply(&self, short: &mut OrderStat, long: &mut OrderStat) -> Result<(), BlockWidthError> {
        short.insert(self.in_short)?;
        short.remove(self.out_short)?;
        long.insert(self.in_long)?;
        long.remove(self.out_long)
    }
}

pub struct BlockWidthWindows {
    store: Box<dyn KvStore>,
    tip_height: Option<u64>,
    /// The short window: the last `SHORT_WINDOW_BLOCKS` raw widths ending at the tip (genesis-prefilled).
    short: OrderStat,
    /// The long-term window: the last `LONG_WINDOW_BLOCKS` clamped long-term weights ending at the tip (prefilled).
    long: OrderStat,
    /// **The one prefill (Story 4.8 T7): the width every height at or before 0 reads as, in both windows.** `MEDIAN_FLOOR_BYTES` on every chain
    /// but a LocalNet preset one. Every read of "the genesis width" below goes through it.
    prefill: u128,
}

impl BlockWidthWindows {
    fn open(store: Box<dyn KvStore>, prefill: u128) -> Result<Self, BlockWidthError> {
        let tip_height = match store.get(&META_TIP_HEIGHT)? {
            Some(b) => Some(u64::from_be_bytes(
                b.try_into()
                    .map_err(|_| StoreError::Backend("tip height meta was not 8 bytes".into()))?,
            )),
            None => None,
        };
        // Condition 4: the sentinel is checked on EVERY open (a build without the feature refuses a database that carries it).
        check_sentinel(prefill, store.get(&META_PRESET)?.as_deref(), tip_height.is_some())?;
        let mut w = BlockWidthWindows { store, tip_height, short: OrderStat::new(), long: OrderStat::new(), prefill };
        // The one O(window) read, at start-up: nothing a block can reach.
        w.rebuild()?;
        Ok(w)
    }

    /// Fills both windows from the store as of the tip.
    fn rebuild(&mut self) -> Result<(), BlockWidthError> {
        let tip = self.tip_height.unwrap_or(0);
        let mut short = OrderStat::new();
        let mut long = OrderStat::new();
        // The heights at and below 0 all read the prefill.
        let floor = |window: u64| u64::try_from((1 - window_start(tip, window)).clamp(0, i128::from(window))).unwrap_or(window);
        short.insert_times(narrow(self.prefill)?, floor(phase1_math::SHORT_WINDOW_BLOCKS))?;
        for h in window_start(tip, phase1_math::SHORT_WINDOW_BLOCKS).max(1)..=i128::from(tip) {
            short.insert(narrow(self.entry_or_floor(h)?.raw)?)?;
        }
        long.insert_times(narrow(self.prefill)?, floor(phase1_math::LONG_WINDOW_BLOCKS))?;
        for h in window_start(tip, phase1_math::LONG_WINDOW_BLOCKS).max(1)..=i128::from(tip) {
            long.insert(narrow(self.entry_or_floor(h)?.long_term)?)?;
        }
        self.short = short;
        self.long = long;
        Ok(())
    }

    pub fn in_memory() -> Self {
        Self::in_memory_with_prefill(active_prefill())
    }

    /// An in-memory window with an explicit prefill (the audit replays use `in_memory`, which is this with the process's prefill).
    pub fn in_memory_with_prefill(prefill: u128) -> Self {
        Self::open(Box::new(MemKvStore::new()), prefill).expect("a fresh in-memory store has no meta key to fail parsing")
    }

    /// The windows over any store: Story 2.6b hands this a *staged* table, so its writes persist only when the caller
    /// commits the whole block's batch.
    pub fn from_store(store: Box<dyn KvStore>) -> Result<Self, BlockWidthError> {
        Self::open(store, active_prefill())
    }

    /// `from_store` with an explicit prefill (tests; the preset's value is `LOCALNET_WIDTH_PRESET_PREFILL`).
    pub fn from_store_with_prefill(store: Box<dyn KvStore>, prefill: u128) -> Result<Self, BlockWidthError> {
        Self::open(store, prefill)
    }

    /// The prefill this window was opened with: what height 0 holds (the genesis chain record's `block_bytes` must equal it).
    pub fn prefill(&self) -> u128 {
        self.prefill
    }

    /// Writes the sentinel row (once, in the genesis batch) when this window runs a preset prefill; a no-op on a plain chain. Staged like any
    /// other write of the genesis, so it persists with it and never without it.
    pub fn stage_preset_sentinel(&mut self) -> Result<(), BlockWidthError> {
        if self.prefill != phase1_math::MEDIAN_FLOOR_BYTES && self.store.get(&META_PRESET)?.is_none() {
            self.store.put(&META_PRESET, &sentinel_value(self.prefill))?;
        }
        Ok(())
    }

    /// Reopens (or opens fresh) the windows over `env`'s `block_widths` table, restoring `tip_height` if the
    /// table already held history — the case a node restart hits.
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_lmdb_env(env: &ChainStateLmdb) -> Result<Self, BlockWidthError> {
        Self::open(Box::new(env.block_widths.clone()), active_prefill())
    }

    pub fn tip_height(&self) -> Option<u64> {
        self.tip_height
    }

    fn entry_at(&self, height: u64) -> Result<Entry, BlockWidthError> {
        if height == 0 {
            return Ok(Entry { raw: self.prefill, long_term: self.prefill });
        }
        match self.store.get(&height_key(height))? {
            Some(b) => de(&b),
            None => {
                let tip = self.tip_height.unwrap_or(0);
                if height <= tip {
                    Err(BlockWidthError::MissingEntry(height, tip))
                } else {
                    // Heights past the tip have not happened yet: this only occurs while computing the window
                    // for a still-open candidate block, which never asks past its own (uncommitted) height.
                    Ok(Entry { raw: self.prefill, long_term: self.prefill })
                }
            },
        }
    }

    /// The entry at a (possibly non-positive) height: heights at or before genesis read as `MEDIAN_FLOOR_BYTES`, the
    /// implicit prefill, never a shrunken window.
    fn entry_or_floor(&self, h: i128) -> Result<Entry, BlockWidthError> {
        if h <= 0 {
            Ok(Entry { raw: self.prefill, long_term: self.prefill })
        } else {
            self.entry_at(u64::try_from(h).expect("positive"))
        }
    }

    /// The raw block weight the window holds for `height`: `MEDIAN_FLOOR_BYTES` for height 0 (the implicit D-30 prefill), the
    /// recorded weight above it. How a test asserts the chain index and the windows name one weight per block.
    pub fn raw_width_at(&self, height: u64) -> Result<u128, BlockWidthError> {
        Ok(self.entry_at(height)?.raw)
    }

    /// The long-term median **Ml** as of the tip: floored at `MEDIAN_FLOOR_BYTES` (D-30). O(1) in the window length.
    pub fn long_term_median(&self) -> Result<u128, BlockWidthError> {
        Ok(phase1_math::MEDIAN_FLOOR_BYTES.max(self.long.monero_median()?))
    }

    pub fn short_median(&self) -> Result<u128, BlockWidthError> {
        self.short.monero_median()
    }

    /// **M**, the effective median, as of the current tip — what a candidate block at `tip + 1` must be
    /// validated against (never including that candidate's own width).
    pub fn effective_median(&self) -> Result<u128, BlockWidthError> {
        Ok(phase1_math::effective_median(self.long_term_median()?, self.short_median()?))
    }

    /// The maximum a block at `tip + 1` may weigh (D-25): `min(2M, BLOCK_CEILING_BYTES)`.
    pub fn max_block_bytes(&self) -> Result<u128, BlockWidthError> {
        Ok(phase1_math::max_block_bytes(self.effective_median()?))
    }

    /// D-34's width penalty a block of weight `w` (already checked `<= max_block_bytes()`) would burn from
    /// fees, given the current tip's effective median.
    pub fn width_penalty(&self, w: u128) -> Result<u128, BlockWidthError> {
        Ok(phase1_math::width_penalty(w, self.effective_median()?))
    }

    /// Records `height`'s raw block width, deriving and storing its long-term-clamped counterpart from the
    /// long-term median **as it stood immediately before this height** (i.e. up to the current tip) — the same
    /// state `effective_median()` would have reported to whoever validated this block's width in the first
    /// place, so the clamp a reader later sees always matches the decision that was actually made.
    ///
    /// The new entry and the tip pointer are written in **one** `apply_batch`: a crash between two separate writes would
    /// leave the tip pointing at a height with no entry, and every later read would fail with `MissingEntry` forever
    /// (review finding, follow-up pass). **Per-block work is bounded by the block (DW-71):** one entry read for the value
    /// leaving each window, two inserts and two removes of 32 steps each, and a median read by rank.
    pub fn push(&mut self, height: u64, raw_width: u128) -> Result<(), BlockWidthError> {
        // Unlike `notes.rs`/`nullifiers.rs` (which don't care what the first height is, since they have no
        // notion of "everything before this is genesis"), this module's phantom prefill is anchored at height
        // 0: `window`/`entry_at` treat every height `<= 0` as the genesis floor, and nothing else. So the
        // first *real* push must be exactly height 1, or heights between 0 and the first push would be an
        // unrecorded (and un-phantom-filled) gap, not a genesis prefill.
        let expected = match self.tip_height {
            Some(tip) => tip.checked_add(1).ok_or(BlockWidthError::HeightOverflow)?,
            None => 1,
        };
        if height != expected {
            return Err(BlockWidthError::NonSequentialHeight { expected, got: height });
        }
        let ml = self.long_term_median()?;
        let long_term = phase1_math::clamp_long_term_weight(raw_width, ml);
        let swap = Swap {
            out_short: narrow(self.entry_or_floor(i128::from(height) - i128::from(phase1_math::SHORT_WINDOW_BLOCKS))?.raw)?,
            in_short: narrow(raw_width)?,
            out_long: narrow(
                self.entry_or_floor(i128::from(height) - i128::from(phase1_math::LONG_WINDOW_BLOCKS))?.long_term,
            )?,
            in_long: narrow(long_term)?,
        };
        let entry_key = height_key(height);
        let entry_bytes = ser(&Entry { raw: raw_width, long_term })?;
        let tip_bytes = height.to_be_bytes();
        self.store
            .apply_batch(&[KvOp::Put(&entry_key, &entry_bytes), KvOp::Put(&META_TIP_HEIGHT, &tip_bytes)])?;
        swap.apply(&mut self.short, &mut self.long)?;
        self.tip_height = Some(height);
        Ok(())
    }

    /// Deletes every height above `target_height` — a reorg's rollback, mirroring `roots.rs::rollback_to`
    /// exactly (no undo log needed: a height is never overwritten in place). Every deletion and the tip
    /// pointer's move both happen in **one** `apply_batch`, for the same crash-consistency reason `push` does: a stale
    /// tip after a crash mid-rollback would point at a height this same call already deleted. Rolling back to height 0
    /// leaves the state a fresh chain at genesis has: no tip pointer at all.
    ///
    /// **Work is bounded by the blocks rolled back (DW-71), never by the window**: each undone height removes its entry
    /// from each window and restores the one that re-enters it.
    pub fn rollback_to(&mut self, target_height: u64) -> Result<(), BlockWidthError> {
        let tip = self.tip_height.ok_or(BlockWidthError::NoHistory)?;
        if target_height >= tip {
            return Err(BlockWidthError::CannotRollForward(target_height));
        }
        // Everything is read before anything is written or changed in memory: the entries re-entering a window may
        // themselves be among those being deleted, so the reads must see the store as it is now.
        let mut swaps = Vec::new();
        for h in ((target_height + 1)..=tip).rev() {
            let leaving = self.entry_at(h)?;
            let (sw, lw) = (i128::from(phase1_math::SHORT_WINDOW_BLOCKS), i128::from(phase1_math::LONG_WINDOW_BLOCKS));
            swaps.push(Swap {
                out_short: narrow(leaving.raw)?,
                in_short: narrow(self.entry_or_floor(i128::from(h) - sw)?.raw)?,
                out_long: narrow(leaving.long_term)?,
                in_long: narrow(self.entry_or_floor(i128::from(h) - lw)?.long_term)?,
            });
        }
        let keys: Vec<[u8; 8]> = ((target_height + 1)..=tip).map(height_key).collect();
        let tip_bytes = target_height.to_be_bytes();
        let mut ops: Vec<KvOp> = keys.iter().map(|k| KvOp::Delete(k.as_slice())).collect();
        if target_height == 0 {
            ops.push(KvOp::Delete(&META_TIP_HEIGHT));
        } else {
            ops.push(KvOp::Put(&META_TIP_HEIGHT, &tip_bytes));
        }
        self.store.apply_batch(&ops)?;
        for sw in swaps {
            sw.apply(&mut self.short, &mut self.long)?;
        }
        self.tip_height = if target_height == 0 { None } else { Some(target_height) };
        Ok(())
    }
}

/// The first height of the `window_len` heights ending at `end` (signed: a window reaching back past genesis starts at
/// a non-positive height, which reads as the prefill).
fn window_start(end: u64, window_len: u64) -> i128 {
    i128::from(end) + 1 - i128::from(window_len)
}

fn narrow(v: u128) -> Result<u32, BlockWidthError> {
    u32::try_from(v).map_err(|_| BlockWidthError::WidthOutOfRange(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use phase1_math::{max_block_bytes, MEDIAN_FLOOR_BYTES};

    #[test]
    fn before_any_block_the_median_is_exactly_the_genesis_floor() {
        let w = BlockWidthWindows::in_memory();
        assert_eq!(w.effective_median().unwrap(), MEDIAN_FLOOR_BYTES);
        assert_eq!(w.max_block_bytes().unwrap(), max_block_bytes(MEDIAN_FLOOR_BYTES));
    }

    /// D-30 item 1's whole point: pushing one block does not collapse the window to "just this one entry" —
    /// the phantom prefill means one real block barely moves a 525,600-wide median.
    #[test]
    fn one_real_block_barely_moves_the_long_term_median() {
        let mut w = BlockWidthWindows::in_memory();
        w.push(1, max_block_bytes(MEDIAN_FLOOR_BYTES)).unwrap();
        // One wide entry among 525,600 floor entries cannot move a median off the floor.
        assert_eq!(w.effective_median().unwrap(), MEDIAN_FLOOR_BYTES);
    }

    /// Unlike `notes.rs`/`nullifiers.rs`, this module's first push must be exactly height 1: the phantom
    /// prefill is anchored at height 0, so a first push at, say, height 5 would leave heights 1-4 as an
    /// unrecorded gap rather than a genesis prefill.
    #[test]
    fn the_first_push_must_be_height_one_and_every_push_after_it_sequential() {
        let mut w = BlockWidthWindows::in_memory();
        assert!(matches!(
            w.push(0, MEDIAN_FLOOR_BYTES),
            Err(BlockWidthError::NonSequentialHeight { expected: 1, got: 0 })
        ));
        assert!(matches!(
            w.push(2, MEDIAN_FLOOR_BYTES),
            Err(BlockWidthError::NonSequentialHeight { expected: 1, got: 2 })
        ));
        w.push(1, MEDIAN_FLOOR_BYTES).unwrap();
        assert!(matches!(
            w.push(3, MEDIAN_FLOOR_BYTES),
            Err(BlockWidthError::NonSequentialHeight { expected: 2, got: 3 })
        ));
        w.push(2, MEDIAN_FLOOR_BYTES).unwrap();
        assert_eq!(w.tip_height(), Some(2));
    }

    /// Sustained maximum widening climbs the effective median — a coarse sanity check that this stateful
    /// wrapper agrees in *direction* with the pure-function simulation in
    /// `reference/phase1-math/tests/fee_model.rs`, which is the authoritative equivalence check and runs the
    /// full 5-year, 1,182,604-block figure using an O(1)-per-block shortcut. This module recomputes each
    /// window from storage on every call (a real node question for a follow-up: an incremental median
    /// structure, not this story's job to build), so a run long enough to reach the ceiling here (over a
    /// million pushes, each rescanning up to 525,600 stored entries) would make this test itself the
    /// performance problem D-25/D-30 exist to avoid on a node. A short run showing the median actually moves
    /// off the floor is enough to catch a wiring mistake (e.g. calling `phase1_math` with the wrong
    /// argument order), which is this test's only job.
    #[test]
    fn sustained_widening_raises_the_median_off_the_floor() {
        let mut w = BlockWidthWindows::in_memory();
        let initial = w.effective_median().unwrap();
        assert_eq!(initial, MEDIAN_FLOOR_BYTES);
        for h in 1..=150u64 {
            let cap = w.max_block_bytes().unwrap();
            w.push(h, cap).unwrap();
        }
        let after = w.effective_median().unwrap();
        assert!(after > initial, "the median must have risen under sustained maximum widening (got {after})");
        assert!(after <= phase1_math::BLOCK_CEILING_BYTES);
    }

    /// Follow-up review finding: the original version of this test asserted medians that hold whether or not
    /// the rollback actually happened (three pushes can never move a 525,600-wide median off the floor at all
    /// -- `one_real_block_barely_moves_the_long_term_median` above is exactly why), so it did not discriminate
    /// "rollback worked" from "rollback did nothing". Fixed by pushing enough sustained max-width blocks first
    /// (the same shape as `sustained_widening_raises_the_median_off_the_floor`) that the median has genuinely
    /// left the floor before the rollback, so a real regression here would actually fail the assertions.
    #[test]
    fn rollback_forgets_abandoned_heights() {
        // One short window of sustained max-widening (200 blocks at Story 1.25's window): the short window is wholly turned over and still rising, so two
        // more blocks genuinely move the median. Story 17.28: it was one and a half windows (300 blocks), but at `SURGE_FACTOR` 3 the median reaches the
        // surge cap (3 x the floor, 81,690 B) after 201 blocks and stops there, so two more blocks would not move it and the `assert_ne!` below would
        // fail. At 200 the median is 68,075 B and the next two blocks lift it to 81,690 B (at the factor 10: 68,075 B to 108,920 B) `[DERIVED]` by a
        // replay of these windows. Derived from the window, and the premise is asserted, so a change of the window or the factor keeps it honest.
        let n = phase1_math::SHORT_WINDOW_BLOCKS;
        let mut w = BlockWidthWindows::in_memory();
        for h in 1..=n {
            let cap = w.max_block_bytes().unwrap();
            w.push(h, cap).unwrap();
        }
        let widened = w.effective_median().unwrap();
        assert!(widened > MEDIAN_FLOOR_BYTES, "{n} blocks of sustained max-widening must move the median off the floor");
        assert!(
            widened < phase1_math::SURGE_FACTOR * MEDIAN_FLOOR_BYTES,
            "the premise: after {n} blocks the median ({widened}) is still below the surge cap, so it can still move"
        );

        let cap = w.max_block_bytes().unwrap();
        w.push(n + 1, cap).unwrap();
        w.push(n + 2, cap).unwrap();
        let before_rollback = w.effective_median().unwrap();

        w.rollback_to(n).unwrap();
        assert_eq!(w.tip_height(), Some(n));
        for abandoned in [n + 1, n + 2] {
            assert_eq!(w.store.get(&height_key(abandoned)).unwrap(), None, "height {abandoned} must be deleted, not just past the tip");
        }
        let after_rollback = w.effective_median().unwrap();
        assert_eq!(after_rollback, widened, "rolling back to height {n} must restore exactly its own median");
        assert_ne!(
            after_rollback, before_rollback,
            "the rollback must actually have changed the median -- a no-op rollback would prove nothing here"
        );

        // The branch is usable again: re-pushing height n + 1 differently must give exactly the state of a
        // chain that never had the abandoned n + 1 / n + 2 at all.
        w.push(n + 1, MEDIAN_FLOOR_BYTES).unwrap();
        let mut fresh = BlockWidthWindows::in_memory();
        for h in 1..=n {
            let cap = fresh.max_block_bytes().unwrap();
            fresh.push(h, cap).unwrap();
        }
        fresh.push(n + 1, MEDIAN_FLOOR_BYTES).unwrap();
        assert_eq!(w.effective_median().unwrap(), fresh.effective_median().unwrap());
        assert_eq!(w.max_block_bytes().unwrap(), fresh.max_block_bytes().unwrap());
        assert_eq!(w.store.get(&height_key(n + 2)).unwrap(), None, "re-pushing {} must not resurrect {}", n + 1, n + 2);
    }

    /// The atomic-write fix (`apply_batch`, one LMDB transaction per `push`/`rollback_to`): a rollback
    /// immediately followed by a reopen (simulating a node restart right after it) must see the rolled-back
    /// state durably, not a tip pointer left dangling at a height the same rollback already deleted.
    #[test]
    fn a_rollback_survives_a_reopen() {
        use crate::chain_storage::kv;

        let dir = tempfile::tempdir().expect("tempdir");
        let median_at_2;
        {
            let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("open env");
            let mut w = BlockWidthWindows::from_lmdb_env(&env).expect("open windows");
            w.push(1, MEDIAN_FLOOR_BYTES).unwrap();
            w.push(2, max_block_bytes(MEDIAN_FLOOR_BYTES)).unwrap();
            median_at_2 = w.effective_median().unwrap();
            w.push(3, max_block_bytes(median_at_2)).unwrap();
            w.rollback_to(2).unwrap();
            assert_eq!(w.tip_height(), Some(2));
        }

        let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("reopen env");
        {
            let w = BlockWidthWindows::from_lmdb_env(&env).expect("reopen windows");
            assert_eq!(w.tip_height(), Some(2), "the reopened store must see the rolled-back tip, not height 3");
            assert_eq!(
                w.effective_median().unwrap(),
                median_at_2,
                "the reopened store's median must match height 2's, not be left inconsistent by a half-written rollback"
            );
        }
        // Height 3's entry must really be gone, atomically with the tip: a fresh push at height 3 must be
        // accepted as sequential (a leftover entry would conflict; a stale tip would instead demand height 4).
        let mut w = BlockWidthWindows::from_lmdb_env(&env).expect("reopen windows again");
        w.push(3, MEDIAN_FLOOR_BYTES).unwrap();
        assert_eq!(w.tip_height(), Some(3));
    }

    #[test]
    fn rollback_without_any_history_is_refused() {
        let mut w = BlockWidthWindows::in_memory();
        assert!(matches!(w.rollback_to(0), Err(BlockWidthError::NoHistory)));
    }

    #[test]
    fn rollback_forward_is_refused() {
        let mut w = BlockWidthWindows::in_memory();
        w.push(1, MEDIAN_FLOOR_BYTES).unwrap();
        assert!(matches!(w.rollback_to(1), Err(BlockWidthError::CannotRollForward(1))));
    }

    /// A node restart: `from_lmdb_env` over a table that already has history must recover `tip_height`, and
    /// the median computed after reopening must match the one before the (simulated) restart.
    #[test]
    fn lmdb_backed_windows_persist_across_a_reopen() {
        use crate::chain_storage::kv;

        let dir = tempfile::tempdir().expect("tempdir");
        let median_before;
        {
            let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("open env");
            let mut w = BlockWidthWindows::from_lmdb_env(&env).expect("open windows");
            for h in 1..=50u64 {
                w.push(h, max_block_bytes(MEDIAN_FLOOR_BYTES)).unwrap();
            }
            median_before = w.effective_median().unwrap();
        }

        let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("reopen env");
        let w = BlockWidthWindows::from_lmdb_env(&env).expect("reopen windows");
        assert_eq!(w.tip_height(), Some(50));
        assert_eq!(w.effective_median().unwrap(), median_before);
    }

    // ---- DW-71: the incremental windows against the naive form ---------------------------------------------------

    /// The naive reference this story replaced, kept as the oracle: rebuild the whole window from the store.
    fn naive_window(w: &BlockWidthWindows, end: u64, window_len: u64, pick: impl Fn(&Entry) -> u128) -> Vec<u128> {
        let mut out = Vec::with_capacity(window_len as usize);
        let mut h = i128::from(end) + 1 - i128::from(window_len);
        while h <= i128::from(end) {
            out.push(if h <= 0 { w.prefill() } else { pick(&w.entry_at(h as u64).unwrap()) });
            h += 1;
        }
        out
    }

    fn naive_effective_median(w: &BlockWidthWindows) -> u128 {
        let tip = w.tip_height().unwrap_or(0);
        let ml = phase1_math::long_term_median(&naive_window(w, tip, phase1_math::LONG_WINDOW_BLOCKS, |e| e.long_term));
        let ms = phase1_math::monero_median(&naive_window(w, tip, phase1_math::SHORT_WINDOW_BLOCKS, |e| e.raw));
        phase1_math::effective_median(ml, ms)
    }

    struct Xorshift(u64);
    impl Xorshift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    /// One width per shape: random, all at the ceiling, all zero, alternating, ascending, a few hot values.
    fn width_for(shape: usize, i: u64, rng: &mut Xorshift) -> u128 {
        let ceiling = phase1_math::BLOCK_CEILING_BYTES;
        match shape {
            0 => u128::from(rng.next()) % (ceiling + 1),
            1 => ceiling,
            2 => 0,
            3 => {
                if i % 2 == 0 {
                    ceiling
                } else {
                    0
                }
            },
            4 => u128::from(i) * 7,
            _ => [MEDIAN_FLOOR_BYTES, 1, ceiling / 2, ceiling][(rng.next() % 4) as usize],
        }
    }

    /// DW-71's property: the incremental windows give exactly the naive form's median, on random and adversarial width
    /// sequences, at every checkpoint, across rollbacks of every depth (including to genesis), and past the point where
    /// the short window (`SHORT_WINDOW_BLOCKS`) and the long window (`LONG_WINDOW_BLOCKS`) both start dropping real entries.
    #[test]
    fn the_incremental_windows_equal_the_naive_form_on_random_and_adversarial_sequences_and_across_rollbacks() {
        for shape in 0..6usize {
            let mut rng = Xorshift(0x9E37_79B9_7F4A_7C15 ^ (shape as u64 + 1));
            let mut w = BlockWidthWindows::in_memory();
            let mut next = 1u64;
            let mut rollbacks = 0;
            // `LONG_WINDOW_BLOCKS` + 7,200 pushes (270,000 at the old 262,800; 532,800 at Story 1.25's 525,600): the long window has dropped its first real
            // entries by the end. Derived, so a change of the window keeps the premise.
            while next <= phase1_math::LONG_WINDOW_BLOCKS + 7_200 {
                // Pushes are bounded by what a block may weigh, as validation enforces.
                let cap = w.max_block_bytes().unwrap();
                let raw = width_for(shape, next, &mut rng).min(cap);
                w.push(next, raw).unwrap();
                next += 1;
                let checkpoint = next % 30_000 == 0 || next <= 250 && next % 37 == 0;
                if checkpoint {
                    assert_eq!(w.effective_median().unwrap(), naive_effective_median(&w), "shape {shape}, tip {}", next - 1);
                }
                // A rollback of a random depth (sometimes to genesis, sometimes across the 100-block boundary), then
                // the branch is rebuilt from there with fresh widths.
                if next % 41_003 == 0 && rollbacks < 3 {
                    rollbacks += 1;
                    let tip = next - 1;
                    let depth = match rng.next() % 4 {
                        0 => tip,
                        1 => 1 + rng.next() % 99,
                        2 => 100 + rng.next() % 300,
                        _ => 1 + rng.next() % tip,
                    };
                    let target = tip - depth.min(tip);
                    if target < tip {
                        w.rollback_to(target).unwrap();
                        next = target + 1;
                        assert_eq!(
                            w.effective_median().unwrap(),
                            naive_effective_median(&w),
                            "shape {shape}, after rolling back to {target}"
                        );
                        assert_eq!(w.tip_height(), if target == 0 { None } else { Some(target) });
                    }
                }
            }
            assert_eq!(w.effective_median().unwrap(), naive_effective_median(&w), "shape {shape}, final");
        }
    }

    /// A state rebuilt from the store (a restart) holds the same windows as the one that was running.
    #[test]
    fn a_window_rebuilt_from_the_store_equals_the_incremental_one() {
        let mut rng = Xorshift(77);
        let mut w = BlockWidthWindows::in_memory();
        for h in 1..=2_000u64 {
            let cap = w.max_block_bytes().unwrap();
            w.push(h, width_for(0, h, &mut rng).min(cap)).unwrap();
        }
        let mut rebuilt = BlockWidthWindows { store: Box::new(MemKvStore::new()), tip_height: None, short: OrderStat::new(), long: OrderStat::new(), prefill: MEDIAN_FLOOR_BYTES };
        // Move the rows across, then rebuild.
        for h in 1..=2_000u64 {
            rebuilt.store.put(&height_key(h), &w.store.get(&height_key(h)).unwrap().unwrap()).unwrap();
        }
        rebuilt.store.put(&META_TIP_HEIGHT, &2_000u64.to_be_bytes()).unwrap();
        rebuilt.tip_height = Some(2_000);
        rebuilt.rebuild().unwrap();
        assert_eq!(rebuilt.effective_median().unwrap(), w.effective_median().unwrap());
        assert_eq!(rebuilt.short.total, w.short.total);
        assert_eq!(rebuilt.long.total, w.long.total);
    }

    /// `median_sim.py --check`: "778 B, surge 3, max: block the 2^25 B ceiling is reached" == 2,890,802 since Story 17.28 (the text below is the
    /// first figure, at D-30's constants). "surge 10, max: block the 2^29 B ceiling is reached" == 1,182,604, in the simulator's
    /// 0-based block index. Here height `h + 1` is simulator block `h`, so the first block the rule lets be `W = 2^29`
    /// is **height 1,182,605**. Reproduced through this module's own `push`/`max_block_bytes`, not a copy of the loop.
    #[test]
    fn the_incremental_windows_reproduce_median_sim_pys_ceiling_figure() {
        let mut w = BlockWidthWindows::in_memory();
        let mut first_ceiling = None;
        let mut h = 1u64;
        while first_ceiling.is_none() {
            let cap = w.max_block_bytes().unwrap();
            if cap >= phase1_math::BLOCK_CEILING_BYTES {
                first_ceiling = Some(h - 1); // the simulator's 0-based index
            }
            w.push(h, cap).unwrap();
            h += 1;
            // Story 17.28: the bound rises from 5.5 to 6.5 years with the factor 3 (the figure is 2,890,802, two blocks past 5.5 years' 2,890,800).
            assert!(h < phase1_math::BLOCKS_PER_YEAR * 13 / 2, "the ceiling must be reached within about 6.5 years of blocks");
        }
        // Story 14.8 (D-142): re-derived for the 27,230 B floor and the 2^26 B ceiling with `median_sim.run(10, 20, "max", zm=27230, ceil=2**26)`: 1,314,003 (it was 1,182,604 at 300,000 B and 2^29).
        // ⭐ Story 1.25 (D-815): re-derived for the 60 s target, the 2^25 B ceiling, the 200-block short window and the 525,600-block long window, by the INDEPENDENT Python
        // simulator `bench/fee_model/median_sim.py` with its short window `ST` set to 200: `median_sim.run(10, 8, "max", zm=27230, ceil=2**25, lt_window=525_600)` gives
        // 2,102,405 (first block index where the cap reaches the ceiling, 0-based; the same harness at the OLD constants gives the old 1,314,003). About 4 years of 60 s blocks.
        // ⭐ Story 17.28 (D-919 item 1, B3 (b)): at `SURGE_FACTOR` 3, `median_sim.run(3, 8, "max", zm=27230, ceil=2**25, lt_window=525_600)` gives 2,890,802
        // (5.500004 years; the same call at 10 gives 2,102,405, so the parameters are Story 1.25's). `[DERIVED]` by the simulator.
        assert_eq!(first_ceiling, Some(2_890_802));
    }

    /// A [`KvStore`] that counts its reads and writes.
    struct CountingStore {
        inner: MemKvStore,
        reads: std::rc::Rc<std::cell::Cell<u64>>,
        writes: std::rc::Rc<std::cell::Cell<u64>>,
    }
    impl KvStore for CountingStore {
        fn seek_prefix(&self, _prefix: &[u8], _from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
            Err(StoreError::Backend("this store cannot seek by prefix (only the award table's backends need it)".into()))
        }

        fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
            self.reads.set(self.reads.get() + 1);
            self.inner.get(key)
        }

        fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
            self.writes.set(self.writes.get() + 1);
            self.inner.put(key, value)
        }

        fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
            self.writes.set(self.writes.get() + 1);
            self.inner.delete(key)
        }
    }

    /// **Measured, not asserted** (the story's acceptance criterion): under a long run of maximum-width blocks, the store
    /// reads and writes one push costs are bounded by two whatever the height, including past the point where the long
    /// window is full and dropping entries. Before DW-71 a push read the whole window (525,600 rows at 60 s). The wall time is
    /// printed for the record (`--nocapture`), and not asserted: a clock is not a measurement of work.
    #[test]
    fn per_block_work_does_not_grow_with_the_window() {
        let reads = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let writes = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let store = CountingStore { inner: MemKvStore::new(), reads: reads.clone(), writes: writes.clone() };
        let mut w = BlockWidthWindows::from_store(Box::new(store)).unwrap();
        let mut per_push = Vec::new();
        let started = std::time::Instant::now();
        let mut early = std::time::Duration::ZERO;
        // Heights 17,200 and 37,200 past the long window's length (280,000 and 300,000 at the old 262,800): the window is full and dropping entries at both.
        let (past_a, past_b) = (phase1_math::LONG_WINDOW_BLOCKS + 17_200, phase1_math::LONG_WINDOW_BLOCKS + 37_200);
        for h in 1..=past_b {
            let (r0, w0) = (reads.get(), writes.get());
            let t = std::time::Instant::now();
            let cap = w.max_block_bytes().unwrap();
            w.push(h, cap).unwrap();
            if h == 1_000 || h == past_a || h == past_b {
                per_push.push((h, reads.get() - r0, writes.get() - w0, t.elapsed()));
            }
            if h == 1_000 {
                early = started.elapsed();
            }
        }
        for (h, r, wr, t) in &per_push {
            println!("height {h:>7}: {r} store reads, {wr} store writes, {t:?} for max_block_bytes + push");
        }
        println!("first 1,000 pushes took {early:?}; all {past_b} took {:?}", started.elapsed());
        // A push reads at most the one entry leaving each window (one while only the short window is dropping real
        // entries, two once both are), and writes its entry and the tip. None of it depends on the window's length.
        for (h, r, wr, _) in &per_push {
            assert!(*r <= 2, "height {h}: a push reads at most the two entries leaving the windows, read {r}");
            assert_eq!(*wr, 2, "height {h}: a push writes the entry and the tip");
        }
        assert_eq!(per_push[1].1, per_push[2].1, "once the window is full, a push costs the same at {past_a} as at {past_b}");
    }

    #[test]
    fn a_width_past_the_window_range_is_refused_by_name() {
        let mut w = BlockWidthWindows::in_memory();
        assert!(matches!(w.push(1, MAX_WIDTH_VALUE + 1), Err(BlockWidthError::WidthOutOfRange(_))));
        assert_eq!(w.tip_height(), None, "a refused push changes nothing");
        w.push(1, MAX_WIDTH_VALUE).unwrap();
    }

    /// D-53: consensus code returns an error, it does not abort the process. Each case that used to be an `assert!`.
    #[test]
    fn the_order_statistic_structure_refuses_by_name_what_used_to_abort() {
        let mut t = OrderStat::new();
        assert!(matches!(t.monero_median(), Err(BlockWidthError::EmptyWindow)));
        assert!(matches!(t.kth(0), Err(BlockWidthError::RankOutOfRange { rank: 0, total: 0 })));
        t.insert(5).unwrap();
        t.insert(9).unwrap();
        assert!(matches!(t.remove(7), Err(BlockWidthError::ValueNotInWindow(7))), "a value that was never added");
        assert!(matches!(t.remove(6), Err(BlockWidthError::ValueNotInWindow(6))));
        assert_eq!(t.total, 2, "a refused remove changes nothing");
        assert_eq!((t.kth(0).unwrap(), t.kth(1).unwrap()), (5, 9));
        assert!(matches!(t.kth(2), Err(BlockWidthError::RankOutOfRange { rank: 2, total: 2 })));
        assert_eq!(t.monero_median().unwrap(), 7);
        t.remove(5).unwrap();
        assert!(matches!(t.remove(5), Err(BlockWidthError::ValueNotInWindow(5))), "removed already");
        assert_eq!(t.monero_median().unwrap(), 9);
    }

    /// The window's one live counter is `total`: after any mix of inserts and removes it equals the number of values held,
    /// and removing every one of them returns the trie to empty (every node freed).
    #[test]
    fn the_live_counter_is_total_and_a_drained_trie_is_empty() {
        let mut t = OrderStat::new();
        let values = [3u32, 3, 7, 1 << 31, u32::MAX, 0, 7];
        for v in values {
            t.insert(v).unwrap();
        }
        assert_eq!(t.total, values.len() as u64);
        for v in values {
            t.remove(v).unwrap();
        }
        assert_eq!(t.total, 0);
        assert_eq!(t.nodes[0].child, [0, 0], "no child of the root survives a drained trie");
    }

    /// **`kth` refuses to answer from a trie that breaks its invariant** (D-55). The median feeds `max_block_bytes`, the width
    /// penalty and the coinbase amount: a wrong one is a fork. A trie whose counts exceed what its children hold used to be
    /// descended to a silent wrong value (and, with a missing child, to the root again); it is an error at every step.
    #[test]
    fn kth_returns_an_error_not_a_wrong_value_from_an_inconsistent_trie() {
        // Counts that claim more than the children hold: `total` says 2, the one value stored is 1.
        let mut t = OrderStat::new();
        t.insert(1).unwrap();
        t.total = 2;
        assert_eq!(t.kth(0).unwrap(), 1, "a rank the trie does hold is still answered");
        assert!(matches!(t.kth(1), Err(BlockWidthError::InconsistentTrie(_))), "a rank it does not hold is an error");

        // A right child that was unlinked while its parent still counts it.
        let mut t = OrderStat::new();
        t.insert(u32::MAX).unwrap();
        t.insert(u32::MAX - 1).unwrap();
        let root_right = t.nodes[0].child[1] as usize;
        t.nodes[root_right].child = [0, 0];
        assert!(matches!(t.kth(1), Err(BlockWidthError::InconsistentTrie(_))));
        assert!(t.monero_median().is_err(), "and so is the median built on it");

        // A consistent trie never trips it: every rank of a mixed multiset equals the sorted order.
        let mut t = OrderStat::new();
        let values = [5u32, 0, u32::MAX, 17, 17, 1 << 31, 3];
        for v in values {
            t.insert(v).unwrap();
        }
        let mut sorted = values.to_vec();
        sorted.sort_unstable();
        for (k, v) in sorted.iter().enumerate() {
            assert_eq!(t.kth(k as u64).unwrap(), *v, "rank {k}");
        }
    }

    // ---- Story 4.8 (T7, D-822 Q-1): the LocalNet width preset -------------------------------------------------------------------------------

    use tari_common::configuration::Network;

    const PRESET: u128 = LOCALNET_WIDTH_PRESET_PREFILL;
    /// A 1B-wallet-load block: 23,148 payments of 778 B (the spec's loads table, dated 2026-11: the payment is 751 B since Story 24.7a, so this block is a little over a real 1B one,
    /// which keeps the margin: the relations below only need it above the plain cap and under the preset's), plus 2 KiB for the coinbase and the header.
    const ONE_B_BLOCK: u128 = 23_148 * 778 + 2_048;

    /// Condition 2: a build that carries the feature is refused on TestNet and MainNet (and any network but LocalNet), whatever the environment says;
    /// LocalNet passes; a build without the feature passes everywhere. The rule is a pure function so this runs in a build without the feature.
    #[test]
    fn story_4_8_t7_the_preset_feature_is_refused_on_testnet_and_mainnet_and_honoured_on_localnet_alone() {
        for n in [Network::TestNet, Network::MainNet] {
            let e = check_width_preset_network(true, n).expect_err("a feature build on any other network is refused");
            assert!(e.contains("localnet-width-preset") && e.contains("refusing to start"), "{e}");
            check_width_preset_network(false, n).expect("a build without the feature is not this rule's business");
        }
        check_width_preset_network(true, Network::LocalNet).expect("honoured on LocalNet");
        check_width_preset_network(false, Network::LocalNet).expect("and a plain build on LocalNet");
        // The start gate itself, with this build's own feature state: a plain build passes every network; a feature build refuses all but LocalNet.
        for n in [Network::TestNet, Network::MainNet] {
            let r = crate::chain_storage::agc_selector::check_start_network(n);
            assert_eq!(r.is_err(), cfg!(feature = "localnet-width-preset"), "{n:?}: {r:?}");
        }
    }

    /// Condition 1: the preset is armed by the feature AND the environment value `1`; the feature alone, the environment alone, and any other
    /// value change nothing.
    #[test]
    fn story_4_8_t7_the_preset_needs_the_feature_and_the_environment_together() {
        assert_eq!(width_prefill_for(true, Some("1")), PRESET);
        for (feature, env) in [(true, None), (true, Some("")), (true, Some("0")), (true, Some("true")), (false, Some("1")), (false, None)] {
            assert_eq!(width_prefill_for(feature, env), MEDIAN_FLOOR_BYTES, "feature {feature}, env {env:?}");
        }
        #[cfg(not(feature = "localnet-width-preset"))]
        assert_eq!(active_prefill(), MEDIAN_FLOOR_BYTES, "a default build never leaves the floor");
    }

    /// Condition 4: a build without the feature (or a run without the preset) refuses a database carrying the sentinel; a preset run refuses a
    /// plain database that holds history; the sentinel's own value must match; a fresh store opens either way.
    #[test]
    fn story_4_8_t7_a_build_without_the_preset_refuses_a_database_carrying_the_sentinel() {
        // A preset chain's width table: the sentinel, written the way genesis writes it, then a block.
        let mut preset = BlockWidthWindows::in_memory_with_prefill(PRESET);
        preset.stage_preset_sentinel().unwrap();
        preset.push(1, PRESET).unwrap();
        let sentinel = preset.store.get(&META_PRESET).unwrap().expect("the sentinel was written");
        let tip = preset.store.get(&META_TIP_HEIGHT).unwrap().expect("a tip");
        let mut table = MemKvStore::new();
        table.put(&META_PRESET, &sentinel).unwrap();
        table.put(&META_TIP_HEIGHT, &tip).unwrap();
        table.put(&height_key(1), &ser(&Entry { raw: PRESET, long_term: PRESET }).unwrap()).unwrap();

        // The same prefill reopens it; a plain prefill does not, and `from_store` in a build without the feature IS the plain prefill.
        BlockWidthWindows::from_store_with_prefill(Box::new(table.clone()), PRESET).expect("reopened under the same preset");
        assert!(matches!(
            BlockWidthWindows::from_store_with_prefill(Box::new(table.clone()), MEDIAN_FLOOR_BYTES),
            Err(BlockWidthError::PresetDatabaseOpenedPlain)
        ));
        #[cfg(not(feature = "localnet-width-preset"))]
        assert!(matches!(BlockWidthWindows::from_store(Box::new(table.clone())), Err(BlockWidthError::PresetDatabaseOpenedPlain)));
        // A sentinel naming another prefill is no sentinel of this run.
        assert!(matches!(
            BlockWidthWindows::from_store_with_prefill(Box::new(table.clone()), PRESET + 1),
            Err(BlockWidthError::PresetDatabaseOpenedPlain)
        ));
        // The reverse: a plain chain with history under the preset.
        let mut plain = BlockWidthWindows::in_memory_with_prefill(MEDIAN_FLOOR_BYTES);
        plain.push(1, MEDIAN_FLOOR_BYTES).unwrap();
        let mut plain_table = MemKvStore::new();
        plain_table.put(&META_TIP_HEIGHT, &plain.store.get(&META_TIP_HEIGHT).unwrap().unwrap()).unwrap();
        plain_table.put(&height_key(1), &plain.store.get(&height_key(1)).unwrap().unwrap()).unwrap();
        assert!(matches!(
            BlockWidthWindows::from_store_with_prefill(Box::new(plain_table.clone()), PRESET),
            Err(BlockWidthError::PlainDatabaseOpenedUnderPreset(_))
        ));
        BlockWidthWindows::from_store_with_prefill(Box::new(plain_table), MEDIAN_FLOOR_BYTES).expect("and a plain chain reopens plain");
        // A fresh store opens either way (genesis writes the sentinel, so a fresh one has none yet).
        BlockWidthWindows::from_store_with_prefill(Box::new(MemKvStore::new()), PRESET).expect("fresh, preset");
        BlockWidthWindows::from_store_with_prefill(Box::new(MemKvStore::new()), MEDIAN_FLOOR_BYTES).expect("fresh, plain");
        // A plain window never writes the sentinel.
        let mut p = BlockWidthWindows::in_memory_with_prefill(MEDIAN_FLOOR_BYTES);
        p.stage_preset_sentinel().unwrap();
        assert_eq!(p.store.get(&META_PRESET).unwrap(), None);
    }

    /// Condition 3 and the number: every read of the genesis width goes through the one prefill (heights 0 and below, the implicit padding of both
    /// windows, a height past the tip), and a young preset chain carries a 1B-load block (above 544,600 B) with no width penalty, where the plain young
    /// chain refuses it. (Story 17.28: 544,600 B is no longer the surge-reached maximum, which is 163,380 B at the factor 3; here it is only a line
    /// above any plain young cap, and the preset gives `M = P` at any factor.)
    #[test]
    fn story_4_8_t7_a_block_above_544600_bytes_is_within_the_cap_on_a_preset_chain_and_not_on_a_plain_one() {
        let plain = BlockWidthWindows::in_memory_with_prefill(MEDIAN_FLOOR_BYTES);
        let preset = BlockWidthWindows::in_memory_with_prefill(PRESET);
        assert!(plain.max_block_bytes().unwrap() < 544_600 && ONE_B_BLOCK > 544_600);
        assert!(ONE_B_BLOCK > plain.max_block_bytes().unwrap(), "refused on an unset chain");
        assert!(ONE_B_BLOCK <= preset.max_block_bytes().unwrap(), "accepted on a preset chain");
        assert_eq!(preset.max_block_bytes().unwrap(), phase1_math::BLOCK_CEILING_BYTES, "2P is capped by the ceiling, never above it");
        assert_eq!(preset.effective_median().unwrap(), PRESET);
        assert_eq!(preset.width_penalty(ONE_B_BLOCK).unwrap(), 0, "a 1B-load block is under M: no width penalty is involved");
        assert_eq!(preset.raw_width_at(0).unwrap(), PRESET);
        assert_eq!(plain.raw_width_at(0).unwrap(), MEDIAN_FLOOR_BYTES);
        // The windows pad with the prefill, not the floor: a preset chain with one block still has a median at the prefill, and the median the
        // naive form computes over the padded window agrees (the padding is the prefill at every non-positive height).
        let mut w = BlockWidthWindows::in_memory_with_prefill(PRESET);
        w.push(1, ONE_B_BLOCK).unwrap();
        assert_eq!(w.effective_median().unwrap(), PRESET);
        assert_eq!(naive_effective_median(&w), PRESET, "the naive reader reads the same prefill");
        // A rebuild from the store (the restart path) reads the prefill too.
        w.rollback_to(0).unwrap();
        assert_eq!(w.effective_median().unwrap(), PRESET);
        // The prefill is far inside what a window can hold, and it is a consensus-width value no honest block exceeds.
        assert!(PRESET <= MAX_WIDTH_VALUE && PRESET * 2 > phase1_math::BLOCK_CEILING_BYTES);
    }

    /// Condition 5, the node half: the marker exists only in a feature build and the CI script and `lib.sh` carry the same string.
    #[test]
    #[cfg(feature = "localnet-width-preset")]
    fn story_4_8_t7_the_marker_is_the_one_the_scripts_grep_for() {
        let lib = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/scripts/lib.sh")).unwrap();
        assert!(lib.contains(&format!("WIDTH_PRESET_MARKER=\"{LOCALNET_WIDTH_PRESET_MARKER}\"")), "lib.sh names another marker");
        assert!(sentinel_value(PRESET).ends_with(LOCALNET_WIDTH_PRESET_MARKER.as_bytes()), "the sentinel carries the marker");
    }

    /// Condition 5, the default-binary half, by reasoning the compiler enforces: without the feature the marker constant does not exist (this test could
    /// not name it), the refusal text carries no marker, and the sentinel is the 16 prefill bytes alone. The grep of a built default release binary is
    /// `testnet/scripts/check_no_localnet_seed.sh`.
    #[test]
    #[cfg(not(feature = "localnet-width-preset"))]
    fn story_4_8_t7_a_default_build_carries_no_marker_text() {
        let e = check_width_preset_network(true, Network::MainNet).unwrap_err();
        assert!(!e.contains("AGC-LOCALNET-WIDTH-PRESET"), "{e}");
        assert_eq!(sentinel_value(PRESET).len(), 16);
        let src = include_str!("block_width.rs");
        // Every occurrence of the marker's text in this file is inside a feature-gated item or a test string; the one definition is gated.
        let at = src.find("pub const LOCALNET_WIDTH_PRESET_MARKER").unwrap();
        assert!(src[..at].trim_end().ends_with("#[cfg(feature = \"localnet-width-preset\")]"), "the marker constant must be feature-gated");
    }
}
