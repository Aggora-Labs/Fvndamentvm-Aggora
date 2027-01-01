//! The wallet's pinned PLONK prover (Story 14.6): `agc_prover`, a Go binary built from `circuits/plonk/cmd/agc_prover/`, driven over a pipe.
//!
//! * **The witness holds `sk`, so it travels ONLY on the child's stdin.** Not a file, not an argument, not an environment variable (the child's
//!   environment is cleared), not a log. The prover writes nothing to disk, silences gnark's logger, disables core dumps, and reports a failure as one
//!   fixed name on stderr (`agc_prover: error: <name>`), never a value. This module keeps only the name.
//! * **Everything is pinned by sha256 before a witness is sent**: the binary (looked for in ONE place, `AGC_PLONK_DIR` or `~/.agc-plonk`, never on `PATH`),
//!   the proving key and the verifying key (`toolchain/pins.env`: `AGC_PROVER_SHA256`, `PLONK_PK_SHA256`, `PLONK_VK_SHA256`). The verifier does not force a
//!   pin (Heiko, DW-813), so the wallet does: the key's `fingerprint()` is compared with the pin as well. A missing or wrong file is refused BY NAME and the
//!   prover is never started. The prover re-hashes the key bytes it reads, which closes a swap between this check and its read.
//! * **The bytes that were hashed are the bytes that run (Story 16.10, DW-817, DW-823).** On Linux the verified bytes are written into a sealed anonymous file
//!   (`memfd_create`; write, shrink, grow and seal seals) and THAT descriptor is executed (`/proc/self/fd/N`), so a rename over the path, a rewrite of the
//!   file or a symlink flip after the hash changes nothing that runs. Where that cannot be done the wallet refuses by name and never runs the path. The
//!   assets directory and the prover file are refused if another user can write them or owns them ([`unsafe_reason`]). The local threat model is
//!   `docs/security/wallet-threat-model.md`; on a non-Linux Unix there is NO swap defence (a descriptor cannot be executed), and that document says so.
//! * **The wallet never hands out a proof it cannot verify**: the returned proof is checked with the Story 14.5 verifier (`agc_plonk_verifier`) under the
//!   pinned key before it is returned.
//!
//! Reply framing (binary, stdout): u32 LE proof length, the proof (512 B), u32 LE public-input count (12), then 12 x 32 B big-endian public inputs.
use crate::send::SendError;

/// `toolchain/pins.env`, the one definition of every pin (H-4).
const PINS_ENV: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../toolchain/pins.env"));

/// `KEY=value` from `toolchain/pins.env`.
fn pin(key: &str) -> Result<&'static str, SendError> {
    PINS_ENV
        .lines()
        .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))
        .map(str::trim)
        .ok_or_else(|| SendError::Io(format!("toolchain/pins.env has no {key}")))
}
use agc_plonk_verifier::{verify, Shape, VerifyingKey, PROOF_LEN, PUBLIC_INPUTS, PUBLIC_INPUTS_TWO};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// What the reply may hold at most: 4 + 512 + 4 + 13 x 32 = 936 B (the two-input circuit; 840 B for the one-input one, with 10 public inputs). A prover that writes more is refused after 4 KiB.
const MAX_REPLY: u64 = 4096;
const MAX_STDERR: u64 = 4096;

/// Which circuit proves (Story 14.7): a CLOSED choice the wallet makes and names to the prover (`-circuit one|two`), never inferred from a witness or a key.
/// The one-input circuit has 10 public inputs and the 751 B layout (1,551 B with a handshake trailer); the two-input circuit has 13 and the 793 B layout (1,593 B), on its own key and its own pins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Circuit {
    One,
    Two,
}

