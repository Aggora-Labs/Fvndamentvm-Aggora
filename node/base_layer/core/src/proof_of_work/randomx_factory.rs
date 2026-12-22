// Copyright 2022 The Tari Project
// SPDX-License-Identifier: BSD-3-Clause

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, RwLock},
    time::Instant,
};

use log::*;
use randomx_rs::{RandomXCache, RandomXDataset, RandomXError, RandomXFlag, RandomXVM};
use tari_transaction_components::consensus::PowVariant;

const LOG_TARGET: &str = "c::pow::randomx_factory";

/// Story 16.32 (D-823): the NODE-LOCAL switch that builds the factory without RandomX JIT (`FLAG_DEFAULT`). It is the slow-node profile the ten-node
/// harness runs (`up.sh --slow-node`). RandomX gives the same hash under every flag set, so this is a speed setting and never a validity rule: it is
/// read from the environment (not a config key, so no config schema or file moves), and it changes no header, body, genesis or constant.
pub const NO_JIT_ENV: &str = "AGC_RANDOMX_NO_JIT";

/// Whether the switch's value asks for no JIT: set and not empty, `0` or `false`.
pub fn no_jit_requested(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some(v) if !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false") && !v.eq_ignore_ascii_case("no") && !v.eq_ignore_ascii_case("off"))
}

/// The one start-up line that says which flags the node's RandomX factory runs with, and whether that came from the switch.
pub fn startup_line(flags: RandomXFlag, no_jit: bool) -> String {
    if no_jit {
        format!("RandomX: {NO_JIT_ENV} is set, so this node runs WITHOUT JIT (flags = {flags:?}); the hashes are the same, only slower (Story 16.32 slow-node profile)")
    } else {
        format!("RandomX: recommended flags (JIT where the CPU allows) = {flags:?}")
    }
}

#[derive(thiserror::Error, Debug)]
pub enum RandomXVMFactoryError {
    // The maximum number of VMs has been reached
    // MaxVMsReached,
    /// The RandomX VM failed to initialize
    // VMInitializationFailed,
    #[error(transparent)]
    RandomXError(#[from] RandomXError),
    #[error("No RandomX library for the variant {0}")]
    UnsupportedVariant(String),
    #[error("Poisoned lock error")]
    PoisonedLockError,
}

/// The RandomX virtual machine instance used for to verify mining.
#[derive(Clone)]
pub struct RandomXVMInstance {
    // Note: If a cache and dataset (if assigned) allocated to the VM drops, the VM will crash.
    // The cache and dataset for the VM need to be stored together with it since they are not
    // mix and match.
    instance: Arc<RwLock<RandomXVM>>,
}

impl RandomXVMInstance {
    fn create(
        key: &[u8],
        flags: RandomXFlag,
        cache: Option<RandomXCache>,
        dataset: Option<RandomXDataset>,
    ) -> Result<Self, RandomXVMFactoryError> {
        // Note: Memory required per VM in light mode is 256MB
        // Note: RandomXFlag::FULL_MEM and RandomXFlag::LARGE_PAGES are incompatible with
        // light mode. These are not set by RandomX automatically even in fast mode.
        let (flags, cache) = match cache {
            Some(c) => (flags, c),
            None => match RandomXCache::new(flags, key) {
                Ok(cache) => (flags, cache),
                Err(err) => {
                    warn!(
                        target: LOG_TARGET,
                        "Error initializing RandomX cache with flags {flags:?}. {err:?}. Fallback to default flags"
                    );
                    // This is informed by how RandomX falls back on any cache allocation failure
                    // https://github.com/xmrig/xmrig/blob/02b2b87bb685ab83b132267aa3c2de0766f16b8b/src/crypto/rx/RxCache.cpp#L88
                    let flags = RandomXFlag::FLAG_DEFAULT;
                    let cache = RandomXCache::new(flags, key)?;
                    (flags, cache)
                },
            },
        };
        let vm = RandomXVM::new(flags, Some(cache), dataset)?;

        Ok(Self {
            #[allow(clippy::arc_with_non_send_sync)]
            instance: Arc::new(RwLock::new(vm)),
        })
    }

