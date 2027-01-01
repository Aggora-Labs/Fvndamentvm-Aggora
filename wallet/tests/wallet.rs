//! Story 3.1's acceptance, against the real pinned `bb` (the same Poseidon2 as the circuit and the node).
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use wallet::hash::{from_u64, Hasher};
use agc_constants::Network;
use wallet::keys::Keys;
use wallet::pair::PairAddress;
use wallet::note::Note;
use wallet::store::{Kdf, Store, StoreError};
use wallet::view;

fn hexf(s: &str) -> [u8; 32] {
    let s = s.trim_start_matches("0x");
    let mut f = [0u8; 32];
    let b: Vec<u8> = (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect();
    f[32 - b.len()..].copy_from_slice(&b);
    f
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-wallet-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_note_layout_is_the_circuits_own() {
    // circuits/plonk/REGISTRY.md section 3.4's known answers: pk(1) and note(2, 3, 4, 5).
    let mut h = Hasher::new().unwrap();
    assert_eq!(h.pk(&from_u64(1)).unwrap(), hexf("0x203af5eb93c957e7cf1129b92ab72675ae26a8ea46e9918dfd5ddf943c42ac5c"));
    let n = Note::new(&mut h, from_u64(2), 3, from_u64(4), 5).unwrap();
    assert_eq!(n.commitment, hexf("0x19def547cd150a0baf905cb566ac50bd4e48b855b7472afd07544a68544de0f7"));
    // nullifier(8, 9, 10) (D-900 item 2: `sk, commitment, r`): the value the chain publishes when a note is spent, so the wallet can recognise its own spends.
    assert_eq!(
        h.nullifier(&from_u64(8), &from_u64(9), &from_u64(10)).unwrap(),
        hexf("0x0add4e501f577f660ad4dd582597709fdb66b5e0b84db258b5796034fe336aec")
    );
    assert!(n.verify(&mut h).unwrap());
    let mut bad = n.clone();
    bad.amount = 4;
    assert!(!bad.verify(&mut h).unwrap());
}

#[test]
fn restore_from_backup_yields_identical_keys_and_address() {
    let mut h = Hasher::new().unwrap();
    let (entropy, a) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let phrase = Keys::phrase(&entropy).unwrap();
    assert_eq!(phrase.split(' ').count(), 24);
    // "second machine": a fresh hasher and nothing but the words.
    let mut h2 = Hasher::new().unwrap();
    let (entropy2, b) = Keys::from_phrase(&phrase, agc_constants::Network::MainNet, &mut h2).unwrap();
    assert_eq!(*entropy, *entropy2);
    assert_eq!(a.spend_key(), b.spend_key());
    assert_eq!(a.view_key(), b.view_key());
    assert_eq!(a.address(), b.address());
    // The pair address (the ML-KEM key too) is the seed's, and its text round-trips.
    assert_eq!(a.pair_address(), b.pair_address());
    assert_eq!(PairAddress::from_text(&a.pair_address().to_text(Network::MainNet)).unwrap(), (a.pair_address().clone(), Network::MainNet));
    // and a different seed gives different keys
    let (_, c) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    assert_ne!(a.address(), c.address());
    assert_ne!(a.pair_address(), c.pair_address());
    assert_ne!(a.spend_key(), c.spend_key());
}

#[test]
fn a_malformed_seed_is_refused_with_a_reason() {
    let mut h = Hasher::new().unwrap();
    assert!(Keys::from_phrase("abandon abandon", agc_constants::Network::MainNet, &mut h).is_err());
    let e = Keys::from_phrase("notaword ".repeat(24).trim(), agc_constants::Network::MainNet, &mut h).err().unwrap().to_string();
    assert!(e.contains("not valid"), "{e}");
    // a valid phrase with a corrupted checksum word
    let mut h2 = Hasher::new().unwrap();
    let (entropy, _) = Keys::generate(agc_constants::Network::MainNet, &mut h2).unwrap();
    let phrase = Keys::phrase(&entropy).unwrap();
    let mut w: Vec<&str> = phrase.split(' ').collect();
    w[23] = if w[23] == "zoo" { "abandon" } else { "zoo" };
    assert!(Keys::from_phrase(&w.join(" "), agc_constants::Network::MainNet, &mut h2).is_err());
}

#[test]
fn an_address_with_a_flipped_character_is_refused() {
    let mut h = Hasher::new().unwrap();
    let (_, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let t = k.pair_address().to_text(Network::MainNet);
    let mut c: Vec<char> = t.chars().collect();
    c[10] = if c[10] == '2' { '3' } else { '2' };
    assert!(PairAddress::from_text(&c.into_iter().collect::<String>()).is_err());
}

#[test]
fn an_empty_wallet_lists_nothing_and_does_not_error() {
    let d = tmp("empty");
    let p = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    Store::create(&p, "a passphrase", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true).unwrap();
    let s = Store::open(&p, "a passphrase").unwrap();
    let l = view::listing(&s.notes().unwrap(), 7).unwrap();
    assert!(l.rows.is_empty());
    assert_eq!(l.render(false), "No coins yet.\n");
}

#[test]
fn notes_reload_after_a_restart_with_amounts_and_ages_from_phase1_math() {
    let d = tmp("reload");
    let p = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let pk = k.address().pk;
    {
        let mut s = Store::create(&p, "a passphrase", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true).unwrap();
        let n1 = Note::new(&mut h, pk, 1_000 * phase1_math::COIN as u64, from_u64(11), 2).unwrap();
        let n2 = Note::new(&mut h, pk, 5, from_u64(12), 9).unwrap();
        s.add_note(&n1, 0).unwrap();
        s.add_note(&n2, 0).unwrap();
        assert!(matches!(s.add_note(&n1, 0), Err(StoreError::DuplicateNote)));
        s.mark_spent(&n2.nullifier(&mut h, k.spend_key()).unwrap()).unwrap();
        s.set_last_scanned_height(9 * phase1_math::BLOCKS_PER_EPOCH + 5).unwrap();
    }
    let s = Store::open(&p, "a passphrase").unwrap();
    assert_eq!(s.address().unwrap(), *k.address());
    assert_eq!(*s.entropy().unwrap(), *entropy);
    assert_eq!(s.spent_nullifiers().len(), 1);
    let notes = s.notes().unwrap();
    assert_eq!(notes.len(), 2);
    for n in &notes {
        assert!(n.verify(&mut h).unwrap());
    }
    let now = view::epoch_of_height(agc_constants::Network::MainNet, s.last_scanned_height());
    assert_eq!(now, 9);
    let l = view::listing(&notes, now).unwrap();
    // The figures are phase1-math's, integer for integer, against the genesis file itself (D-6).
    let t = frozen_file_table();
    let want_owed = phase1_math::owed(1_000 * phase1_math::COIN, t.k(7));
    assert_eq!(l.rows[0].owed, want_owed);
    assert_eq!(l.rows[0].spendable, phase1_math::spendable(1_000 * phase1_math::COIN, t.k(7)));
    assert_eq!(l.rows[0].age, 7);
    assert_eq!(l.rows[1].age, 0);
    let text = l.render(true);
    assert!(text.contains("held 7 months") && text.contains("held less than a month"), "{text}");
    assert!(text.contains("created epoch 2"), "{text}");
    assert!(!l.render(false).contains("epoch"), "an epoch number must stay out of the primary view (D-52)");
}

fn frozen_file_table() -> phase1_math::KTable {
    let b = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../reference/phase1-math/k_table.bin")).unwrap();
    phase1_math::KTable::from_le_bytes(&b).unwrap()
}

#[test]
fn the_k_table_is_the_genesis_file_and_a_corrupted_copy_is_refused() {
    // D-6: the wallet's k is read from k_table.bin (sha256 and length checked), never rebuilt in-process.
    let t = view::k_table().unwrap();
    let f = frozen_file_table();
    assert_eq!(t.len(), 7_910);
    assert_eq!(t.to_le_bytes(), f.to_le_bytes());
    let mut b = f.to_le_bytes();
    view::check_k_table_bytes(&b).unwrap();
    b[16 * 100] ^= 1;
    assert!(view::check_k_table_bytes(&b).unwrap_err().contains("sha256"));
    assert!(view::check_k_table_bytes(&b[16..]).unwrap_err().contains("bytes"));
    // and nothing in the crate reaches for the in-process rebuild
    for f in src_files() {
        let src = std::fs::read_to_string(&f).unwrap();
        assert!(!src.contains("frozen()") && !src.contains("k_stepwise"), "{} rebuilds k (D-6)", f.display());
    }
}

#[cfg(unix)]
#[test]
fn the_wallet_file_is_readable_by_its_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let d = tmp("mode");
    let p = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let mut s = Store::create(&p, "a passphrase", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true).unwrap();
    assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600, "after create");
    s.set_last_scanned_height(1).unwrap();
    assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600, "after a save");
    assert_eq!(files_without_lock(&d), 1, "no temp file left");
}