impl Circuit {
    /// The prover's `-circuit` argument.
    pub fn flag(self) -> &'static str {
        match self {
            Circuit::One => "one",
            Circuit::Two => "two",
        }
    }
    /// The number of public inputs of this circuit's statement.
    pub fn public_inputs(self) -> usize {
        match self {
            Circuit::One => PUBLIC_INPUTS,
            Circuit::Two => PUBLIC_INPUTS_TWO,
        }
    }
    fn shape(self) -> Shape {
        match self {
            Circuit::One => Shape::OneInput,
            Circuit::Two => Shape::TwoInput,
        }
    }
    /// The stem of this circuit's key files: `agc_payment` or `agc_payment2`.
    pub fn key_stem(self) -> &'static str {
        match self {
            Circuit::One => "agc_payment",
            Circuit::Two => "agc_payment2",
        }
    }
    fn pk_pin_name(self) -> &'static str {
        match self {
            Circuit::One => "PLONK_PK_SHA256",
            Circuit::Two => "PLONK2_PK_SHA256",
        }
    }
    fn vk_pin_name(self) -> &'static str {
        match self {
            Circuit::One => "PLONK_VK_SHA256",
            Circuit::Two => "PLONK2_VK_SHA256",
        }
    }
}

/// The pinned hashes (hex, lowercase): the binary, and each circuit's proving key and verifying key. `pk`/`vk` are the ONE-input circuit's (unchanged since
/// Story 14.6); `pk2`/`vk2` are the two-input circuit's (Story 14.7).
#[derive(Clone, Debug)]
pub struct Pins {
    pub prover: String,
    pub pk: String,
    pub vk: String,
    pub pk2: String,
    pub vk2: String,
}

impl Pins {
    /// This circuit's (proving key, verifying key) pins.
    pub fn keys_of(&self, c: Circuit) -> (&str, &str) {
        match c {
            Circuit::One => (&self.pk, &self.vk),
            Circuit::Two => (&self.pk2, &self.vk2),
        }
    }
}

impl Pins {
    /// Read from `toolchain/pins.env`, the one definition (compiled in, like the rest of the wallet's pins).
    pub fn from_toolchain() -> Result<Pins, SendError> {
        Ok(Pins {
            prover: pin("AGC_PROVER_SHA256")?.to_ascii_lowercase(),
            pk: pin("PLONK_PK_SHA256")?.to_ascii_lowercase(),
            vk: pin("PLONK_VK_SHA256")?.to_ascii_lowercase(),
            pk2: pin("PLONK2_PK_SHA256")?.to_ascii_lowercase(),
            vk2: pin("PLONK2_VK_SHA256")?.to_ascii_lowercase(),
        })
    }
}

/// The directory the prover and keys are looked for: `AGC_PLONK_DIR` (absolute), else `$HOME/.agc-plonk`. Nothing relative, nothing on `PATH`.
/// This only NAMES the directory (it may not exist yet: `install.sh` makes it). Its owner and mode are checked by [`PinnedProver::verified`] before any
/// file in it is read, by the one rule [`unsafe_reason`]: owned by the effective user or root, and not writable by group or others.
pub fn assets_dir() -> Result<PathBuf, SendError> {
    let refuse = |why: String| SendError::ProverMissing(format!("no usable directory: {why}. Set AGC_PLONK_DIR to an absolute path holding agc_prover, agc_payment.pk and agc_payment.vk (circuits/plonk/cmd/agc_prover/install.sh makes them)"));
    if let Some(d) = std::env::var_os("AGC_PLONK_DIR").filter(|d| !d.is_empty()) {
        let d = PathBuf::from(d);
        return if d.is_absolute() { Ok(d) } else { Err(refuse(format!("AGC_PLONK_DIR={} is not absolute", d.display()))) };
    }
    match std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()) {
        Some(h) => Ok(h.join(".agc-plonk")),
        None => Err(refuse("AGC_PLONK_DIR is unset and HOME is unset or not absolute".into())),
    }
}

