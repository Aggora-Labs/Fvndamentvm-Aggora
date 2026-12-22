//! Story 12.6: a panic is the task's, not the process's.
//!
//! The hook logs the panic (log, a file, stderr) and RETURNS. Rust then unwinds the panicking task and tokio reports it as a
//! `JoinError`; the rest of the node keeps serving. No profile sets `panic = "abort"` (and none may), and `overflow-checks`
//! stays on in release, so an overflow ends its task instead of wrapping. Chain state stays honest by another road: a
//! poisoned engine refuses every verb (`PoisonSidecar`), it never needs the process to die.
//!
//! Nothing here may panic or `unwrap`: a panic inside a panic hook aborts the process, which is the failure this removes.

use std::{
    fs::OpenOptions,
    io::Write,
    panic,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use log::error;

/// The file the panic line is written to, in the working directory.
pub const PANIC_LOG_FILE: &str = "minotari-node-panic.log";

fn timestamp() -> String {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => chrono::DateTime::from_timestamp(i64::try_from(d.as_secs()).unwrap_or(0), d.subsec_nanos())
            .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_else(|| "unknown time".to_string()),
        Err(_) => "unknown time".to_string(),
    }
}

/// Installs the process-wide hook, logging to [`PANIC_LOG_FILE`].
pub fn install_panic_hook() {
    install_panic_hook_to(PathBuf::from(PANIC_LOG_FILE));
}

/// As [`install_panic_hook`], with the file chosen by the caller (tests). A file that cannot be written is ignored.
pub fn install_panic_hook_to(log_file: PathBuf) {
    panic::set_hook(Box::new(move |panic_info| {
        let location = panic_info
            .location()
            .map(|loc| format!("{} file: '{}', line: {}", timestamp(), loc.file(), loc.line()))
            .unwrap_or_else(|| "unknown location".to_string());

        let message = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Unknown panic message".to_string()
        };

        error!(target: "minotari::base_node", "Panic occurred at {location}: {message}");

        let line = format!("Panic at {location}: {message}\n");
        // Best effort, never `unwrap`: a failure here must not become a panic in the hook.
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_file) {
            let _ = file.write_all(line.as_bytes());
        }
        let _ = std::io::stderr().write_all(line.as_bytes());
        // Return: the panicking task unwinds; the process keeps running.
    }));
}
