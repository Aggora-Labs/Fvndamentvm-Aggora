// Story 16.7 (DW-707): **the built `agc_sign` binary, run as an operator would run it**, with a throwaway OpenSSH key in a temp directory.
//
// ⚠️ Story 18.19: TestNet and MainNet sign from a sealed store alone, so every Ed25519 signature here for those networks comes from a sealed store of the
// same throwaway key (`key_for`); LocalNet reads the clear file. ⭐ Stories 23.3 to 23.5: a HYBRID item (award, cancellation, Foundation payment, term
// seal, founder checkpoint) is signed here from a 160-hex key file on LocalNet (`city_key_file`); Story 23.6's sealed hybrid store, on every network, has
// its own test at the end.
//
// ⛔ No real private key is ever here: the OpenSSH key below was made for the `checkpoint_tool.rs` tests with `ssh-keygen -t ed25519 -N ''` and the
// seeds of the m-of-n parts are bytes this file chose. The unit tests of `src/authority_sign.rs` hold the exhaustive tables (every field, every kind,
// every network); this one proves the COMMAND LINE: the verbs, the exit codes, the refusals, the files, and that the seed never leaves the process.
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const BIN: &str = env!("CARGO_BIN_EXE_agc_sign");

const OPENSSH_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\n\
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\n\
QyNTUxOQAAACBqE8h02S9I7o6yvYQ8RtrJ2dXsaJaqWGoVFMK6Zk1oYgAAAJjnjWXE541l\n\
xAAAAAtzc2gtZWQyNTUxOQAAACBqE8h02S9I7o6yvYQ8RtrJ2dXsaJaqWGoVFMK6Zk1oYg\n\
AAAEDo8hq/BYPLY90+Levgk2hPGVEaOhBaB3IXF5P6Rq/4N2oTyHTZL0jujrK9hDxG2snZ\n\
1exolqpYahUUwrpmTWhiAAAAEndvcnRobGVzcy10ZXN0LWtleQECAw==\n\
-----END OPENSSH PRIVATE KEY-----\n";
const OPENSSH_PUBLIC: &str = "6a13c874d92f48ee8eb2bd843c46dac9d9d5ec6896aa586a1514c2ba664d6862";
const ENCRYPTED_OPENSSH_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\n\
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABAZEvFPve\n\
mg3WAQLAyumTc0AAAAGAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAII+wWymOnRk0e1HW\n\
UUMhU/Cv9gKBE7qYzoHE1q57EqRIAAAAkIDsASsAV1/LAE4GN54/TrgBv4WAdXxvsHX3TH\n\
o864ng9ekAjOqIL8ZoriamiAzX5RsLP2rQHOKnywU78lffMsT6zj+Q8AMM1Lwqoi0fBEDd\n\
hExIsS/Ds8b2Jozl+pnBujAC2Wkqe1UAphS6Tka9QXYZIiqZdIdrhrllM5GBM342QkxW/9\n\
8FrC5yw3NbxqpkzA==\n\
-----END OPENSSH PRIVATE KEY-----\n";
const NETWORKS: [&str; 3] = ["localnet", "testnet", "mainnet"];

struct Out {
    ok: bool,
    stdout: String,
    stderr: String,
}

/// The passphrase of this file's sealed THROWAWAY stores. Every run gets it on stdin; only a command that opens a store (`--passphrase-fd 0`) reads it.
const PASSPHRASE: &str = "a throwaway passphrase for a test";

fn run(args: &[&str]) -> Out {
    run_with_stdin(args, &format!("{PASSPHRASE}\n"))
}

fn run_with_stdin(args: &[&str], stdin: &str) -> Out {
    let mut child = Command::new(BIN).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("agc_sign runs");
    // A command that never reads its stdin may have closed it already.
    let _ = child.stdin.take().expect("piped").write_all(stdin.as_bytes());
    let o = child.wait_with_output().expect("agc_sign exits");
    Out { ok: o.status.success(), stdout: String::from_utf8_lossy(&o.stdout).into_owned(), stderr: String::from_utf8_lossy(&o.stderr).into_owned() }
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).to_string_lossy().into_owned()
}

fn public_of_hex_seed(seed: &str) -> String {
    let bytes: [u8; 32] = hex::decode(seed).unwrap().try_into().unwrap();
    hex::encode(ed25519_dalek::SigningKey::from_bytes(&bytes).verifying_key().to_bytes())
}

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temp dir")
}

/// The clear throwaway key: LocalNet's form alone (Story 18.19).
fn key_file(dir: &Path) -> String {
    let p = path(dir, "throwaway_key");
    std::fs::write(&p, OPENSSH_KEY).unwrap();
    p
}

/// ⭐ **Stories 23.3 to 23.5: the throwaway HYBRID key** (a city's award and cancellation, a Foundation payment and seal and a founder checkpoint are signed hybrid): the
/// throwaway's Ed25519 seed then 48 bytes of SLH-DSA key generation material, as the clear form of 160 hex characters, LocalNet alone (every other network
/// reads Story 23.6's version-2 sealed store). Not a real key.
const CITY_KEY_SEED: [u8; 32] = [0x42; 32];
const CITY_KEY_SLH: [u8; 48] = [0x5A; 48];

fn city_key_file(dir: &Path) -> String {
    let p = path(dir, "throwaway_city_key");
    std::fs::write(&p, format!("{}{}\n", hex::encode(CITY_KEY_SEED), hex::encode(CITY_KEY_SLH))).unwrap();
    p
}

/// Its 64-byte hybrid public key as 128 hex characters (one SLH-DSA key generation, about 80 ms).
fn city_public_hex() -> String {
    hex::encode(tari_core::chain_storage::authority_sig::hybrid_public_of(&CITY_KEY_SEED, &CITY_KEY_SLH))
}

/// **Story 18.19: the throwaway key as a network takes it, with the arguments that open it.** LocalNet reads the clear file; TestNet and MainNet sign from
/// a sealed store alone, so the same throwaway key is sealed (from a pipe) once per directory.
fn key_for(dir: &Path, network: &str) -> (String, Vec<String>) {
    if network == "localnet" {
        return (key_file(dir), Vec::new());
    }
    let store = path(dir, "throwaway.store");
    if !Path::new(&store).exists() {
        let o = run_with_stdin(
            &["key-seal", "--network", network, "--seed-fd", "0", "--passphrase-fd", "0", "--out", &store],
            &format!("{OPENSSH_KEY}{PASSPHRASE}\n"),
        );
        assert!(o.ok, "{}", o.stderr);
    }
    (store, vec!["--passphrase-fd".into(), "0".into()])
}

/// The kinds a hybrid key signs: the command line reads such a key from a CLEAR file on LocalNet alone.
const HYBRID_KINDS: [&str; 5] = ["foundation-payment", "term-seal", "award", "cancel", "checkpoint"];

/// A Foundation payment, a term seal and a founder checkpoint for `network`, signed through the tool's own library functions (what the command calls). The
/// command line reads a CLEAR hybrid key on LocalNet alone, so this is how a TestNet or MainNet item is made for `verify` to judge.
fn hybrid_items_by_library(network: &str, csv: &str) -> Vec<(&'static str, String)> {
    use agc_node::authority_sign::{self as sign, Item, PaymentSpec, SignContext};
    let key = sign::parse_city_key_file(format!("{}{}", hex::encode(CITY_KEY_SEED), hex::encode(CITY_KEY_SLH)).as_bytes()).unwrap();
    let cx = SignContext { network: sign::network_of(network).unwrap(), signer_index: 0, partial: false, policy_check: false };
    let spec = PaymentSpec {
        seq: 4,
        amount: 2_000_000_000,
        to_pk: [1; 32],
        tag: [0; 32],
        purpose: b"Lagos translation of the wallet guide".to_vec(),
        fee: None,
        expiry_height: 5_000,
        threshold: Some(1),
    };
    let payment = Item::Payment(sign::sign_payment(&cx, &key, &spec).unwrap());
    let seal = Item::Seal(sign::sign_term_seal(&cx, &key, 300, 1, csv).unwrap().0);
    let checkpoint = Item::Checkpoint(sign::sign_checkpoint_item(cx.network, false, &key, 77, [0x42; 32]).unwrap());
    [("foundation-payment", payment), ("term-seal", seal), ("checkpoint", checkpoint)].into_iter().map(|(kind, item)| (kind, hex::encode(item.to_wire().unwrap()))).collect()
}