fn sha_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn hex32(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The ONE rule for a directory (or file) the wallet will run a secret-holding prover from (Story 16.10): owned by the effective user (`euid`) or root, and
/// no group or other write bit. `None` is accepted; `Some(reason)` is the refusal's text. Pure, so the rule is tested without a second user.
#[doc(hidden)]
pub fn unsafe_reason(owner: u32, mode: u32, euid: u32) -> Option<String> {
    if owner != euid && owner != 0 {
        return Some(format!("owned by uid {owner}, not you (uid {euid}) or root"));
    }
    if mode & 0o022 != 0 {
        return Some(format!("writable by group or others, mode {:04o}", mode & 0o7777));
    }
    None
}

/// Refuse `path` (the assets directory, or the prover file; symlinks are followed to what they resolve to) by [`unsafe_reason`]. Names the path and the
/// reason, never a value. A path that cannot be examined is the same refusal as a missing prover.
fn refuse_unsafe(path: &Path, what: &str) -> Result<(), SendError> {
    // SAFETY: geteuid has no preconditions and cannot fail.
    refuse_unsafe_as(path, what, unsafe { libc::geteuid() })
}

/// [`refuse_unsafe`] for a stated effective uid (the owner branch is tested through the real metadata call by naming another uid).
fn refuse_unsafe_as(path: &Path, what: &str, euid: u32) -> Result<(), SendError> {
    let md = std::fs::metadata(path).map_err(|e| SendError::ProverMissing(format!("{what} {} ({e})", path.display())))?;
    match unsafe_reason(md.uid(), md.mode(), euid) {
        // The remedy is named: `install.sh` makes its directory under the umask, and a 002 umask makes 0775.
        Some(why) => Err(SendError::AssetsDirUnsafe(format!("{what} {} is {why} (it must be yours or root's, with no group or other write bit: chmod go-w)", path.display()))),
        None => Ok(()),
    }
}

/// Move `raw` to a close-on-exec descriptor numbered at least `floor` when it is below it (the original is closed); `raw` itself when it is not. The wallet
/// asks for 3 so the sealed copy never sits at 0, 1 or 2 (a wallet started with a closed stdio would otherwise hand the child's stdio pipes the binary's
/// own number); `floor` is a parameter so a test can reach the branch without touching the process's stdio.
#[cfg(target_os = "linux")]
fn lift_above(raw: i32, floor: i32) -> Result<i32, String> {
    if raw >= floor {
        return Ok(raw);
    }
    let moved = unsafe { libc::fcntl(raw, libc::F_DUPFD_CLOEXEC, floor) };
    let e = format!("fcntl(F_DUPFD_CLOEXEC): {}", std::io::Error::last_os_error());
    unsafe { libc::close(raw) };
    if moved < 0 {
        return Err(e);
    }
    Ok(moved)
}

/// The verified bytes of `agc_prover` in a sealed anonymous file (Linux): no later write, shrink or grow can change them, and no path names them.
#[cfg(target_os = "linux")]
fn seal_copy(bytes: &[u8]) -> Result<std::os::fd::OwnedFd, String> {
    use std::ffi::CString;
    use std::os::fd::{FromRawFd, OwnedFd};
    let os = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
    // The descriptor is executed through /proc: without it (a chroot, a sandbox) the spawn would fail as a missing prover, so name it here.
    if !Path::new("/proc/self/fd").is_dir() {
        return Err("/proc is not mounted, so a descriptor cannot be executed".into());
    }
    let name = CString::new("agc_prover").expect("no NUL");
    let base = libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING;
    // SAFETY: plain syscalls on a descriptor this function owns; `name` outlives the call.
    let mut raw = unsafe { libc::memfd_create(name.as_ptr(), base | libc::MFD_EXEC) };
    if raw < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINVAL) {
        // A kernel older than 6.3 does not know MFD_EXEC.
        raw = unsafe { libc::memfd_create(name.as_ptr(), base) };
    }
    if raw < 0 {
        // EACCES is what `vm.memfd_noexec=2` (kernel 6.3+) answers to an executable memfd: say so, the wallet will not run the prover by path instead.
        let hint = if std::io::Error::last_os_error().raw_os_error() == Some(libc::EACCES) { " (the kernel forbids executable memfds, sysctl vm.memfd_noexec)" } else { "" };
        return Err(format!("{}{hint}", os("memfd_create")));
    }
    // Never leave the descriptor at 0, 1 or 2: the child's stdio is set up over those numbers.
    raw = lift_above(raw, 3)?;
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut file = std::fs::File::from(fd);
    file.write_all(bytes).map_err(|e| format!("writing the sealed copy: {e}"))?;
    let fd: OwnedFd = file.into();
    let want = libc::F_SEAL_WRITE | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
    use std::os::fd::AsRawFd;
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_ADD_SEALS, want) } < 0 {
        return Err(os("fcntl(F_ADD_SEALS)"));
    }
    let got = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GET_SEALS) };
    if got < 0 {
        return Err(os("fcntl(F_GET_SEALS)"));
    }
    if got & want != want {
        return Err(format!("the seals did not take (have {got:#x}, want {want:#x})"));
    }
    Ok(fd)
}

