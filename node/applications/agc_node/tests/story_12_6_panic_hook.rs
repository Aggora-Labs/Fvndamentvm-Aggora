//! Story 12.6: a panic ends its task, not the process. The hook is process-global, so this file holds one test.

use std::time::Duration;

use agc_node::panic_hook::install_panic_hook_to;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_panicking_task_dies_and_its_siblings_and_the_process_live() {
    let dir = std::env::temp_dir().join(format!("agc-12-6-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("panic.log");
    install_panic_hook_to(log.clone());

    let sibling = tokio::spawn(async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        7u8
    });
    let bad = tokio::spawn(async { panic!("story 12.6 test panic") });
    let err = bad.await.expect_err("the task panicked");
    assert!(err.is_panic());
    let blocking = tokio::task::spawn_blocking(|| -> u8 { panic!("blocking panic") }).await;
    assert!(blocking.expect_err("panicked").is_panic());
    assert_eq!(sibling.await.unwrap(), 7, "a sibling task is unaffected");

    let written = std::fs::read_to_string(&log).unwrap();
    assert!(written.contains("story 12.6 test panic"), "{written}");

    // A log file that cannot be created must not turn the hook into a second panic (which aborts the process).
    install_panic_hook_to(dir.join("no-such-dir").join("panic.log"));
    assert!(tokio::spawn(async { panic!("unwritable log") }).await.unwrap_err().is_panic());
    assert_eq!(tokio::spawn(async { 1u8 }).await.unwrap(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
