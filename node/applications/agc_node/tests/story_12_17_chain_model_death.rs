//! Story 12.17 (DW-576): a panic on the chain-model thread ends the process non-zero within 5 s. The panic hook is process-global,
//! so this file holds one test. The thread panics through the same `UnwindGuard` the real `agc-chain-model` thread holds; the real
//! host thread's own panic is proved in tari_core (`a_host_thread_panic_fires_the_fatal_signal_and_a_clean_drop_does_not`).

use std::{sync::Arc, time::{Duration, Instant}};

use agc_node::{chain_model_exit_status, exit_when_chain_model_dies};
use tari_core::chain_storage::chain_model_driver::{ChainModelFatal, UnwindGuard};
use tari_shutdown::Shutdown;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chain_model_thread_panic_ends_the_process_nonzero_within_5s() {
    let fatal = Arc::new(ChainModelFatal::new());
    let shutdown = Shutdown::new();
    let signal = shutdown.to_signal();
    let watcher = tokio::spawn(exit_when_chain_model_dies(fatal.clone(), shutdown.clone()));

    let started = Instant::now();
    let guard_fatal = fatal.clone();
    let joined = std::thread::Builder::new()
        .name("agc-chain-model".into())
        .spawn(move || {
            let _guard = UnwindGuard::new(guard_fatal);
            panic!("story 12.17 test panic");
        })
        .unwrap()
        .join();
    assert!(joined.is_err(), "the thread really panicked");

    tokio::time::timeout(Duration::from_secs(5), watcher).await.expect("within 5 s").unwrap().expect("a death");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(signal.is_triggered(), "the node's Shutdown was triggered");
    let err = chain_model_exit_status(Some(&fatal)).expect_err("a dead thread ends the node with an error");
    assert_ne!(err.exit_code as i32, 0, "the exit is non-zero");
    // A clean shutdown (the guard never fired) exits 0.
    assert!(chain_model_exit_status(Some(&ChainModelFatal::new())).is_ok());
    assert!(chain_model_exit_status(None).is_ok());
}