#[test]
fn a_wrong_passphrase_refuses_and_leaves_the_store_byte_for_byte_intact() {
    let d = tmp("wrongpw");
    let p = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    Store::create(&p, "right", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true).unwrap();
    let before = std::fs::read(&p).unwrap();
    for _ in 0..3 {
        assert!(matches!(Store::open(&p, "wrong"), Err(StoreError::WrongPassphrase)));
    }
    assert_eq!(std::fs::read(&p).unwrap(), before, "a refused open must not touch the file");
    assert!(Store::open(&p, "right").is_ok(), "and the right passphrase still opens it");
    // No stray temp file left behind either.
    assert_eq!(files_without_lock(&d), 1);
}

#[test]
fn the_file_holds_no_plaintext_and_a_tampered_file_is_refused() {
    let d = tmp("tamper");
    let p = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    Store::create(&p, "a passphrase", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true).unwrap();
    let bytes = std::fs::read(&p).unwrap();
    let ent_hex: String = entropy.iter().map(|b| format!("{b:02x}")).collect();
    let hay = String::from_utf8_lossy(&bytes);
    assert!(!hay.contains(&ent_hex) && !hay.contains("entropy") && !hay.contains("notes"));
    // flip a header byte (the AAD) and a ciphertext byte
    for at in [20, bytes.len() - 3] {
        let mut b = bytes.clone();
        b[at] ^= 1;
        std::fs::write(&p, &b).unwrap();
        assert!(Store::open(&p, "a passphrase").is_err());
    }
    // garbage and a missing file read as "unreadable", not as a wrong passphrase
    std::fs::write(&p, b"nope").unwrap();
    assert!(matches!(Store::open(&p, "a passphrase"), Err(StoreError::Unreadable(_))));
    assert!(matches!(Store::open(&d.join("missing"), "a passphrase"), Err(StoreError::Unreadable(_))));
    // create never overwrites
    assert!(matches!(Store::create(&p, "a passphrase", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true), Err(StoreError::Exists(_))));
}