    /// Calculate the RandomX mining hash
    pub fn calculate_hash(&self, input: &[u8]) -> Result<Vec<u8>, RandomXVMFactoryError> {
        let lock = self
            .instance
            .write()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;

        Ok(lock.calculate_hash(input)?)
    }
}

// This type should be Send and Sync since it is wrapped in an Arc RwLock, but
// for some reason Rust and clippy don't see it automatically.
#[allow(clippy::non_send_fields_in_send_ty)]
unsafe impl Send for RandomXVMInstance {}
unsafe impl Sync for RandomXVMInstance {}

/// The RandomX factory that manages the creation of RandomX VMs.
#[derive(Clone, Debug)]
pub struct RandomXFactory {
    // Thread safe impl of the inner impl
    inner: Arc<RwLock<RandomXFactoryInner>>,
    /// Story 19.5 (D-834, F9): held for the length of one build, so builds stay one at a time (the memory bound) while `inner` stays free
    /// for every cached key.
    building: Arc<Mutex<()>>,
    /// Story 19.5 (tests only): called where a build runs, so a test can hold one open.
    #[cfg(test)]
    build_hook: Arc<Mutex<Option<BuildHook>>>,
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct BuildHook(Arc<dyn Fn(&[u8]) + Send + Sync>);

#[cfg(test)]
impl fmt::Debug for BuildHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BuildHook")
    }
}

impl Default for RandomXFactory {
    fn default() -> Self {
        Self::new(2)
    }
}

impl RandomXFactory {
    /// Create a new RandomX factory with the specified maximum number of VMs
    pub fn new(max_vms: usize) -> Self {
        Self::from_inner(RandomXFactoryInner::new(max_vms))
    }

    fn from_inner(inner: RandomXFactoryInner) -> Self {
        Self {
            inner: Arc::new(RwLock::new(inner)),
            building: Arc::new(Mutex::new(())),
            #[cfg(test)]
            build_hook: Arc::new(Mutex::new(None)),
        }
    }

    /// Story 16.32: the factory a node starts with. `no_jit` (from [`NO_JIT_ENV`]) picks `FLAG_DEFAULT`, otherwise the recommended flags. Returns the
    /// one start-up line to log.
    pub fn for_node(max_vms: usize, no_jit: bool) -> (Self, String) {
        let factory = if no_jit {
            Self::new_with_flags(max_vms, RandomXFlag::FLAG_DEFAULT)
        } else {
            Self::new(max_vms)
        };
        let flags = factory.get_flags().unwrap_or(RandomXFlag::FLAG_DEFAULT);
        let line = startup_line(flags, no_jit);
        (factory, line)
    }

    pub fn new_with_flags(max_vms: usize, flags: RandomXFlag) -> Self {
        Self::from_inner(RandomXFactoryInner::new_with_flags(max_vms, flags))
    }

    /// Create a new RandomX VM instance with the specified key, for RandomX v1 (the only variant there is a library for).
    pub fn create(
        &self,
        key: &[u8],
        cache: Option<RandomXCache>,
        dataset: Option<RandomXDataset>,
    ) -> Result<RandomXVMInstance, RandomXVMFactoryError> {
        self.create_for_variant(PowVariant::RandomXv1, key, cache, dataset)
    }

    /// Story 12.10: as [`Self::create`], with the VM cached under (variant, seed), so two variants never share a VM.
    /// Only `RandomXv1` can be built today: the library has no v2, and asking for it is an error, never a v1 VM.
    pub fn create_for_variant(
        &self,
        variant: PowVariant,
        key: &[u8],
        cache: Option<RandomXCache>,
        dataset: Option<RandomXDataset>,
    ) -> Result<RandomXVMInstance, RandomXVMFactoryError> {
        if variant != PowVariant::RandomXv1 {
            return Err(RandomXVMFactoryError::UnsupportedVariant(variant.name().to_string()));
        }
        // Story 12.27: a heartbeat point per VM built (the slowest honest single step on the chain-model thread).
        crate::chain_storage::chain_model_watchdog::beat();
        let res = self.get_or_build(variant, key, cache, dataset)?;
        crate::chain_storage::chain_model_watchdog::beat();
        Ok(res)
    }

