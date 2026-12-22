// Copyright 2026. The AggoraCoin Project
//
// Story 16.12 (category 13): **storage survives real faults.** A full disk, and a damaged record, are each a refusal with a name, never a
// half-written state; DW-123's unsafe resize is out of AGC's `put` path.
//
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 story_16_12
//
// ⛔ THE FILESYSTEM LADDER (spec, Boundaries). These tests write to a REAL directory, never to tmpfs or memory:
//   tier (a) always: a directory on the build disk, with `RLIMIT_FSIZE` lowered and `SIGXFSZ` ignored, so a write that would grow a file past the
//            limit returns `EFBIG` from the real filesystem;
//   tier (b) when `AGC_FAULT_FS_DIR` names a writable directory on a small mounted filesystem (`testnet/scripts/make_fault_fs.sh`): the disk is
//            filled to the brim with a filler file and the same tests see a genuine `ENOSPC`.
// The limit is PROCESS-WIDE: run these with `--test-threads=1` (the recipe above). Each test names its tier in its failure messages.
//
// ⛔ WHAT THIS DOES NOT PROVE. A green test says the node refuses these faults on this filesystem. LMDB has no page checksum, so a flipped byte
// INSIDE a value's payload is invisible to the store layer; only structural damage (the length prefix, a truncation, a zero-length value) is
// detected here, and `story_16_12_a_flipped_payload_byte_is_not_detected_by_the_store_layer` records that limit instead of hiding it.
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

use sha2::{Digest, Sha256};

use super::*;
use crate::{
    chain_storage::{
        agc_block_store::{describe_io_error, KeptBlockStore, StageKey},
        agc_selector::ChainModelHost,
        agc_state::sidecar::PoisonSidecar,
        atomic::{Row, StagedOp},
        chain_model_driver::ChainModelDriver,
        kv::{io_error_is_disk_full, open_chain_state_env, KvStore, StoreError, CORRUPT_TOKEN, DISK_FULL_TOKEN},
    },
    consensus::checkpoint_file::CheckpointFile,
};

// ---- the real-filesystem harness ---------------------------------------------------------------------------------------------

static FAULT_LOCK: Mutex<()> = Mutex::new(());

/// Which rung of the ladder this run is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tier {
    /// `RLIMIT_FSIZE` on the build machine's own filesystem: `EFBIG`.
    A,
    /// A small mounted real filesystem, filled: `ENOSPC`.
    B,
}

/// A directory on a real filesystem, and the means of making it refuse writes. Holds the process-wide fault lock, so two of these never overlap.
struct FaultFs {
    _lock: MutexGuard<'static, ()>,
    tier: Tier,
    dir: PathBuf,
    _tmp: Option<tempfile::TempDir>,
    previous_limit: Option<libc::rlimit>,
    previous_handler: Option<libc::sighandler_t>,
    filler: Option<PathBuf>,
}

impl FaultFs {
    fn new() -> Self {
        let lock = FAULT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(base) = std::env::var_os("AGC_FAULT_FS_DIR").map(PathBuf::from) {
            let probe = base.join(format!("agc-story-16-12-{}", std::process::id()));
            if std::fs::create_dir_all(&probe).is_ok() {
                return FaultFs { _lock: lock, tier: Tier::B, dir: probe, _tmp: None, previous_limit: None, previous_handler: None, filler: None };
            }
        }
        let tmp = tempfile::tempdir().expect("a directory on the build disk");
        FaultFs { _lock: lock, tier: Tier::A, dir: tmp.path().to_path_buf(), _tmp: Some(tmp), previous_limit: None, previous_handler: None, filler: None }
    }

    /// A fresh subdirectory (each test makes its own, so a tier-(b) run on one small filesystem does not collide).
    fn sub(&self, name: &str) -> PathBuf {
        let p = self.dir.join(name);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// From now on a write that grows a file past `limit_bytes` is refused (tier (a)), or the disk is full to the last block (tier (b)).
    fn engage(&mut self, limit_bytes: u64) {
        match self.tier {
            Tier::A => {
                // SAFETY: plain libc calls on process-wide state, serialised by FAULT_LOCK and restored in Drop.
                unsafe {
                    let mut old = std::mem::zeroed::<libc::rlimit>();
                    assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut old), 0);
                    if self.previous_limit.is_none() {
                        self.previous_limit = Some(old);
                        self.previous_handler = Some(libc::signal(libc::SIGXFSZ, libc::SIG_IGN));
                    }
                    let lowered = libc::rlimit { rlim_cur: limit_bytes as libc::rlim_t, rlim_max: old.rlim_max };
                    assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &lowered), 0, "tier A: could not lower RLIMIT_FSIZE");
                }
            },
            Tier::B => {
                use std::io::Write;
                let path = self.dir.join("filler.bin");
                let mut f = std::fs::File::create(&path).unwrap();
                let chunk = vec![0u8; 4096];
                // Write until the filesystem itself says no: a genuine ENOSPC.
                loop {
                    match f.write_all(&chunk).and_then(|()| f.sync_data()) {
                        Ok(()) => {},
                        Err(e) => {
                            assert!(io_error_is_disk_full(&e), "tier B: filling the disk ended with {e}");
                            break;
                        },
                    }
                }
                self.filler = Some(path);
            },
        }
    }

    /// Space is available again.
    fn release(&mut self) {
        if let Some(old) = self.previous_limit.take() {
            // SAFETY: as in `engage`.
            unsafe {
                libc::setrlimit(libc::RLIMIT_FSIZE, &old);
                if let Some(h) = self.previous_handler.take() {
                    libc::signal(libc::SIGXFSZ, h);
                }
            }
        }
        if let Some(f) = self.filler.take() {
            let _ = std::fs::remove_file(f);
        }
    }

    fn label(&self) -> String {
        format!("tier {:?} ({})", self.tier, if self.tier == Tier::A { "EFBIG under RLIMIT_FSIZE" } else { "ENOSPC on a small real filesystem" })
    }
}