#[test]
fn a_header_out_of_bounds_is_refused_before_any_key_derivation() {
    // A damaged or hostile header may not choose the wallet's version or its Argon2 cost. Each value below would get
    // past Argon2's own parameter checks, so only the store's bounds turn it into `Unreadable` (unchecked, it would
    // derive a key and fail the tag as a wrong passphrase).
    let d = tmp("header");
    let p = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    Store::create(&p, "a passphrase", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true).unwrap();
    let bytes = std::fs::read(&p).unwrap();
    let edits: [(usize, Vec<u8>); 4] = [
        (4, vec![6]),                                   // an unknown file version (Story 22.12 made 5 current: 1 to 5 are read; was 5, owed run 2026-12-10)
        (4, vec![0]),                                   // and version 0
        (5, (256 * 1024 + 1u32).to_le_bytes().to_vec()), // m_kib one above the cap
        (9, 65u32.to_le_bytes().to_vec()),               // t one above the cap
    ];
    for (at, v) in edits {
        let mut b = bytes.clone();
        b[at..at + v.len()].copy_from_slice(&v);
        std::fs::write(&p, &b).unwrap();
        assert!(matches!(Store::open(&p, "a passphrase"), Err(StoreError::Unreadable(_))), "header byte {at}");
    }
    // and create never writes a wallet its own open would refuse
    let q = d.join("q.agcw");
    for kdf in [Kdf { m_kib: 256 * 1024 + 1, t: 1, p: 1 }, Kdf { m_kib: 64, t: 65, p: 1 }, Kdf { m_kib: 64, t: 0, p: 1 }] {
        assert!(matches!(Store::create(&q, "a passphrase", kdf, &entropy, agc_constants::Network::MainNet, k.address(), true), Err(StoreError::Unreadable(_))));
        assert!(!q.exists());
    }
}

// ---- the CLI, and the offline negative test ------------------------------------------------------------------------

