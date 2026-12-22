//! Story 22.14 (D-836, L16): what lies on disk does not tell a passer-by what was spent. The files beside the wallet are sealed under a key from the seed, named by a
//! keyed hash, and the details of `send` and `award-pk` can come from standard input. The tests that need a node and a real payment (`send`, `submit`, the whole CLI) are in
//! `tests/cli_send.rs`, under the same prefix, so one filter finds them all. Each comment names the wrong behaviour the test would let through.
mod common;
use std::path::{Path, PathBuf};
use wallet::keys::Address;
use wallet::pair_pay::{OFF_NULLIFIER, OFF_OUT0, OFF_OUT1, OFF_ROOT};
use wallet::seal::{self, LocalKey, Opened, ReadError, SEAL_OVERHEAD};
use wallet::store::{Kdf, Store};
use wallet::submit::{Inclusion, NodeClaim, Transport, TransportError};
use wallet::{archive, route, send};

/// A payment-sized wire made of well-spread bytes (no 8-byte window repeats), its first byte below the field modulus's.
fn wire_of(seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut v: Vec<u8> = (0..send::wire_size())
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect();
    v[0] = 0x11;
    v
}

struct Rig {
    dir: PathBuf,
    store: Store,
}

impl Rig {
    fn new(name: &str, entropy: u8) -> Rig {
        let dir = std::env::temp_dir().join(format!("agc-story-22-14-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let addr = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &[entropy; 16], agc_constants::Network::LocalNet, &addr, true).unwrap();
        Rig { dir, store }
    }
    fn key(&self) -> LocalKey {
        self.store.local_key().unwrap()
    }
    fn outbox(&self) -> PathBuf {
        route::outbox_dir(self.store.path())
    }
    fn archive(&self) -> PathBuf {
        route::archive_dir(self.store.path())
    }
    /// A payment written the way `send` writes it: sealed, under a keyed name.
    fn write(&self, wire: &[u8]) -> PathBuf {
        route::write_outbox(&self.outbox(), wire, &self.key()).unwrap()
    }
}

fn holds(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// A sealed file holds no byte of the payment: a stored payment that is merely "encoded" (or a seal that leaves the nullifier or a commitment in the open) would hand a
/// passer-by exactly what the chain shows, and so a match to every payment on it.
#[test]
fn story_22_14_a_sealed_file_holds_no_byte_of_the_payment() {
    let r = Rig::new("nobyte", 3);
    let wire = wire_of(1);
    let path = r.write(&wire);
    let file = std::fs::read(&path).unwrap();
    assert_eq!(file.len(), wire.len() + SEAL_OVERHEAD);
    assert_eq!(&file[..4], b"AGCL");
    for w in wire.windows(8) {
        assert!(!holds(&file, w), "an 8-byte window of the payment is in the file");
    }
    for (what, at) in [("root", OFF_ROOT), ("nullifier", OFF_NULLIFIER), ("first output", OFF_OUT0), ("second output", OFF_OUT1)] {
        assert!(!holds(&file, &wire[at..at + 32]), "the {what} is in the file");
        assert!(!holds(&file, &wire[at..at + 8]), "the first 8 bytes of the {what} are in the file");
    }
    // Control: the same search finds them in a PLAIN file.
    let plain_dir = r.dir.join("plain");
    std::fs::create_dir_all(&plain_dir).unwrap();
    let plain = route::outbox_file(&plain_dir, &wire);
    send::write_wire(&wire, &plain).unwrap();
    assert!(holds(&std::fs::read(&plain).unwrap(), &wire[OFF_NULLIFIER..OFF_NULLIFIER + 32]));
}

/// A seal that opens after a changed byte, a cut file or a wrong key would let a damaged or another wallet's file be read as a payment; and a panic on a short file would
/// make a damaged outbox crash every command.
#[test]
fn story_22_14_seal_and_open_round_trip_and_every_tamper_is_refused() {
    let r = Rig::new("tamper", 4);
    let key = r.key();
    let wire = wire_of(2);
    let path = r.write(&wire);
    assert_eq!(seal::read_payment_file(&path, Some(&key)).unwrap(), Opened::Payment(wire.clone()));
    let sealed = std::fs::read(&path).unwrap();
    let probe = r.dir.join("probe.agcpay");
    let read = |bytes: &[u8], k: Option<&LocalKey>| {
        std::fs::write(&probe, bytes).unwrap();
        seal::read_payment_file(&probe, k)
    };
    // A flipped bit in the version, the nonce, the ciphertext and the tag is refused; one in the magic makes it "not sealed", which reads as a plain file of the wrong size.
    for at in [4usize, 5, 20, 29, 100, sealed.len() - 1] {
        let mut t = sealed.clone();
        t[at] ^= 1;
        assert!(matches!(read(&t, Some(&key)), Err(ReadError::Tampered)), "byte {at}");
    }
    let mut t = sealed.clone();
    t[0] ^= 1;
    assert!(matches!(read(&t, Some(&key)), Ok(Opened::NotAPayment(_))), "a changed magic is not sealed, and not a payment either");
    // Every truncation to 0..=45 bytes, and the one-byte-short file, is refused or empty, never a panic and never a payment.
    for n in (0..=SEAL_OVERHEAD).chain([sealed.len() - 1]) {
        assert!(!matches!(read(&sealed[..n], Some(&key)), Ok(Opened::Payment(_))), "cut to {n}");
    }
    // A sealed file of an empty message is refused as not a payment, after it is opened.
    assert!(matches!(read(&key.seal(&[]), Some(&key)), Ok(Opened::NotAPayment(0))));
    // Another wallet's key does not open it.
    let other = Rig::new("tamper-other", 5).key();
    assert!(matches!(read(&sealed, Some(&other)), Err(ReadError::Tampered)));
    // Two seals of one plaintext differ.
    assert_ne!(key.seal(&wire), key.seal(&wire));
}

/// The associated data must not name the file: `move_aside` renames a file to `x.1.agcpay` and the archive moves it, so a name in the data would make a payment
/// that was let go unreadable (and its coin unaccounted).
#[test]
fn story_22_14_the_seal_does_not_name_the_file_so_a_rename_keeps_it_readable() {
    let r = Rig::new("rename", 6);
    let key = r.key();
    let wire = wire_of(3);
    let path = r.write(&wire);
    // The name is taken in `abandoned/`, so `abandon` keeps the file as `<name>.1.agcpay`.
    let abandoned = r.outbox().join("abandoned");
    std::fs::create_dir_all(&abandoned).unwrap();
    std::fs::copy(&path, abandoned.join(path.file_name().unwrap())).unwrap();
    let moved = route::abandon(&path, &r.outbox()).unwrap();
    assert!(moved.file_name().unwrap().to_string_lossy().contains(".1."), "{moved:?}");
    assert_eq!(seal::read_payment_file(&moved, Some(&key)).unwrap(), Opened::Payment(wire.clone()));
    // The archive moves the file under its own name, and lists and reads it.
    let wire2 = wire_of(4);
    let second = r.write(&wire2);
    let archived = archive::file_into(&second, &wire2, &r.archive(), "included", &[], Some(&key)).unwrap();
    assert_eq!(archived.file_name(), second.file_name(), "the payment keeps its own name");
    assert_eq!(seal::read_payment_file(&archived, Some(&key)).unwrap(), Opened::Payment(wire2));
    assert_eq!(archive::list(&r.archive(), Some(&key)).unwrap().len(), 1);
}

/// A file name derived from the bytes alone can be matched against every payment on the chain; keyed, two wallets name one payment differently.
#[test]
fn story_22_14_a_file_name_is_keyed_and_two_wallets_name_one_payment_differently() {
    let (a, b) = (Rig::new("name-a", 7), Rig::new("name-b", 8));
    let wire = wire_of(5);
    let (na, nb) = (seal::keyed_name(&a.key(), &wire), seal::keyed_name(&b.key(), &wire));
    assert_ne!(na, nb);
    assert_eq!(na.len(), 16);
    let sha = route::payment_name(&wire);
    assert!(na != sha && nb != sha, "neither is the first 16 hex digits of sha256(wire)");
    assert_eq!(seal::keyed_name(&a.key(), &wire), na, "the same key and wire give the same name");
    // A second write of one payment leaves ONE file.
    a.write(&wire);
    a.write(&wire);
    let files: Vec<_> = std::fs::read_dir(a.outbox()).unwrap().filter_map(|e| e.ok()).filter(|e| e.path().extension().is_some_and(|x| x == "agcpay")).collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file_name().to_string_lossy(), format!("{na}.agcpay"));
    // 1,000 payments, 1,000 names.
    let key = a.key();
    let names: std::collections::HashSet<String> = (100..1100u64).map(|i| seal::keyed_name(&key, &wire_of(i))).collect();
    assert_eq!(names.len(), 1000);
}

/// The archive's record names the node, its answers and the evidence: an unsealed record tells a passer-by which node the user trusts and which block holds the payment.
#[test]
fn story_22_14_the_archive_record_is_sealed_and_lists_with_the_key() {
    let r = Rig::new("record", 9);
    let key = r.key();
    let wire = wire_of(6);
    let path = r.write(&wire);
    let mut claim = NodeClaim::bare(Inclusion::Included);
    claim.node = "UNIQUE-NODE-ADDRESS.example:12345".into();
    claim.block_hash = Some([0xCD; 32]);
    claim.height = Some(77);
    let archived = archive::file_into(&path, &wire, &r.archive(), "included", &[claim], Some(&key)).unwrap();
    let record = std::fs::read(archived.with_extension("json")).unwrap();
    assert!(seal::is_sealed(&record));
    assert!(!holds(&record, b"UNIQUE-NODE-ADDRESS") && !holds(&record, b"cdcdcdcd") && !holds(&record, b"included"), "the record is in the clear");
    let listed = archive::list(&r.archive(), Some(&key)).unwrap();
    assert_eq!((listed.len(), listed[0].outcome.as_str(), listed[0].height), (1, "included", Some(77)));
    let blind = archive::list(&r.archive(), None).unwrap();
    assert_eq!((blind.len(), blind[0].outcome.as_str(), blind[0].height), (1, "", None), "with no key the entry is listed and its record is not read");
    assert_eq!(blind[0].note.as_deref(), Some(wallet::words::SEALED_RECORD_NEEDS_UNLOCK));
    // A record from another wallet does not open and is said so, never read.
    let other = Rig::new("record-other", 10).key();
    let wrong = archive::list(&r.archive(), Some(&other)).unwrap();
    assert!(wrong[0].outcome.is_empty() && wrong[0].note.as_deref().is_some_and(|n| n.contains("does not open")), "{:?}", wrong[0]);
    // A plain record (before the story, or with no key) is read as it is.
    let wire2 = wire_of(7);
    let p2 = route::outbox_file(&r.outbox(), &wire2);
    send::write_wire(&wire2, &p2).unwrap();
    let plain = archive::file_into(&p2, &wire2, &r.archive(), "superseded", &[], None).unwrap();
    assert!(std::fs::read_to_string(plain.with_extension("json")).unwrap().contains("superseded"));
    assert!(archive::list(&r.archive(), None).unwrap().iter().any(|a| a.outcome == "superseded"));
}

struct Silent;
impl Transport for Silent {
    fn submit(&self, _: &[u8]) -> Result<(), TransportError> {
        Ok(())
    }
    fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
        Ok(false)
    }
}

/// A plain file written before the story must be read by every reader and never rewritten: a command that "upgraded" it would change a file the user may hold copies
/// of, and a reader that read only sealed files would drop a held coin from the pending list.
#[test]
fn story_22_14_a_plain_file_from_before_is_read_everywhere_and_never_rewritten() {
    let mut r = Rig::new("plain", 11);
    let key = r.key();
    let wire = wire_of(8);
    let refused = r.outbox().join("refused");
    std::fs::create_dir_all(&refused).unwrap();
    let file = route::outbox_file(&refused, &wire);
    send::write_wire(&wire, &file).unwrap();
    let (bytes, mtime) = (std::fs::read(&file).unwrap(), std::fs::metadata(&file).unwrap().modified().unwrap());
    let nf: [u8; 32] = wire[OFF_NULLIFIER..OFF_NULLIFIER + 32].try_into().unwrap();
    for k in [Some(&key), None] {
        assert_eq!(route::pending_nullifiers(&r.outbox(), k).unwrap(), vec![nf]);
        assert_eq!(seal::read_payment_file(&file, k).unwrap(), Opened::Payment(wire.clone()));
        assert_eq!(wallet::inclusion::PaymentWatch::load(r.store.path(), &[], k).unwrap().watched().count(), 1);
    }
    assert_eq!(route::held(&r.store, &r.outbox()).unwrap().len(), 1);
    assert!(route::release_due(&r.store, &r.outbox()).unwrap().released.is_empty());
    route::record_of_file(&r.store, &file).unwrap();
    let a = wallet::status::Node { name: "n:1", transport: &Silent };
    let outbox_copy = route::outbox_file(&r.outbox(), &wire);
    send::write_wire(&wire, &outbox_copy).unwrap();
    let wallet_file = r.store.path().to_path_buf();
    wallet::status::check_outbox(&wallet_file, &mut r.store, &a, None).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "the plain file's bytes are unchanged");
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), mtime, "and so is its modification time");
    assert_eq!(std::fs::read(&outbox_copy).unwrap(), wire, "the plain outbox file, settled by status, is as it was");
}

