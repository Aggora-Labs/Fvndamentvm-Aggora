// Story 18.19 (D-828, DW-1000): **a city re-key batch is signed in two halves, and no clear seed signs on MainNet or TestNet.** The built `agc_sign` and
// `agc_checkpoint` binaries, run as an operator would run them.
//
// ⛔ Every key here is a throwaway made of bytes this file chose (or the throwaway OpenSSH key of the Story 12.30 and 16.7 tests). No key of any real
// network is ever an input of a test or of CI.
//   cd node && cargo test --release -p agc_node -- --test-threads=1 story_18_19
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const BIN: &str = env!("CARGO_BIN_EXE_agc_sign");
const CHECKPOINT_BIN: &str = env!("CARGO_BIN_EXE_agc_checkpoint");

const OPENSSH_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\n\
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\n\
QyNTUxOQAAACBqE8h02S9I7o6yvYQ8RtrJ2dXsaJaqWGoVFMK6Zk1oYgAAAJjnjWXE541l\n\
xAAAAAtzc2gtZWQyNTUxOQAAACBqE8h02S9I7o6yvYQ8RtrJ2dXsaJaqWGoVFMK6Zk1oYg\n\
AAAEDo8hq/BYPLY90+Levgk2hPGVEaOhBaB3IXF5P6Rq/4N2oTyHTZL0jujrK9hDxG2snZ\n\
1exolqpYahUUwrpmTWhiAAAAEndvcnRobGVzcy10ZXN0LWtleQECAw==\n\
-----END OPENSSH PRIVATE KEY-----\n";

const PASSPHRASE: &str = "a throwaway passphrase for a test";
/// A prefix, in hex, of [`OPENSSH_KEY`]'s throwaway seed.
const OPENSSH_SEED_PREFIX: &str = "e8f21abf0583cb63dd3e2debe093684f19511a3a105a077217179";

struct Out {
    ok: bool,
    stdout: String,
    stderr: String,
}

fn run_bin(bin: &str, args: &[&str], stdin: &str) -> Out {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the tool runs");
    // A command that refuses before reading its passphrase closes the pipe: that write error is not the test's business.
    let _ = child.stdin.take().expect("piped").write_all(stdin.as_bytes());
    let o = child.wait_with_output().expect("the tool exits");
    Out { ok: o.status.success(), stdout: String::from_utf8_lossy(&o.stdout).into_owned(), stderr: String::from_utf8_lossy(&o.stderr).into_owned() }
}

fn run(args: &[&str]) -> Out {
    run_bin(BIN, args, "")
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).to_string_lossy().into_owned()
}

fn write(dir: &Path, name: &str, contents: &str) -> String {
    let p = path(dir, name);
    std::fs::write(&p, contents).unwrap();
    p
}

fn public_of(seed_byte: u8) -> String {
    hex::encode(ed25519_dalek::SigningKey::from_bytes(&[seed_byte; 32]).verifying_key().to_bytes())
}

/// ⭐ Story 23.3: the city's replacement key is a 64-byte hybrid key (128 hex characters): the throwaway Ed25519 seed `NEW` and fixed SLH-DSA material.
fn new_city_public() -> String {
    hex::encode(tari_core::chain_storage::authority_sig::hybrid_public_of(&[NEW; 32], &[0x44; 48]))
}

fn seed_hex(seed_byte: u8) -> String {
    hex::encode([seed_byte; 32])
}

/// ⭐ Stories 23.4 and 23.5: a throwaway Foundation or founder key is hybrid: the Ed25519 seed of `seed_byte` and SLH-DSA material made from it, as the
/// interim 160-hex file (LocalNet alone). `seed_hex` is the one-seed form, which a sync's `k1` still takes.
fn hybrid_hex(seed_byte: u8) -> String {
    format!("{}{}", seed_hex(seed_byte), hex::encode([seed_byte ^ 0x40; 48]))
}

/// The hybrid public key of [`hybrid_hex`], 128 hex characters: what `--foundation-key` and `--founder-key` take.
fn hybrid_public(seed_byte: u8) -> String {
    hex::encode(tari_core::chain_storage::authority_sig::hybrid_public_of(&[seed_byte; 32], &[seed_byte ^ 0x40; 48]))
}

/// The Foundation half's throwaway seed, the founder half's, and the city's replacement key's.
const F: u8 = 0x11;
const C: u8 = 0x22;
const NEW: u8 = 0x33;

fn make_batch(dir: &Path, name: &str, city: &str, revision: &str) -> String {
    let out = path(dir, name);
    let o = run(&[
        "rekey-make", "--network", "localnet", "--city", city, "--new-key", &new_city_public(), "--revision", revision, "--not-after-epoch", "9",
        "--reason-code", "1", "--reason", "the city key was stolen", "--out", &out,
    ]);
    assert!(o.ok, "rekey-make: {}", o.stderr);
    assert_eq!(o.stdout.trim(), std::fs::read_to_string(&out).unwrap().trim(), "stdout is the file's one line");
    out
}

fn fields_of(file: &str) -> serde_json::Value {
    // `verify --json` prints the fields even for a batch it refuses (a half is missing).
    let o = run(&["verify", "--network", "localnet", "--kind", "rekey", "--json", &format!("@{file}")]);
    let v: serde_json::Value = serde_json::from_str(o.stdout.trim()).unwrap_or_else(|e| panic!("{e}: {} {}", o.stdout, o.stderr));
    v["fields"].clone()
}

fn without_signers(mut fields: serde_json::Value) -> serde_json::Value {
    let m = fields.as_object_mut().unwrap();
    m.remove("foundation_signer_indices");
    m.remove("founder_signer_indices");
    fields
}

fn sign_half(role: &str, batch: &str, key: &str, extra: &[&str]) -> Out {
    let command = format!("rekey-sign-{role}");
    let mut args = vec![command.as_str(), "--network", "localnet", "--batch", batch, "--key-file", key];
    args.extend(extra);
    run(&args)
}