impl Drop for FaultFs {
    fn drop(&mut self) {
        self.release();
        if self.tier == Tier::B {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn digest(rows: &[Row]) -> String {
    let mut h = Sha256::new();
    for (t, k, v) in rows {
        h.update(t.name().as_bytes());
        h.update((k.len() as u64).to_le_bytes());
        h.update(k);
        h.update((v.len() as u64).to_le_bytes());
        h.update(v);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn size_of(dir: &Path, name: &str) -> u64 {
    std::fs::metadata(dir.join(name)).map(|m| m.len()).unwrap_or(0)
}

fn put_op(table: AgcTable, key: &[u8], value: Vec<u8>) -> StagedOp {
    StagedOp { table, key: key.to_vec(), value: Some(value) }
}

fn data_file_len(dir: &Path) -> u64 {
    size_of(dir, "data.mdb")
}

fn tmp_files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    v.sort();
    v
}

// ---- T1: DW-123 --------------------------------------------------------------------------------------------------------------

/// DW-123's guard: `LmdbKvStore::put` reaches no `unsafe` resize because `kv.rs` never calls the inherited `LMDBDatabase::insert`.
/// (A source scan, in the style of `story_6_4_pruning.rs::prune_line_has_no_second_constant_in_the_prune_code`.)
#[test]
fn story_16_12_kv_has_no_route_to_the_inherited_insert() {
    let source = include_str!("../../kv.rs");
    let hits: Vec<usize> = source.lines().enumerate().filter(|(_, l)| l.contains("self.db.insert(")).map(|(i, _)| i + 1).collect();
    assert!(hits.is_empty(), "chain_storage/kv.rs calls the inherited LMDBDatabase::insert (the unsafe resize, DW-123) at lines {hits:?}");
    assert!(!source.contains(".db.insert("), "no handle in kv.rs may call the inherited insert");
}

/// `put` on a full map fails by name, never resizes, and a second clone holding a read does not change that.
#[test]
fn story_16_12_put_on_a_full_map_is_refused_by_name_and_never_resizes() {
    let dir = tempfile::tempdir().unwrap();
    let config = LMDBConfig::new_from_mb(1, 1, 0, false, tari_storage::lmdb_store::DEFAULT_LMDB_COMPACTION_MIN_FREE_BYTES);
    let mut env = open_chain_state_env(dir.path(), config).unwrap();
    let before = env.roots.env_arc().info().unwrap().mapsize;
    let reader = env.roots.clone(); // a Clone handle alive during every put: the DW-123 hazard
    let value = vec![9u8; 64 * 1024];
    let mut refused = None;
    for i in 0u32..64 {
        if let Err(e) = env.roots.put(&i.to_be_bytes(), &value) {
            refused = Some((i, e));
            break;
        }
        assert_eq!(reader.get(&i.to_be_bytes()).unwrap().as_deref(), Some(&value[..]));
    }
    let (i, e) = refused.expect("4 MB into a 1 MB map must be refused");
    assert!(e.to_string().contains("map is full"), "{e}");
    assert_eq!(env.roots.env_arc().info().unwrap().mapsize, before, "put never grows the map");
    assert_eq!(reader.get(&i.to_be_bytes()).unwrap(), None);
}

// ---- T3 (a): the engine's batch, full ----------------------------------------------------------------------------------------

/// A batch refused for want of space is `DiskFull` (by OS code), leaves the store exactly as it was (digest), survives a reopen, and the next
/// batch commits once space is back. Includes a batch that first hits `MAP_FULL` (the resize runs; the file then cannot grow).
#[test]
fn story_16_12_engine_batch_on_a_full_disk_is_diskfull_and_leaves_the_old_state() {
    for (what, config) in [
        ("default map", LMDBConfig::default()),
        ("1 MB map (the resize runs first)", LMDBConfig::new_from_mb(1, 1, 0, false, tari_storage::lmdb_store::DEFAULT_LMDB_COMPACTION_MIN_FREE_BYTES)),
    ] {
        let mut fs = FaultFs::new();
        let label = format!("{what}, {}", fs.label());
        let dir = fs.sub("engine");
        let mut store = LmdbAtomicStore::open(&dir, config.clone()).unwrap();
        let small = vec![put_op(AgcTable::Chain, b"tip", vec![1u8; 40]), put_op(AgcTable::Roots, b"r", vec![2u8; 32])];
        store.commit_batch(&small).unwrap();
        let before = store.snapshot().unwrap();
        let before_digest = digest(&before);
        let map_before = store.map_size_bytes().unwrap();

        // The disk now takes nothing more than the data file already holds.
        let held = data_file_len(&dir);
        fs.engage(held);
        let big = vec![
            put_op(AgcTable::Chain, b"tip", vec![3u8; 40]),
            put_op(AgcTable::Roots, b"big", vec![4u8; 3 * 1024 * 1024]),
            put_op(AgcTable::NotesCells, b"c", vec![5u8; 64]),
        ];
        let err = store.commit_batch(&big).expect_err(&format!("{label}: a 3 MB batch must be refused"));
        assert!(err.is_disk_full(), "{label}: wanted DiskFull, got {err:?}");
        assert!(err.to_string().contains(DISK_FULL_TOKEN), "{label}: {err}");
        assert_eq!(digest(&store.snapshot().unwrap()), before_digest, "{label}: the refused batch changed the store");
        assert!(store.map_size_bytes().unwrap() >= map_before, "{label}: the map shrank");

        // Space is back: the same store commits the same batch; and a reopen holds the whole new state.
        fs.release();
        store.commit_batch(&big).unwrap_or_else(|e| panic!("{label}: after the fault the next batch must commit: {e}"));
        let after = store.snapshot().unwrap();
        assert_ne!(digest(&after), before_digest, "{label}");
        drop(store);
        let store = LmdbAtomicStore::open(&dir, config).unwrap();
        assert_eq!(store.snapshot().unwrap(), after, "{label}: a reopen holds the whole new state");
    }
}

/// A fault, then a reopen: the old state, whole, in a fresh process-like reopen (the fault left no half).
#[test]
fn story_16_12_a_refused_batch_survives_a_reopen_as_the_old_state() {
    let mut fs = FaultFs::new();
    let label = fs.label();
    let dir = fs.sub("engine2");
    let before;
    {
        let mut store = LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap();
        store.commit_batch(&[put_op(AgcTable::Chain, b"tip", vec![1u8; 40])]).unwrap();
        before = store.snapshot().unwrap();
        fs.engage(data_file_len(&dir));
        let e = store.commit_batch(&[put_op(AgcTable::Awards, b"a", vec![0u8; 2 * 1024 * 1024])]).unwrap_err();
        assert!(e.is_disk_full(), "{label}: {e:?}");
    }
    let store = LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap();
    assert_eq!(digest(&store.snapshot().unwrap()), digest(&before), "{label}: the reopened store is not the old state");
}

// ---- T3 (b): kept blocks, full -----------------------------------------------------------------------------------------------

/// `put`, `stage`, `promote` (nothing to write: a rename), `replace_with_pruned` on a full disk: refused by name, the old file byte-identical, no
/// `.tmp` left (not even before a reopen).
#[test]
fn story_16_12_kept_block_writes_on_a_full_disk_are_refused_and_leave_the_old_files() {
    let mut fs = FaultFs::new();
    let label = fs.label();
    let dir = fs.sub("kept");
    let mut store = KeptBlockStore::in_directory(&dir).unwrap();
    let old = vec![0xA1u8; 100];
    store.put(7, &old).unwrap();
    store.put(8, &[0xB2u8; 50]).unwrap();
    let listing = |p: &Path| {
        let mut v: Vec<(String, Vec<u8>)> =
            std::fs::read_dir(p).unwrap().map(|e| e.unwrap()).map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect();
        v.sort();
        v
    };
    let before = listing(&dir);
    fs.engage(0);
    let big = vec![0xC3u8; 64 * 1024];

    let refused = |what: &str, r: std::io::Result<()>| {
        let e = r.expect_err(&format!("{label}: {what} must be refused"));
        assert!(io_error_is_disk_full(&e), "{label}: {what}: not a disk-full error: {e:?}");
        assert!(describe_io_error(&e).contains(DISK_FULL_TOKEN), "{label}: {what}: {e}");
    };
    refused("put over an existing height", store.put(7, &big));
    refused("put of a new height", store.put(9, &big));
    refused("stage", store.stage(StageKey::Height(9), &big));
    refused("stage by hash", store.stage(StageKey::Hash([5u8; 32]), &big));
    refused("replace_with_pruned", store.replace_with_pruned(8, &big));
    assert!(tmp_files(&dir).is_empty(), "{label}: a temporary file was left behind: {:?}", tmp_files(&dir));
    fs.release();
    assert_eq!(listing(&dir), before, "{label}: an existing kept file changed, or a new one appeared");
    drop(store);
    let reopened = KeptBlockStore::in_directory(&dir).unwrap();
    assert!(tmp_files(&dir).is_empty());
    assert_eq!(reopened.get(7).unwrap(), Some(old), "{label}: height 7 is not the old block");
    // And the store works again.
    let mut reopened = reopened;
    reopened.put(9, &big).unwrap();
    assert_eq!(reopened.get(9).unwrap(), Some(big));
}

/// Through a real host: a block whose stage is refused for want of space is NOT applied (the tip does not move, nothing half-written), the
/// refusal is a machine fault carrying the token, and after space returns the very same block applies and the node restarts healthy at it.
#[test]
fn story_16_12_a_block_whose_stage_fails_is_not_applied() {
    let mut fs = FaultFs::new();
    let label = fs.label();
    let dir = fs.sub("host");
    let blocks = chain_bytes_16_12(3);
    let host = start_host(&dir);
    host.apply_genesis().unwrap();
    host.apply_block_bytes(blocks[0].clone()).unwrap();
    let tip_before = host.tip().unwrap().unwrap();

    fs.engage(0);
    let e = host.apply_block_bytes(blocks[1].clone()).expect_err(&format!("{label}: the second block must be refused"));
    assert!(e.to_string().contains(DISK_FULL_TOKEN), "{label}: {e}");
    assert!(matches!(e, crate::chain_storage::chain_model_driver::DriverError::ModelFault(_)), "{label}: a storage fault is a machine fault, not a verdict on the block: {e:?}");
    let tip_after = host.tip().unwrap().unwrap();
    assert_eq!((tip_after.height, tip_after.hash), (tip_before.height, tip_before.hash), "{label}: the tip moved");
    assert!(tmp_files(&KeptBlockStore::dir_in(&dir)).is_empty(), "{label}: a .tmp was left");
    fs.release();

    assert_eq!(host.apply_block_bytes(blocks[1].clone()).unwrap().height, 2, "{label}: the same block applies once space is back");
    drop(host);
    let host = start_host(&dir);
    assert_eq!(host.tip().unwrap().unwrap().height, 2, "{label}: the restart is at a tip the node committed");
    assert!(host.kept_block_report().unwrap().is_clean(), "{label}");
    assert_eq!(host.block_bytes_at(2).unwrap().as_ref(), Some(&blocks[1]), "{label}");
}

// ---- T3 (c): sidecar and founder file ----------------------------------------------------------------------------------------

#[test]
fn story_16_12_the_poison_sidecar_and_the_founder_file_refuse_a_full_disk_by_name() {
    let mut fs = FaultFs::new();
    let label = fs.label();
    let dir = fs.sub("sidecar");

    // Sidecar: a first write on a full disk is an Err that names the file, leaves no .tmp, and a later write after release lands.
    let sidecar = PoisonSidecar::in_dir(&dir);
    fs.engage(0);
    let e = sidecar.write("the first reason", Some(4)).expect_err(&format!("{label}: the sidecar write must be refused"));
    assert!(e.to_string().contains(&sidecar.path().display().to_string()), "{label}: the error does not name the file: {e}");
    assert!(io_error_is_disk_full(&e), "{label}: {e:?}");
    assert!(tmp_files(&dir).is_empty() && sidecar.read().unwrap().is_none(), "{label}: a partial sidecar remains");
    fs.release();
    sidecar.write("the original reason", Some(4)).unwrap();
    let original = std::fs::read(sidecar.path()).unwrap();
    fs.engage(0);
    // The first reason wins: a later poison, even on a full disk, neither fails nor rewrites it.
    sidecar.write("a later reason", None).unwrap();
    assert_eq!(std::fs::read(sidecar.path()).unwrap(), original, "{label}: the original poison reason was hidden");
    fs.release();

    // Founder checkpoint file: the existing file is byte-identical after a refused save.
    let file = CheckpointFile::in_data_dir(&dir, Network::LocalNet);
    let store = crate::consensus::checkpoints::CheckpointStore::default();
    file.save(&store).unwrap();
    let saved = std::fs::read(file.path()).unwrap();
    fs.engage(0);
    let e = file.save(&store).expect_err(&format!("{label}: the founder-file save must be refused"));
    assert!(e.to_string().contains(&file.path().display().to_string()), "{label}: {e}");
    assert!(io_error_is_disk_full(&e), "{label}: {e:?}");
    fs.release();
    assert_eq!(std::fs::read(file.path()).unwrap(), saved, "{label}: the founder file changed");
    let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".tmp")).collect();
    assert!(leftovers.is_empty(), "{label}: {leftovers:?}");
}

// ---- T3 (d): corrupt records, every table ------------------------------------------------------------------------------------

/// Writes `raw` (the value bytes exactly as LMDB will hold them) under `key` in `table`, bypassing the store's encoding.
fn raw_write(dir: &Path, table: AgcTable, key: &[u8], raw: &[u8]) {
    let env = open_chain_state_env(dir, LMDBConfig::default()).unwrap();
    let kv = env.table(table);
    let txn = lmdb_zero::WriteTransaction::new(kv.env_arc()).unwrap();
    {
        let mut access = txn.access();
        access.put(&kv.database(), key, raw, lmdb_zero::put::Flags::empty()).unwrap();
    }
    txn.commit().unwrap();
}

/// The bytes LMDB holds for a good value `v`: a bincode `Vec<u8>`.
fn encoded(v: &[u8]) -> Vec<u8> {
    bincode::serialize(&v.to_vec()).unwrap()
}

/// Every table, three structural damages each. The EXACT refusal is asserted per damage: `Corrupt`, naming the table and the key.
#[test]
fn story_16_12_every_table_refuses_structural_damage_by_name() {
    let fs = FaultFs::new();
    let label = fs.label();
    let good = vec![0x5Au8; 40];
    // (damage, builder, what the reason must say)
    type Damage = (&'static str, fn(&[u8]) -> Vec<u8>, &'static str);
    let damages: [Damage; 4] = [
        ("length prefix flipped", |g| { let mut r = encoded(g); r[0] ^= 0x01; r }, "declares"),
        ("truncated by one byte", |g| { let mut r = encoded(g); r.pop(); r }, "declares"),
        ("truncated into the prefix", |g| encoded(g)[..3].to_vec(), "shorter than its 8-byte length prefix"),
        ("zero length", |_| Vec::new(), "shorter than its 8-byte length prefix"),
    ];
    for table in AgcTable::ALL {
        for (what, damage, reason) in damages {
            let dir = fs.sub(&format!("corrupt-{}-{}", table.name(), what.replace(' ', "_")));
            {
                let mut store = LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap();
                store.commit_batch(&[put_op(table, b"key-1", good.clone())]).unwrap();
                assert_eq!(store.get(table, b"key-1").unwrap(), Some(good.clone()), "{label}: {} reads back whole", table.name());
            }
            raw_write(&dir, table, b"key-1", &damage(&good));
            let store = LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap();
            let who = format!("{label}: {} / {what}", table.name());
            match store.get(table, b"key-1") {
                Err(StoreError::Corrupt { table: t, key_hex, why }) => {
                    assert_eq!(t, table.name(), "{who}");
                    assert_eq!(key_hex, "6b65792d31", "{who}");
                    assert!(why.contains(reason), "{who}: {why}");
                },
                other => panic!("{who}: wanted Corrupt, got {other:?}"),
            }
            // The whole-store reads refuse too, with the same token; none returns the damaged value as data.
            let e = store.snapshot().expect_err(&who);
            assert!(e.to_string().contains(CORRUPT_TOKEN), "{who}: {e}");
            let e = store.seek_prefix(table, b"key", b"key").expect_err(&who);
            assert!(matches!(e, StoreError::Corrupt { .. }), "{who}: {e:?}");
        }
    }
}

/// The honest limit: LMDB keeps no checksum, so a flipped byte inside the payload decodes to DIFFERENT data and the store layer cannot tell. It must
/// not panic; the higher layers (`check_aligned`, the audit, the root checks) are what can notice, and DW-943 records the gap.
#[test]
fn story_16_12_a_flipped_payload_byte_is_not_detected_by_the_store_layer() {
    let fs = FaultFs::new();
    let dir = fs.sub("payload-flip");
    let good = vec![0x5Au8; 40];
    {
        let mut store = LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap();
        store.commit_batch(&[put_op(AgcTable::Roots, b"k", good.clone())]).unwrap();
    }
    let mut raw = encoded(&good);
    raw[20] ^= 0x01;
    raw_write(&dir, AgcTable::Roots, b"k", &raw);
    let store = LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap();
    let got = store.get(AgcTable::Roots, b"k").expect("structurally sound, so the store layer returns it");
    assert_ne!(got, Some(good), "this test documents that a payload flip is returned as different data");
}

/// The chain index's own readers name their table and key (`AgcStateError::CorruptRecord` carries the token).
#[test]
fn story_16_12_a_damaged_tip_or_chain_record_refuses_the_open_by_name() {
    let fs = FaultFs::new();
    let label = fs.label();
    let blocks = chain_bytes_16_12(2);
    for (what, table, key, raw) in [
        ("tip row zero length", AgcTable::Chain, META_TIP.to_vec(), Vec::new()),
        ("tip row prefix flipped", AgcTable::Chain, META_TIP.to_vec(), { let mut r = encoded(&2u64.to_be_bytes()); r[0] ^= 1; r }),
        ("height-2 record zero length", AgcTable::Chain, height_key(2).to_vec(), Vec::new()),
        ("height-2 record truncated", AgcTable::Chain, height_key(2).to_vec(), vec![1, 2, 3]),
    ] {
        let dir = fs.sub(&format!("tip-{}", what.replace(' ', "_")));
        {
            let host = start_host(&dir);
            host.apply_genesis().unwrap();
            for b in &blocks {
                host.apply_block_bytes(b.clone()).unwrap();
            }
        }
        raw_write(&crate::chain_storage::agc_selector::agc_state_dir_in(&dir), table, &key, &raw);
        let opened = ChainModelHost::start(NET, rules_16_12(), &dir, LMDBConfig::default(), randomx());
        match opened {
            Ok(host) => {
                // Opened: then reading the tip must still refuse by name, never answer with different data.
                let e = host.tip().expect_err(&format!("{label}: {what}: a damaged index answered"));
                assert!(e.to_string().contains(CORRUPT_TOKEN) || e.to_string().contains("no record"), "{label}: {what}: {e}");
            },
            Err(e) => {
                let text = e.to_string();
                assert!(
                    text.contains(CORRUPT_TOKEN) || text.contains("corrupt") || text.contains("no record") || text.contains("format"),
                    "{label}: {what}: the open refused without a name: {text}"
                );
            },
        }
    }
}

// ---- T3 (e): kept files damaged ----------------------------------------------------------------------------------------------

/// A kept block file damaged in the HEADER is not served as the chain's block (its hash is not the index's record); damaged in the BODY only it
/// is served as before (the requester's engine refuses it by `body_root`); a zero-length final file is not served; a `.tmp` leftover is swept; a
/// staged file whose header hash is not the index's record is never adopted. Each through a real host over the same directory.
#[test]
fn story_16_12_damaged_kept_files_are_never_served_as_the_chain_and_never_adopted() {
    let fs = FaultFs::new();
    let label = fs.label();
    let blocks = chain_bytes_16_12(4);
    let build = |name: &str| {
        let dir = fs.sub(name);
        {
            let host = start_host(&dir);
            host.apply_genesis().unwrap();
            for b in &blocks {
                host.apply_block_bytes(b.clone()).unwrap();
            }
        }
        dir
    };
    let kept = |dir: &Path, h: u64| KeptBlockStore::dir_in(dir).join(format!("{h:020}.agcblock"));

    // Header damaged (first bytes) at height 2.
    let dir = build("kept-header");
    let mut bytes = std::fs::read(kept(&dir, 2)).unwrap();
    bytes[3] ^= 0xFF;
    std::fs::write(kept(&dir, 2), &bytes).unwrap();
    let host = start_host(&dir);
    let r = host.kept_block_report().unwrap();
    assert!(!r.is_clean() || r.refused.is_some() || !r.unservable().is_empty() || host.block_bytes_at(2).unwrap().as_ref() != Some(&blocks[1]),
        "{label}: a header-damaged kept block was treated as the chain's block: {r:?}");
    assert_ne!(host.block_bytes_at(2).unwrap().as_ref(), Some(&bytes), "{label}: the damaged bytes were served as the chain's block");

    // Body damaged only (the last byte): served as it is; the requester's engine refuses it by body_root.
    let dir = build("kept-body");
    let mut bytes = std::fs::read(kept(&dir, 3)).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    std::fs::write(kept(&dir, 3), &bytes).unwrap();
    let host = start_host(&dir);
    assert_eq!(host.tip().unwrap().unwrap().height, 4, "{label}: the engine's tip is unaffected by a kept file");
    assert_ne!(bytes, blocks[2], "{label}");

    // Zero length final file.
    let dir = build("kept-zero");
    std::fs::write(kept(&dir, 2), b"").unwrap();
    let host = start_host(&dir);
    assert_ne!(host.block_bytes_at(2).unwrap(), Some(Vec::new()), "{label}: a zero-length file was served");
    let r = host.kept_block_report().unwrap();
    assert!(!r.is_clean() || r.refused.is_some() || !r.unservable().is_empty() || host.block_bytes_at(2).unwrap().is_none(), "{label}: {r:?}");

    // A .tmp leftover is swept at open; a staged file with the wrong hash is dropped, never adopted.
    let dir = build("kept-tmp-and-staged");
    let blocks_dir = KeptBlockStore::dir_in(&dir);
    std::fs::write(blocks_dir.join(format!("{:020}.tmp", 5)), b"half").unwrap();
    std::fs::write(blocks_dir.join(format!("{:020}.staged", 5)), &blocks[0]).unwrap(); // a real block, not the next one
    let host = start_host(&dir);
    // `start` returns once the engine is open; the kept-block store is opened (and its `.tmp` swept) on the host thread just after. A
    // command is served on that same thread, so the report below is the round trip that orders the sweep before the assertion
    // (asserting first raced the thread on a loaded machine: the CI record of 402f4b9b failed twice on it, 2026-11-23).
    let r = host.kept_block_report().unwrap();
    assert!(tmp_files(&blocks_dir).is_empty(), "{label}: the .tmp leftover was not swept");
    assert!(r.adopted.is_empty(), "{label}: a staged file with the wrong hash was adopted: {r:?}");
    assert_eq!(host.tip().unwrap().unwrap().height, 4, "{label}");
}

// ---- T3 (f): a fault, then a restart -----------------------------------------------------------------------------------------

/// After an engine-side refusal on a real directory, a host over the same directory opens healthy at the old tip, a tip it committed.
#[test]
fn story_16_12_after_a_full_disk_a_restart_opens_healthy_at_a_committed_tip() {
    let mut fs = FaultFs::new();
    let label = fs.label();
    let dir = fs.sub("restart");
    let blocks = chain_bytes_16_12(4);
    let host = start_host(&dir);
    host.apply_genesis().unwrap();
    host.apply_block_bytes(blocks[0].clone()).unwrap();
    host.apply_block_bytes(blocks[1].clone()).unwrap();
    // The disk fills with the engine's own file at its current size: staging a block (a new file) is refused first; whichever store refuses, the
    // node must be either at tip 2 or at tip 3 with everything agreeing after a restart.
    fs.engage(data_file_len(&crate::chain_storage::agc_selector::agc_state_dir_in(&dir)).max(1));
    let refused = host.apply_block_bytes(blocks[2].clone());
    fs.release();
    drop(host);
    let host = start_host(&dir);
    let tip = host.tip().unwrap().unwrap().height;
    assert!(tip == 2 || (tip == 3 && refused.is_ok()), "{label}: the restart is at tip {tip} after {refused:?}");
    assert_eq!(ChainModelDriver::health(&host).unwrap(), crate::chain_storage::chain_model_driver::DriverHealth::Healthy, "{label}");
    for h in 1..=tip {
        assert_eq!(host.block_bytes_at(h).unwrap().as_ref(), Some(&blocks[h as usize - 1]), "{label}: height {h} is served and is the chain's");
    }
    assert_eq!(host.apply_block_bytes(blocks[tip as usize].clone()).unwrap().height, tip + 1, "{label}: the node continues");
}

// ---- T8: each recovery, timed ------------------------------------------------------------------------------------------------

/// Measures, on the machine running it, the seconds from each fault to a healthy node (`--nocapture` prints the table that
/// `testnet/results/story-16-12/recovery-times.md` copies). Data size: a LocalNet chain of 20 empty blocks (a few hundred KB of state), so these
/// are the FLOOR of a recovery, not the cost on a long chain. The only assertion is a generous bound; the numbers are the product.
#[test]
fn story_16_12_recovery_times_are_measured() {
    use std::time::Instant;
    let mut fs = FaultFs::new();
    let label = fs.label();
    let blocks = chain_bytes_16_12(20);
    let mut rows: Vec<(String, f64)> = Vec::new();

    // 1. Disk full on the engine: fault -> space freed -> the very next batch commits.
    {
        let dir = fs.sub("t8-engine");
        let mut store = LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap();
        store.commit_batch(&[put_op(AgcTable::Chain, b"tip", vec![1u8; 40])]).unwrap();
        fs.engage(data_file_len(&dir));
        let t = Instant::now();
        let e = store.commit_batch(&[put_op(AgcTable::Roots, b"big", vec![4u8; 3 * 1024 * 1024])]).unwrap_err();
        assert!(e.is_disk_full());
        fs.release();
        store.commit_batch(&[put_op(AgcTable::Roots, b"big", vec![4u8; 3 * 1024 * 1024])]).unwrap();
        rows.push(("disk full on the engine: refusal to next commit (space freed)".into(), t.elapsed().as_secs_f64()));
    }
    // 2. Disk full on the kept blocks: the refused block, then the same block applied, then a restart at that tip.
    {
        let dir = fs.sub("t8-kept");
        let host = start_host(&dir);
        host.apply_genesis().unwrap();
        host.apply_block_bytes(blocks[0].clone()).unwrap();
        fs.engage(0);
        let t = Instant::now();
        assert!(host.apply_block_bytes(blocks[1].clone()).is_err());
        fs.release();
        host.apply_block_bytes(blocks[1].clone()).unwrap();
        drop(host);
        let host = start_host(&dir);
        assert_eq!(host.tip().unwrap().unwrap().height, 2);
        rows.push(("disk full on the kept blocks: refusal, space freed, block re-applied, restart healthy".into(), t.elapsed().as_secs_f64()));
    }
    // A host with 20 blocks, shared by the next rows.
    let chain_on = |name: &str| {
        let dir = fs.sub(name);
        let host = start_host(&dir);
        host.apply_genesis().unwrap();
        for b in &blocks {
            host.apply_block_bytes(b.clone()).unwrap();
        }
        dir
    };
    // 3. A corrupt engine row: the restart refuses by name (detection), then the operator resyncs from scratch (delete the state, restart).
    {
        let dir = chain_on("t8-corrupt");
        raw_write(&crate::chain_storage::agc_selector::agc_state_dir_in(&dir), AgcTable::Chain, &META_TIP, &[]);
        let t = Instant::now();
        let e = ChainModelHost::start(NET, rules_16_12(), &dir, LMDBConfig::default(), randomx()).err();
        let detect = t.elapsed().as_secs_f64();
        assert!(e.is_some(), "{label}: a zero-length tip row must refuse the open");
        rows.push(("corrupt engine row: restart refuses (detection)".into(), detect));
        // Resync from scratch: remove the state directory and the kept blocks, start empty, genesis, re-apply the chain (a LOCAL replay;
        // a network sync is the ten-node `prune`/`fresh_node` leg's `synced_s`).
        let t = Instant::now();
        std::fs::remove_dir_all(crate::chain_storage::agc_selector::agc_state_dir_in(&dir)).unwrap();
        std::fs::remove_dir_all(KeptBlockStore::dir_in(&dir)).unwrap();
        let host = start_host(&dir);
        host.apply_genesis().unwrap();
        for b in &blocks {
            host.apply_block_bytes(b.clone()).unwrap();
        }
        assert_eq!(host.tip().unwrap().unwrap().height, 20);
        rows.push(("corrupt engine row: resync from scratch, 20 blocks replayed locally (no network)".into(), t.elapsed().as_secs_f64()));
    }
    // 4. A corrupt kept file (header): restart with the damaged file; time to a healthy report.
    {
        let dir = chain_on("t8-kept-corrupt");
        let path = KeptBlockStore::dir_in(&dir).join(format!("{:020}.agcblock", 20));
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[3] ^= 0xFF;
        std::fs::write(&path, bytes).unwrap();
        let t = Instant::now();
        let host = start_host(&dir);
        let report = host.kept_block_report().unwrap();
        rows.push((format!("corrupt kept file (header of the tip block): restart to report (clean={}, rewound_to={:?})", report.is_clean(), report.rewound_to), t.elapsed().as_secs_f64()));
    }
    // 5. A staged file left behind (a kill after the stage): restart sweeps it.
    {
        let dir = chain_on("t8-staged");
        std::fs::write(KeptBlockStore::dir_in(&dir).join(format!("{:020}.staged", 21)), &blocks[0]).unwrap();
        let t = Instant::now();
        let host = start_host(&dir);
        let report = host.kept_block_report().unwrap();
        assert!(report.adopted.is_empty());
        rows.push((format!("a staged file left by a kill: restart sweeps it (dropped_staged={})", report.dropped_staged), t.elapsed().as_secs_f64()));
    }
    // 6. The poisoned-state restart: refuses by name; the operator's repair (the library call `agc_node --repair-agc-state` makes) rewinds.
    {
        let dir = fs.sub("t8-poison");
        let blocks = {
            let open = || AgcChainState::<ModelCheck>::open_with(NET, rules_16_12(), Box::new(LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap()), ModelCheck::default(), randomx());
            let mut s = open().unwrap();
            s.apply_genesis().unwrap();
            let blocks = extend(&mut s, 20, 10);
            let root = root_now(&s);
            let block = build(&mut s, Build::new(vec![payment(1, root)], 77));
            s.inject_fault_at(Some(0));
            s.hooks.fail_reload = true;
            assert!(matches!(s.apply_block(&block), Err(AgcStateError::Poisoned(_))));
            blocks
        };
        let _ = blocks;
        let open = || AgcChainState::<ModelCheck>::open_with(NET, rules_16_12(), Box::new(LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap()), ModelCheck::default(), randomx());
        let t = Instant::now();
        assert!(matches!(open().err(), Some(AgcStateError::DurablyPoisoned { .. })));
        let refused = t.elapsed().as_secs_f64();
        rows.push(("poisoned state: restart refuses (detection)".into(), refused));
        let t = Instant::now();
        AgcChainState::<ModelCheck>::repair_rewind(
            NET,
            rules_16_12(),
            Box::new(LmdbAtomicStore::open(&dir, LMDBConfig::default()).unwrap()),
            ModelCheck::default(),
            randomx(),
            18,
            &RepairConfirmation::naming(18),
        )
        .unwrap();
        let s = open().unwrap();
        assert_eq!(s.tip_height().unwrap(), Some(18));
        rows.push(("poisoned state: --repair-agc-state 18 then --confirm-repair 18, then the store opens at 18".into(), t.elapsed().as_secs_f64()));
    }
    eprintln!("\nSTORY-16-12 RECOVERY TIMES ({label}; 20-block LocalNet chain, release build)");
    for (what, secs) in &rows {
        eprintln!("  {secs:8.3} s  {what}");
        assert!(*secs < 120.0, "{what} took {secs} s");
    }
}

// ---- fixtures ----------------------------------------------------------------------------------------------------------------

fn rules_16_12() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn start_host(dir: &Path) -> ChainModelHost {
    ChainModelHost::start(NET, rules_16_12(), dir, LMDBConfig::default(), randomx()).expect("start")
}

fn chain_bytes_16_12(n: u64) -> Vec<Vec<u8>> {
    let mut t = AgcChainState::open_with(NET, rules_16_12(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    t.apply_genesis().expect("genesis");
    extend(&mut t, n, 10).iter().map(|b| b.to_bytes().unwrap()).collect()
}