/// A sealed file met without the key must say it is sealed. Said to be "not a payment" it would send the user to move a held coin's file away, and a scan that passed it
/// over would offer the coin a second time.
#[test]
fn story_22_14_a_sealed_file_without_the_key_is_refused_by_name_and_never_read_as_a_non_payment() {
    let r = Rig::new("nokey", 12);
    let wire = wire_of(9);
    let path = r.write(&wire);
    let e = route::pending_nullifiers(&r.outbox(), None).unwrap_err();
    assert!(e.contains(&path.display().to_string()) && e.contains("sealed") && !e.contains("is not a payment"), "{e}");
    assert!(wallet::inclusion::PaymentWatch::load(r.store.path(), &[], None).is_err(), "a scan with no key stops, it does not pass the file over");
    // A sealed file whose opened length is not a payment's is "not a payment" only once opened.
    let odd = r.outbox().join("odd.agcpay");
    std::fs::write(&odd, r.key().seal(&[1u8; 100])).unwrap();
    std::fs::remove_file(&path).unwrap();
    let e = route::pending_nullifiers(&r.outbox(), Some(&r.key())).unwrap_err();
    assert!(e.contains("is not a payment (100 bytes"), "{e}");
    let e = route::pending_nullifiers(&r.outbox(), None).unwrap_err();
    assert!(e.contains("sealed") && !e.contains("is not a payment"), "{e}");
}

