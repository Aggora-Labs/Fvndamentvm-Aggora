//! Story 12.28 (DW-626, V12.27-3; Vikram's `vikram_12_27_a_blocked_log_sink_does_not_stop_the_hard_exit`). Its own test binary, because it
//! installs the process-wide logger. A log sink that blocks every `error` record must not stop the hard exit.

/// **V12.27-3 (Vikram, Story 12.27 attack).** The escape from a hang passes through a BLOCKING log call before each of its two
/// actions: `exit_when_chain_model_dies_with` logs at `error` before it triggers the shutdown and before it spawns the backstop, and
/// the backstop logs at `error` before it calls `exit`. Both reach the console (threshold `warn`) and a rolling file under the
/// base path (`log4rs_sample.yml`). A stdout nobody drains (a full pipe, a terminal at XOFF, a stuck journald stream) or a hung disk
/// that holds the log file (D-219 names disk hangs as covered) blocks that call: the watchdog fires, but no shutdown starts, no
/// backstop is spawned, and the process never exits. The zombie of V12.17-1 again. Here a logger that blocks every `error` record
/// stands in for the blocked sink; the exit is injected as in the story's own test.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vikram_12_27_a_blocked_log_sink_does_not_stop_the_hard_exit() {
    use std::sync::{Arc, Condvar, Mutex};
    type Gate = Arc<(Mutex<bool>, Condvar)>;
    struct Blocking(Gate);
    impl log::Log for Blocking {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            if r.level() <= log::Level::Error {
                let (m, c) = &*self.0;
                let mut open = m.lock().unwrap();
                while !*open {
                    open = c.wait(open).unwrap();
                }
            }
        }
        fn flush(&self) {}
    }
    struct Release(Gate);
    impl Drop for Release {
        fn drop(&mut self) {
            *self.0 .0.lock().unwrap() = true;
            self.0 .1.notify_all();
        }
    }
    let gate: Gate = Arc::new((Mutex::new(false), Condvar::new()));
    log::set_boxed_logger(Box::new(Blocking(gate.clone()))).expect("no other logger in this test binary");
    log::set_max_level(log::LevelFilter::Error);
    let _release = Release(gate.clone());
    let fatal = Arc::new(tari_core::chain_storage::chain_model_driver::ChainModelFatal::new());
    let shutdown = tari_shutdown::Shutdown::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let grace = std::time::Duration::from_millis(300);
    let _task = tokio::spawn(agc_node::exit_when_chain_model_dies_with(fatal.clone(), shutdown, grace, move |code| {
        let _ = tx.send(code);
    }));
    fatal.fire("the watchdog judged a stall (a hung data disk, which holds the log file too)");
    let got = tokio::task::spawn_blocking(move || rx.recv_timeout(grace * 10)).await.unwrap();
    assert_eq!(
        got.ok(),
        Some(102),
        "the fatal signal fired, but with the log sink blocked the hard exit never ran within 10x the grace: the process stays a zombie"
    );
}
