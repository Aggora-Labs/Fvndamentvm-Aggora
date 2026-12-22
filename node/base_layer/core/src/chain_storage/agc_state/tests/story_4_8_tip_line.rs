// Copyright 2026. The AggoraCoin Project
//
// Story 4.8 (T2): the tip line. One structured `info!` line, `AGC_BLOCK_TIP height=.. hash=.. bytes=.. payments=.. source=..`, where a block becomes this node's
// tip: the one place (`publish_applied_block`) that an apply and a reorg both end in. Node-local: no peer and no block can observe it.
//   cd node && cargo test --release -p tari_core --lib story_4_8_tip_line -- --test-threads=1
use std::sync::{Arc, Mutex};

use super::*;
use crate::chain_storage::{
    agc_selector::{tip_line, ChainModelHost, TipSource, TIP_LOG_TARGET},
    chain_model_driver::ChainModelDriver,
};

struct Capture(Mutex<Vec<String>>);

impl log::Log for Capture {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target() == TIP_LOG_TARGET
    }

    fn log(&self, r: &log::Record) {
        if r.target() == TIP_LOG_TARGET {
            self.0.lock().unwrap().push(r.args().to_string());
        }
    }

    fn flush(&self) {}
}

static CAPTURE: Capture = Capture(Mutex::new(Vec::new()));

fn rules() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn twin() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn host_in(dir: &std::path::Path) -> Arc<ChainModelHost> {
    let host = ChainModelHost::start(NET, rules(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    host.apply_genesis().expect("genesis");
    Arc::new(host)
}

#[test]
fn the_tip_line_has_the_five_fields_in_order_for_every_source() {
    let hash = [0xab; 32];
    for (src, name) in [(TipSource::Peer, "peer"), (TipSource::Local, "local"), (TipSource::Reorg, "reorg")] {
        let l = tip_line(7, &hash, 1234, Some(5), src);
        assert_eq!(l, format!("AGC_BLOCK_TIP height=7 hash={} bytes=1234 payments=5 source={name}", "ab".repeat(32)));
    }
    assert!(tip_line(1, &hash, 9, None, TipSource::Local).contains("payments=? "), "an undecodable body is said, not counted as zero");
}

/// The line is logged ONCE for each block that becomes a tip, with `source=peer` for a pushed block and `source=local` for one that arrived without a peer
/// (the miner's submit, the synchronizer), and never for a refused or an already-known block.
#[test]
fn the_tip_line_is_logged_once_per_tip_change_with_the_right_source() {
    // Install the capture once for this test process; if another logger already owns the slot the test says so rather than passing vacuously.
    log::set_logger(&CAPTURE).expect("no other logger may own the process in this test binary");
    log::set_max_level(log::LevelFilter::Info);
    CAPTURE.0.lock().unwrap().clear();

    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let mut t = twin();
    let blocks = extend(&mut t, 2, 10);

    h.apply_block_bytes_from(blocks[0].to_bytes().unwrap(), Some(b"peer".to_vec())).unwrap();
    h.apply_block_bytes(blocks[1].to_bytes().unwrap()).unwrap();
    // known again and junk: neither is a tip change
    assert!(h.apply_block_bytes(blocks[1].to_bytes().unwrap()).is_err());
    assert!(h.apply_block_bytes(vec![1, 2, 3]).is_err());

    let lines = CAPTURE.0.lock().unwrap().clone();
    assert_eq!(lines.len(), 2, "one line per tip change, none for a refusal: {lines:?}");
    let h0 = blocks[0].hash_for_network(NET);
    let hex0: String = h0.as_slice().iter().map(|b| format!("{b:02x}")).collect();
    assert!(lines[0].starts_with("AGC_BLOCK_TIP height=1 hash="), "{}", lines[0]);
    assert!(lines[0].contains(&hex0), "{}", lines[0]);
    assert!(lines[0].contains(&format!("bytes={}", blocks[0].to_bytes().unwrap().len())), "{}", lines[0]);
    assert!(lines[0].ends_with("source=peer"), "{}", lines[0]);
    assert!(lines[1].starts_with("AGC_BLOCK_TIP height=2 "), "{}", lines[1]);
    assert!(lines[1].ends_with("source=local"), "{}", lines[1]);
    assert!(lines.iter().all(|l| l.contains("payments=0")), "{lines:?}");
}