/// Every reader must read a sealed file in every directory: one that read plain files only would lose a held coin from `held`, `release_due` and the scan's watch the day
/// the first sealed file is written.
#[test]
fn story_22_14_every_reader_of_a_payment_file_reads_a_sealed_one() {
    let mut r = Rig::new("readers", 13);
    let key = r.key();
    let outbox = r.outbox();
    let (refused, abandoned, archive_dir) = (outbox.join("refused"), outbox.join("abandoned"), r.archive());
    for d in [&refused, &abandoned, &archive_dir] {
        std::fs::create_dir_all(d).unwrap();
    }
    let wires: Vec<Vec<u8>> = (20..24).map(wire_of).collect();
    let files: Vec<PathBuf> = [&outbox, &refused, &abandoned, &archive_dir]
        .iter()
        .zip(&wires)
        .map(|(d, w)| {
            let f = d.join(format!("{}.agcpay", seal::keyed_name(&key, w)));
            send::write_sealed(&key, w, &f).unwrap();
            f
        })
        .collect();
    // The outbox file is unanswered, so `held` speaks of it.
    std::fs::write(files[0].with_extension("unanswered"), b"").unwrap();
    let nfs: Vec<Vec<u8>> = wires.iter().map(|w| w[OFF_NULLIFIER..OFF_NULLIFIER + 32].to_vec()).collect();
    let pending: Vec<Vec<u8>> = route::pending_nullifiers(&outbox, Some(&key)).unwrap().iter().map(|n| n.to_vec()).collect();
    assert_eq!(pending.len(), 2);
    assert!(pending.contains(&nfs[0]) && pending.contains(&nfs[1]));
    assert_eq!(route::held(&r.store, &outbox).unwrap().len(), 2, "the unanswered outbox file and the refused one");
    let released = route::release_due(&r.store, &outbox).unwrap();
    assert!(released.not_moved.is_empty(), "{:?}", released.not_moved);
    for f in &files {
        route::record_of_file(&r.store, f).unwrap();
    }
    assert_eq!(wallet::inclusion::PaymentWatch::load(r.store.path(), &[], Some(&key)).unwrap().watched().count(), 4);
    wallet::submit::settle_one(&files[0], &Silent, &mut r.store).expect("settle_one reads a sealed file");
    wallet::submit::submit(&files[1], &Silent, Some(&key)).expect("submit reads a sealed file");
    assert!(wallet::submit::submit(&files[1], &Silent, None).is_err(), "and without the key it says so");
}