/// A witness for the prover: the JSON of `circuits/plonk/payment`'s `Witness`, in a buffer that is zeroed on drop. It never prints.
pub struct Witness(Zeroizing<Vec<u8>>);

impl Witness {
    pub fn from_json(json: Zeroizing<Vec<u8>>) -> Witness {
        Witness(json)
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for Witness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Witness(<{} B, redacted>)", self.0.len())
    }
}

/// What a verified prove returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlonkProof {
    /// 512 B, accepted by the Story 14.5 verifier under the pinned key.
    pub proof: [u8; PROOF_LEN],
    /// The public inputs (10, or 13 for the two-input circuit), big-endian, in the circuit's order (`circuits/plonk/README.md`).
    pub public_inputs: Vec<[u8; 32]>,
}

/// What a payment about to be proved says, in base units: the numbers of the statement itself, so what is shown is what is proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Figures {
    /// What the recipient gets. For a sweep, what reaches the wallet's own address.
    pub amount: u64,
    pub fee: u64,
    /// What comes back to the payer.
    pub change: u64,
    /// The `(city, owed)` of each tuple the payment publishes, in the wire's order.
    pub published: Vec<(u32, u64)>,
}

/// The thing that proves, on the PLONK path. [`PinnedProver`] is the real one; tests substitute faults. A distinct trait from [`crate::send::Prove`] on
/// purpose: the old trait takes a Noir `Prover.toml`, the new witness is another format, and nothing can hand one to the other by accident.
pub trait PlonkProve {
    /// Called once with the figures of the payment about to be proved, before [`PlonkProve::prove`]. `Err` stops the build there: a caller that answers for
    /// a user asks them here, while nothing has been proved, recorded or offered. The default goes on.
    fn approve(&self, _figures: &Figures) -> Result<(), SendError> {
        Ok(())
    }

    fn prove(&self, witness: &Witness) -> Result<PlonkProof, SendError>;
}

/// `agc_prover` and its two keys, in one directory, each against its pin.
pub struct PinnedProver {
    dir: PathBuf,
    pins: Pins,
    timeout: Duration,
    circuit: Circuit,
    /// Test seam (Story 16.10, `#[doc(hidden)]`): make the sealed-copy step fail, to show the prover is not started by path instead.
    fail_seal: bool,
}

/// The longest a prove may take before the child is killed: generous (the measured prove is about 2 s on a desktop, Story 3.6 owns phones), constant, and
/// overridable by [`PinnedProver::with_timeout`] (tests).
pub const PROVE_TIMEOUT: Duration = Duration::from_secs(120);

impl PinnedProver {
    /// The default place ([`assets_dir`]) and the repository's pins.
    pub fn pinned() -> Result<PinnedProver, SendError> {
        Ok(PinnedProver { dir: assets_dir()?, pins: Pins::from_toolchain()?, timeout: PROVE_TIMEOUT, circuit: Circuit::One, fail_seal: false })
    }

    /// A chosen directory and chosen pins (tests; a deployment that keeps the assets elsewhere).
    pub fn at(dir: impl Into<PathBuf>, pins: Pins) -> PinnedProver {
        PinnedProver { dir: dir.into(), pins, timeout: PROVE_TIMEOUT, circuit: Circuit::One, fail_seal: false }
    }

    /// The same directory and pins, proving with the named circuit (Story 14.7): its key files, its pins, its public-input count, and `-circuit` to the prover.
    pub fn for_circuit(mut self, circuit: Circuit) -> PinnedProver {
        self.circuit = circuit;
        self
    }

