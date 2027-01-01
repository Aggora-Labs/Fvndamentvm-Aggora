// Copyright 2026. The AggoraCoin Project
//
// Story 12.27 (D-219 section 2, DW-611): **a chain-model thread that is stuck stops the node.**
//
// Story 12.17 ends the process when the chain-model thread PANICS. A thread that HANGS (a `bb` pipe read has no
// timeout, a lock, a disk) is the same zombie: it keeps its peers and answers nothing, and nothing polls `health()`
// after start-up. This module judges PROGRESS, not latency. The chain-model thread bumps a heartbeat at every point
// where it makes headway (a command started and finished, a block applied, a RandomX VM built, a `bb` call) and keeps
// an "in flight" flag while it serves a command. A watchdog on a plain `std::thread` (not a tokio task: a stuck runtime
// must not silence it) fires `ChainModelFatal` when a command is in flight and the heartbeat has not moved for
// `CHAIN_MODEL_STALL`. It judges no proof and blames no peer: a stall bans nobody and calls no block bad.
//
// Rejected (D-219): polling `try_status` (it reads Busy during an honest 720-block reorg), and a read timeout on the
// `bb` pipe (a timed out verify cannot say valid or invalid, DW-235).
//
// Process lifecycle only. Nothing here is consensus-visible and nothing changes a byte on the wire.
use std::{
    cell::RefCell,
    sync::{
        Arc,
        Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use super::chain_model_driver::{ChainModelFatal, UnwindGuard};

/// **How long a command may be in flight with no heartbeat before the node ends itself.** Set from the measured worst
/// honest single step (see the Change Log of Story 12.27), at least ten times it. ⚠️ A process paused for longer than
/// this (SIGSTOP, a VM pause, heavy swap) while a command is in flight also fires the watchdog: that is the accepted
/// cost.
pub const CHAIN_MODEL_STALL: Duration = Duration::from_secs(120);

/// How the progress of the chain-model thread is told to the watchdog.
#[derive(Debug)]
pub struct Heartbeat {
    beats: AtomicU64,
    in_flight: AtomicBool,
    /// The stall bound, in milliseconds (tests shorten it).
    stall_ms: AtomicU64,
}

impl Default for Heartbeat {
    fn default() -> Self {
        Self {
            beats: AtomicU64::new(0),
            in_flight: AtomicBool::new(false),
            stall_ms: AtomicU64::new(u64::try_from(CHAIN_MODEL_STALL.as_millis()).unwrap_or(u64::MAX)),
        }
    }
}

impl Heartbeat {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn beat(&self) {
        self.beats.fetch_add(1, Ordering::SeqCst);
    }

    pub fn beats(&self) -> u64 {
        self.beats.load(Ordering::SeqCst)
    }

    pub fn in_flight(&self) -> bool {
        self.in_flight.load(Ordering::SeqCst)
    }

    pub fn stall(&self) -> Duration {
        Duration::from_millis(self.stall_ms.load(Ordering::SeqCst))
    }

    #[cfg(test)]
    pub(crate) fn set_stall_for_test(&self, d: Duration) {
        self.stall_ms
            .store(u64::try_from(d.as_millis()).unwrap_or(u64::MAX), Ordering::SeqCst);
    }

    /// Mark a command in flight until the returned guard drops. A drop guard, so an early return, a `?` or an unwind
    /// clears it.
    pub fn command(self: &Arc<Self>) -> InFlight {
        self.beat();
        self.in_flight.store(true, Ordering::SeqCst);
        InFlight {
            heartbeat: self.clone(),
        }
    }
}

/// A command is being served; see [`Heartbeat::command`].
pub struct InFlight {
    heartbeat: Arc<Heartbeat>,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.heartbeat.beat();
        self.heartbeat.in_flight.store(false, Ordering::SeqCst);
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Heartbeat>>> = const { RefCell::new(None) };
}

/// Make `heartbeat` the one [`beat`] bumps on THIS thread, for the life of the returned guard. The chain-model thread
/// installs its own; every other thread has none, so a `beat()` there is a no-op.
pub fn install(heartbeat: Arc<Heartbeat>) -> InstalledHeartbeat {
    CURRENT.with(|c| *c.borrow_mut() = Some(heartbeat));
    InstalledHeartbeat
}

pub struct InstalledHeartbeat;

impl Drop for InstalledHeartbeat {
    fn drop(&mut self) {
        let _ = CURRENT.try_with(|c| *c.borrow_mut() = None);
    }
}

/// The heartbeat installed on this thread, if any. A thread that starts workers and waits for them hands them this, so
/// that the work they finish counts as progress of the command that waits.
pub(crate) fn current() -> Option<Arc<Heartbeat>> {
    CURRENT.try_with(|c| c.borrow().clone()).ok().flatten()
}

/// **The heartbeat point.** Called where the chain-model thread makes headway: a block applied, a VM built, a `bb`
/// call. Cheap (one atomic add) and a no-op on any thread that installed none.
pub fn beat() {
    let _ = CURRENT.try_with(|c| {
        if let Some(h) = c.borrow().as_ref() {
            h.beat();
        }
    });
}

/// The watchdog's judgement as a pure function of `(now, beats, in_flight)`, so the bound is testable with an injected
/// clock.
#[derive(Debug)]
pub struct StallJudge {
    stall: Duration,
    last_beats: u64,
    last_progress: Duration,
}

impl StallJudge {
    /// `start` is the clock reading when the judge begins to watch.
    pub fn new(stall: Duration, start: Duration) -> Self {
        Self {
            stall,
            last_beats: 0,
            last_progress: start,
        }
    }

    pub fn set_stall(&mut self, stall: Duration) {
        self.stall = stall;
    }

    /// `true` when a command is in flight and nothing has moved for at least `stall`. Not in flight, or any new beat,
    /// restarts the window; an idle thread and a queue starved behind quick commands therefore never fire.
    pub fn observe(&mut self, now: Duration, beats: u64, in_flight: bool) -> bool {
        if beats != self.last_beats || !in_flight {
            self.last_beats = beats;
            self.last_progress = now;
            return false;
        }
        now.saturating_sub(self.last_progress) >= self.stall
    }
}

/// Start the watchdog on its own `std::thread`. It holds the heartbeat weakly and ends when its host drops it, or after
/// it has fired. It has its own [`UnwindGuard`] on the same signal: if the watchdog panics, nothing else watches, so
/// the node exits.
pub fn spawn_watchdog(
    heartbeat: &Arc<Heartbeat>,
    fatal: Arc<ChainModelFatal>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    let weak: Weak<Heartbeat> = Arc::downgrade(heartbeat);
    std::thread::Builder::new()
        .name("agc-chain-model-watchdog".into())
        .spawn(move || {
            let _guard = UnwindGuard::new(fatal.clone());
            let epoch = Instant::now();
            let mut judge = StallJudge::new(CHAIN_MODEL_STALL, Duration::ZERO);
            loop {
                let Some(hb) = weak.upgrade() else { return };
                let stall = hb.stall();
                judge.set_stall(stall);
                if judge.observe(epoch.elapsed(), hb.beats(), hb.in_flight()) {
                    fatal.fire(format!(
                        "the chain-model thread made no progress (no heartbeat) for {stall:?} while serving a \
                         command: a hang, or a pause of the process longer than the bound"
                    ));
                    return;
                }
                drop(hb);
                std::thread::sleep((stall / 10).clamp(Duration::from_millis(10), Duration::from_secs(1)));
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(120);

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// Rule 10: a command in flight at time 0 and an empty queue. One tick under the bound is silent; at the bound it
    /// fires.
    /// The production bound is the measured, ruled one (Story 12.27, Change Log): the judge tests below use a local `S`, so
    /// this ties them to the constant the watchdog really runs on.
    #[test]
    fn the_production_stall_bound_is_the_ruled_120_seconds() {
        assert_eq!(CHAIN_MODEL_STALL, S);
    }

    #[test]
    fn the_stall_bound_is_exact() {
        let mut j = StallJudge::new(S, Duration::ZERO);
        // The command began at time 0 (the judge's start) and nothing has beaten since.
        assert!(
            !j.observe(S - Duration::from_nanos(1), 0, true),
            "one tick under the bound is silent"
        );
        assert!(j.observe(S, 0, true), "at the bound it fires");
        let mut j = StallJudge::new(S, Duration::ZERO);
        assert!(
            !j.observe(Duration::ZERO, 1, true),
            "a first beat restarts the window at 0"
        );
        assert!(!j.observe(S - Duration::from_nanos(1), 1, true));
        assert!(j.observe(S + Duration::from_nanos(1), 1, true), "and past it");
    }

    #[test]
    fn a_long_honest_apply_with_a_steady_heartbeat_never_fires() {
        let mut j = StallJudge::new(S, Duration::ZERO);
        // Ten minutes of one-second steps, each one a beat.
        for t in 1..=600u64 {
            assert!(
                !j.observe(secs(t), t, true),
                "fired at {t} s despite a beat every second"
            );
        }
    }

    #[test]
    fn an_idle_thread_with_an_empty_queue_never_fires() {
        let mut j = StallJudge::new(S, Duration::ZERO);
        for t in 0..=1000u64 {
            assert!(
                !j.observe(secs(t * 10), 0, false),
                "an idle thread fired at {} s",
                t * 10
            );
        }
    }

    #[test]
    fn a_queue_starved_behind_junk_never_fires() {
        // Many quick commands: each starts and finishes (two beats), the flag flickers, and the queue behind them waits
        // for hours.
        let mut j = StallJudge::new(S, Duration::ZERO);
        let mut beats = 0;
        for t in 1..=10_000u64 {
            beats += 2;
            assert!(
                !j.observe(secs(t), beats, t % 2 == 0),
                "fired at {t} s while commands kept completing"
            );
        }
    }

    /// An idle gap does not count towards a stall: the window restarts when a command begins.
    #[test]
    fn a_long_idle_gap_does_not_pre_charge_the_next_command() {
        let mut j = StallJudge::new(S, Duration::ZERO);
        assert!(!j.observe(secs(10_000), 0, false));
        // A command starts (one beat): in flight, window restarts at the first sight of the new beat.
        assert!(!j.observe(secs(10_001), 1, true));
        assert!(!j.observe(secs(10_001) + S - Duration::from_nanos(1), 1, true));
        assert!(j.observe(secs(10_001) + S, 1, true));
    }

    #[test]
    fn the_in_flight_flag_is_cleared_by_an_unwind_and_an_early_return() {
        let hb = Arc::new(Heartbeat::new());
        {
            let _c = hb.command();
            assert!(hb.in_flight());
        }
        assert!(!hb.in_flight());
        let h2 = hb.clone();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _c = h2.command();
            panic!("test");
        }));
        assert!(r.is_err());
        assert!(!hb.in_flight(), "an unwind clears the flag");
    }

    #[test]
    fn beat_bumps_only_the_installing_thread() {
        beat(); // no heartbeat installed here: a no-op
        let hb = Arc::new(Heartbeat::new());
        let _i = install(hb.clone());
        beat();
        beat();
        assert_eq!(hb.beats(), 2);
        let other = hb.clone();
        std::thread::spawn(beat).join().unwrap();
        assert_eq!(other.beats(), 2, "another thread has none installed");
    }

    /// Rule 4: if the watchdog thread panics, nothing watches, so its own guard fires the same signal. Here a panic is
    /// forced by a poisoned expectation inside a copy of its guard arrangement.
    #[test]
    fn a_panicking_watchdog_thread_fires_the_fatal_signal() {
        let fatal = Arc::new(ChainModelFatal::new());
        let f = fatal.clone();
        let _ = std::thread::Builder::new()
            .name("agc-chain-model-watchdog".into())
            .spawn(move || {
                let _guard = UnwindGuard::new(f);
                panic!("watchdog test panic");
            })
            .unwrap()
            .join();
        assert!(fatal.reason().is_some_and(|r| r.contains("agc-chain-model-watchdog")));
    }

    /// The real thread fires on a real stall, and only a stall: a stalled command fires; a ticking one and an idle one
    /// do not.
    #[test]
    fn the_watchdog_thread_fires_on_a_real_stall_and_blames_nobody() {
        let hb = Arc::new(Heartbeat::new());
        hb.set_stall_for_test(Duration::from_millis(300));
        let fatal = Arc::new(ChainModelFatal::new());
        spawn_watchdog(&hb, fatal.clone()).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        assert!(fatal.reason().is_none(), "idle: silent");
        let _c = hb.command();
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(100));
            hb.beat();
        }
        assert!(fatal.reason().is_none(), "ticking: silent");
        std::thread::sleep(Duration::from_millis(1200));
        let reason = fatal.reason().expect("a stalled command fires");
        assert!(reason.contains("no progress"), "{reason}");
    }
}