    fn write_inner(&self) -> Result<std::sync::RwLockWriteGuard<'_, RandomXFactoryInner>, RandomXVMFactoryError> {
        self.inner.write().map_err(|_| RandomXVMFactoryError::PoisonedLockError)
    }

    /// Story 19.5 (D-834, the report's F9): **a cache build does not hold the map's lock.** A cached key is answered under a short lock
    /// whether or not another key is being built. A miss takes `building` (one build at a time, as before), looks again (another caller
    /// may have just built this key), makes room, builds with the map unlocked, and locks again only to keep the result.
    fn get_or_build(
        &self,
        variant: PowVariant,
        key: &[u8],
        cache: Option<RandomXCache>,
        dataset: Option<RandomXDataset>,
    ) -> Result<RandomXVMInstance, RandomXVMFactoryError> {
        let map_key = (variant, key.to_vec());
        if let Some(vm) = self.write_inner()?.hit(&map_key) {
            return Ok(vm);
        }
        // The lock guards no data, so a build that panicked leaves nothing broken: later misses must not fail for it.
        let _one_build = self.building.lock().unwrap_or_else(|e| e.into_inner());
        let (flags, keep) = {
            let mut inner = self.write_inner()?;
            if let Some(vm) = inner.hit(&map_key) {
                return Ok(vm);
            }
            (inner.flags, inner.make_room())
        };

        #[cfg(test)]
        let started = Instant::now();
        #[cfg(test)]
        {
            let hook = self.build_hook.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(hook) = hook {
                (hook.0)(key);
            }
        }
        let vm = RandomXVMInstance::create(key, flags, cache, dataset)?;

        let mut inner = self.write_inner()?;
        inner.builds += 1;
        #[cfg(test)]
        inner.build_times.push(started.elapsed());
        // Only the holder of `building` inserts, so the room made above is still there.
        if keep {
            inner.vms.insert(map_key, (Instant::now(), vm.clone()));
        }
        Ok(vm)
    }

    /// Story 19.5 (tests only): run `hook` inside every build from now on.
    #[cfg(test)]
    pub(crate) fn set_build_hook(&self, hook: impl Fn(&[u8]) + Send + Sync + 'static) {
        *self.build_hook.lock().unwrap_or_else(|e| e.into_inner()) = Some(BuildHook(Arc::new(hook)));
    }

    /// Get the number of VMs currently allocated
    pub fn get_count(&self) -> Result<usize, RandomXVMFactoryError> {
        let inner = self
            .inner
            .read()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;
        Ok(inner.get_count())
    }

    /// Story 12.2: the number of VM slots this factory was configured with (`base_node.max_randomx_vms` for the live node).
    pub fn max_vms(&self) -> Result<usize, RandomXVMFactoryError> {
        let inner = self
            .inner
            .read()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;
        Ok(inner.max_vms)
    }

    /// Story 12.2: whether a VM for `key` is already cached, so asking for it builds nothing. A read: it does not refresh the key's
    /// age, and (Story 19.5) it does not wait for a build in progress.
    pub fn contains(&self, key: &[u8]) -> Result<bool, RandomXVMFactoryError> {
        let inner = self
            .inner
            .read()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;
        Ok(inner.vms.contains_key(&(PowVariant::RandomXv1, key.to_vec())))
    }

    /// Story 12.2 (`map-mergemining.md` O-1): **reserve the slot of `key`** (the chain tip's current seed): the factory never evicts
    /// it to make room, so a stranger's seeds cannot push the honest seed's VM out. One reserved key at a time; a later call moves
    /// the reservation. If every other slot is empty the reserved VM simply stays, and a new key that finds no evictable slot is built
    /// for that one request and not cached.
    pub fn pin(&self, key: &[u8]) -> Result<(), RandomXVMFactoryError> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;
        inner.pinned = Some(key.to_vec());
        Ok(())
    }

    /// Story 18.12 (DR-8): whether `key` is the reserved (pinned) key. A build for it is the honest tip's own and is never charged to the seed
    /// budget; a build for any other key is, seen before or not.
    pub fn is_pinned(&self, key: &[u8]) -> Result<bool, RandomXVMFactoryError> {
        let inner = self
            .inner
            .read()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;
        Ok(inner.pinned.as_deref() == Some(key))
    }

    /// Story 12.2: drop the reservation (no seed is known to be the tip's).
    pub fn unpin(&self) -> Result<(), RandomXVMFactoryError> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;
        inner.pinned = None;
        Ok(())
    }

    /// Story 12.2: how many RandomX caches (VMs) this factory has BUILT in its lifetime, the measure of "VM builds under a stream of
    /// unseen seeds" (a hit on a cached key is not a build).
    pub fn builds(&self) -> Result<u64, RandomXVMFactoryError> {
        let inner = self
            .inner
            .read()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;
        Ok(inner.builds)
    }

    /// Story 19.4 (tests only, read-only): how long each build counted by [`Self::builds`] took (cache and VM), in build order.
    #[cfg(test)]
    pub(crate) fn build_times(&self) -> Vec<std::time::Duration> {
        self.inner.read().unwrap_or_else(|e| e.into_inner()).build_times.clone()
    }

    /// Get the flags used to create the VMs
    pub fn get_flags(&self) -> Result<RandomXFlag, RandomXVMFactoryError> {
        let inner = self
            .inner
            .read()
            .map_err(|_| RandomXVMFactoryError::PoisonedLockError)?;
        Ok(inner.get_flags())
    }
}
struct RandomXFactoryInner {
    flags: RandomXFlag,
    vms: HashMap<(PowVariant, Vec<u8>), (Instant, RandomXVMInstance)>,
    max_vms: usize,
    /// Story 12.2: the key whose VM is never evicted (the tip's seed).
    pinned: Option<Vec<u8>>,
    /// Story 12.2: caches built in this factory's lifetime.
    builds: u64,
    /// Story 19.4: the time each of those builds took.
    #[cfg(test)]
    build_times: Vec<std::time::Duration>,
}