    /// Make the sealed-copy step fail (tests only; shows that no fallback to the path exists).
    #[doc(hidden)]
    pub fn with_sealed_copy_fault(mut self) -> PinnedProver {
        self.fail_seal = true;
        self
    }

    /// A different deadline (tests).
    pub fn with_timeout(mut self, timeout: Duration) -> PinnedProver {
        self.timeout = timeout;
        self
    }

    fn bin(&self) -> PathBuf {
        self.dir.join("agc_prover")
    }
    fn pk_path(&self) -> PathBuf {
        self.dir.join(format!("{}.pk", self.circuit.key_stem()))
    }
    fn vk_path(&self) -> PathBuf {
        self.dir.join(format!("{}.vk", self.circuit.key_stem()))
    }

    fn read(path: &Path, missing: impl FnOnce(String) -> SendError) -> Result<Vec<u8>, SendError> {
        std::fs::read(path).map_err(|e| missing(format!("{} ({e})", path.display())))
    }

    /// Everything that must hold BEFORE a witness is sent: the assets directory and the binary are not another user's to write, the binary, the proving key
    /// and the verifying key exist and hash to their pins, and the verifying key is the payment circuit's shape and its fingerprint is the pin. Returns the
    /// parsed key (the verifier's) for the check of the proof.
    pub fn check(&self) -> Result<VerifyingKey, SendError> {
        Ok(self.verified()?.vk)
    }

    /// [`PinnedProver::check`] plus, on Linux, the sealed copy of the very bytes that were hashed (Story 16.10). The directory's owner and mode are
    /// refused BEFORE any file is read; the hash is compared BEFORE any memfd is made. [`VerifiedProver::run`] executes the copy, never the path.
    pub fn verified(&self) -> Result<VerifiedProver<'_>, SendError> {
        refuse_unsafe(&self.dir, "the assets directory")?;
        refuse_unsafe(&self.bin(), "the prover file")?;
        let bin = Self::read(&self.bin(), SendError::ProverMissing)?;
        let got = sha_hex(&bin);
        if got != self.pins.prover {
            return Err(SendError::ProverHashMismatch(format!("{} has sha256 {got}, the pin AGC_PROVER_SHA256 is {} (toolchain/pins.env)", self.bin().display(), self.pins.prover)));
        }
        let missing_pk = |p: String| SendError::KeyMissing { which: "proving", path: p };
        let missing_vk = |p: String| SendError::KeyMissing { which: "verifying", path: p };
        let pk = Self::read(&self.pk_path(), missing_pk)?;
        let vk = Self::read(&self.vk_path(), missing_vk)?;
        let (pk_pin, vk_pin) = self.pins.keys_of(self.circuit);
        let got = sha_hex(&pk);
        if got != pk_pin {
            return Err(SendError::KeyHashMismatch { which: "proving", detail: format!("{} has sha256 {got}, the pin {} is {pk_pin}", self.pk_path().display(), self.circuit.pk_pin_name()) });
        }
        let got = sha_hex(&vk);
        if got != vk_pin {
            return Err(SendError::KeyHashMismatch { which: "verifying", detail: format!("{} has sha256 {got}, the pin {} is {vk_pin}", self.vk_path().display(), self.circuit.vk_pin_name()) });
        }
        // The right hash of the wrong circuit is refused by the verifier's shape checks (10 or 13 public inputs, no commitments, a primitive root, ...): the key is
        // read for the shape of the circuit this prover was made for, and for no other.
        let parsed = VerifyingKey::from_bytes_for(self.circuit.shape(), &vk).map_err(|e| SendError::KeyWrongCircuit(format!("the verifying key is refused by the verifier: {e}")))?;
        let fp = hex32(&parsed.fingerprint());
        if fp != vk_pin {
            return Err(SendError::KeyHashMismatch { which: "verifying", detail: format!("the verifier's fingerprint {fp} is not the pin {vk_pin}") });
        }
        let want = self.circuit.public_inputs();
        if parsed.public_inputs() != want {
            return Err(SendError::KeyWrongCircuit(format!("the verifying key has {} public inputs, the payment circuit has {want}", parsed.public_inputs())));
        }
        // The hashed `Vec` is what is sealed: the path is not read a second time.
        #[cfg(target_os = "linux")]
        let sealed = {
            if self.fail_seal {
                return Err(SendError::SealedCopyFailed("fault injected by a test".into()));
            }
            seal_copy(&bin).map_err(SendError::SealedCopyFailed)?
        };
        #[cfg(not(target_os = "linux"))]
        let _ = &bin;
        Ok(VerifiedProver { prover: self, vk: parsed, #[cfg(target_os = "linux")] sealed })
    }
}

/// A prover whose binary and keys passed [`PinnedProver::verified`]. On Linux it holds the sealed copy of the binary that was hashed, and `run` executes
/// THAT; on another Unix it runs the path after the owner and mode checks and has no swap defence (`docs/security/wallet-threat-model.md`).
pub struct VerifiedProver<'a> {
    prover: &'a PinnedProver,
    vk: VerifyingKey,
    #[cfg(target_os = "linux")]
    sealed: std::os::fd::OwnedFd,
}

