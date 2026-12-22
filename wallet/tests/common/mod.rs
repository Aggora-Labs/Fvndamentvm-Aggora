//! Shared by the Story 14.6 tests: the pinned PLONK assets (made once, never committed) and the vector witnesses.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use wallet::plonk::prover::{PinnedProver, Pins};

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// `agc_prover`, `agc_payment.pk`, `agc_payment.vk` and (Story 14.7) `agc_payment2.pk` and `agc_payment2.vk`, in `wallet/target/plonk-assets/` (gitignored), made by `circuits/plonk/cmd/agc_prover/install.sh`
/// on first use (about 15 s) and compared with the pins in `toolchain/pins.env` by that script, which fails on a mismatch. Never committed.
pub fn assets() -> &'static PathBuf {
    static A: OnceLock<PathBuf> = OnceLock::new();
    A.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plonk-assets");
        let script = repo().join("circuits/plonk/cmd/agc_prover/install.sh");
        let out = std::process::Command::new("bash").arg(&script).arg(&dir).output().expect("bash");
        assert!(
            out.status.success(),
            "the PLONK assets could not be made: run `{} {}` (needs the Go toolchain at ~/toolchains/go and the pinned Ignition files in ~/.bb-crs): {}",
            script.display(),
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        // `install.sh` makes the directory with `mkdir -p`, so its mode follows the umask; the wallet refuses a group- or other-writable directory (Story 16.10).
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("the assets directory is the test user's");
        dir
    })
}

pub fn pins() -> Pins {
    Pins::from_toolchain().expect("toolchain/pins.env carries the PLONK pins")
}

pub fn prover() -> PinnedProver {
    PinnedProver::at(assets().clone(), pins())
}

/// The prover for the TWO-input circuit (Story 14.7): the same directory and binary, its own keys and pins.
pub fn prover2() -> PinnedProver {
    PinnedProver::at(assets().clone(), pins()).for_circuit(wallet::plonk::prover::Circuit::Two)
}

/// The `w` of the named case of `circuits/plonk/testdata/cases.json` (committed; written by the Rust vector bin).
pub fn case_w(name: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(repo().join("circuits/plonk/testdata/cases.json")).expect("circuits/plonk/testdata/cases.json");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["cases"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no case {name}"))["w"].clone()
}

/// The ten public inputs of a case, in the circuit's order (`circuits/plonk/README.md`: `root, nullifier, out0, out1, epoch, city, fee, owed, ct0, ct1`), as 32-byte big-endian.
/// ⭐ Story 24.7a: the age is no longer one of them (it is a private witness), and the outputs are two SLOTS with their two digests, not a recipient and a change.
pub fn case_public_inputs(w: &serde_json::Value) -> Vec<[u8; 32]> {
    let order = ["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"];
    order
        .iter()
        .map(|k| {
            let s = w[k].as_str().unwrap();
            let mut out = [0u8; 32];
            if let Some(h) = s.strip_prefix("0x") {
                for i in 0..32 {
                    out[i] = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap();
                }
            } else {
                let n: u128 = s.parse().unwrap();
                out[16..].copy_from_slice(&n.to_be_bytes());
            }
            out
        })
        .collect()
}

pub fn witness_of(w: &serde_json::Value) -> wallet::plonk::prover::Witness {
    wallet::plonk::prover::Witness::from_json(zeroize::Zeroizing::new(serde_json::to_vec(w).unwrap()))
}

pub fn sha_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// ⭐ Story 22.14: the local key of the test wallet `wallet_file` (passphrase `pw`). Many tests hold the wallet's `Store` while they read a payment file, and
/// Story 18.5's lock refuses a second open in the same process (`InUse`); the key is a function of the wallet's entropy alone, so a held wallet is read through a
/// COPY of its file (its own lock), which is removed after. (Owed run of 2026-12-10: the helpers opened the wallet itself and every such test went red.)
pub fn wallet_key(wallet_file: &Path) -> wallet::seal::LocalKey {
    match wallet::store::Store::open(wallet_file, "pw") {
        Ok(s) => s.local_key().unwrap(),
        Err(wallet::store::StoreError::InUse(_)) => {
            use std::sync::atomic::{AtomicU64, Ordering};
            static N: AtomicU64 = AtomicU64::new(0);
            let copy = std::env::temp_dir().join(format!("agc-test-keycopy-{}-{}.agcw", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            std::fs::copy(wallet_file, &copy).unwrap_or_else(|e| panic!("{}: {e}", wallet_file.display()));
            let key = wallet::store::Store::open(&copy, "pw").expect("the copy of the test wallet opens with `pw`").local_key().unwrap();
            let _ = std::fs::remove_file(&copy);
            let _ = std::fs::remove_file(copy.with_extension("agcw.lock"));
            key
        },
        Err(e) => panic!("the test wallet {} opens with `pw`: {e:?}", wallet_file.display()),
    }
}

/// ⭐ Story 22.14: the bytes of a payment file the wallet WROTE (it is sealed under the wallet's key), opened through that key. The wallet file is the `w.agcw`, passphrase
/// `pw`, in the nearest directory above `file` that has one; a plain file (written by `write_wire`, or from before the story) is returned as it is. A test that reads a
/// payment file raw is re-based to this, never loosened.
pub fn plain_payment(file: &Path) -> Vec<u8> {
    let bytes = std::fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    if !wallet::seal::is_sealed(&bytes) {
        return bytes;
    }
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d.join("w.agcw").is_file() {
            return wallet_key(&d.join("w.agcw")).open(&bytes).expect("the sealed file opens under the wallet's own key");
        }
        dir = d.parent();
    }
    panic!("no w.agcw above {}", file.display());
}

/// ⭐ Story 22.14: an archive record (`<name>.json`) the wallet wrote, sealed under its key, as text; a plain record is returned as it is.
pub fn plain_record(file: &Path) -> String {
    let bytes = std::fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    if !wallet::seal::is_sealed(&bytes) {
        return String::from_utf8(bytes).expect("a plain record is text");
    }
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d.join("w.agcw").is_file() {
            return String::from_utf8(wallet_key(&d.join("w.agcw")).open(&bytes).expect("the sealed record opens under the wallet's key")).unwrap();
        }
        dir = d.parent();
    }
    panic!("no w.agcw above {}", file.display());
}