impl RandomXFactoryInner {
    /// Create a new RandomXFactoryInner
    pub(crate) fn new(max_vms: usize) -> Self {
        let flags = RandomXFlag::get_recommended_flags();
        debug!(
            target: LOG_TARGET,
            "RandomX factory started with {max_vms} max VMs and recommended flags = {flags:?}"
        );
        Self {
            flags,
            vms: Default::default(),
            max_vms,
            pinned: None,
            builds: 0,
            #[cfg(test)]
            build_times: Vec::new(),
        }
    }

    pub(crate) fn new_with_flags(max_vms: usize, flags: RandomXFlag) -> Self {
        debug!(
            target: LOG_TARGET,
            "RandomX factory started with {max_vms} max VMs and recommended flags = {flags:?}"
        );
        Self {
            flags,
            vms: Default::default(),
            max_vms,
            pinned: None,
            builds: 0,
            #[cfg(test)]
            build_times: Vec::new(),
        }
    }

    /// The cached VM of `map_key`, its age refreshed.
    fn hit(&mut self, map_key: &(PowVariant, Vec<u8>)) -> Option<RandomXVMInstance> {
        let entry = self.vms.get_mut(map_key)?;
        entry.0 = Instant::now();
        Some(entry.1.clone())
    }

    /// Frees a slot for a VM about to be built, and says whether it is to be kept.
    ///
    /// Story 12.2: the reserved key is never the one evicted. If it is the only entry there is nothing to evict: the new
    /// VM is built for this request and not kept, so the reservation holds (and so does the memory bound).
    fn make_room(&mut self) -> bool {
        let mut keep = true;
        if self.vms.len() >= self.max_vms {
            let pinned = self.pinned.as_deref();
            match self
                .vms
                .iter()
                .filter(|(k, _)| Some(k.1.as_slice()) != pinned)
                .min_by_key(|(_, (i, _))| *i)
                .map(|(k, _)| k.clone())
            {
                Some(oldest_key) => {
                    self.vms.remove(&oldest_key);
                },
                None => keep = false,
            }
        }
        keep
    }

    /// Get the number of VMs currently allocated
    pub(crate) fn get_count(&self) -> usize {
        self.vms.len()
    }

    /// Get the flags used to create the VMs
    pub(crate) fn get_flags(&self) -> RandomXFlag {
        self.flags
    }
}