// ---- the binary, with no node --------------------------------------------------------------------------------------------------------------

fn make_wallet(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agc-story-22-14-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.agcw");
    Store::create(&path, "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::LocalNet, &Address { pk: [1u8; 32], pk_d: [2u8; 32] }, true).unwrap();
    path
}

/// The binary on `wallet`, its standard input `input`: (success, stdout, stderr). The arguments it was spawned with are the test's own.
fn run(wallet: &Path, args: &[&str], input: &str) -> (bool, String, String) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", wallet.to_str().unwrap(), "--passphrase-stdin"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = c.stdin.take().unwrap().write_all(input.as_bytes());
    let o = c.wait_with_output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

/// A refusal that echoed a value would put an address or an amount into a log and a terminal scroll-back, which is what the flag is for avoiding; and an argument beside
/// `--details-stdin` would be both visible and ignored.
#[test]
fn story_22_14_details_stdin_refuses_an_argument_a_missing_line_a_second_line_and_an_unknown_key() {
    let w = make_wallet("refuse");
    const MARK: &str = "UNIQUEVALUEMARKER";
    let (ok, _, err) = run(&w, &["send", "--details-stdin", "--to", "X", "--network", "local"], "pw\n");
    assert!(!ok && err.contains("with --details-stdin the details come from standard input, not from arguments"), "{err}");
    let (ok, _, err) = run(&w, &["send", "--details-stdin", "--details-stdin", "--network", "local"], "pw\n");
    assert!(!ok && err.contains("--details-stdin given twice"), "{err}");
    let (ok, _, err) = run(&w, &["status", "--details-stdin", "--node", "127.0.0.1:1"], "pw\n");
    assert!(!ok && err.contains("applies only to send and award-pk"), "{err}");
    let (ok, _, err) = run(&w, &["award-pk", "--details-stdin", "--c", "ab", "--network", "local"], "pw\n");
    assert!(!ok && err.contains("not from arguments"), "{err}");
    for (what, input, want) in [
        ("a second line", format!("pw\nto {MARK}\nto {MARK}\namount 5\n"), "line 2"),
        ("an unknown key", format!("pw\nto {MARK}\nbogus {MARK}\namount 5\n"), "line 2"),
        ("a missing line", format!("pw\nto {MARK}\n"), "`amount`"),
        ("an empty value", format!("pw\nto \namount 5\n"), "line 1"),
        ("no space", format!("pw\n{MARK}\n"), "line 1"),
    ] {
        let (ok, out, err) = run(&w, &["send", "--details-stdin", "--node", "127.0.0.1:1", "--network", "local"], &input);
        assert!(!ok && err.contains(want), "{what}: {err}");
        assert!(!err.contains(MARK) && !out.contains(MARK), "{what}: a value was printed: {err}");
    }
    // The same function, driven directly.
    assert!(wallet::details::parse_details("send", "to a\namount 1\nbogus 2").unwrap_err().contains("line 3"));
}

/// `award-pk --details-stdin` must print the key the argument form prints: a different parse of the same code would hand the city a key the wallet does not hold.
#[test]
fn story_22_14_award_pk_takes_the_code_on_standard_input() {
    let w = make_wallet("awardpk");
    let c = "ab".repeat(32);
    let (ok, with_arg, err) = run(&w, &["award-pk", "--c", &c, "--network", "local"], "pw\n");
    assert!(ok, "{with_arg} {err}");
    let (ok, from_stdin, err) = run(&w, &["award-pk", "--details-stdin", "--network", "local"], &format!("pw\nc {c}\n"));
    assert!(ok, "{from_stdin} {err}");
    assert_eq!(with_arg.lines().next(), from_stdin.lines().next(), "the same key");
    assert!(from_stdin.contains("Already recorded"), "{from_stdin}");
}

/// What the documents say: the section exists and names what stays in the clear; the design row says what is sealed and keeps "not yet accepted"; no document says the
/// history or the outbox is "hidden".
#[test]
fn story_22_14_the_threat_model_and_the_design_row_say_what_stays_in_clear() {
    let model = include_str!("../../docs/security/wallet-threat-model.md");
    let design = include_str!("../../docs/design.md");
    let ux = include_str!("../../docs/wallet/wallet-ux.md");
    assert!(model.contains("The files beside the wallet"));
    for word in ["sizes", "times", "counts", ".unanswered", "refused/", "abandoned/", "archive/", "--details-stdin"] {
        assert!(model.contains(word), "the threat model does not mention {word}");
    }
    let row = design.lines().find(|l| l.contains("**In clear:**") && l.contains("outbox/")).expect("the design row of the device");
    assert!(row.contains("sealed") && row.contains("not yet accepted"), "{row}");
    assert!(!design.contains("file names come from the bytes"));
    assert!(ux.contains("sealed") && ux.contains("--details-stdin"));
    for (name, text) in [("threat model", model), ("design", design), ("ux", ux)] {
        for line in text.lines().filter(|l| l.contains("hidden")) {
            assert!(!(line.contains("outbox") && line.contains("history")), "{name} says the history or the outbox is hidden: {line}");
        }
    }
}

/// A receipt finds the evidence of a sealed archive record by the record's own `payment` field (the file is named by a keyed hash, no longer by the payment's id). A lookup
/// that matched on the file name alone would find nothing; one that matched on a prefix of the id, or without the key, would hand one payment another's evidence.
#[test]
fn story_22_14_receipt_finds_sealed_archive_evidence_by_payment_field() {
    use wallet::evidence::forge_for_test;
    use wallet::submit::EvidenceState;
    let r = Rig::new("receipt", 14);
    let key = r.key();
    let wire = wire_of(30);
    let path = r.write(&wire);
    let evidence = forge_for_test(0x29, &wire, 1, 3);
    let checked = wallet::evidence::check(&evidence, &wire, 0x29).expect("forged evidence is consistent");
    let mut claim = NodeClaim::bare(Inclusion::Included);
    claim.block_hash = Some(evidence.block_hash);
    claim.evidence = EvidenceState::Consistent(evidence.clone(), checked);
    archive::file_into(&path, &wire, &r.archive(), "included", &[claim], Some(&key)).unwrap();
    let id = route::payment_name(&wire);
    let dir = r.archive();
    let found = wallet::receipt::evidence_in_archive(&dir, &id, &evidence.block_hash, Some(&key));
    assert_eq!(found, Some(evidence.clone()), "found by the payment field");
    assert!(wallet::receipt::evidence_in_archive(&dir, &id, &evidence.block_hash, None).is_none(), "no key, no evidence");
    let other = Rig::new("receipt-other", 15).key();
    assert!(wallet::receipt::evidence_in_archive(&dir, &id, &evidence.block_hash, Some(&other)).is_none(), "another wallet's key");
    assert!(wallet::receipt::evidence_in_archive(&dir, &id[..8], &evidence.block_hash, Some(&key)).is_none(), "a prefix of the id is another payment");
    assert!(wallet::receipt::evidence_in_archive(&dir, &format!("{id}0"), &evidence.block_hash, Some(&key)).is_none(), "so is an extension of it");
    assert!(wallet::receipt::evidence_in_archive(&dir, &route::payment_name(&wire_of(31)), &evidence.block_hash, Some(&key)).is_none(), "and a different payment");
}