impl VerifiedProver<'_> {
    /// The verifying key the proof is to be checked against (the pinned one).
    pub fn vk(&self) -> &VerifyingKey {
        &self.vk
    }

    #[cfg(target_os = "linux")]
    fn command(&self) -> Command {
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;
        let raw = self.sealed.as_raw_fd();
        let mut c = Command::new(format!("/proc/self/fd/{raw}"));
        // SAFETY: the closure runs between fork and exec and calls only fcntl (async-signal-safe). It clears close-on-exec on this one descriptor in the CHILD
        // only, so that a `#!` interpreter can reopen /proc/self/fd/N; the parent's copy stays close-on-exec.
        unsafe {
            c.pre_exec(move || {
                let flags = libc::fcntl(raw, libc::F_GETFD);
                if flags < 0 || libc::fcntl(raw, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        c
    }

    #[cfg(not(target_os = "linux"))]
    fn command(&self) -> Command {
        Command::new(self.prover.bin())
    }

    /// Start the verified prover, send the witness on its stdin, return its raw reply. Parsing and the verifier's check are [`PlonkProve::prove`]'s.
    pub fn run(&self, witness: &Witness) -> Result<Vec<u8>, SendError> {
        let this = self.prover;
        let (pk_pin, vk_pin) = this.pins.keys_of(this.circuit);
        let mut child = self
            .command()
            .arg("-circuit")
            .arg(this.circuit.flag())
            .arg("-pk")
            .arg(this.pk_path())
            .arg("-vk")
            .arg(this.vk_path())
            .arg("-pk-sha256")
            .arg(pk_pin)
            .arg("-vk-sha256")
            .arg(vk_pin)
            // The witness is on stdin and nowhere else; the child inherits no environment at all.
            .env_clear()
            .env("GOTRACEBACK", "none")
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| SendError::ProverMissing(format!("{} could not be started{}: {e}", this.bin().display(), if cfg!(target_os = "linux") { " (from its sealed copy, /proc/self/fd)" } else { "" })))?;
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        // Readers are detached and report over channels, so a grandchild that keeps a pipe open after the child is killed cannot hang the wallet.
        let reader = |r: Option<Box<dyn Read + Send>>, cap: u64| {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let mut v = Vec::new();
                if let Some(r) = r {
                    let _ = r.take(cap).read_to_end(&mut v);
                }
                let _ = tx.send(v);
            });
            rx
        };
        let out_rx = reader(stdout.map(|s| Box::new(s) as Box<dyn Read + Send>), MAX_REPLY + 1);
        let err_rx = reader(stderr.map(|s| Box::new(s) as Box<dyn Read + Send>), MAX_STDERR);
        let deadline = Instant::now() + this.timeout;
        let status = std::thread::scope(|sc| {
            // A thread writes so that a child that replies before it has read everything cannot deadlock the pipe.
            sc.spawn(move || {
                if let Some(mut si) = stdin {
                    let _ = si.write_all(witness.as_bytes());
                }
            });
            loop {
                match child.try_wait() {
                    Ok(Some(st)) => return Ok(st),
                    Ok(None) if Instant::now() >= deadline => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(SendError::ProverTimeout { secs: this.timeout.as_secs() });
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                    Err(_) => {
                        // Never join the stdin writer with a live child behind it: kill first, and report a fixed name (no OS text).
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(SendError::ProverExit { name: "wait_failed".into(), code: -1 });
                    }
                }
            }
        })?;
        let grace = Duration::from_secs(2);
        let out = out_rx.recv_timeout(grace).unwrap_or_default();
        let err = err_rx.recv_timeout(grace).unwrap_or_default();
        if !status.success() {
            return Err(exit_error(&err, status.code()));
        }
        Ok(out)
    }
}