fn cli(args: &[&str], stdin: &str, offline: bool) -> (bool, String, String) {
    let bin = env!("CARGO_BIN_EXE_agc-wallet");
    let mut c = if offline && unshare_works() {
        let mut c = Command::new("unshare");
        c.args(["--user", "--map-root-user", "--net", bin]);
        c
    } else {
        Command::new(bin)
    };
    c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // proxy variables pointed at a dead port: if anything ever tried to reach out, it would fail loudly
    c.env("HTTP_PROXY", "http://127.0.0.1:1").env("HTTPS_PROXY", "http://127.0.0.1:1").env("ALL_PROXY", "http://127.0.0.1:1");
    let mut child = c.spawn().unwrap();
    // A command refused while its arguments are read exits before it reads stdin, so the pipe may already be closed. Only that is allowed here: the exit
    // status and the words, which every caller asserts, say what happened.
    if let Err(e) = child.stdin.take().unwrap().write_all(stdin.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    let o = child.wait_with_output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

/// Is an empty network namespace available to this user? (Not everywhere: it needs unprivileged user namespaces.)
fn unshare_works() -> bool {
    Command::new("unshare").args(["--user", "--map-root-user", "--net", "true"]).output().map(|o| o.status.success()).unwrap_or(false)
}

#[test]
fn with_networking_blocked_keys_are_created_and_notes_listed() {
    if !unshare_works() {
        eprintln!("NOTE: no unprivileged network namespace here; the run below is not network-isolated, the static check below carries the claim");
    }
    let d = tmp("offline");
    let w = d.join("w.agcw");
    let ws = w.to_str().unwrap();
    // create, skipping the backup confirmation by typing the acknowledgement at the first prompt
    let ack = "I understand that losing my seed means losing my coins permanently";
    let (ok, out, err) = cli(&["--wallet", ws, "--passphrase-stdin", "create"], &format!("a passphrase\na passphrase\n{ack}\n"), true);
    assert!(ok, "create failed: {err}\n{out}");
    assert!(out.contains("Your seed. It is shown once") && out.contains("Your address: "), "{out}");
    assert!(w.exists());
    let (ok, out, err) = cli(&["--wallet", ws, "--passphrase-stdin", "list"], "a passphrase\n", true);
    assert!(ok, "list failed: {err}");
    assert!(out.contains("No coins yet.") && out.contains("not confirmed"), "{out}");
    // the seed was shown once, at creation, and no later command repeats it
    let words: Vec<&str> = out.split_whitespace().collect();
    assert!(words.len() < 40);
    // a wrong passphrase refuses, says the store is intact, and changes nothing
    let before = std::fs::read(&w).unwrap();
    let (ok, _, err) = cli(&["--wallet", ws, "--passphrase-stdin", "list"], "nope\n", true);
    assert!(!ok && err.contains("Nothing was changed; your wallet files are intact"), "{err}");
    assert_eq!(std::fs::read(&w).unwrap(), before);
}

/// Story 17.22 (review pass 2): `create` and `restore` under `--network test|local` print an address of that network, with its label.
#[test]
fn create_and_restore_under_a_network_flag_print_that_networks_address() {
    let ack = "I understand that losing my seed means losing my coins permanently";
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let phrase = Keys::phrase(&entropy).unwrap();
    for (flag, net, name, byte) in [("test", Network::TestNet, "TestNet", 2u8), ("local", Network::LocalNet, "LocalNet", 3u8)] {
        let d = tmp(&format!("cli-net-{flag}"));
        let w = d.join("w.agcw");
        let ws = w.to_str().unwrap();
        let (ok, out, err) = cli(&["--wallet", ws, "--passphrase-stdin", "--network", flag, "create"], &format!("a passphrase\na passphrase\n{ack}\n"), true);
        assert!(ok, "{err}");
        let line = out.lines().find(|l| l.contains("Your address: ")).expect("address line");
        assert!(line.contains(name) || out.contains(name), "{out}");
        let text = line.split("Your address: ").nth(1).unwrap().split_whitespace().next().unwrap();
        assert_eq!(PairAddress::from_text(text).unwrap().1, net, "{out}");
        let print = format!("Fingerprint: {}", wallet::words::address_fingerprint(text));
        assert!(out.contains(&print), "`create` shows it: {out}");
        let w2 = d.join("r.agcw");
        let ws2 = w2.to_str().unwrap();
        let (ok, out, err) = cli(&["--wallet", ws2, "--passphrase-stdin", "--network", flag, "restore"], &format!("{}\na passphrase\na passphrase\n", &*phrase), true);
        assert!(ok, "{err}");
        // D-902: the keys of THAT network, not MainNet's under another version byte.
        let of_net = Keys::from_entropy(&entropy, net, &mut h).unwrap();
        assert_ne!(*of_net.address(), *k.address());
        assert!(out.contains(&of_net.pair_address().to_text(net)) && out.contains(name), "{out}");
        let print = format!("Fingerprint: {}", wallet::words::address_fingerprint(&of_net.pair_address().to_text(net)));
        assert!(out.contains(&print), "`restore` shows it: {out}");
        assert_eq!(PairAddress::from_text(&of_net.pair_address().to_text(net)).unwrap().1, net);
        let _ = byte;
    }
}

#[test]
fn restore_through_the_cli_gives_the_same_address_as_creation() {
    let d = tmp("cli-restore");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let phrase = Keys::phrase(&entropy).unwrap();
    let w = d.join("w.agcw");
    let ws = w.to_str().unwrap();
    let (ok, out, err) = cli(&["--wallet", ws, "--passphrase-stdin", "restore"], &format!("{}\na passphrase\na passphrase\n", &*phrase), true);
    assert!(ok, "{err}");
    assert!(out.contains(&k.pair_address().to_text(Network::MainNet)), "{out}");
    let (ok, out, _) = cli(&["--wallet", ws, "--passphrase-stdin", "address"], "a passphrase\n", true);
    assert!(ok && out.lines().next() == Some(k.pair_address().to_text(Network::MainNet).as_str()) && out.contains("Network: MainNet"), "{out}");
    // Story 17.22 (review), as D-902 changes it: this MainNet file refuses every other network, and a restore of the same phrase under one gives a file whose
    // `address` is that network's own keys, in the text, in the label and in the first byte.
    for (flag, net, name, byte) in [("test", Network::TestNet, "TestNet", 2u8), ("local", Network::LocalNet, "LocalNet", 3u8)] {
        let (ok, out, err) = cli(&["--wallet", ws, "--passphrase-stdin", "address", "--network", flag], "a passphrase\n", true);
        assert!(!ok && err.contains("this wallet file is for MainNet"), "{err}\n{out}");
        let other = d.join(format!("{flag}.agcw"));
        let os = other.to_str().unwrap();
        let (ok, out, err) = cli(&["--wallet", os, "--passphrase-stdin", "--network", flag, "restore"], &format!("{}\na passphrase\na passphrase\n", &*phrase), true);
        assert!(ok, "{err}\n{out}");
        let (ok, out, err) = cli(&["--wallet", os, "--passphrase-stdin", "address", "--network", flag], "a passphrase\n", true);
        let first = out.lines().next().unwrap_or("");
        let of_net = Keys::from_entropy(&entropy, net, &mut h).unwrap();
        assert!(ok && first == of_net.pair_address().to_text(net) && out.contains(&format!("Network: {name}")), "{err}\n{out}");
        assert_ne!(first, k.pair_address().to_text(net), "not MainNet's keys under another version byte");
        assert_eq!(bs58::decode(first).into_vec().unwrap()[0], byte);
    }
    // a backup written down in capitals is the same backup
    let w3 = d.join("w3.agcw");
    let (ok, out, err) =
        cli(&["--wallet", w3.to_str().unwrap(), "--passphrase-stdin", "restore"], &format!("{}\na passphrase\na passphrase\n", phrase.to_uppercase()), true);
    assert!(ok && out.contains(&k.pair_address().to_text(Network::MainNet)), "{err}\n{out}");
    // a bad seed creates nothing
    let w2 = d.join("w2.agcw");
    let (ok, _, err) = cli(&["--wallet", w2.to_str().unwrap(), "--passphrase-stdin", "restore"], "abandon abandon\na passphrase\na passphrase\n", true);
    assert!(!ok && err.contains("Nothing was created") && !w2.exists(), "{err}");
}

/// Story 9.2 (DW-177): `list` and its total count the notes the wallet can still spend; `--all` shows every held note, spent ones too.
#[test]
fn the_list_command_leaves_out_a_note_whose_spend_is_recorded_unless_asked_for_all() {
    let d = tmp("cli-list-spent");
    let w = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    {
        let mut s = Store::create(&w, "a passphrase", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true).unwrap();
        let kept = Note::new(&mut h, k.address().pk, 7 * phase1_math::COIN as u64, from_u64(21), 2).unwrap();
        let spent = Note::new(&mut h, k.address().pk, 900 * phase1_math::COIN as u64, from_u64(22), 2).unwrap();
        s.add_note(&kept, 0).unwrap();
        s.add_note(&spent, 0).unwrap();
        s.mark_spent(&spent.nullifier(&mut h, k.spend_key()).unwrap()).unwrap();
        s.set_last_scanned_height(2 * phase1_math::BLOCKS_PER_EPOCH).unwrap();
    }
    let t = frozen_file_table();
    let kept_v = phase1_math::spendable(7 * phase1_math::COIN, t.k(0));
    let spent_v = phase1_math::spendable(900 * phase1_math::COIN, t.k(0));
    let (ok, out, err) = cli(&["--wallet", w.to_str().unwrap(), "--passphrase-stdin", "list"], "a passphrase\n", true);
    assert!(ok, "{err}");
    assert!(out.contains(&format!("Total: {}", view::agc(kept_v))), "the total is the unspent note alone: {out}");
    assert!(!out.contains(&view::agc(spent_v)), "{out}");
    let (ok, out, err) = cli(&["--wallet", w.to_str().unwrap(), "--passphrase-stdin", "list", "--all"], "a passphrase\n", true);
    assert!(ok && out.contains(&format!("Total: {}", view::agc(kept_v + spent_v))), "{err}\n{out}");
}

#[test]
fn the_list_command_shows_each_held_note_with_its_amount_and_age_after_a_restart() {
    // The Restart row of the I/O matrix at the CLI surface: notes put in the store (as Story 3.2's scan will), then a
    // fresh `agc-wallet list` process shows each one with phase1-math's figures.
    let d = tmp("cli-list");
    let w = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    {
        let mut s = Store::create(&w, "a passphrase", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, k.address(), true).unwrap();
        s.add_note(&Note::new(&mut h, k.address().pk, 1_000 * phase1_math::COIN as u64, from_u64(11), 2).unwrap(), 0).unwrap();
        s.add_note(&Note::new(&mut h, k.address().pk, 5, from_u64(12), 9).unwrap(), 0).unwrap();
        s.set_last_scanned_height(9 * phase1_math::BLOCKS_PER_EPOCH).unwrap();
    }
    let t = frozen_file_table();
    let a = 1_000 * phase1_math::COIN;
    let (ok, out, err) = cli(&["--wallet", w.to_str().unwrap(), "--passphrase-stdin", "list"], "a passphrase\n", true);
    assert!(ok, "{err}");
    let row1 = format!(
        "{} - held 7 months. Contributed {}.",
        view::agc(phase1_math::spendable(a, t.k(7))),
        view::agc(phase1_math::owed(a, t.k(7)))
    );
    let row2 = format!("{} - held less than a month. Contributed {}.", view::agc(5), view::agc(0));
    assert!(out.contains(&row1) && out.contains(&row2), "{out}");
    assert!(out.contains(&format!("Total: {}", view::agc(phase1_math::spendable(a, t.k(7)) + 5))), "{out}");
    assert!(!out.contains("epoch"), "{out}");
    let (ok, out, err) = cli(&["--wallet", w.to_str().unwrap(), "--passphrase-stdin", "list", "--diagnostic"], "a passphrase\n", true);
    assert!(ok && out.contains("created epoch 2") && out.contains("today epoch 9"), "{err}\n{out}");
    // `--epoch N` states the figures at epoch N instead of the scanned height's
    let (ok, out, err) = cli(&["--wallet", w.to_str().unwrap(), "--passphrase-stdin", "list", "--epoch", "12"], "a passphrase\n", true);
    let row1 = format!(
        "{} - held 10 months. Contributed {}.",
        view::agc(phase1_math::spendable(a, t.k(10))),
        view::agc(phase1_math::owed(a, t.k(10)))
    );
    let row2 = format!("{} - held 3 months. Contributed {}.", view::agc(phase1_math::spendable(5, t.k(3))), view::agc(phase1_math::owed(5, t.k(3))));
    assert!(ok && out.contains(&row1) && out.contains(&row2), "{err}\n{out}");
    let (ok, _, err) = cli(&["--wallet", w.to_str().unwrap(), "--passphrase-stdin", "list", "--epoch", "soon"], "a passphrase\n", true);
    assert!(!ok && err.contains("--epoch needs a number"), "{err}");
    // `--network` picks the epoch length: the same scanned height (9 x 43,200 = 388,800) is epoch 9 on mainnet, 270 on the
    // 1,440-block testnet and 38,880 on the 10-block localnet. Each flag value is pinned to its own epoch, so a swapped mapping fails.
    let wp = w.to_str().unwrap();
    let height = 9 * phase1_math::BLOCKS_PER_EPOCH;
    for (flag, net) in [("main", agc_constants::Network::MainNet), ("test", agc_constants::Network::TestNet), ("local", agc_constants::Network::LocalNet)] {
        // D-902: a wallet file is for one network, so each flag reads its own network's file, holding the same note at the same height.
        let of_net = d.join(format!("{flag}.agcw"));
        {
            let k = Keys::from_entropy(&entropy, net, &mut h).unwrap();
            let mut s = Store::create(&of_net, "a passphrase", Kdf::TESTING, &entropy, net, k.address(), true).unwrap();
            s.add_note(&Note::new(&mut h, k.address().pk, 5, from_u64(13), 9).unwrap(), 0).unwrap();
            s.set_last_scanned_height(height).unwrap();
        }
        let today = height / agc_constants::agc_blocks_per_epoch(net);
        let (ok, out, err) = cli(&["--wallet", of_net.to_str().unwrap(), "--passphrase-stdin", "list", "--diagnostic", "--network", flag], "a passphrase\n", true);
        assert!(ok && out.contains(&format!("today epoch {today}")), "--network {flag}: {err}\n{out}");
    }
    // D-902: and the MainNet file refuses the other two.
    for flag in ["test", "local"] {
        let (ok, out, err) = cli(&["--wallet", wp, "--passphrase-stdin", "list", "--network", flag], "a passphrase\n", true);
        assert!(!ok && err.contains("this wallet file is for MainNet"), "--network {flag}: {err}\n{out}");
    }
    let (ok, _, err) = cli(&["--wallet", wp, "--passphrase-stdin", "list", "--network", "foo"], "a passphrase\n", true);
    assert!(!ok && err.contains("main, test or local"), "{err}");
    let (ok, _, err) = cli(&["--wallet", wp, "--passphrase-stdin", "list", "--network"], "a passphrase\n", true);
    assert!(!ok && err.contains("main, test or local"), "{err}");
}

#[test]
fn the_only_code_that_can_open_a_socket_is_the_one_transport_module() {
    // Story 3.3c narrowed this from "nothing opens a socket" (3.3a/3.3b had no transport) to "exactly one module does": a source
    // check only. No HTTP client or other networking crate is named in the manifest (tonic, prost and tokio are the transport's, and
    // `tokio` is a runtime for it alone), and no std::net / socket use appears in src/ outside `grpc.rs`. It does NOT cover
    // transitive dependencies (tonic's tokio pulls in mio and socket2), so it is no substitute for the network-namespace
    // run of `with_networking_blocked_keys_are_created_and_notes_listed`, which is why that test is unchanged: create and list still
    // work with no network at all, because only `submit`-ing code reaches `grpc.rs`.
    //
    // ⭐ D-917 (DW-2288): the manifest is read as dependency ENTRIES, comments stripped, not as text (a comment that names "hyper" is no dependency). Every
    // entry of every dependency table (its key and its value, so a `package = "..."` rename is read too) is refused if it names an HTTP or socket crate, as
    // before, with ONE exception pinned by its exact line: `hyper-util`, the stream adapter of Story 21.24b's pinned TLS (`grpc.rs` alone uses it), with its
    // default features off and `tokio` alone. A `client*`, `server`, `http1` or `http2` feature, a bare `hyper`, or any other form of it is refused.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    const HYPER_UTIL: &str = r#"hyper-util = { version = "0.1", default-features = false, features = ["tokio"] }"#;
    let entries = dependency_entries(&manifest);
    assert!(entries.iter().any(|(_, e)| e.starts_with("tonic ")) && entries.iter().any(|(_, e)| e.starts_with("tokio ")), "the parse reads the transport's entries: {entries:?}");
    assert!(!entries.iter().any(|(_, e)| e.contains("Story") || e.contains("stream adapter")), "no comment is read as an entry: {entries:?}");
    let hyper_util: Vec<&(String, String)> = entries.iter().filter(|(_, e)| e.starts_with("hyper-util")).collect();
    assert_eq!(hyper_util.len(), 1, "hyper-util appears once, in [dependencies]: {hyper_util:?}");
    assert_eq!(hyper_util[0].0, "dependencies", "hyper-util is a dependency of the wallet itself and nowhere else");
    assert_eq!(hyper_util[0].1, HYPER_UTIL, "hyper-util is pinned by its exact line (default features off, `tokio` alone)");
    for feature in ["client", "server", "http1", "http2", "full"] {
        assert!(!hyper_util[0].1.contains(feature), "hyper-util must not take the {feature} feature");
    }
    for (table, entry) in &entries {
        if entry == HYPER_UTIL {
            continue;
        }
        for dep in ["reqwest", "hyper", "ureq", "curl", "isahc", "surf", "tungstenite", "socket2", "mio"] {
            assert!(!entry.contains(dep), "the wallet must not depend on {dep}: [{table}] {entry}");
        }
    }
    for f in src_files() {
        if f.file_name().is_some_and(|n| n == "grpc.rs") {
            continue;
        }
        let src = std::fs::read_to_string(&f).unwrap();
        // `src/evidence/chain_check_tests.rs` (Story 21.18) is a unit-test file: `evidence.rs` compiles it under `#[cfg(test)]` alone, so no shipped binary holds it. It
        // names `tonic::Code` to fake a node's refusals. Exempt by exact file, and only while that holds.
        if f.ends_with("evidence/chain_check_tests.rs") {
            let parent = std::fs::read_to_string(root.join("src/evidence.rs")).unwrap();
            assert!(parent.contains("#[cfg(test)]\nmod chain_check_tests;"), "the exempt file is compiled outside the tests");
            continue;
        }
        for bad in ["std::net", "TcpStream", "UdpSocket", "TcpListener", "tonic", "tokio"] {
            // The module docs of lib.rs and submit.rs NAME the transport; a `use` or a path is what would be a dependency.
            for line in src.lines().filter(|l| !l.trim_start().starts_with("//")) {
                assert!(!line.contains(bad), "{} uses {bad}: {line}", f.display());
            }
        }
    }
}

/// D-917: the entries of every dependency table of a Cargo manifest, as `(table, "key = value")`, each comment stripped (a `#` outside a string to the end of
/// its line) and the spacing of a line kept. A table is `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]` or a `[target.*.…]` one; a sub-table
/// `[dependencies.NAME]` is read as one entry, its header and its lines joined. A value that runs over several lines (an inline table or an array) is joined
/// to its first line, so no part of an entry escapes the check.
fn dependency_entries(manifest: &str) -> Vec<(String, String)> {
    fn strip_comment(line: &str) -> &str {
        let mut in_string = false;
        for (i, c) in line.char_indices() {
            match c {
                '"' => in_string = !in_string,
                '#' if !in_string => return &line[..i],
                _ => {},
            }
        }
        line
    }
    let is_dep_table = |name: &str| ["dependencies", "dev-dependencies", "build-dependencies"].iter().any(|t| name == *t || name.ends_with(&format!(".{t}")));
    let mut out: Vec<(String, String)> = Vec::new();
    let mut table = String::new();
    let mut in_deps = false;
    let mut subtable: Option<usize> = None;
    let mut open = 0i32;
    for raw in manifest.lines() {
        let line = strip_comment(raw).trim_end();
        if line.trim().is_empty() {
            continue;
        }
        if open > 0 {
            let last = out.last_mut().expect("an entry is open");
            last.1.push(' ');
            last.1.push_str(line.trim());
            open += line.matches(['{', '[']).count() as i32 - line.matches(['}', ']']).count() as i32;
            continue;
        }
        let t = line.trim();
        if t.starts_with('[') {
            let name = t.trim_start_matches('[').trim_end_matches(']').trim().to_string();
            subtable = None;
            // `[dependencies.NAME]`: one entry, keyed by NAME.
            let parent_dep = name.rsplit_once('.').is_some_and(|(parent, _)| is_dep_table(parent));
            if parent_dep && !is_dep_table(&name) {
                in_deps = true;
                table = name.clone();
                out.push((table.clone(), name.rsplit_once('.').unwrap().1.to_string()));
                subtable = Some(out.len() - 1);
            } else {
                in_deps = is_dep_table(&name);
                table = name;
            }
            continue;
        }
        if !in_deps {
            continue;
        }
        if let Some(i) = subtable {
            out[i].1.push(' ');
            out[i].1.push_str(t);
            continue;
        }
        out.push((table.clone(), t.to_string()));
        open = t.matches(['{', '[']).count() as i32 - t.matches(['}', ']']).count() as i32;
    }
    out
}

/// Every file under `src/`, the directories of it read too (Story 21.18: `src/evidence/` holds a unit-test file). The guards below read each as text. Story 24.7a adds
/// `pair.rs`, `pair_state.rs` and `pair_pay.rs` and takes `plonk_pay.rs` away: this reads whatever is there.
fn src_files() -> Vec<PathBuf> {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
    out.sort();
    assert!(out.len() > 20 && out.iter().any(|f| f.ends_with("pair_pay.rs")) && !out.iter().any(|f| f.ends_with("plonk_pay.rs")), "the guards read the new layout: {out:?}");
    out
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// `[CANDIDATE]`: the derivation is not frozen (keys.rs). This pins today's behaviour so an accidental change to it
/// is loud; a deliberate change to the derivation updates these values in the same commit that ratifies it.
/// Last moved by D-902 (Story 24.7): the labels now name the network, MainNet's included (`AGC/v1/wallet/main/...`).
#[test]
fn candidate_known_answer_for_a_fixed_entropy() {
    use ark_ec::{CurveGroup, PrimeGroup};
    use ark_ff::PrimeField;
    use ark_serialize::CanonicalSerialize;
    use sha2::Digest;
    let mut h = Hasher::new().unwrap();
    let entropy: Vec<u8> = (0u8..32).collect();
    let k = Keys::from_entropy(&entropy, agc_constants::Network::MainNet, &mut h).unwrap();
    assert_eq!(k.address().pk.to_vec(), unhex("0a17d61eb14e6ff98203cee0412325956c4cbbab4d6364fdaceebca50e736144"));
    assert_eq!(k.view_key().to_vec(), unhex("2db679de194d6b7d8fa5ccdbd1a7b59bd28aa35bcf33ec98d81211d1077fb8dd"));
    assert_eq!(k.address().pk_d.to_vec(), unhex("09b12677f6e93629d229ec55ee9e081d172351810fb6df64d3e647bf40f42395"));
    // The address a payer types is the pair address (D-848): `pk`, `pk_d` and the ML-KEM-512 encapsulation key, about 1,160 characters, pinned by its sha256 (the same
    // answer as `tests/story_24_7.rs` `story_24_7_known_answers` holds for this entropy on MainNet).
    let text = k.pair_address().to_text(Network::MainNet);
    assert!(text.len() <= wallet::pair::PAIR_ADDRESS_TEXT_MAX && text.len() > 1_000, "{}", text.len());
    assert_eq!(
        sha2::Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>(),
        "4941cc0128fe7c047ab63acb0b0dd125402bf9717928d56f8f7b40ee88c9e6e7"
    );
    assert_eq!(PairAddress::from_text(&text).unwrap(), (k.pair_address().clone(), Network::MainNet));
    assert_eq!((k.pair_address().pk, k.pair_address().pk_d), (k.address().pk, k.address().pk_d));
    // pk_d is ivk * G, computed here directly with ark-grumpkin.
    let ivk = ark_grumpkin::Fr::from_be_bytes_mod_order(k.view_key());
    let mut want = [0u8; 32];
    (ark_grumpkin::Projective::generator() * ivk).into_affine().serialize_compressed(&mut want[..]).unwrap();
    assert_eq!(k.address().pk_d, want);
}

/// The bytes of a pair address text (`version | pk | pk_d | ek | checksum`, D-848) with the given parts and a GOOD checksum, so that only the part under test is wrong.
fn addr_bytes(pk: [u8; 32], pk_d: [u8; 32], ek: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut b = vec![1u8];
    b.extend_from_slice(&pk);
    b.extend_from_slice(&pk_d);
    b.extend_from_slice(ek);
    let d = Sha256::digest(Sha256::digest(&b));
    b.extend_from_slice(&d[..4]);
    bs58::encode(b).into_string()
}

#[test]
fn an_address_with_a_good_checksum_but_a_bad_key_is_refused() {
    use ark_serialize::CanonicalDeserialize;
    let mut h = Hasher::new().unwrap();
    let (_, k) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let a = k.pair_address();
    assert!(PairAddress::from_text(&addr_bytes(a.pk, a.pk_d, &a.ek)).is_ok());
    // pk >= the BN254 modulus
    let e = PairAddress::from_text(&addr_bytes([0xff; 32], a.pk_d, &a.ek)).unwrap_err().to_string();
    assert!(e.contains("canonical"), "{e}");
    let modulus = unhex("30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001");
    assert!(PairAddress::from_text(&addr_bytes(modulus.clone().try_into().unwrap(), a.pk_d, &a.ek)).is_err());
    // pk_d that is not a point: find an x that is not on the curve
    let bad = (1u8..=255)
        .map(|i| {
            let mut x = [0u8; 32];
            x[0] = i;
            x
        })
        .find(|x| ark_grumpkin::Affine::deserialize_compressed(&x[..]).is_err())
        .expect("some small x is not on the curve");
    let e = PairAddress::from_text(&addr_bytes(a.pk, bad, &a.ek)).unwrap_err().to_string();
    assert!(e.contains("Grumpkin"), "{e}");
    // and the all-zero encoding (the point at infinity) is not a key
    assert!(PairAddress::from_text(&addr_bytes(a.pk, [0; 32], &a.ek)).is_err());
    // The encapsulation key is held to FIPS 203's input check too: a coefficient at or above q is no key.
    let e = PairAddress::from_text(&addr_bytes(a.pk, a.pk_d, &[0xff; 800])).unwrap_err().to_string();
    assert!(e.contains("FIPS 203"), "{e}");
    // And the old 69 B address (no encapsulation key) is no address now: nothing can be encrypted to it.
    let old = addr_bytes(a.pk, a.pk_d, &[]);
    assert!(PairAddress::from_text(&old).unwrap_err().to_string().contains("length"));
}

#[test]
fn creating_twice_on_one_path_refuses_and_leaves_the_first_intact() {
    let d = tmp("twice");
    let p = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (e1, k1) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let (e2, k2) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    Store::create(&p, "one", Kdf::TESTING, &e1, agc_constants::Network::MainNet, k1.address(), true).unwrap();
    let before = std::fs::read(&p).unwrap();
    assert!(matches!(Store::create(&p, "two", Kdf::TESTING, &e2, agc_constants::Network::MainNet, k2.address(), true), Err(StoreError::Exists(_))));
    assert_eq!(std::fs::read(&p).unwrap(), before);
    assert_eq!(Store::open(&p, "one").unwrap().address().unwrap(), *k1.address());
    assert_eq!(files_without_lock(&d), 1, "no temp file left");
    // The race itself: the file appears after the caller's exists() check but before the write; the exclusive
    // publish must still refuse. Simulated by pre-creating the target, which is all the publish step can see.
    let q = d.join("raced.agcw");
    std::fs::write(&q, b"someone else's wallet").unwrap();
    assert!(matches!(Store::create(&q, "two", Kdf::TESTING, &e2, agc_constants::Network::MainNet, k2.address(), true), Err(StoreError::Exists(_))));
    assert_eq!(std::fs::read(&q).unwrap(), b"someone else's wallet");
}

// ---- the interactive create flow ----------------------------------------------------------------------------------

/// Drives `create` prompt by prompt: answers each "Enter word N" via `answer(N, seed_words)`.
/// Returns (exit ok, everything printed).
fn drive_create(wallet: &str, answer: impl Fn(usize, &[String]) -> String, prompts: usize) -> (bool, String) {
    use std::io::Read;
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", wallet, "--passphrase-stdin", "create"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = c.stdin.take().unwrap();
    let mut out = c.stdout.take().unwrap();
    stdin.write_all(b"a passphrase\na passphrase\n").unwrap();
    let mut text = String::new();
    let mut seen = 0usize;
    let mut buf = [0u8; 1];
    let mut seed: Vec<String> = Vec::new();
    while seen < prompts {
        if out.read(&mut buf).unwrap() == 0 {
            break;
        }
        text.push(buf[0] as char);
        // A prompt is a LINE that starts "Enter word " and ends "): ". The trust words printed before the seed hold "(D-803): " mid-line (owed run, 2026-12-10).
        if text.ends_with("): ") && text.rsplit('\n').next().is_some_and(|l| l.starts_with("Enter word ")) {
            if seed.is_empty() {
                seed = text
                    .lines()
                    .filter_map(|l| {
                        let (n, w) = l.trim().split_once(". ")?;
                        n.parse::<usize>().ok()?;
                        Some(w.to_string())
                    })
                    .collect();
            }
            let at = text.rfind("Enter word ").unwrap();
            let n: usize = text[at + 11..].split(' ').next().unwrap().parse().unwrap();
            stdin.write_all(format!("{}\n", answer(n, &seed)).as_bytes()).unwrap();
            seen += 1;
        }
    }
    drop(stdin); // end of input: a flow still waiting for answers stops here
    let mut rest = String::new();
    out.read_to_string(&mut rest).unwrap();
    text.push_str(&rest);
    (c.wait().unwrap().success(), text)
}

#[test]
fn confirming_the_right_words_makes_a_confirmed_wallet_even_with_case_and_spaces() {
    let d = tmp("confirm-ok");
    let w = d.join("w.agcw");
    let (ok, out) = drive_create(w.to_str().unwrap(), |n, seed| format!("  {}  ", seed[n - 1].to_uppercase()), 3);
    assert!(ok, "{out}");
    assert!(w.exists());
    let (ok, out, err) = cli(&["--wallet", w.to_str().unwrap(), "--passphrase-stdin", "list"], "a passphrase\n", false);
    assert!(ok, "{err}");
    assert!(out.contains("No coins yet.") && !out.contains("not confirmed"), "{out}");
}

#[test]
fn a_wrong_word_asks_again_and_creates_nothing() {
    let d = tmp("confirm-bad");
    let w = d.join("w.agcw");
    // answer every prompt wrongly: three prompts, then the retry message and a second round of prompts, then EOF
    let (ok, out) = drive_create(w.to_str().unwrap(), |_, _| "wrongword".into(), 6);
    assert!(out.contains("The backup was not confirmed. Try again with new positions. Nothing was created."), "{out}");
    assert!(out.matches("Enter word ").count() >= 6, "the prompts were asked again: {out}");
    assert!(!ok, "input ended before any confirmation");
    assert!(!w.exists(), "no wallet file may exist before the backup is confirmed or the skip acknowledged");
}

/// Story 18.5: the store's advisory-lock marker (`<wallet>.lock`) is an empty file that stays beside the wallet; it is not a stray temp file.
fn files_without_lock(d: &std::path::Path) -> usize {
    std::fs::read_dir(d).unwrap().filter(|e| !e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".lock")).count()
}