impl fmt::Debug for RandomXFactoryInner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RandomXFactory")
            .field("flags", &self.flags)
            .field("max_vms", &self.max_vms)
            .finish()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn pow_variant_vms_are_keyed_by_variant_and_seed() {
        let f = RandomXFactory::new(2);
        f.create(b"seed", None, None).unwrap();
        assert!(f.contains(b"seed").unwrap());
        assert_eq!(f.builds().unwrap(), 1);
        // v1 through the explicit entry is the same slot.
        f.create_for_variant(PowVariant::RandomXv1, b"seed", None, None).unwrap();
        assert_eq!(f.builds().unwrap(), 1);
        // v2 has no library: an error, never a v1 VM filed under v2.
        let err = f.create_for_variant(PowVariant::RandomXv2, b"seed", None, None).err().unwrap();
        assert!(matches!(err, RandomXVMFactoryError::UnsupportedVariant(ref n) if n == "RandomXv2"));
        assert_eq!(f.get_count().unwrap(), 1);
    }

    /// Story 16.32: the no-JIT switch is a speed setting: a fixed header's RandomX hash is the same with the recommended flags and with `FLAG_DEFAULT`.
    #[test]
    fn story_16_32_the_hash_of_a_fixed_header_is_the_same_with_and_without_jit() {
        let header = [0x5au8; 160];
        let key = b"story-16-32-fixed-seed";
        let (jit, _) = RandomXFactory::for_node(2, false);
        let (nojit, _) = RandomXFactory::for_node(2, true);
        assert_eq!(nojit.get_flags().unwrap(), RandomXFlag::FLAG_DEFAULT);
        let h1 = jit.create(key, None, None).unwrap().calculate_hash(&header).unwrap();
        let h2 = nojit.create(key, None, None).unwrap().calculate_hash(&header).unwrap();
        assert_eq!(h1, h2, "RandomX hashes must not depend on the JIT flag");
    }

    /// Story 16.32: the start-up line names the switch exactly when it is on, and the switch's value is read strictly.
    #[test]
    fn story_16_32_the_startup_line_names_the_switch() {
        let (_, on) = RandomXFactory::for_node(1, true);
        assert!(on.contains(NO_JIT_ENV) && on.contains("WITHOUT JIT"), "{on}");
        let (_, off) = RandomXFactory::for_node(1, false);
        assert!(!off.contains(NO_JIT_ENV) && !off.contains("WITHOUT JIT"), "{off}");
        assert!(no_jit_requested(Some("1")) && no_jit_requested(Some("yes")));
        assert!(!no_jit_requested(Some("off")) && !no_jit_requested(Some("NO")) && !no_jit_requested(Some(" False\n")));
        assert!(!no_jit_requested(None) && !no_jit_requested(Some("")) && !no_jit_requested(Some("0")) && !no_jit_requested(Some("false")));
    }

    #[test]
    fn basic_initialization_and_hash() {
        let factory = RandomXFactory::new(2);

        let key = b"some-key";
        let vm = factory.create(&key[..], None, None).unwrap();
        let preimage = b"hashme";
        let hash1 = vm.calculate_hash(&preimage[..]).unwrap();
        let vm = factory.create(&key[..], None, None).unwrap();
        assert_eq!(vm.calculate_hash(&preimage[..]).unwrap(), hash1);

        let key = b"another-key";
        let vm = factory.create(&key[..], None, None).unwrap();
        assert_ne!(vm.calculate_hash(&preimage[..]).unwrap(), hash1);
    }

    /// Story 12.2 (O-1): the reserved key's VM is never the one evicted; with no other slot to free, a new key is built for its request and
    /// not kept, so the reservation and the memory bound both hold.
    #[test]
    fn seed_admission_the_factory_never_evicts_the_pinned_key() {
        let f = RandomXFactory::new(2);
        f.create(b"tip", None, None).unwrap();
        f.pin(b"tip").unwrap();
        f.create(b"x", None, None).unwrap();
        f.create(b"y", None, None).unwrap(); // full: evicts the oldest UNPINNED key, x, though "tip" is older
        assert!(f.contains(b"tip").unwrap() && f.contains(b"y").unwrap() && !f.contains(b"x").unwrap());
        assert_eq!((f.get_count().unwrap(), f.builds().unwrap()), (2, 3));
        // A hit builds nothing.
        f.create(b"tip", None, None).unwrap();
        assert_eq!(f.builds().unwrap(), 3);

        let one = RandomXFactory::new(1);
        one.create(b"tip", None, None).unwrap();
        one.pin(b"tip").unwrap();
        let vm = one.create(b"z", None, None).unwrap();
        vm.calculate_hash(b"still usable").unwrap();
        assert_eq!(one.get_count().unwrap(), 1, "the memory bound holds");
        assert!(one.contains(b"tip").unwrap() && !one.contains(b"z").unwrap(), "the pinned VM stays; z was built for its request only");
        assert_eq!(one.max_vms().unwrap(), 1);
    }

    /// Story 19.5 (D-834, F9): while one key's cache is being built, a verification under a key already cached runs to its end. The build is
    /// held open by a hook; before this story the factory's write lock was held across it and the cached key waited.
    #[test]
    fn story_19_5_a_build_does_not_block_a_verification_under_a_cached_key() {
        use std::{sync::mpsc, time::Duration};
        let f = RandomXFactory::new(3);
        f.create(b"cached", None, None).unwrap();
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let (entered_tx, release_rx) = (Mutex::new(entered_tx), Mutex::new(release_rx));
        f.set_build_hook(move |_| {
            entered_tx.lock().unwrap().send(()).unwrap();
            // Bounded, so a failure of this test ends rather than hangs.
            let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(30));
        });
        let builder = {
            let f = f.clone();
            std::thread::spawn(move || f.create(b"being-built", None, None).map(|_| ()))
        };
        entered_rx.recv_timeout(Duration::from_secs(30)).expect("the build started");

        let (done_tx, done_rx) = mpsc::channel();
        let verifier = {
            let f = f.clone();
            std::thread::spawn(move || {
                assert!(f.contains(b"cached").unwrap());
                let hash = f.create(b"cached", None, None).unwrap().calculate_hash(b"a header").unwrap();
                done_tx.send(hash).unwrap();
            })
        };
        let verified = done_rx.recv_timeout(Duration::from_secs(10));
        release_tx.send(()).unwrap();
        builder.join().unwrap().unwrap();
        verifier.join().unwrap();
        assert!(verified.is_ok(), "the cached key waited for another key's build");
        assert!(f.contains(b"being-built").unwrap());
        assert_eq!(f.builds().unwrap(), 2);
    }

    /// Story 19.5: with the map unlocked during a build, callers that miss on one key at once still build it ONCE, and the slots stay bounded.
    #[test]
    fn story_19_5_concurrent_misses_build_a_key_once_and_the_slots_stay_bounded() {
        let f = RandomXFactory::new(1);
        f.create(b"old", None, None).unwrap();
        f.set_build_hook(|_| std::thread::sleep(std::time::Duration::from_millis(200)));
        let callers: Vec<_> = (0..8)
            .map(|_| {
                let f = f.clone();
                std::thread::spawn(move || f.create(b"new", None, None).map(|_| ()))
            })
            .collect();
        for c in callers {
            c.join().unwrap().unwrap();
        }
        assert_eq!(f.builds().unwrap(), 2, "one for the old key, one for the new");
        assert_eq!(f.get_count().unwrap(), 1);
        assert!(f.contains(b"new").unwrap() && !f.contains(b"old").unwrap());
    }

    /// Story 19.5: misses on DIFFERENT keys still build one at a time, which is what keeps the cache memory and the slot count bounded now
    /// that the map is unlocked during a build.
    #[test]
    fn story_19_5_builds_of_different_keys_run_one_at_a_time() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let f = RandomXFactory::new(1);
        let (running, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (r, p) = (running.clone(), peak.clone());
        f.set_build_hook(move |_| {
            p.fetch_max(r.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(200));
            r.fetch_sub(1, Ordering::SeqCst);
        });
        let callers: Vec<_> = (0..4u8)
            .map(|i| {
                let f = f.clone();
                std::thread::spawn(move || f.create(&[b'k', i], None, None).map(|_| ()))
            })
            .collect();
        for c in callers {
            c.join().unwrap().unwrap();
        }
        assert_eq!(peak.load(Ordering::SeqCst), 1, "one build at a time");
        assert_eq!(f.builds().unwrap(), 4);
        assert_eq!(f.get_count().unwrap(), 1, "the memory bound holds");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 100)]
    async fn test_spawning_multiples() {
        let factory = RandomXFactory::new(1);

        let mut threads = vec![];
        for _ in 0..100 {
            let factory = factory.clone();
            threads.push(tokio::spawn(async move {
                let key = b"some-key";
                let vm = factory.create(&key[..], None, None).unwrap();
                let preimage = b"hashme";
                let _hash = vm.calculate_hash(&preimage[..]).unwrap();
            }));
        }
        for t in threads {
            t.await.unwrap();
        }
    }
}

#[cfg(test)]
mod heartbeat_tests {
    use std::sync::Arc;

    use super::RandomXFactory;
    use crate::chain_storage::chain_model_watchdog::{Heartbeat, install};

    /// **Story 12.27 (review patch 1).** Building a VM is a heartbeat point (it is the slowest honest single step): deleting the `beat()`s
    /// in `RandomXFactory::create` turns this red.
    #[test]
    fn building_a_randomx_vm_beats_the_installed_heartbeat() {
        let hb = Arc::new(Heartbeat::new());
        let _installed = install(hb.clone());
        let before = hb.beats();
        let _vm = RandomXFactory::default().create(&[9u8; 32], None, None).unwrap();
        assert!(hb.beats() >= before + 2, "a VM build beats before and after: {} -> {}", before, hb.beats());
    }
}