/// The prover's error name from its stderr: `agc_prover: error: <name>`, a name of lowercase letters and underscores or `unnamed`. Never the raw text.
fn exit_error(stderr: &[u8], code: Option<i32>) -> SendError {
    let name = String::from_utf8_lossy(stderr)
        .lines()
        .find_map(|l| l.strip_prefix("agc_prover: error: "))
        .map(str::trim)
        .filter(|n| !n.is_empty() && n.len() <= 40 && n.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
        .unwrap_or("unnamed")
        .to_string();
    match name.as_str() {
        "pk_vk_mismatch" | "key_wrong_circuit" | "pk_unreadable" | "vk_unreadable" => SendError::KeyWrongCircuit(format!("agc_prover refused the keys: {name}")),
        "pk_hash_mismatch" => SendError::KeyHashMismatch { which: "proving", detail: "agc_prover read different bytes than the wallet hashed".into() },
        "vk_hash_mismatch" => SendError::KeyHashMismatch { which: "verifying", detail: "agc_prover read different bytes than the wallet hashed".into() },
        _ => SendError::ProverExit { name, code: code.unwrap_or(-1) },
    }
}

/// The frame: u32 LE length, proof, u32 LE count (the circuit's), count x 32 B. Exactly that, nothing after.
fn parse_reply(b: &[u8], inputs: usize) -> Result<([u8; PROOF_LEN], Vec<[u8; 32]>), SendError> {
    let bad = |m: &str| SendError::ProverReplyMalformed(m.into());
    let len = u32::from_le_bytes(b.get(..4).ok_or_else(|| bad("shorter than a length"))?.try_into().expect("4 bytes")) as usize;
    if len != PROOF_LEN {
        return Err(SendError::ProofWrongLength { got: len });
    }
    let proof: [u8; PROOF_LEN] = b.get(4..4 + PROOF_LEN).ok_or_else(|| bad("shorter than its proof"))?.try_into().expect("512 bytes");
    let at = 4 + PROOF_LEN;
    let n = u32::from_le_bytes(b.get(at..at + 4).ok_or_else(|| bad("no public-input count"))?.try_into().expect("4 bytes")) as usize;
    if n != inputs {
        return Err(bad(&format!("the public-input count is not {inputs}")));
    }
    let rest = b.get(at + 4..).ok_or_else(|| bad("no public inputs"))?;
    if rest.len() != 32 * inputs {
        return Err(bad(&format!("the public inputs are not {inputs} x 32 bytes")));
    }
    Ok((proof, rest.chunks(32).map(|c| c.try_into().expect("32 bytes")).collect()))
}

impl PlonkProve for PinnedProver {
    fn prove(&self, witness: &Witness) -> Result<PlonkProof, SendError> {
        // Before any witness is sent: the binary and both keys, by hash and by shape.
        let v = self.verified()?;
        let reply = v.run(witness)?;
        let (proof, public_inputs) = parse_reply(&reply, self.circuit.public_inputs())?;
        // The wallet never hands out a proof it cannot verify itself.
        verify(v.vk(), &proof, &public_inputs).map_err(|e| SendError::ProofRefused(e.to_string()))?;
        Ok(PlonkProof { proof, public_inputs })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod story_16_10_unit {
    use super::*;
    use std::os::fd::AsRawFd;

    /// The seals are observed, not assumed: the copy reads back the bytes, refuses a write, a truncate and a grow, and carries all four seals.
    #[test]
    fn the_sealed_copy_holds_the_bytes_and_refuses_write_shrink_and_grow() {
        let bytes = b"#!/bin/sh\nexit 0\n";
        let fd = seal_copy(bytes).expect("a sealed copy");
        let raw = fd.as_raw_fd();
        let want = libc::F_SEAL_WRITE | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
        let got = unsafe { libc::fcntl(raw, libc::F_GET_SEALS) };
        assert_eq!(got & want, want, "all four seals are set");
        let mut back = vec![0u8; bytes.len()];
        assert_eq!(unsafe { libc::pread(raw, back.as_mut_ptr().cast(), back.len(), 0) }, bytes.len() as isize);
        assert_eq!(&back[..], &bytes[..]);
        let one = [0u8; 1];
        assert!(unsafe { libc::pwrite(raw, one.as_ptr().cast(), 1, 0) } < 0, "a write in place is refused");
        assert!(unsafe { libc::pwrite(raw, one.as_ptr().cast(), 1, bytes.len() as i64) } < 0, "a write past the end (a grow) is refused");
        assert!(unsafe { libc::ftruncate(raw, 1) } < 0, "a shrink is refused");
        assert!(unsafe { libc::ftruncate(raw, 1 << 20) } < 0, "a grow is refused");
        assert!(unsafe { libc::fcntl(raw, libc::F_ADD_SEALS, libc::F_SEAL_FUTURE_WRITE) } < 0, "no seal can be added after F_SEAL_SEAL");
    }

    /// The branch that keeps the sealed copy off descriptors 0, 1 and 2, reached without touching the process's stdio: a floor above the descriptor.
    #[test]
    fn a_descriptor_below_the_floor_is_moved_above_it_close_on_exec_and_the_original_is_closed() {
        let fd = seal_copy(b"x").expect("a sealed copy");
        let raw = fd.as_raw_fd();
        let floor = raw + 5;
        let moved = lift_above(std::os::fd::IntoRawFd::into_raw_fd(fd), floor).expect("moved");
        assert!(moved >= floor, "moved {moved} is at or above the floor {floor}");
        assert!(unsafe { libc::fcntl(moved, libc::F_GETFD) } & libc::FD_CLOEXEC != 0, "the moved descriptor is close-on-exec");
        assert!(unsafe { libc::fcntl(raw, libc::F_GETFD) } < 0, "the original descriptor is closed");
        let mut b = [0u8; 1];
        assert_eq!(unsafe { libc::pread(moved, b.as_mut_ptr().cast(), 1, 0) }, 1, "the sealed bytes are still there");
        assert_eq!(b[0], b'x');
        // at or above the floor: untouched
        assert_eq!(lift_above(moved, moved).unwrap(), moved);
        unsafe { libc::close(moved) };
    }

    /// The owner branch through the real metadata call: a directory this user owns, judged by a DIFFERENT effective uid, is refused naming the owner.
    #[test]
    fn a_directory_owned_by_someone_else_is_refused_through_the_real_metadata_call() {
        let d = std::env::temp_dir().join(format!("agc-16-10-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir(&d).unwrap();
        std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let me = unsafe { libc::geteuid() };
        assert!(refuse_unsafe_as(&d, "the assets directory", me).is_ok(), "the owner's own 0755 directory is accepted");
        if me == 0 {
            // Run as root (a CI container), the directory is root-owned and a root-owned directory is always accepted (the rule's `owner == 0` arm), so the
            // owner branch cannot be reached through a real metadata call without a second real user; the pure-function test covers it with fabricated uids.
            let _ = std::fs::remove_dir_all(&d);
            return;
        }
        let other = if me == 4242 { 4243 } else { 4242 };
        let e = refuse_unsafe_as(&d, "the assets directory", other);
        let _ = std::fs::remove_dir_all(&d);
        match e {
            Err(SendError::AssetsDirUnsafe(m)) if m.contains(&format!("uid {me}")) && m.contains("not you") => {}
            other => panic!("expected AssetsDirUnsafe naming the owner, got {other:?}"),
        }
    }
}