/// One signed item of each of the six kinds, signed for `network`, as the lines of hex the tool printed. ⭐ Stories 23.3 to 23.5: all but a sync need a hybrid
/// key, here a clear file read on LocalNet alone, so on TestNet and MainNet this table signs the sync alone (the refusals are their own test) and the payment, the seal
/// and the checkpoint come from the library.
fn sign_all(dir: &Path, network: &str) -> Vec<(&'static str, String)> {
    let (key, opens) = key_for(dir, network);
    let terms = path(dir, "terms.json");
    std::fs::write(
        &terms,
        format!(
            r#"{{"code":"{}","city":11,"total":"10000000000","schedule":[2500,5000,10000],"commitment":"{}","expiry_epoch":9}}"#,
            "01".repeat(32),
            "02".repeat(32)
        ),
    )
    .unwrap();
    let csv = path(dir, "decision.csv");
    std::fs::write(&csv, "rate,2,1\nremove,5,1,idle for a term\n").unwrap();
    let seal_dir = path(dir, &format!("seal-{network}"));
    let c = "02".repeat(32);
    let calls: Vec<(&'static str, Vec<String>)> = vec![
        ("foundation-payment", vec!["foundation-pay".into(), "--seq".into(), "4".into(), "--amount".into(), "2000000000".into(), "--to-pk".into(), "01".repeat(32), "--purpose".into(), "Lagos translation of the wallet guide".into(), "--expiry-height".into(), "5000".into()]),
        ("term-seal", vec!["term-seal".into(), "--boundary".into(), "300".into(), "--revision".into(), "1".into(), "--entries".into(), csv, "--out-dir".into(), seal_dir]),
        ("award", vec!["award".into(), "--terms".into(), terms]),
        ("cancel", vec!["cancel".into(), "--code".into(), "01".repeat(32), "--city".into(), "11".into(), "--c".into(), c.clone()]),
        ("stage-action", vec!["sync".into(), "--c".into(), c, "--payee".into(), "03".repeat(32)]),
        ("checkpoint", vec!["checkpoint".into(), "--height".into(), "77".into(), "--hash".into(), "42".repeat(32)]),
    ];
    let city_key = city_key_file(dir);
    let by_library = if network == "localnet" { Vec::new() } else { hybrid_items_by_library(network, "rate,2,1\nremove,5,1,idle for a term\n") };
    calls
        .into_iter()
        .filter(|(kind, _)| network == "localnet" || !HYBRID_KINDS.contains(kind))
        .map(|(kind, mut args)| {
            if HYBRID_KINDS.contains(&kind) {
                args.extend(["--network".into(), network.into(), "--key-file".into(), city_key.clone(), "--no-policy-check".into()]);
            } else {
                args.extend(["--network".into(), network.into(), "--key-file".into(), key.clone(), "--no-policy-check".into()]);
                args.extend(opens.clone());
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let o = run(&refs);
            assert!(o.ok, "{kind} on {network}: {}", o.stderr);
            let line = o.stdout.trim().to_string();
            assert_eq!(o.stdout.lines().count(), 1, "{kind}: the hex is ONE line on stdout");
            assert!(line.bytes().all(|b| b.is_ascii_hexdigit()), "{kind}: {line}");
            // (A sync has no policy to turn off: its key is `k1`, which the node binds to the award through `C`.)
            assert!(kind == "stage-action" || o.stderr.contains("--no-policy-check"), "{kind}: the unchecked key is said on stderr");
            (kind, line)
        })
        .chain(by_library)
        .collect()
}

/// **The 6 x 3 x 3 table through the command line** (acceptance criterion 1): one throwaway key signs every kind for each network (the hybrid kinds by the
/// throwaway HYBRID key: Stories 23.3 to 23.5), `verify` is run on each output for each network with the key named, and exactly the diagonal cells exit 0
/// (a payment, a seal, a sync and a checkpoint x 3 networks, and the award and the cancellation on LocalNet: 14), each refusal saying which rule refused.
#[test]
fn story_16_7_the_binary_signs_six_kinds_on_three_networks_and_each_verifies_on_its_own_network_only() {
    let dir = temp();
    let mut accepted = 0;
    for signed_for in NETWORKS {
        for (kind, line) in sign_all(dir.path(), signed_for) {
            for verified_on in NETWORKS {
                // A sync is judged under its own K1 and takes no `--key` (the tool refuses one by name).
                let mut args = vec!["verify", "--network", verified_on, "--kind", kind, &line];
                let city_public = city_public_hex();
                if HYBRID_KINDS.contains(&kind) {
                    args.extend(["--key", &city_public]);
                }
                let o = run(&args);
                assert_eq!(o.ok, signed_for == verified_on, "{kind} signed for {signed_for}, verified on {verified_on}: {} {}", o.stdout, o.stderr);
                if o.ok {
                    accepted += 1;
                } else {
                    assert!(o.stdout.contains("REFUSES") || o.stderr.contains("refuses"), "a refusal names the rule: {} {}", o.stdout, o.stderr);
                }
            }
        }
    }
    assert_eq!(accepted, 14);
}

/// I/O rows 1 and 2: a key that is not TestNet's Foundation signer is refused BEFORE signing; with `--no-policy-check` it signs, and verifies under a set
/// naming the throwaway key with TestNet's genesis only.
#[test]
fn story_16_7_a_key_the_network_does_not_name_is_refused_before_signing() {
    let dir = temp();
    let key = key_file(dir.path());
    let city_key = city_key_file(dir.path());
    let pay = |network: &str, key: &str| {
        run(&["foundation-pay", "--network", network, "--seq", "0", "--amount", "1000000000", "--to-pk", &"01".repeat(32), "--purpose", "a translation", "--expiry-height", "9", "--key-file", key])
    };
    // Story 23.4: the Foundation key is hybrid. LocalNet's set does not name the throwaway, so the policy check refuses it before signing ...
    let o = pay("localnet", &city_key);
    assert!(!o.ok && o.stdout.is_empty(), "nothing is signed: {}", o.stdout);
    assert!(o.stderr.contains("a node on LocalNet would refuse") && o.stderr.contains("Foundation signer at index 0"), "{}", o.stderr);
    // ... an Ed25519-only key is no Foundation key, and on TestNet and MainNet no CLEAR hybrid key is read.
    let o = pay("localnet", &key);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("160 hex characters"), "{}", o.stderr);
    for network in ["testnet", "mainnet"] {
        let o = pay(network, &city_key);
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("not a sealed hybrid key store"), "{network}: {}", o.stderr);
    }
    // TestNet's own policy, asked of the library function the command calls.
    {
        use agc_node::authority_sign::{self as sign, PaymentSpec, SignContext};
        let hybrid = sign::parse_city_key_file(std::fs::read(&city_key).unwrap().as_slice()).unwrap();
        let cx = SignContext { network: sign::network_of("testnet").unwrap(), signer_index: 0, partial: false, policy_check: true };
        let spec = PaymentSpec { seq: 0, amount: 1_000_000_000, to_pk: [1; 32], tag: [0; 32], purpose: b"a translation".to_vec(), fee: None, expiry_height: 9, threshold: Some(1) };
        let e = sign::sign_payment(&cx, &hybrid, &spec).unwrap_err();
        assert!(e.contains("a node on TestNet would refuse") && e.contains("Foundation signer at index 0"), "{e}");
    }
    // Story 23.5: the founder key is hybrid too, so a checkpoint is refused the same three ways: not LocalNet's founder key, an Ed25519-only key, another network.
    let checkpoint = |network: &str, key: &str| run(&["checkpoint", "--network", network, "--height", "77", "--hash", &"42".repeat(32), "--key-file", key]);
    let o = checkpoint("localnet", &city_key);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("would refuse"), "{}", o.stderr);
    let o = checkpoint("localnet", &key);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("160 hex characters"), "{}", o.stderr);
    for network in ["testnet", "mainnet"] {
        let o = checkpoint(network, &city_key);
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("not a sealed hybrid key store"), "{network}: {}", o.stderr);
    }
    // An award for LocalNet's city 11 under a key that is not the city's: refused by the policy check.
    let terms = path(dir.path(), "terms.json");
    std::fs::write(&terms, format!(r#"{{"code":"{}","city":11,"total":"10000000000","schedule":[10000],"commitment":"{}","expiry_epoch":9}}"#, "01".repeat(32), "02".repeat(32))).unwrap();
    let o = run(&["award", "--network", "localnet", "--terms", &terms, "--key-file", &city_key]);
    assert!(!o.ok && o.stderr.contains("would refuse") && o.stderr.contains("for city 11"), "{}", o.stderr);
    // Story 23.3: a clear city key is read on LocalNet alone, and an OpenSSH (Ed25519-only) key is no city key.
    let o = run(&["award", "--network", "testnet", "--terms", &terms, "--key-file", &city_key, "--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("not a sealed hybrid key store"), "{}", o.stderr);
    let o = run(&["award", "--network", "localnet", "--terms", &terms, "--key-file", &key, "--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("160 hex characters"), "{}", o.stderr);
    // With the check off it signs, and the NODE'S table (verify with no --key) refuses it.
    let o = run(&["award", "--network", "localnet", "--terms", &terms, "--key-file", &city_key, "--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
    let v = run(&["verify", "--network", "localnet", o.stdout.trim()]);
    assert!(!v.ok && v.stdout.contains("REFUSES"), "{} {}", v.stdout, v.stderr);
}

/// A damaged file, a passphrase-protected key and a key whose public half is not its seed's are refused by name; the tool never writes over the key it was
/// given; and the seed never appears in anything it prints.
#[test]
fn story_16_7_bad_keys_are_refused_by_name_and_the_key_is_never_written_or_printed() {
    let dir = temp();
    let sign_with = |key: &str, extra: &[&str]| {
        let mut args = vec!["sync", "--network", "localnet", "--c", "0202020202020202020202020202020202020202020202020202020202020202", "--payee", "0303030303030303030303030303030303030303030303030303030303030303", "--key-file", key];
        args.extend(extra);
        run(&args)
    };
    let encrypted = path(dir.path(), "encrypted");
    std::fs::write(&encrypted, ENCRYPTED_OPENSSH_KEY).unwrap();
    let o = sign_with(&encrypted, &[]);
    assert!(!o.ok && o.stderr.contains("passphrase-protected") && o.stderr.contains("decrypt a COPY"), "{}", o.stderr);
    let damaged = path(dir.path(), "damaged");
    std::fs::write(&damaged, &OPENSSH_KEY[..OPENSSH_KEY.len() - 120]).unwrap();
    assert!(!sign_with(&damaged, &[]).ok);
    // The public half is not the seed's: one character inside the seed changed (the check integers and the structure stay valid), so the file's own public
    // half is no longer the seed's.
    let tampered = OPENSSH_KEY.replacen("Levgk2hP", "Levgl2hP", 1);
    assert_ne!(tampered, OPENSSH_KEY, "the test really changed the key");
    let tampered_file = path(dir.path(), "tampered");
    std::fs::write(&tampered_file, tampered).unwrap();
    let o = sign_with(&tampered_file, &[]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("does not match its seed"), "a key file whose public half is not its seed's signs nothing: {} {}", o.stdout, o.stderr);
    // A hex seed works, is never printed, and `--out` over the key file is refused with the key untouched.
    let seed = "42".repeat(32);
    let seed_file = path(dir.path(), "seed");
    std::fs::write(&seed_file, format!("{seed}\n")).unwrap();
    let o = sign_with(&seed_file, &["--json"]);
    assert!(o.ok, "{}", o.stderr);
    assert!(!o.stdout.contains(&seed) && !o.stderr.contains(&seed), "the seed is never printed");
    let json: serde_json::Value = serde_json::from_str(o.stdout.trim()).expect("one JSON object with --json");
    assert_eq!((json["kind"].as_str(), json["signatures"].as_u64()), (Some("stage-action"), Some(1)));
    let before = std::fs::read(&seed_file).unwrap();
    let o = sign_with(&seed_file, &["--out", &seed_file]);
    assert!(!o.ok && o.stderr.contains("never writes over a key"), "{}", o.stderr);
    assert_eq!(std::fs::read(&seed_file).unwrap(), before, "the key file is untouched");
    // `--out` to another file writes the same line the tool printed.
    let out = path(dir.path(), "sync.hex");
    let o = sign_with(&seed_file, &["--out", &out]);
    assert!(o.ok);
    assert_eq!(std::fs::read_to_string(&out).unwrap().trim(), o.stdout.trim());
    // The public half of that seed signed: the item verifies against it.
    let v = run(&["verify", "--network", "localnet", &format!("@{out}")]);
    assert!(v.ok, "a sync verifies under its own K1: {} {}", v.stdout, v.stderr);
    assert_eq!(public_of_hex_seed(&seed).len(), 64);
}

/// The 2-of-3 flow through the command line: partials at indices 0 and 2, `combine`, `verify` against the 3 keys at threshold 2; a single partial, the same
/// partial twice and partials of different bodies are refused with the reason, naming the index where there is one. Story 23.4 (D-846): three parts are one
/// signature too many, and a threshold of 3 is refused.
#[test]
fn story_16_7_partials_combine_through_the_command_line() {
    let dir = temp();
    let seeds = [[0x11u8; 32], [0x22; 32], [0x33; 32]];
    // Three different keys need three different SLH-DSA halves too (no signer set holds one half twice).
    let slh = [[0x51u8; 48], [0x52; 48], [0x53; 48]];
    let publics: Vec<String> = seeds.iter().zip(&slh).map(|(s, m)| hex::encode(tari_core::chain_storage::authority_sig::hybrid_public_of(s, m))).collect();
    let mut keys = Vec::new();
    for (i, (s, m)) in seeds.iter().zip(&slh).enumerate() {
        let p = path(dir.path(), &format!("signer{i}"));
        std::fs::write(&p, format!("{}{}\n", hex::encode(s), hex::encode(m))).unwrap();
        keys.push(p);
    }
    let part = |index: usize, seq: &str, name: &str| -> String {
        let out = path(dir.path(), name);
        let index_s = index.to_string();
        let o = run(&[
            "foundation-pay", "--network", "localnet", "--seq", seq, "--amount", "1000000000", "--to-pk", &"01".repeat(32), "--purpose", "a translation",
            "--expiry-height", "9", "--threshold", "2", "--signer-index", &index_s, "--partial", "--no-policy-check", "--key-file", &keys[index], "--out", &out,
        ]);
        assert!(o.ok, "{}", o.stderr);
        out
    };
    let (p0, p1, p2) = (part(0, "0", "p0.hex"), part(1, "0", "p1.hex"), part(2, "0", "p2.hex"));
    let judged_by: Vec<&str> = vec!["--key", &publics[0], "--key", &publics[1], "--key", &publics[2], "--threshold", "2"];
    let verify = |file: &str| {
        let at = format!("@{file}");
        let mut args = vec!["verify", "--network", "localnet", at.as_str()];
        args.extend(&judged_by);
        run(&args)
    };
    let one = verify(&p0);
    assert!(!one.ok && one.stdout.contains("threshold is 2"), "one partial is below the threshold: {} {}", one.stdout, one.stderr);
    let joined = path(dir.path(), "joined.hex");
    let o = run(&["combine", &format!("@{p2}"), &format!("@{p0}"), "--out", &joined]);
    assert!(o.ok, "{}", o.stderr);
    let v = verify(&joined);
    assert!(v.ok && v.stdout.contains("accepts its 2 signature(s)"), "{} {}", v.stdout, v.stderr);
    // D-846: three parts are one signature more than an item carries, and a threshold of 3 is refused before anything is signed.
    let o = run(&["combine", &format!("@{p0}"), &format!("@{p1}"), &format!("@{p2}")]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("at most 2"), "{}", o.stderr);
    let o = run(&[
        "foundation-pay", "--network", "localnet", "--seq", "0", "--amount", "1000000000", "--to-pk", &"01".repeat(32), "--purpose", "a translation", "--expiry-height", "9",
        "--threshold", "3", "--partial", "--no-policy-check", "--key-file", &keys[0],
    ]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("--threshold 3"), "{}", o.stderr);
    // The same partial twice: refused by the tool, naming the index.
    let o = run(&["combine", &format!("@{p0}"), &format!("@{p0}")]);
    assert!(!o.ok && o.stderr.contains("signer index 0 is signed twice"), "{}", o.stderr);
    // Partials of different bodies (another seq, so another digest): refused.
    let other = part(1, "1", "other.hex");
    let o = run(&["combine", &format!("@{p0}"), &format!("@{other}")]);
    assert!(!o.ok && o.stderr.contains("digests differ"), "{}", o.stderr);
    // A hand-made duplicate list, as a node would see it: the signature rule refuses it by name (the node's own function says so).
    let (a, b) = (std::fs::read_to_string(&p0).unwrap(), std::fs::read_to_string(&p1).unwrap());
    let (a, b) = (a.trim(), b.trim());
    assert_eq!(a.len(), b.len());
    // The signature list is the tail of the wire: count (2) then (index 4, signature 7,920) entries. Doubling p0's entry makes `[(0,s),(0,s)]`.
    const ENTRY_HEX: usize = 2 * (4 + 7_920);
    let entry = &a[a.len() - ENTRY_HEX..];
    let doubled = format!("{}{}{}", &a[..a.len() - ENTRY_HEX - 4], "0200", format!("{entry}{entry}"));
    let dup = path(dir.path(), "dup.hex");
    std::fs::write(&dup, &doubled).unwrap();
    let v = verify(&dup);
    assert!(!v.ok && v.stdout.contains("not strictly increasing"), "{} {}", v.stdout, v.stderr);
}

/// `term-seal` writes the seal and every chunk from the builder `agc_pay term-decide` uses, judged by `verify_complete` before signing: a decision over
/// the ceiling is refused by name and nothing is written.
#[test]
fn story_16_7_term_seal_writes_the_seal_and_chunks_and_refuses_a_bad_decision_by_name() {
    let dir = temp();
    let key = city_key_file(dir.path());
    let csv = path(dir.path(), "d.csv");
    std::fs::write(&csv, "rate,2,1\nremove,5,1,idle for a term\n").unwrap();
    let out_dir = path(dir.path(), "out");
    let o = run(&["term-seal", "--network", "localnet", "--boundary", "300", "--revision", "1", "--entries", &csv, "--out-dir", &out_dir, "--key-file", &key, "--no-policy-check", "--json"]);
    assert!(o.ok, "{}", o.stderr);
    let json: serde_json::Value = serde_json::from_str(o.stdout.trim()).unwrap();
    assert_eq!((json["kind"].as_str(), json["chunks"].as_u64(), json["removals"].as_u64()), (Some("term-seal"), Some(1), Some(1)));
    let seal_hex = std::fs::read_to_string(Path::new(&out_dir).join("seal.hex")).unwrap();
    assert_eq!(seal_hex.trim(), json["wire"].as_str().unwrap());
    assert!(Path::new(&out_dir).join("chunk-0.hex").exists());
    let v = run(&["verify", "--network", "localnet", &format!("@{}/seal.hex", out_dir), "--key", &city_public_hex()]);
    assert!(v.ok, "{} {}", v.stdout, v.stderr);
    // A boundary that is not a term boundary is refused by name, and nothing is written.
    let bad_dir = path(dir.path(), "bad");
    let o = run(&["term-seal", "--network", "localnet", "--boundary", "301", "--revision", "1", "--entries", &csv, "--out-dir", &bad_dir, "--key-file", &key, "--no-policy-check"]);
    assert!(!o.ok && o.stderr.contains("not a positive multiple of 300"), "{}", o.stderr);
    assert!(!Path::new(&bad_dir).exists(), "nothing is written for a refused decision");
    // A chunk has nothing to verify, and says so.
    let c = run(&["verify", "--network", "localnet", &format!("@{}/chunk-0.hex", out_dir)]);
    assert!(!c.ok && c.stderr.contains("carries no signature"), "{}", c.stderr);
}

/// `combine --network` judges BEFORE it prints or writes: an item the network refuses (here LocalNet's placeholder Foundation set, which no key signs for) is on
/// neither stdout nor `--out`, and the exit is non-zero. `verify`'s `--threshold` and `--key` that mean nothing are refused by name.
#[test]
fn story_16_7_combine_judges_before_it_prints_and_a_meaningless_threshold_or_key_is_refused() {
    let dir = temp();
    let key = key_file(dir.path());
    let city_key = city_key_file(dir.path());
    let public = city_public_hex();
    let part = path(dir.path(), "part.hex");
    let o = run(&["foundation-pay", "--network", "localnet", "--seq", "0", "--amount", "1000000000", "--to-pk", &"01".repeat(32), "--purpose", "a translation", "--expiry-height", "9",
                  "--no-policy-check", "--threshold", "1", "--key-file", &city_key, "--out", &part]);
    assert!(o.ok, "{}", o.stderr);
    let joined = path(dir.path(), "joined.hex");
    let o = run(&["combine", &format!("@{part}"), "--network", "localnet", "--out", &joined]);
    assert!(!o.ok && o.stdout.is_empty(), "a refused item is not printed: {:?}", o.stdout);
    assert!(!Path::new(&joined).exists(), "a refused item is not written");
    assert!(o.stderr.contains("refused on LocalNet") && o.stderr.contains("nothing is printed or written"), "{}", o.stderr);
    // Without --network nothing is judged against a set, and the same item is printed and written.
    let o = run(&["combine", &format!("@{part}"), "--out", &joined]);
    assert!(o.ok && Path::new(&joined).exists(), "{}", o.stderr);
    // `--out` over a part is refused.
    let o = run(&["combine", &format!("@{part}"), "--out", &part]);
    assert!(!o.ok && o.stderr.contains("never writes over its input"), "{}", o.stderr);

    let line = std::fs::read_to_string(&part).unwrap();
    let line = line.trim();
    let o = run(&["verify", "--network", "localnet", line, "--threshold", "2"]);
    assert!(!o.ok && o.stderr.contains("--threshold is only for --key"), "{}", o.stderr);
    let o = run(&["verify", "--network", "localnet", line, "--key", &public, "--threshold", "0"]);
    assert!(!o.ok && o.stderr.contains("--threshold 0"), "{}", o.stderr);
    let o = run(&["verify", "--network", "localnet", line, "--key", OPENSSH_PUBLIC]);
    assert!(!o.ok && o.stderr.contains("128 hex characters"), "a payment is judged by hybrid keys: {}", o.stderr);
    let o = run(&["verify", "--network", "localnet", line, "--key", &public]);
    assert!(o.ok && o.stdout.contains("fields:") && o.stdout.contains("recipient_pk"), "verify prints what the signature covers: {} {}", o.stdout, o.stderr);
    let o = run(&["verify", "--network", "localnet", line, "--key", &public, "--json"]);
    let json: serde_json::Value = serde_json::from_str(o.stdout.trim()).expect("one JSON object");
    assert_eq!((json["accepted"].as_bool(), json["fields"]["seq"].as_u64(), json["fields"]["amount"].as_u64()), (Some(true), Some(0), Some(1_000_000_000)));
    let sync = run(&["sync", "--network", "localnet", "--c", &"02".repeat(32), "--payee", &"03".repeat(32), "--key-file", &key]);
    let o = run(&["verify", "--network", "localnet", sync.stdout.trim(), "--key", OPENSSH_PUBLIC]);
    assert!(!o.ok && o.stderr.contains("--key does not apply to a stage-action"), "{}", o.stderr);
}

/// `term-seal` removes what an earlier, larger decision left in `--out-dir` (and nothing else), and never writes over `--entries`; `award --out` over the terms
/// file is refused.
#[test]
fn story_16_7_term_seal_clears_stale_chunks_and_never_writes_over_its_inputs() {
    let dir = temp();
    let key = city_key_file(dir.path());
    let csv = path(dir.path(), "d.csv");
    std::fs::write(&csv, "rate,2,1\n").unwrap();
    let out_dir = path(dir.path(), "out");
    std::fs::create_dir_all(&out_dir).unwrap();
    for stale in ["chunk-7.hex", "chunk-0.hex", "seal.hex"] {
        std::fs::write(Path::new(&out_dir).join(stale), "stale\n").unwrap();
    }
    std::fs::write(Path::new(&out_dir).join("notes.txt"), "mine\n").unwrap();
    std::fs::write(Path::new(&out_dir).join("chunk-x.hex"), "not a chunk file name\n").unwrap();
    let args = ["term-seal", "--network", "localnet", "--boundary", "300", "--revision", "1", "--entries", &csv, "--out-dir", &out_dir, "--key-file", &key, "--no-policy-check"];
    let o = run(&args);
    assert!(o.ok, "{}", o.stderr);
    let seal = std::fs::read_to_string(Path::new(&out_dir).join("seal.hex")).unwrap();
    assert_eq!(seal.trim(), o.stdout.trim(), "the old seal.hex is replaced by the new one");
    assert!(!Path::new(&out_dir).join("chunk-7.hex").exists(), "a chunk of an earlier larger decision is removed");
    assert_ne!(std::fs::read_to_string(Path::new(&out_dir).join("chunk-0.hex")).unwrap(), "stale\n", "chunk-0 is the new one");
    assert!(Path::new(&out_dir).join("notes.txt").exists() && Path::new(&out_dir).join("chunk-x.hex").exists(), "nothing else is touched");
    // The entries file as one of the outputs: refused, and the file is untouched.
    let inside = path(Path::new(&out_dir), "seal.hex");
    std::fs::write(&inside, "rate,2,1\n").unwrap();
    let o = run(&["term-seal", "--network", "localnet", "--boundary", "300", "--revision", "1", "--entries", &inside, "--out-dir", &out_dir, "--key-file", &key, "--no-policy-check"]);
    assert!(!o.ok && o.stderr.contains("--entries") && o.stderr.contains("never writes over its input"), "{}", o.stderr);
    assert_eq!(std::fs::read_to_string(&inside).unwrap(), "rate,2,1\n");
    // `--out` equal to the terms file of an award.
    let terms = path(dir.path(), "terms.json");
    let body = format!(r#"{{"code":"{}","city":11,"total":"10000000000","schedule":[10000],"commitment":"{}","expiry_epoch":9}}"#, "01".repeat(32), "02".repeat(32));
    std::fs::write(&terms, &body).unwrap();
    let o = run(&["award", "--network", "localnet", "--terms", &terms, "--key-file", &key, "--no-policy-check", "--out", &terms]);
    assert!(!o.ok && o.stderr.contains("--terms") && o.stderr.contains("never writes over its input"), "{}", o.stderr);
    assert_eq!(std::fs::read_to_string(&terms).unwrap(), body);
}

/// ⭐ **Story 23.6 through the command line.** `keygen` makes a store and a public file (the machine that runs a test is online, so with the flag); the
/// store signs a hybrid item on MainNet with `agc_sign` and `agc_checkpoint`, and it verifies under the public file's key; a version-1 store and a first
/// sync are refused each way round; no file is written over.
#[test]
fn story_23_6_the_binary_makes_a_key_and_signs_with_its_store_on_mainnet() {
    let dir = temp();
    let (store, public_file) = (path(dir.path(), "hybrid.store"), path(dir.path(), "hybrid.pub"));
    let keygen = ["keygen", "--network", "mainnet", "--role", "foundation", "--out", &store, "--pub", &public_file, "--passphrase-fd", "0", "--i-am-offline-anyway"];
    let o = run(&keygen);
    assert!(o.ok, "{}", o.stderr);
    let printed: Vec<&str> = o.stdout.lines().collect();
    assert_eq!(printed.len(), 2, "the public file's line and the fingerprint: {}", o.stdout);
    let line = std::fs::read_to_string(&public_file).unwrap();
    assert_eq!(line.trim_end(), printed[0]);
    assert!(printed[1].starts_with("SHA256:"), "{}", o.stdout);
    assert!(!o.stdout.contains(PASSPHRASE) && !o.stderr.contains(PASSPHRASE));
    let words: Vec<&str> = line.split_whitespace().collect();
    assert_eq!(words[0], "agc-hybrid-v1");
    let public = format!("{}{}", words[1], words[2]);
    let before = std::fs::read(&store).unwrap();
    let o = run(&keygen);
    assert!(!o.ok && o.stderr.contains("never writes over"), "{}", o.stderr);
    assert_eq!(std::fs::read(&store).unwrap(), before);

    // The store test of the runbook: opening it re-derives both halves.
    let o = run(&["city-key-public", "--network", "mainnet", "--key-file", &store, "--passphrase-fd", "0"]);
    assert!(o.ok && o.stdout.trim() == public && o.stderr.contains(printed[1]), "{} {}", o.stdout, o.stderr);

    let hash = "42".repeat(32);
    let o = run(&["checkpoint", "--network", "mainnet", "--height", "77", "--hash", &hash, "--key-file", &store, "--passphrase-fd", "0", "--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
    let v = run(&["verify", "--network", "mainnet", "--kind", "checkpoint", o.stdout.trim(), "--key", &public]);
    assert!(v.ok, "{} {}", v.stdout, v.stderr);
    let o = run_checkpoint_tool(&["sign", "--network", "mainnet", "--height", "77", "--hash", &hash, "--key-file", &store, "--passphrase-fd", "0", "--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
    let v = run(&["verify", "--network", "mainnet", "--kind", "checkpoint", o.stdout.trim(), "--key", &public]);
    assert!(v.ok, "{} {}", v.stdout, v.stderr);

    // Every other authority command opens the same store with the same flag: each item verifies under the public file's key.
    let terms = path(dir.path(), "store-terms.json");
    std::fs::write(&terms, format!(r#"{{"code":"{}","city":11,"total":"10000000000","schedule":[10000],"commitment":"{}","expiry_epoch":9}}"#, "01".repeat(32), "02".repeat(32))).unwrap();
    let csv = path(dir.path(), "store-decision.csv");
    std::fs::write(&csv, "rate,2,1\n").unwrap();
    let seal_dir = path(dir.path(), "store-seal");
    let from_store = |args: &[&str]| {
        let mut all = args.to_vec();
        all.extend(["--network", "mainnet", "--key-file", &store, "--passphrase-fd", "0", "--no-policy-check"]);
        let o = run(&all);
        assert!(o.ok, "{}: {}", args[0], o.stderr);
        o.stdout.trim().to_string()
    };
    let verifies = |kind: &str, line: &str| {
        let v = run(&["verify", "--network", "mainnet", "--kind", kind, line, "--key", &public]);
        assert!(v.ok, "{kind}: {} {}", v.stdout, v.stderr);
    };
    verifies("award", &from_store(&["award", "--terms", &terms]));
    verifies("cancel", &from_store(&["cancel", "--code", &"01".repeat(32), "--city", "11", "--c", &"02".repeat(32)]));
    verifies("foundation-payment", &from_store(&["foundation-pay", "--seq", "0", "--amount", "1000000000", "--to-pk", &"01".repeat(32), "--purpose", "a translation", "--expiry-height", "9"]));
    from_store(&["term-seal", "--boundary", "300", "--revision", "1", "--entries", &csv, "--out-dir", &seal_dir]);
    verifies("term-seal", &format!("@{seal_dir}/seal.hex"));
    // The two halves of a re-key, each from a store (the second is another key made by `keygen`).
    let (other_store, other_public_file) = (path(dir.path(), "other.store"), path(dir.path(), "other.pub"));
    let o = run(&["keygen", "--network", "mainnet", "--role", "founder", "--out", &other_store, "--pub", &other_public_file, "--passphrase-fd", "0", "--i-am-offline-anyway"]);
    assert!(o.ok, "{}", o.stderr);
    let batch = path(dir.path(), "batch.hex");
    let o = run(&["rekey-make", "--network", "mainnet", "--city", "7", "--new-key", &public, "--revision", "1", "--not-after-epoch", "9", "--reason-code", "1", "--reason", "a rehearsal", "--out", &batch]);
    assert!(o.ok, "{}", o.stderr);
    for (command, key_store) in [("rekey-sign-foundation", &store), ("rekey-sign-founder", &other_store)] {
        let o = run(&[command, "--network", "mainnet", "--batch", &batch, "--key-file", key_store, "--passphrase-fd", "0", "--no-policy-check"]);
        assert!(o.ok, "{command}: {}", o.stderr);
    }
    let other_line = std::fs::read_to_string(&other_public_file).unwrap();
    let other: Vec<&str> = other_line.split_whitespace().collect();
    let other_public = format!("{}{}", other[1], other[2]);
    let v = run(&["rekey-verify", "--network", "mainnet", &format!("@{batch}"), "--foundation-key", &public, "--founder-key", &other_public]);
    assert!(v.ok, "{} {}", v.stdout, v.stderr);

    // No output goes over a public file; an ssh-ed25519 line is refused with the reason.
    let o = run(&["checkpoint", "--network", "mainnet", "--height", "77", "--hash", &hash, "--key-file", &store, "--passphrase-fd", "0", "--no-policy-check", "--out", &public_file]);
    assert!(!o.ok && o.stderr.contains("public key file"), "{}", o.stderr);
    assert_eq!(std::fs::read_to_string(&public_file).unwrap(), line);
    let ssh = path(dir.path(), "old.pub");
    std::fs::write(&ssh, "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA a-test\n").unwrap();
    let o = run(&["city-key-public", "--network", "mainnet", "--key-file", &ssh]);
    assert!(!o.ok && o.stderr.contains("D-844") && o.stderr.contains("an authority key"), "{}", o.stderr);

    // Without the flag, on a machine with an interface up, the BINARY refuses and writes nothing. (An offline machine has nothing to refuse.)
    if agc_node::keygen::check_offline(Path::new(agc_node::keygen::NETWORK_INTERFACES), false).is_err() {
        let (no_store, no_public) = (path(dir.path(), "no.store"), path(dir.path(), "no.pub"));
        let o = run(&["keygen", "--network", "mainnet", "--role", "city", "--out", &no_store, "--pub", &no_public, "--passphrase-fd", "0"]);
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("refused"), "{}", o.stderr);
        assert!(!Path::new(&no_store).exists() && !Path::new(&no_public).exists());
    }

    // The hybrid store signs no first sync; a one-seed store signs no authority item.
    let z = "02".repeat(32);
    let o = run(&["sync", "--network", "mainnet", "--c", &z, "--payee", &z, "--key-file", &store, "--passphrase-fd", "0"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("hybrid authority key"), "{}", o.stderr);
    let (one_seed, _) = key_for(dir.path(), "mainnet");
    let o = run(&["checkpoint", "--network", "mainnet", "--height", "77", "--hash", &hash, "--key-file", &one_seed, "--passphrase-fd", "0", "--no-policy-check"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("re-made as hybrid"), "{}", o.stderr);
    // A wrong passphrase, and an edited byte.
    let wrong = run_with_stdin(&["city-key-public", "--network", "mainnet", "--key-file", &store, "--passphrase-fd", "0"], "not the passphrase at all\n");
    assert!(!wrong.ok && wrong.stderr.contains("wrong passphrase"), "{}", wrong.stderr);
    let mut edited = before.clone();
    *edited.last_mut().unwrap() ^= 1;
    let edited_path = path(dir.path(), "edited.store");
    std::fs::write(&edited_path, edited).unwrap();
    let o = run(&["city-key-public", "--network", "mainnet", "--key-file", &edited_path, "--passphrase-fd", "0"]);
    assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("edited"), "{}", o.stderr);
}

/// ⭐ **Story 23.6a through the command line: the commands of the key ceremony** (`docs/authority-keys.md` §1b) run from a store. `keygen` on MainNet is
/// refused without `--role`; `fingerprint --pub` prints what `keygen` printed, with the role, and `city-key-public` reads the role back from the store;
/// the LocalNet-bound test signature of each store verifies under the public file's key, and on no other network. (A test has no terminal, so the
/// passphrase comes through a pipe, and its machine is online, so `keygen` is told so: the ceremony does neither.)
#[test]
fn story_23_6a_the_ceremony_commands_run_from_a_store() {
    let dir = temp();
    let ones = "01".repeat(32);
    let (no_store, no_public) = (path(dir.path(), "no.store"), path(dir.path(), "no.pub"));
    for network in ["mainnet", "testnet"] {
        for role in [&[][..], &["--role", "unnamed"][..]] {
            let mut args = vec!["keygen", "--network", network, "--out", &no_store, "--pub", &no_public, "--passphrase-fd", "0", "--i-am-offline-anyway"];
            args.extend(role);
            // Nothing on stdin: a command that asked for the passphrase would fail for another reason.
            let o = run_with_stdin(&args, "");
            assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains("--role"), "{network} {role:?}: {}", o.stderr);
            assert!(!Path::new(&no_store).exists() && !Path::new(&no_public).exists());
        }
    }
    let o = run_with_stdin(
        &["keygen", "--network", "mainnet", "--role", "treasurer", "--out", &no_store, "--pub", &no_public, "--passphrase-fd", "0", "--i-am-offline-anyway"],
        "",
    );
    assert!(!o.ok && o.stderr.contains("--role: not a role"), "{}", o.stderr);

    for (role, kind) in [("foundation", "foundation-payment"), ("founder", "checkpoint")] {
        let (store, public_file) = (path(dir.path(), &format!("{role}.store")), path(dir.path(), &format!("{role}.pub")));
        let comment = format!("AGC MainNet {role}, a throwaway");
        let o = run(&["keygen", "--network", "mainnet", "--role", role, "--out", &store, "--pub", &public_file, "--comment", &comment, "--passphrase-fd", "0", "--i-am-offline-anyway"]);
        assert!(o.ok, "{}", o.stderr);
        let printed: Vec<&str> = o.stdout.lines().collect();
        let words: Vec<&str> = printed[0].split(' ').collect();
        assert_eq!(words[3], role, "{}", o.stdout);
        let public = format!("{}{}", words[1], words[2]);

        // The paper copy against the file: no store and no passphrase.
        let o = run_with_stdin(&["fingerprint", "--pub", &public_file], "");
        assert!(o.ok, "{}", o.stderr);
        assert_eq!(o.stdout, format!("{} {role} {comment}\n", printed[1]));
        // The store: both halves re-derived, and the role read back from it.
        let o = run(&["city-key-public", "--network", "mainnet", "--key-file", &store, "--passphrase-fd", "0"]);
        assert!(o.ok && o.stdout == format!("{public}\n"), "{} {}", o.stdout, o.stderr);
        assert!(o.stderr.contains(&format!("fingerprint {} {role}", printed[1])), "{}", o.stderr);

        // The test signature, bound to LocalNet.
        let signed = path(dir.path(), &format!("{role}-test.hex"));
        let mut sign = if role == "foundation" {
            vec!["foundation-pay", "--seq", "0", "--amount", "1000000000", "--to-pk", &ones, "--purpose", "key ceremony test", "--expiry-height", "1"]
        } else {
            vec!["checkpoint", "--height", "1", "--hash", &ones]
        };
        sign.extend(["--network", "localnet", "--no-policy-check", "--key-file", &store, "--passphrase-fd", "0", "--out", &signed]);
        let o = run(&sign);
        assert!(o.ok, "{role}: {}", o.stderr);
        let item = format!("@{signed}");
        let v = run(&["verify", "--network", "localnet", "--kind", kind, "--key", &public, &item]);
        assert!(v.ok, "{role}: {} {}", v.stdout, v.stderr);
        for other in ["testnet", "mainnet"] {
            let v = run(&["verify", "--network", other, "--kind", kind, "--key", &public, &item]);
            assert!(!v.ok && v.stderr.contains("refuses this"), "{role} on {other}: {} {}", v.stdout, v.stderr);
        }
    }
    // Another key's public file does not judge it.
    let founder_line = std::fs::read_to_string(path(dir.path(), "founder.pub")).unwrap();
    let words: Vec<&str> = founder_line.split(' ').collect();
    let v = run(&["verify", "--network", "localnet", "--kind", "foundation-payment", "--key", &format!("{}{}", words[1], words[2]), &format!("@{}", path(dir.path(), "foundation-test.hex"))]);
    assert!(!v.ok, "{}", v.stdout);

    // A LocalNet clear key file has no role, and a file that is no hybrid public file has no fingerprint.
    let clear = city_key_file(dir.path());
    let o = run_with_stdin(&["city-key-public", "--network", "localnet", "--key-file", &clear], "");
    assert!(o.ok && o.stderr.trim_end().ends_with(" unnamed"), "{}", o.stderr);
    let o = run_with_stdin(&["fingerprint", "--pub", &clear], "");
    assert!(!o.ok && o.stdout.is_empty(), "{}", o.stderr);
}

/// `agc_checkpoint`, with this file's passphrase on stdin.
fn run_checkpoint_tool(args: &[&str]) -> Out {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agc_checkpoint"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("agc_checkpoint runs");
    let _ = child.stdin.take().expect("piped").write_all(format!("{PASSPHRASE}\n").as_bytes());
    let o = child.wait_with_output().expect("agc_checkpoint exits");
    Out { ok: o.status.success(), stdout: String::from_utf8_lossy(&o.stdout).into_owned(), stderr: String::from_utf8_lossy(&o.stderr).into_owned() }
}

// ---- what is shown before a signature is made ------------------------------------------------------------------------------------

/// Runs the binary with a pseudo-terminal as its standard input (`script` of util-linux), as a person at a shell has it, and types `typed` there.
/// A terminal has one screen: everything it showed is in `stdout`.
#[cfg(target_os = "linux")]
fn run_at_a_terminal(args: &[&str], typed: &str) -> Out {
    let line: Vec<String> = std::iter::once(BIN).chain(args.iter().copied()).map(|a| format!("'{a}'")).collect();
    let mut child = Command::new("script")
        .args(["-q", "-e", "-c", &line.join(" "), "/dev/null"])
        .env("SHELL", "/bin/sh")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("script (util-linux) runs");
    let _ = child.stdin.take().expect("piped").write_all(typed.as_bytes());
    let o = child.wait_with_output().expect("script exits");
    Out { ok: o.status.success(), stdout: String::from_utf8_lossy(&o.stdout).replace('\r', ""), stderr: String::from_utf8_lossy(&o.stderr).into_owned() }
}

/// Each of the six signing commands on LocalNet, without `--out`: the kind it shows, its arguments, and one thing the screen must show before it signs.
fn six_commands(dir: &Path) -> Vec<(&'static str, Vec<String>, String)> {
    let key = city_key_file(dir);
    let k1 = key_file(dir);
    let terms = path(dir, "terms.json");
    std::fs::write(
        &terms,
        format!(r#"{{"code":"{}","city":11,"total":"10000000000","schedule":[10000],"commitment":"{}","expiry_epoch":9}}"#, "01".repeat(32), "02".repeat(32)),
    )
    .unwrap();
    let csv = path(dir, "decision.csv");
    std::fs::write(&csv, "rate,2,1\nremove,5,1,idle for a term\n").unwrap();
    let seal_dir = path(dir, "seal-asked");
    let words = |words: &[&str], key: &str| {
        words.iter().copied().chain(["--network", "localnet", "--no-policy-check", "--key-file", key]).map(str::to_string).collect::<Vec<_>>()
    };
    let (to, c, hash) = ("07".repeat(32), "02".repeat(32), "42".repeat(32));
    vec![
        (
            "foundation-payment",
            words(&["foundation-pay", "--seq", "4", "--amount", "2000000000", "--to-pk", &to, "--purpose", "a guide", "--expiry-height", "5000"], &key),
            format!("recipient_pk: \"{to}\""),
        ),
        (
            "term-seal",
            words(&["term-seal", "--boundary", "300", "--revision", "1", "--entries", &csv, "--out-dir", &seal_dir], &key),
            r#""action":"rate","annual_amount":1,"city":2"#.to_string(),
        ),
        ("award", words(&["award", "--terms", &terms], &key), "total: \"10000000000\"".to_string()),
        ("cancel", words(&["cancel", "--code", &"01".repeat(32), "--city", "11", "--c", &c], &key), format!("commitment: \"{c}\"")),
        ("stage-action", words(&["sync", "--c", &c, "--payee", &to], &k1), format!("payee: \"{to}\"")),
        ("checkpoint", words(&["checkpoint", "--height", "77", "--hash", &hash], &key), format!("block_hash: \"{hash}\"")),
    ]
}

/// **At a terminal nothing is signed until `yes` is typed**, and what will be signed is on the screen before the question.
#[cfg(target_os = "linux")]
#[test]
fn story_16_7_at_a_terminal_every_command_shows_the_fields_and_signs_only_after_yes() {
    let dir = temp();
    let out = path(dir.path(), "signed.hex");
    let seal_dir = path(dir.path(), "seal-asked");
    for (kind, mut args, shown) in six_commands(dir.path()) {
        args.extend(["--out".to_string(), out.clone()]);
        let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
        for typed in ["no\n", "y\n", "\n", ""] {
            let o = run_at_a_terminal(&args, typed);
            assert!(!o.ok && o.stdout.contains("you did not type `yes`"), "{kind} answered {typed:?}: {}", o.stdout);
            let at = |needle: &str| o.stdout.find(needle).unwrap_or_else(|| panic!("{kind}: no `{needle}` on the screen: {}", o.stdout));
            assert!(at(&format!("to be signed on LocalNet: {kind}")) < at("Type `yes` to sign") && at(&shown) < at("Type `yes` to sign"));
            assert!(!Path::new(&out).exists() && !Path::new(&seal_dir).exists(), "{kind} answered {typed:?}: a file was written");
        }
        let o = run_at_a_terminal(&args, "yes\n");
        assert!(o.ok && Path::new(&out).exists(), "{kind} after yes: {}", o.stdout);
        std::fs::remove_file(&out).unwrap();
        args.push("--yes");
        let o = run_at_a_terminal(&args, "");
        assert!(o.ok && o.stdout.contains(&shown) && !o.stdout.contains("Type `yes`"), "{kind} with --yes: {}", o.stdout);
        std::fs::remove_file(&out).unwrap();
        let _ = std::fs::remove_dir_all(&seal_dir);
    }
}

/// A script has no terminal: it is not asked, the fields go to stderr, and stdout is still the one line of hex.
#[test]
fn story_16_7_without_a_terminal_the_fields_go_to_stderr_and_nothing_is_asked() {
    let dir = temp();
    for (kind, args, shown) in six_commands(dir.path()) {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let o = run(&args);
        assert!(o.ok, "{kind}: {}", o.stderr);
        assert!(o.stderr.contains(&format!("to be signed on LocalNet: {kind}")) && o.stderr.contains(&shown), "{kind}: {}", o.stderr);
        assert!(!o.stderr.contains("Type `yes`") && o.stdout.lines().count() == 1, "{kind}: {} {}", o.stdout, o.stderr);
    }
}

/// Two decisions with the same seal total differ in an entry alone, so the entries are what must be shown before signing.
#[test]
fn story_16_7_a_term_decision_shows_every_entry() {
    let dir = temp();
    let key = city_key_file(dir.path());
    let csv = path(dir.path(), "d.csv");
    // A real key (the throwaway's public half): the node refuses bytes that are none.
    let added = city_public_hex();
    std::fs::write(&csv, format!("rate,2,1\nrate,7,12345\nadd,28414,3,777,{added}\n")).unwrap();
    let out_dir = path(dir.path(), "out");
    let o = run(&["term-seal", "--network", "localnet", "--boundary", "300", "--revision", "1", "--entries", &csv, "--out-dir", &out_dir, "--key-file", &key, "--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
    // A chunk carries no signature, so `verify` shows nothing of it: its fields are read as the tool reads them.
    use agc_node::authority_sign::{hex_or_file, Item};
    let chunk = Item::from_wire(&hex_or_file(&format!("@{out_dir}/chunk-0.hex")).unwrap(), None).unwrap();
    let expected = serde_json::json!([
        {"action": "rate", "city": 2, "annual_amount": 1},
        {"action": "rate", "city": 7, "annual_amount": 12345},
        {"action": "add", "city": 28414, "zone": 3, "annual_amount": 777, "key": added},
    ]);
    assert_eq!(chunk.fields()["entries"], expected);
    for entry in expected.as_array().unwrap() {
        assert!(o.stderr.contains(&entry.to_string()), "{entry} is not shown: {}", o.stderr);
    }
}

/// A person reads the file before it is signed: what they read must be what is signed.
#[test]
fn story_16_7_a_file_that_reads_differently_from_what_would_be_signed_is_refused() {
    let dir = temp();
    let key = city_key_file(dir.path());
    let terms = path(dir.path(), "terms.json");
    let six = format!(r#""code":"{}","city":11,"total":"10000000000","schedule":[10000],"commitment":"{}","expiry_epoch":9"#, "01".repeat(32), "02".repeat(32));
    let award = |text: String| {
        std::fs::write(&terms, text).unwrap();
        run(&["award", "--network", "localnet", "--no-policy-check", "--terms", &terms, "--key-file", &key])
    };
    for (extra, said) in [(r#""city":12"#, "\"city\" is given twice"), (r#""Total":"1""#, "\"Total\" is not one a terms file holds")] {
        let o = award(format!("{{{six},{extra}}}"));
        assert!(!o.ok && o.stdout.is_empty() && o.stderr.contains(said), "{extra}: {}", o.stderr);
    }
    // The two other keys `agc_pay award` writes are still taken.
    let o = award(format!(r#"{{{six},"keys":["00"],"award_wire":"00"}}"#));
    assert!(o.ok, "{}", o.stderr);

    let csv = path(dir.path(), "d.csv");
    let out_dir = path(dir.path(), "out");
    for text in ["# kept\u{1b}[1A\u{1b}[2K\nrate,2,1\n", "rate,2,1\r# rate,2,9\n", "rate,2,1\t\n", "# \u{9b}2K\nrate,2,1\n"] {
        std::fs::write(&csv, text).unwrap();
        let o = run(&["term-seal", "--network", "localnet", "--boundary", "300", "--revision", "1", "--entries", &csv, "--out-dir", &out_dir, "--key-file", &key, "--no-policy-check"]);
        assert!(!o.ok && o.stderr.contains("a control character") && !Path::new(&out_dir).exists(), "{text:?}: {}", o.stderr);
    }
    // A line ended the Windows way is an ordinary line.
    std::fs::write(&csv, "rate,2,1\r\n").unwrap();
    let o = run(&["term-seal", "--network", "localnet", "--boundary", "300", "--revision", "1", "--entries", &csv, "--out-dir", &out_dir, "--key-file", &key, "--no-policy-check"]);
    assert!(o.ok, "{}", o.stderr);
}

/// A character that is not seen, or that turns the text around, makes a file show other than what it holds: none is taken, wherever it stands.
#[test]
fn story_16_7_invisible_and_direction_changing_characters_are_refused() {
    use agc_node::authority_sign::{parse_award_terms, parse_decision};
    let terms = format!(r#"{{"code":"{}","city":11,"total":"10000000000","schedule":[10000],"commitment":"{}","expiry_epoch":9}}"#, "01".repeat(32), "02".repeat(32));
    let csv = "# a decision\nrate,2,1\nremove,5,1,idle for a term\n";
    assert!(parse_award_terms(&terms).is_ok() && parse_decision(csv).is_ok());
    let ranges = [
        ('\u{00AD}', '\u{00AD}'), ('\u{061C}', '\u{061C}'), ('\u{180E}', '\u{180E}'), ('\u{200B}', '\u{200F}'), ('\u{2028}', '\u{202E}'),
        ('\u{2060}', '\u{2069}'), ('\u{FEFF}', '\u{FEFF}'), ('\u{E0000}', '\u{E007F}'),
    ];
    for c in ranges.into_iter().flat_map(|(first, last)| first..=last) {
        // In a comment, in a public reason and at the start of the file.
        for text in [csv.replace("a decision", &format!("a {c}decision")), csv.replace("idle", &format!("id{c}le")), format!("{c}{csv}")] {
            let refused = parse_decision(&text).err();
            assert!(refused.as_deref().is_some_and(|e| e.contains("reading direction")), "U+{:04X} in the CSV: {refused:?}", u32::from(c));
        }
        for text in [format!("{c}{terms}"), terms.replace("\"city\"", &format!("\"ci{c}ty\"")), terms.replace("}", &format!(",\"keys\":\"{c}\"}}"))] {
            let refused = parse_award_terms(&text).err();
            assert!(refused.as_deref().is_some_and(|e| e.contains("reading direction")), "U+{:04X} in the terms: {refused:?}", u32::from(c));
        }
    }
}