/// Two batch files of the same keys over the same body are the same bytes but for the SLH-DSA half (7,856 bytes) of each role's signature, which is
/// hedged (`mechanisms.md` §1.5: fresh randomness in every signature, Stories 23.4 and 23.5). Every byte outside those exact ranges must match.
fn assert_same_but_for_the_slh_dsa_half(a: &str, b: &str, founder_signatures: u8) {
    let read = |file: &str| hex::decode(std::fs::read_to_string(file).unwrap().trim()).unwrap();
    let (x, y) = (read(a), read(b));
    assert_eq!(x.len(), y.len(), "{a} and {b}");
    // One Foundation signature, no or one founder signature. The batch ends
    // `f u8 ‖ signer u32 ‖ Ed25519 64 ‖ SLH-DSA 7,856 ‖ k u8 ‖ k × (key u32 ‖ Ed25519 64 ‖ SLH-DSA 7,856)`.
    assert!(founder_signatures <= 1, "a founder half carries one signature");
    let founder_tail = 1 + usize::from(founder_signatures) * (4 + 7_920);
    let end = x.len() - founder_tail;
    let start = end - 7_856;
    assert_eq!(x[start - 64 - 4 - 1], 1, "one Foundation signature");
    assert_eq!(x[end], founder_signatures, "the founder signature count");
    // Everything up to the founder's SLH-DSA half (the whole tail when there is none).
    let founder_slh = if founder_signatures == 1 { x.len() - 7_856 } else { x.len() };
    assert_eq!(x[..start], y[..start], "{a} and {b} differ before the Foundation's SLH-DSA half");
    assert_eq!(x[end..founder_slh], y[end..founder_slh], "{a} and {b} differ between the two SLH-DSA halves");
}

/// Neither stream of a command holds a seed.
fn assert_no_seed(o: &Out, seeds: &[u8]) {
    for seed in seeds {
        let hex = seed_hex(*seed);
        assert!(!o.stdout.contains(&hex) && !o.stderr.contains(&hex), "a seed is printed: {} {}", o.stdout, o.stderr);
    }
}

