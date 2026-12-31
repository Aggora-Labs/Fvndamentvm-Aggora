// SPDX-License-Identifier: BSD-3-Clause

//! The stop signals of a node that runs without a terminal (`--non-interactive-mode`): SIGINT (Ctrl-C) and SIGTERM (`kill`,
//! `systemctl stop`). The first one asks for an orderly stop. SIGHUP is left as the parent set it, so `nohup` works as before.

use std::{io, thread, time::Duration};

use tari_shutdown::{Shutdown, ShutdownSignal};

/// How long an orderly stop may take before the process ends itself. It is above the longest silence measured on the chain
/// thread (44 s, a reorganisation of 1420 blocks) and below the 90 s that systemd waits before it kills a unit. Ending the
/// process then is safe: the node is built to open again at its last saved block.
pub const STOP_HARD_EXIT_GRACE: Duration = Duration::from_secs(60);

/// Listens for the stop signals. The returned signal fires at the first one. From then on the process ends by `exit`, with 128
/// plus the signal number, if a second one arrives or if `grace` runs out first.
///
/// The signals are caught when this returns. The caller shuts the node down once it has started, so a stop asked for during
/// the start is kept.
pub fn watch(grace: Duration, exit: impl FnOnce(i32) + Send + 'static) -> io::Result<ShutdownSignal> {
    // A thread and a runtime of its own, and no logging: a stuck node must not hold up the second signal or the time limit.
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let mut signals = {
        let _guard = runtime.enter();
        Signals::new()?
    };
    let asked = Shutdown::new();
    let requested = asked.to_signal();
    thread::Builder::new().name("agc-stop-signals".into()).spawn(move || {
        runtime.block_on(async move {
            let first = signals.recv().await;
            asked.trigger();
            let last = tokio::select! {
                second = signals.recv() => second,
                () = tokio::time::sleep(grace) => first,
            };
            exit(128 + last);
        });
    })?;
    Ok(requested)
}

#[cfg(unix)]
struct Signals {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Signals {
    fn new() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    /// The number of the next signal.
    async fn recv(&mut self) -> i32 {
        use tokio::signal::unix::SignalKind;
        tokio::select! {
            _ = self.interrupt.recv() => SignalKind::interrupt().as_raw_value(),
            _ = self.terminate.recv() => SignalKind::terminate().as_raw_value(),
        }
    }
}

/// Without unix signals there is only Ctrl-C, numbered 2 like SIGINT.
#[cfg(windows)]
struct Signals(tokio::signal::windows::CtrlC);

#[cfg(windows)]
impl Signals {
    fn new() -> io::Result<Self> {
        Ok(Self(tokio::signal::windows::ctrl_c()?))
    }

    async fn recv(&mut self) -> i32 {
        self.0.recv().await;
        2
    }
}

#[cfg(all(test, unix))]
mod test {
    use std::{sync::mpsc, time::Instant};

    use super::*;

    fn send(signal: &str) {
        let pid = std::process::id().to_string();
        let status = std::process::Command::new("kill").args([signal, &pid]).status().expect("kill");
        assert!(status.success(), "kill {signal}");
    }

    fn wait_for_the_request(requested: &ShutdownSignal) {
        let until = Instant::now() + Duration::from_secs(5);
        while !requested.is_triggered() {
            assert!(Instant::now() < until, "no stop was asked for within 5 s");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// One test, because a signal reaches the whole test process: both signals ask for a stop, a second one ends at once, and
    /// the time limit ends a stop that does not finish.
    #[test]
    fn sigint_and_sigterm_ask_for_a_stop_and_a_second_one_or_the_time_limit_ends_the_process() {
        for (first, second, grace, code) in [
            ("-TERM", Some("-INT"), Duration::from_secs(600), 128 + 2),
            ("-INT", None, Duration::from_millis(500), 128 + 2),
            ("-TERM", None, Duration::from_millis(500), 128 + 15),
        ] {
            let (ended, exits) = mpsc::channel();
            let requested = watch(grace, move |c| ended.send(c).expect("the test listens")).expect("listen");
            assert!(!requested.is_triggered(), "nothing was sent yet");
            send(first);
            wait_for_the_request(&requested);
            if let Some(second) = second {
                assert!(exits.try_recv().is_err(), "the first signal does not end the process");
                send(second);
            }
            assert_eq!(exits.recv_timeout(Duration::from_secs(5)), Ok(code), "{first} then {second:?}");
        }
    }
}