/// K1, K2, K3, K4, K5, K10: one command writes the batch file; each half is signed from its own copy and adds only its signature; combine needs both
/// halves over one body; a half signed with the other role's key is refused; no output goes over a key.
#[test]
fn story_18_19_a_rekey_batch_is_made_and_signed_in_two_halves() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("machine-a"), dir.path().join("machine-b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    // Each "machine" holds its own key and its own copy of the batch file, and nothing of the other's.
    let f_key = write(&a, "foundation.key", &format!("{}\n", hybrid_hex(F)));
    let c_key = write(&b, "founder.key", &format!("{}\n", hybrid_hex(C)));
    let batch = make_batch(dir.path(), "batch.hex", "5", "1");
    let unsigned = fields_of(&batch);
    assert_eq!(unsigned["entries"][0]["city"], 5);
    assert_eq!(unsigned["entries"][0]["new_key"], new_city_public());
    assert_eq!(unsigned["entries"][0]["revision"], 1);
    assert_eq!((unsigned["not_after_epoch"].as_u64(), unsigned["reason_code"].as_u64()), (Some(9), Some(1)));
    assert_eq!(unsigned["reason"], "the city key was stolen");
    assert_eq!(unsigned["foundation_signer_indices"], serde_json::json!([]));
    assert_eq!(unsigned["founder_signer_indices"], serde_json::json!([]));
    let (copy_a, copy_b) = (path(&a, "batch.hex"), path(&b, "batch.hex"));
    std::fs::copy(&batch, &copy_a).unwrap();
    std::fs::copy(&batch, &copy_b).unwrap();

    // The signer is shown every entry from the bytes about to be signed (the runbook's rule).
    let o = sign_half("foundation", &copy_a, &f_key, &["--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
    assert_no_seed(&o, &[F, C]);
    for shown in ["the city key was stolen", new_city_public().as_str(), "\"city\":5", "\"not_after_epoch\":9", "\"revision\":1"] {
        assert!(o.stderr.contains(shown), "the signer is not shown {shown}: {}", o.stderr);
    }
    let o = sign_half("founder", &copy_b, &c_key, &["--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
    assert_no_seed(&o, &[F, C]);
    let (half_a, half_b) = (fields_of(&copy_a), fields_of(&copy_b));
    assert_eq!((half_a["foundation_signer_indices"].clone(), half_a["founder_signer_indices"].clone()), (serde_json::json!([0]), serde_json::json!([])));
    assert_eq!((half_b["foundation_signer_indices"].clone(), half_b["founder_signer_indices"].clone()), (serde_json::json!([]), serde_json::json!([0])));
    assert_eq!(without_signers(half_a), without_signers(unsigned.clone()), "the body is unchanged by a signature");
    assert_eq!(without_signers(half_b), without_signers(unsigned), "the body is unchanged by a signature");

    // K4: one half, the same half twice, and halves of two bodies.
    let combined = path(dir.path(), "combined.hex");
    for parts in [[copy_a.as_str(), batch.as_str()], [copy_b.as_str(), batch.as_str()]] {
        let o = run(&["rekey-combine", parts[0], parts[1], "--out", &combined]);
        assert!(!o.ok && o.stderr.contains("both halves"), "{}", o.stderr);
    }
    let o = run(&["rekey-combine", &copy_a, &copy_a, "--out", &combined]);
    assert!(!o.ok && o.stderr.contains("signed twice"), "{}", o.stderr);
    let other = make_batch(dir.path(), "other.hex", "6", "1");
    assert!(sign_half("founder", &other, &c_key, &["--no-policy-check"]).ok);
    let o = run(&["rekey-combine", &copy_a, &other, "--out", &combined]);
    assert!(!o.ok && o.stderr.contains("not byte-identical"), "{}", o.stderr);
    assert!(!Path::new(&combined).exists(), "a refused combine writes nothing");
    // ... and never over a part.
    let o = run(&["rekey-combine", &copy_a, &copy_b, "--out", &copy_a]);
    assert!(!o.ok && o.stderr.contains("never writes over its input"), "{}", o.stderr);

    // K3: both halves, in either order, and the node's own check accepts the result under the two keys, and refuses them swapped.
    let o = run(&["rekey-combine", &copy_b, &copy_a, "--out", &combined]);
    assert!(o.ok, "{}", o.stderr);
    assert_no_seed(&o, &[F, C]);
    let verify = |foundation: u8, founder: u8, file: &str| {
        run(&["rekey-verify", "--network", "localnet", &format!("@{file}"), "--foundation-key", &hybrid_public(foundation), "--founder-key", &hybrid_public(founder)])
    };
    let v = verify(F, C, &combined);
    assert!(v.ok && v.stdout.contains("accepts"), "{} {}", v.stdout, v.stderr);
    let v = verify(C, F, &combined);
    assert!(!v.ok && v.stdout.contains("REFUSES"), "{} {}", v.stdout, v.stderr);
    let v = verify(F, C, &copy_a);
    assert!(!v.ok && v.stdout.contains("REFUSES"), "one half is not a batch: {} {}", v.stdout, v.stderr);
    // The other order of signing, on one file passed from hand to hand, makes the same item (the SLH-DSA half's randomness apart).
    let passed = make_batch(dir.path(), "passed.hex", "5", "1");
    assert!(sign_half("founder", &passed, &c_key, &["--no-policy-check"]).ok);
    assert!(sign_half("foundation", &passed, &f_key, &["--no-policy-check"]).ok);
    assert_same_but_for_the_slh_dsa_half(&passed, &combined, 1);
    // In that route there is nothing to combine: the passed file IS the item. It is verified as it stands, and combine refuses it given twice.
    let v = verify(F, C, &passed);
    assert!(v.ok && v.stdout.contains("accepts"), "{} {}", v.stdout, v.stderr);
    let o = run(&["rekey-combine", &passed, &passed, "--out", &path(dir.path(), "never.hex")]);
    assert!(!o.ok && o.stderr.contains("signed twice"), "{}", o.stderr);

    // A throwaway-signed batch is REFUSED under the networks' own sets, by both verbs, with a non-zero exit.
    for network in ["localnet", "testnet", "mainnet"] {
        for command in ["verify", "rekey-verify"] {
            let o = run(&[command, "--network", network, &format!("@{combined}")]);
            assert!(!o.ok && o.stdout.contains("REFUSES") && o.stderr.contains("refuses"), "{command} on {network}: {} {}", o.stdout, o.stderr);
        }
    }
    // `rekey-combine --network` judges before it writes: halves the network refuses are neither printed nor written.
    let judged = path(dir.path(), "judged.hex");
    let o = run(&["rekey-combine", &copy_a, &copy_b, "--out", &judged, "--network", "localnet"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("refused on LocalNet"), "{:?} {}", o.stdout, o.stderr);
    assert!(!Path::new(&judged).exists(), "a refused batch is not written");

    // A half that is already signed is never replaced, by the same key or another.
    let signed_before = std::fs::read(&copy_a).unwrap();
    let o = sign_half("foundation", &copy_a, &f_key, &["--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("already signed") && o.stderr.contains("never replaces"), "{}", o.stderr);
    let another = write(&a, "another.key", &format!("{}\n", hybrid_hex(0x44)));
    let o = sign_half("foundation", &copy_a, &another, &["--no-policy-check"]);
    assert!(!o.ok && o.stderr.contains("never replaces"), "{}", o.stderr);
    assert_eq!(std::fs::read(&copy_a).unwrap(), signed_before);

    // An explicit --out is a NEW file, or the batch itself: another store, a combined batch or any other existing file is never written over.
    let fresh = make_batch(dir.path(), "fresh.hex", "5", "1");
    for victim in [&c_key, &combined, &copy_b] {
        let victim_before = std::fs::read(victim).unwrap();
        let o = sign_half("foundation", &fresh, &f_key, &["--out", victim, "--no-policy-check"]);
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("is not the batch file"), "{victim}: {}", o.stderr);
        assert_eq!(std::fs::read(victim).unwrap(), victim_before, "{victim} is untouched");
    }
    let new_out = path(dir.path(), "fresh-signed.hex");
    let fresh_before = std::fs::read(&fresh).unwrap();
    let o = sign_half("foundation", &fresh, &f_key, &["--out", &new_out, "--no-policy-check"]);
    assert!(o.ok && Path::new(&new_out).exists(), "{}", o.stderr);
    assert_eq!(std::fs::read(&fresh).unwrap(), fresh_before, "with a new --out the batch file is left");
    let o = sign_half("foundation", &fresh, &f_key, &["--out", &fresh, "--no-policy-check"]);
    assert!(o.ok, "--out naming the batch itself rewrites it: {}", o.stderr);
    assert_same_but_for_the_slh_dsa_half(&fresh, &new_out, 0);

    // K5: a half made with the key that already made the other half, either way round (even with the policy check off). Both roles' files have one form.
    let o = sign_half("founder", &copy_a, &f_key, &["--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("one key may not sign both halves"), "the founder half with the Foundation key: {}", o.stderr);
    let o = sign_half("foundation", &copy_b, &c_key, &["--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("one key may not sign both halves"), "the Foundation half with the founder key: {}", o.stderr);
    // ... and a key that shares only ONE half with the other role's signer is that signer's too: here the Ed25519 half (the SLH-DSA half: below).
    let f_ed_other_slh = write(&a, "half-of-foundation.key", &format!("{}{}\n", seed_hex(F), hex::encode([0x77u8; 48])));
    let o = sign_half("founder", &copy_a, &f_ed_other_slh, &["--no-policy-check"]);
    assert!(!o.ok && o.stderr.contains("one key may not sign both halves"), "a shared Ed25519 half: {}", o.stderr);
    // ... the other way round too: the founder half is there and the Foundation key shares only its Ed25519 half.
    let c_ed_other_slh = write(&a, "half-of-founder.key", &format!("{}{}\n", seed_hex(C), hex::encode([0x77u8; 48])));
    let o = sign_half("foundation", &copy_b, &c_ed_other_slh, &["--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("already signed the other half"), "a shared Ed25519 half, founder first: {}", o.stderr);
    // ... and with the policy ON (the default) a key the role's set does not name is refused before signing.
    let before = std::fs::read(&batch).unwrap();
    let o = sign_half("foundation", &batch, &c_key, &[]);
    assert!(!o.ok && o.stderr.contains("would refuse") && o.stderr.contains("Foundation"), "{}", o.stderr);
    let o = sign_half("founder", &batch, &f_key, &[]);
    assert!(!o.ok && o.stderr.contains("would refuse") && o.stderr.contains("founder"), "{}", o.stderr);
    assert_eq!(std::fs::read(&batch).unwrap(), before, "a refused half leaves the file");
    // A command given two keys is refused by name.
    for role in ["foundation", "founder"] {
        let o = sign_half(role, &batch, &f_key, &["--key-file", &c_key, "--no-policy-check"]);
        assert!(!o.ok && o.stderr.contains("takes ONE key") && o.stderr.contains("never meet"), "{role}: {}", o.stderr);
    }

    // K10: an output path equal to the key path, and a batch path equal to the key path.
    let key_before = std::fs::read(&f_key).unwrap();
    let o = sign_half("foundation", &batch, &f_key, &["--out", &f_key, "--no-policy-check"]);
    assert!(!o.ok && o.stderr.contains("never writes over a key"), "{}", o.stderr);
    let o = sign_half("foundation", &f_key, &f_key, &["--no-policy-check"]);
    assert!(!o.ok, "the batch path is the key path");
    assert_eq!(std::fs::read(&f_key).unwrap(), key_before, "the key file is untouched");
    // No command prints a seed (or the SLH-DSA material beside it).
    for seed in [seed_hex(F), seed_hex(C), hex::encode([F ^ 0x40; 48]), hex::encode([C ^ 0x40; 48])] {
        for file in [&copy_a, &copy_b, &combined] {
            assert!(!std::fs::read_to_string(file).unwrap().contains(&seed));
        }
    }
    // A combined batch is read by the tool's generic reader too.
    let o = run(&["verify", "--network", "localnet", &format!("@{combined}")]);
    assert!(o.stdout.contains("rekey on LocalNet"), "{} {}", o.stdout, o.stderr);
}

/// **Story 23.5: two keys that share only the SLH-DSA half are one secret in two roles.** The batch file carries signer indices and signatures, no keys,
/// so the tool asks the signature already there. Either order, with the policy check off.
#[test]
fn story_23_5_a_shared_slh_dsa_half_may_not_sign_both_halves_of_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let f_key = write(dir.path(), "foundation.key", &format!("{}\n", hybrid_hex(F)));
    let c_key = write(dir.path(), "founder.key", &format!("{}\n", hybrid_hex(C)));
    // C's Ed25519 seed with F's SLH-DSA material.
    let shares_slh = write(dir.path(), "shares-slh.key", &format!("{}{}\n", seed_hex(C), hex::encode([F ^ 0x40; 48])));
    for (name, first, key, second) in [("a.hex", "foundation", &f_key, "founder"), ("b.hex", "founder", &shares_slh, "foundation")] {
        let batch = make_batch(dir.path(), name, "5", "1");
        assert!(sign_half(first, &batch, key, &["--no-policy-check"]).ok);
        let before = std::fs::read(&batch).unwrap();
        let other = if second == "founder" { &shares_slh } else { &f_key };
        let o = sign_half(second, &batch, other, &["--no-policy-check"]);
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("already signed the other half"), "{second} second: {}", o.stderr);
        assert_eq!(std::fs::read(&batch).unwrap(), before, "a refused half leaves the file");
    }
    // The control: a key sharing neither half signs the second half.
    let batch = make_batch(dir.path(), "control.hex", "5", "1");
    assert!(sign_half("foundation", &batch, &f_key, &["--no-policy-check"]).ok);
    let o = sign_half("founder", &batch, &c_key, &["--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
}

/// **Story 23.5, the set-based refusal for the SLH-DSA half alone:** a key with the published LocalNet founder key's SLH-DSA material and another Ed25519
/// seed is that role's key, and may not sign the Foundation half. Only a build that carries the published key can make such a file.
#[cfg(feature = "localnet-checkpoint-signer")]
#[test]
fn story_23_5_the_founder_sets_slh_dsa_half_may_not_sign_the_foundation_half() {
    let dir = tempfile::tempdir().unwrap();
    let published = tari_core::consensus::localnet_checkpoint_signer::secret();
    let key = write(dir.path(), "shares-slh.key", &format!("{}{}\n", seed_hex(F), hex::encode(published.slh_seed_material)));
    let batch = make_batch(dir.path(), "set.hex", "5", "1");
    let before = std::fs::read(&batch).unwrap();
    let o = sign_half("foundation", &batch, &key, &["--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("belongs to the other role"), "{}", o.stderr);
    assert_eq!(std::fs::read(&batch).unwrap(), before);
}

/// **The same refusal the other way round:** the published LocalNet Foundation signer's SLH-DSA material with another Ed25519 seed may not sign the
/// founder half.
#[cfg(feature = "localnet-foundation-signer")]
#[test]
fn story_23_5_the_foundation_sets_slh_dsa_half_may_not_sign_the_founder_half() {
    let dir = tempfile::tempdir().unwrap();
    // The published signer number 1's SLH-DSA material, derived as `localnet_signer.rs` states it (Story 23.7: an integration test of this crate may not name
    // that module, `agc_state_is_reachable_from_no_live_path`). A drift fails here: material that is not that signer's is not refused for the role.
    use sha2::{Digest, Sha512};
    let published = Sha512::new().chain_update(b"AGC/v1/localnet-foundation-slh").chain_update(1u32.to_le_bytes()).finalize();
    let key = write(dir.path(), "shares-slh.key", &format!("{}{}\n", seed_hex(C), hex::encode(&published[..48])));
    let batch = make_batch(dir.path(), "set.hex", "5", "1");
    let before = std::fs::read(&batch).unwrap();
    let o = sign_half("founder", &batch, &key, &["--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("belongs to the other role"), "{}", o.stderr);
    assert_eq!(std::fs::read(&batch).unwrap(), before);
}

/// **Story 23.5: no passphrase offered with a clear key file is left unread by the checkpoint and founder commands, and no checkpoint is written over a key file.**
#[test]
fn story_23_5_no_passphrase_is_ignored_and_no_checkpoint_is_written_over_a_key_file() {
    let dir = tempfile::tempdir().unwrap();
    let key = write(dir.path(), "founder.key", &format!("{}\n", hybrid_hex(C)));
    let z = "02".repeat(32);
    let agc_sign = |extra: &[&str]| {
        let mut args = vec!["checkpoint", "--network", "localnet", "--height", "7", "--hash", z.as_str(), "--key-file", key.as_str(), "--no-policy-check"];
        args.extend(extra);
        run(&args)
    };
    let o = agc_sign(&["--passphrase-fd", "0"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("--passphrase-fd does not apply"), "{}", o.stderr);
    let batch = make_batch(dir.path(), "p.hex", "5", "1");
    let o = sign_half("founder", &batch, &key, &["--no-policy-check", "--passphrase-fd", "0"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("passphrase-fd"), "{}", o.stderr);

    let hybrid = write(dir.path(), "another.key", &format!("{}\n", hybrid_hex(F)));
    let seed = write(dir.path(), "seed.key", &format!("{}\n", seed_hex(F)));
    let openssh = write(dir.path(), "openssh.key", OPENSSH_KEY);
    // Keys that do not parse: a passphrase-protected PEM after a preamble, and one longer than the part of the file that is read.
    let protected = write(
        dir.path(),
        "protected.pem",
        "Bag Attributes\n-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n",
    );
    let long = write(dir.path(), "long.pem", &format!("-----BEGIN PRIVATE KEY-----\n{}\n", "A".repeat(20_000)));
    for victim in [&hybrid, &seed, &openssh, &protected, &long] {
        let before = std::fs::read(victim).unwrap();
        let o = agc_sign(&["--out", victim]);
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("never writes over a key"), "agc_sign over {victim}: {}", o.stderr);
        let args = ["sign", "--network", "localnet", "--height", "7", "--hash", &z, "--no-policy-check", "--key-file", &key, "--out", victim];
        let o = run_bin(CHECKPOINT_BIN, &args, "");
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("never writes over a key"), "agc_checkpoint over {victim}: {}", o.stderr);
        #[cfg(feature = "localnet-checkpoint-signer")]
        {
            let args = ["sign", "--network", "localnet", "--height", "7", "--hash", &z, "--localnet-key", "--out", victim];
            let o = run_bin(CHECKPOINT_BIN, &args, "");
            assert!(!o.ok && o.stderr.contains("never writes over a key"), "--localnet-key over {victim}: {}", o.stderr);
        }
        assert_eq!(std::fs::read(victim).unwrap(), before, "{victim} is untouched");
    }
}

/// No output goes over ANY sealed store; a link to the batch signs the batch; a line naming another file is not followed; a batch that would not read
/// back is never written.
#[cfg(unix)]
#[test]
fn story_18_19_no_output_harms_a_store_or_leaves_the_batch_unsigned() {
    let dir = tempfile::tempdir().unwrap();
    let f_key = write(dir.path(), "foundation.seed", &format!("{}\n", seed_hex(F)));
    let f_hybrid = write(dir.path(), "foundation.key", &format!("{}\n", hybrid_hex(F)));
    // Another key's store: its magic is what makes it a store, and nothing here opens it.
    let other = write(dir.path(), "other.store", "AGCKSTOR and the rest of another key's store");
    let hard = path(dir.path(), "hard-link.hex");
    std::fs::hard_link(&other, &hard).unwrap();
    let kept = std::fs::read(&other).unwrap();
    for out in [&other, &hard] {
        let o = run(&["sync", "--network", "localnet", "--c", &"11".repeat(32), "--payee", &"22".repeat(32), "--key-file", &f_key, "--out", out]);
        assert!(!o.ok && o.stderr.contains("never writes over a key store"), "{}", o.stderr);
        let o = run_bin(
            CHECKPOINT_BIN,
            &["sign", "--network", "localnet", "--height", "5", "--hash", &"33".repeat(32), "--key-file", &f_hybrid, "--no-policy-check", "--out", out],
            "",
        );
        assert!(!o.ok && o.stderr.contains("never writes over a key store"), "{}", o.stderr);
        assert_eq!(std::fs::read(&other).unwrap(), kept);
    }

    // `term-seal` writes several files and REMOVES an earlier decision's: another key's store under any of those names, or as `--out`, stays as it is.
    let csv = write(dir.path(), "decision.csv", "rate,2,1\nremove,5,1,idle for a term\n");
    let seal_args = ["term-seal", "--network", "localnet", "--boundary", "300", "--revision", "1", "--entries", &csv, "--key-file", &f_hybrid, "--no-policy-check"];
    for (n, name) in ["seal.hex", "chunk-0.hex", "chunk-7.hex"].into_iter().enumerate() {
        let out_dir = dir.path().join(format!("seal-out-{n}"));
        std::fs::create_dir(&out_dir).unwrap();
        let store = write(&out_dir, name, std::str::from_utf8(&kept).unwrap());
        let out_dir = out_dir.to_string_lossy().into_owned();
        let o = run(&[&seal_args[..], &["--out-dir", &out_dir]].concat());
        assert!(!o.ok && o.stderr.contains("never writes over a key store"), "{name}: {}", o.stderr);
        assert_eq!(std::fs::read(&store).unwrap(), kept, "{name}");
        assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 1, "{name}: nothing was written");
    }
    // A refusal removes NONE of an earlier decision's files, whichever order the directory lists them in: the store is one name among many stale ones.
    let mixed = dir.path().join("seal-out-mixed");
    std::fs::create_dir(&mixed).unwrap();
    let stale: Vec<String> = std::iter::once("seal.hex".to_string()).chain((2..40).map(|i| format!("chunk-{i}.hex"))).collect();
    for name in &stale {
        write(&mixed, name, if name == "chunk-21.hex" { std::str::from_utf8(&kept).unwrap() } else { "an earlier decision's\n" });
    }
    let o = run(&[&seal_args[..], &["--out-dir", &mixed.to_string_lossy()]].concat());
    assert!(!o.ok && o.stderr.contains("never writes over a key store"), "{}", o.stderr);
    let left: Vec<&String> = stale.iter().filter(|name| mixed.join(name).exists()).collect();
    assert_eq!(left.len(), stale.len(), "a refused term-seal removed an earlier decision's files");
    assert_eq!(std::fs::read_dir(&mixed).unwrap().count(), stale.len(), "nothing was written");

    let good_dir = path(dir.path(), "seal-good");
    let o = run(&[&seal_args[..], &["--out-dir", &good_dir, "--out", &other]].concat());
    assert!(!o.ok && o.stderr.contains("never writes over a key store"), "term-seal --out: {}", o.stderr);
    assert_eq!(std::fs::read(&other).unwrap(), kept);
    // `combine --out` over a store, with parts it would otherwise join.
    let o = run(&[&seal_args[..], &["--out-dir", &good_dir, "--partial"]].concat());
    assert!(o.ok, "{}", o.stderr);
    let part = format!("@{good_dir}/seal.hex");
    let o = run(&["combine", &part, "--out", &other]);
    assert!(!o.ok && o.stderr.contains("never writes over a key store"), "combine --out: {}", o.stderr);
    assert_eq!(std::fs::read(&other).unwrap(), kept);

    // --out is a link to the batch; then --batch is a link and there is no --out. Either way the batch itself is signed and the link stays a link.
    for (name, by_out) in [("by-out", true), ("by-batch", false)] {
        let batch = make_batch(dir.path(), &format!("{name}.hex"), "5", "1");
        let link = path(dir.path(), &format!("{name}.link"));
        std::os::unix::fs::symlink(&batch, &link).unwrap();
        let o = if by_out {
            sign_half("foundation", &batch, &f_hybrid, &["--no-policy-check", "--out", &link])
        } else {
            sign_half("foundation", &link, &f_hybrid, &["--no-policy-check"])
        };
        assert!(o.ok, "{}", o.stderr);
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "{name}");
        assert_eq!(fields_of(&batch)["foundation_signer_indices"], serde_json::json!([0]), "{name}");
    }

    let real = make_batch(dir.path(), "real.hex", "6", "1");
    let redirect = write(dir.path(), "redirect.hex", &format!("@{real}\n"));
    let o = sign_half("foundation", &redirect, &f_hybrid, &["--no-policy-check"]);
    assert!(!o.ok && o.stderr.contains("not hex"), "{}", o.stderr);
    assert_eq!(fields_of(&real)["foundation_signer_indices"], serde_json::json!([]));

    // Sign index after index until the tool refuses: whatever it last wrote still reads, and the refused signature changed nothing.
    let full = make_batch(dir.path(), "full.hex", "7", "1");
    let mut refused = false;
    for index in 0..300u32 {
        let before = std::fs::read(&full).unwrap();
        let o = sign_half("foundation", &full, &f_hybrid, &["--no-policy-check", "--signer-index", &index.to_string()]);
        if !o.ok {
            assert_eq!(std::fs::read(&full).unwrap(), before, "{}", o.stderr);
            refused = true;
            break;
        }
    }
    assert!(refused, "a half takes only so many signatures");
    assert!(fields_of(&full)["foundation_signer_indices"].is_array());
}

/// Every signing command of `agc_sign` and `agc_checkpoint sign`, with inputs that DO NOT EXIST: the key is refused before any of them is read.
fn signing_commands(dir: &Path, network: &str, key: &str) -> Vec<(&'static str, &'static str, Vec<String>)> {
    let missing = path(dir, "no-such-input");
    let z = "02".repeat(32);
    let mut calls: Vec<(&'static str, &'static str, Vec<&str>)> = vec![
        (BIN, "foundation-pay", vec!["foundation-pay", "--seq", "0", "--amount", "1000000000", "--to-pk", &z, "--purpose", "a translation", "--expiry-height", "9"]),
        (BIN, "term-seal", vec!["term-seal", "--boundary", "300", "--revision", "1", "--entries", &missing, "--out-dir", &missing]),
        (BIN, "award", vec!["award", "--terms", &missing]),
        (BIN, "cancel", vec!["cancel", "--code", &z, "--city", "11", "--c", &z]),
        (BIN, "sync", vec!["sync", "--c", &z, "--payee", &z]),
        (BIN, "checkpoint", vec!["checkpoint", "--height", "7", "--hash", &z]),
        (BIN, "rekey-sign-foundation", vec!["rekey-sign-foundation", "--batch", &missing]),
        (BIN, "rekey-sign-founder", vec!["rekey-sign-founder", "--batch", &missing]),
        (CHECKPOINT_BIN, "agc_checkpoint sign", vec!["sign", "--height", "7", "--hash", &z]),
    ];
    calls
        .drain(..)
        .map(|(bin, name, args)| {
            let mut args: Vec<String> = args.into_iter().map(str::to_string).collect();
            args.extend(["--network".to_string(), network.to_string(), "--key-file".to_string(), key.to_string()]);
            (bin, name, args)
        })
        .collect()
}

/// K8, K9: on MainNet and TestNet a clear seed file (an unencrypted OpenSSH key or 64 hex characters) is refused by name by EVERY signing command,
/// before any signature input is read, with the policy check on or off; on LocalNet the same files still sign.
#[test]
fn story_18_19_a_clear_seed_file_is_refused_on_mainnet_and_testnet() {
    let dir = tempfile::tempdir().unwrap();
    let openssh = write(dir.path(), "openssh", OPENSSH_KEY);
    let hex_seed = write(dir.path(), "hex", &format!("{}\n", seed_hex(F)));
    for network in ["mainnet", "testnet"] {
        for (key, form) in [(&openssh, "OpenSSH private key"), (&hex_seed, "64 hex characters")] {
            for (bin, name, mut args) in signing_commands(dir.path(), network, key) {
                for no_policy in [false, true] {
                    if no_policy {
                        args.push("--no-policy-check".to_string());
                    }
                    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                    let o = run_bin(bin, &refs, "");
                    assert!(!o.ok && o.stdout.is_empty(), "{name} on {network} with {form}: {}", o.stdout);
                    if name != "sync" {
                        // Stories 23.3 to 23.5: a city's key, the Foundation's and the founder's are two secrets; no clear file of one seed is one, and the
                        // sealed form is Story 23.6's version-2 store.
                        assert!(o.stderr.contains("Story 23.6"), "{name} on {network} with {form}: {}", o.stderr);
                    } else {
                        assert!(o.stderr.contains("clear seed") && o.stderr.contains(form), "{name} on {network} with {form}: {}", o.stderr);
                    }
                    assert!(!o.stderr.contains(&seed_hex(F)) && !o.stderr.contains(OPENSSH_SEED_PREFIX), "{name}: the seed is printed");
                    assert!(!o.stderr.contains("no-such-input"), "{name}: an input was read before the key was refused: {}", o.stderr);
                }
            }
        }
        // `key-seal` takes no clear FILE on these networks: not by --seed-file, and not through a descriptor that is a file.
        for key in [&openssh, &hex_seed] {
            let store = path(dir.path(), "never.store");
            let o = run_bin(BIN, &["key-seal", "--network", network, "--seed-file", key, "--out", &store, "--passphrase-fd", "0"], &format!("{PASSPHRASE}\n"));
            assert!(!o.ok && o.stderr.contains("clear seed"), "{}", o.stderr);
            let o = Command::new(BIN)
                .args(["key-seal", "--network", network, "--seed-fd", "0", "--out", &store, "--passphrase-fd", "0"])
                .stdin(std::fs::File::open(key).unwrap())
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&o.stderr);
            assert!(!o.status.success() && err.contains("is a file"), "{err}");
            assert!(!Path::new(&store).exists(), "nothing is sealed");
        }
    }
    // K9: LocalNet's keys are published or throwaway, and a clear file still signs there: a one-seed file for a sync's `k1`, the 160-hex file for the
    // founder's hybrid key (a one-seed file is not one).
    let z = "02".repeat(32);
    let checkpoint = |key: &str| run_bin(CHECKPOINT_BIN, &["sign", "--network", "localnet", "--height", "7", "--hash", &z, "--no-policy-check", "--key-file", key], "");
    for key in [&openssh, &hex_seed] {
        let o = run(&["sync", "--network", "localnet", "--c", &z, "--payee", &z, "--key-file", key]);
        assert!(o.ok, "{}", o.stderr);
        let o = checkpoint(key);
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("160 hex characters"), "{}", o.stderr);
        let batch = make_batch(dir.path(), "k9.hex", "5", "1");
        let o = sign_half("founder", &batch, key, &["--no-policy-check"]);
        assert!(!o.ok && o.stderr.contains("160 hex characters"), "{}", o.stderr);
        std::fs::remove_file(batch).unwrap();
    }
    let hybrid = write(dir.path(), "hybrid.key", &format!("{}\n", hybrid_hex(C)));
    let o = checkpoint(&hybrid);
    assert!(o.ok, "{}", o.stderr);
    let batch = make_batch(dir.path(), "k9.hex", "5", "1");
    let o = sign_half("founder", &batch, &hybrid, &["--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
}

/// K6, K7, K10 through the command line: a seed sealed from a pipe signs on MainNet with the right passphrase; a wrong passphrase and a flipped byte are
/// refused by name; the store is never written over, and neither the seed nor the passphrase is printed or written. (The format's own unit test, with
/// every byte and the parameter floor, is `story_18_19_a_sealed_key_store_roundtrips_and_refuses_a_wrong_passphrase` in `src/key_store.rs`.)
#[test]
fn story_18_19_a_sealed_store_signs_on_mainnet_through_the_command_line() {
    let dir = tempfile::tempdir().unwrap();
    let store = path(dir.path(), "foundation.store");
    // One pipe carries the seed, then the passphrase: a whole OpenSSH key is read up to its END line.
    let o = run_bin(
        BIN,
        &["key-seal", "--network", "mainnet", "--seed-fd", "0", "--passphrase-fd", "0", "--out", &store],
        &format!("{OPENSSH_KEY}{PASSPHRASE}\n"),
    );
    assert!(o.ok, "{}", o.stderr);
    let public = "6a13c874d92f48ee8eb2bd843c46dac9d9d5ec6896aa586a1514c2ba664d6862";
    assert!(o.stderr.contains(public), "the public key is said: {}", o.stderr);
    let bytes = std::fs::read(&store).unwrap();
    for printed in [&o.stdout, &o.stderr] {
        assert!(!printed.contains(OPENSSH_SEED_PREFIX) && !printed.contains(PASSPHRASE), "key-seal prints a secret: {printed}");
    }
    assert!(!hex::encode(&bytes).contains(OPENSSH_SEED_PREFIX), "the seed is in the store in clear");
    assert!(!String::from_utf8_lossy(&bytes).contains(PASSPHRASE));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&store).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // A store that exists is never written over.
    let o = run_bin(BIN, &["key-seal", "--network", "mainnet", "--seed-fd", "0", "--passphrase-fd", "0", "--out", &store], &format!("{}\n{PASSPHRASE}\n", seed_hex(F)));
    assert!(!o.ok, "{}", o.stderr);
    assert_eq!(std::fs::read(&store).unwrap(), bytes);
    // A short passphrase is not accepted for a new store.
    let weak = path(dir.path(), "weak.store");
    let o = run_bin(BIN, &["key-seal", "--network", "mainnet", "--seed-fd", "0", "--passphrase-fd", "0", "--out", &weak], &format!("{}\nshort\n", seed_hex(F)));
    assert!(!o.ok && o.stderr.contains("at least"), "{}", o.stderr);
    assert!(!Path::new(&weak).exists());

    let z = "02".repeat(32);
    let sync = |store: &str, passphrase: &str, extra: &[&str]| {
        let mut args = vec!["sync", "--network", "mainnet", "--c", &z, "--payee", &z, "--key-file", store, "--passphrase-fd", "0"];
        args.extend(extra);
        run_bin(BIN, &args, passphrase)
    };
    let o = sync(&store, &format!("{PASSPHRASE}\n"), &[]);
    assert!(o.ok, "{}", o.stderr);
    assert!(!o.stderr.contains(PASSPHRASE) && !o.stdout.contains(OPENSSH_SEED_PREFIX) && !o.stderr.contains(OPENSSH_SEED_PREFIX));
    assert!(run(&["verify", "--network", "mainnet", o.stdout.trim()]).ok);
    let o = sync(&store, "not the passphrase at all\n", &[]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("wrong passphrase"), "{}", o.stderr);
    assert!(!o.stderr.contains(OPENSSH_SEED_PREFIX) && !o.stderr.contains("not the passphrase at all"), "{}", o.stderr);
    let mut edited = bytes.clone();
    *edited.last_mut().unwrap() ^= 1;
    let edited_path = path(dir.path(), "edited.store");
    std::fs::write(&edited_path, edited).unwrap();
    let o = sync(&edited_path, &format!("{PASSPHRASE}\n"), &[]);
    assert!(!o.ok && o.stderr.contains("edited"), "{}", o.stderr);
    // K10: an output path equal to the store path.
    let o = sync(&store, &format!("{PASSPHRASE}\n"), &["--out", &store]);
    assert!(!o.ok && o.stderr.contains("never writes over a key"), "{}", o.stderr);
    assert_eq!(std::fs::read(&store).unwrap(), bytes, "the store is untouched");
    // The passphrase is never an argument: there is no such option.
    let o = run(&["sync", "--network", "mainnet", "--c", &z, "--payee", &z, "--key-file", &store, "--passphrase", PASSPHRASE]);
    assert!(!o.ok && o.stderr.contains("unexpected argument"), "{}", o.stderr);
    // ... and not a file on a descriptor either.
    let pass_file = write(dir.path(), "pass", &format!("{PASSPHRASE}\n"));
    let o = Command::new(BIN)
        .args(["sync", "--network", "mainnet", "--c", &z, "--payee", &z, "--key-file", &store, "--passphrase-fd", "0"])
        .stdin(std::fs::File::open(pass_file).unwrap())
        .output()
        .unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("is a file"));
    // Story 23.5: a store holds ONE Ed25519 seed, so it is no founder key: the checkpoint tool refuses it by name on MainNet, and still never writes
    // over it.
    let checkpoint = |extra: &[&str]| {
        let mut args = vec!["sign", "--network", "mainnet", "--height", "7", "--hash", &z, "--no-policy-check", "--key-file", &store];
        args.extend(extra);
        run_bin(CHECKPOINT_BIN, &args, "")
    };
    let o = checkpoint(&[]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("Story 23.6"), "{}", o.stderr);
    let o = checkpoint(&["--out", &store]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("never writes over a key"), "{:?} {}", o.stdout, o.stderr);
    assert_eq!(std::fs::read(&store).unwrap(), bytes, "the store is untouched");
}

/// `docs/authority-keys.md` §12.3's way to test a real store: a sync signed on LocalNet carries the store's public half as `K1` and verifies there, and
/// TestNet and MainNet refuse it, so testing a store makes no signature a real network takes. (A checkpoint was the test until Story 23.5 made the
/// founder key hybrid, which only Story 23.6's version-2 store holds.)
#[test]
fn story_18_19_a_store_is_tested_with_a_signature_no_real_network_takes() {
    let dir = tempfile::tempdir().unwrap();
    let store = path(dir.path(), "real.store");
    let o = run_bin(
        BIN,
        &["key-seal", "--network", "mainnet", "--seed-fd", "0", "--passphrase-fd", "0", "--out", &store],
        &format!("{}\n{PASSPHRASE}\n", seed_hex(C)),
    );
    assert!(o.ok, "{}", o.stderr);
    let check = path(dir.path(), "store-check.hex");
    let z = "00".repeat(32);
    let o = run_bin(
        BIN,
        &["sync", "--network", "localnet", "--c", &z, "--payee", &z, "--key-file", &store, "--passphrase-fd", "0", "--out", &check],
        &format!("{PASSPHRASE}\n"),
    );
    assert!(o.ok, "{}", o.stderr);
    let verify = |network: &str| run(&["verify", "--network", network, "--json", &format!("@{check}")]);
    let v = verify("localnet");
    assert!(v.ok, "{} {}", v.stdout, v.stderr);
    let answer: serde_json::Value = serde_json::from_str(v.stdout.trim()).unwrap_or_else(|e| panic!("{e}: {}", v.stdout));
    assert_eq!(answer["fields"]["k1_public"], public_of(C), "the store's key signed it, and not another: {}", v.stdout);
    assert_ne!(public_of(C), public_of(F));
    for network in ["testnet", "mainnet"] {
        let v = verify(network);
        assert!(!v.ok && v.stdout.contains("REFUSES"), "{network} takes the test signature: {} {}", v.stdout, v.stderr);
    }
}

/// **Story 18.19 (decision 5): the drill script's pieces.** Its offline half (everything but the network: make, two halves, combine, verify) runs
/// here against the built tool; every `agc_sign` subcommand and long option the script calls is, whole, in that subcommand's own help; and the refusal
/// strings the drill matches are the node's source's. ⚠️ The script's `agc_pay` calls are parsed by `agc_pay`'s own command line, which this test cannot
/// reach: `story_18_19_every_agc_pay_call_of_the_drill_script_parses` in `examples/agc_pay.rs` (run with `--example agc_pay`).
#[test]
fn story_18_19_the_drill_scripts_offline_pieces_run_and_its_commands_exist() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/scripts/rekey_drill.sh");
    let dir = tempfile::tempdir().unwrap();
    let o = Command::new("bash").args(["-n", script]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let o = Command::new("bash")
        .args([script, "--offline", &path(dir.path(), "drill")])
        .env("AGC_SIGN", BIN)
        .output()
        .unwrap();
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success(), "{out}\n{err}");
    assert!(out.contains("offline pieces: PASS"), "{out}");

    let text = std::fs::read_to_string(script).unwrap();
    let mut seen = 0;
    // Story 23.5: both roles' keys are hybrid files, so the drill seals no store (`key-seal`'s own help is still checked below).
    for command in ["city-key-public", "rekey-make", "rekey-sign-foundation", "rekey-sign-founder", "rekey-combine", "rekey-verify", "award", "submit"] {
        assert!(text.contains(&format!("sign_tool {command}")), "the script no longer calls agc_sign {command}");
        let help = run(&[command, "--help"]);
        assert!(help.ok, "agc_sign {command}: {}", help.stderr);
        // WHOLE flags: `--out` is not found inside `--out-dir`.
        let flags = long_flags(&help.stdout);
        for line in logical_lines(&text).iter().filter(|l| l.contains(&format!("sign_tool {command} "))) {
            // Only the words of this call: up to the first pipe or redirection.
            let call = line.split(&format!("sign_tool {command} ")).nth(1).unwrap().split(['|', '>', '<', ')']).next().unwrap();
            for flag in call.split_whitespace().filter(|w| w.starts_with("--")) {
                assert!(flags.contains(flag), "agc_sign {command} has no {flag}");
                seen += 1;
            }
        }
    }
    assert!(seen >= 20, "the flag scan read {seen} flags: it is not reading the script");
    let key_seal_help = run(&["key-seal", "--help"]).stdout;
    let key_seal = long_flags(&key_seal_help);
    assert!(key_seal.contains("--passphrase-fd") && !key_seal.contains("--passphrase") && !key_seal.contains("--seed"), "{key_seal:?}");
    // The reasons the drill accepts as proof are the node's own words.
    let node = include_str!("../../../base_layer/core/src/chain_storage/awards.rs");
    for (name, reason) in [
        ("FROZEN", "CityKeyBeingReplaced"),
        ("BAD_SIG", "the signature does not verify under the city's own key"),
        ("DUPLICATE", "duplicate C"),
    ] {
        assert!(text.contains(&format!("{name}=\"{reason}\"")), "the script's {name}");
        assert!(node.contains(reason), "the node no longer says {reason:?}");
    }
    for stamp in ["key stolen", "batch submitted", "in a block", "new key in force", "first item under the new key"] {
        assert!(text.contains(&format!("stamp \"{stamp}\"")), "the script no longer records \"{stamp}\"");
    }
}

/// Every long option a help text names, each whole.
fn long_flags(help: &str) -> std::collections::BTreeSet<&str> {
    help.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).filter(|w| w.starts_with("--")).collect()
}

/// The script's lines with `\` continuations joined.
fn logical_lines(text: &str) -> Vec<String> {
    text.replace("\\\n", " ").lines().filter(|l| !l.trim_start().starts_with('#')).map(str::to_string).collect()
}
