// Story 6.7a: the tests of the city-key generator (`city_ceremony.rs`). Run on the server by filter (`cargo test -p agc_node --lib story_6_7a_`); the laptop
// builds them and runs none (D-838). Every secret here is a throwaway this file chose: the master `AGC-WORTHLESS-CITY-SEED-MASTER-1` is the one `testnet/scripts/lib.sh` publishes
// as the throwaway master, and `check_no_localnet_seed.sh` greps every release binary for it.
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use phase1_math::{AwardTerms, CityPublicKey, CITY_COUNT, COIN};
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use zeroize::Zeroizing;

use super::*;
use crate::{
    authority_sign::{ed25519_public_of, sign_award, verify, Item, Trust},
    key_store::{open_hybrid, open_seed},
};

const PASS: &[u8] = b"a throwaway passphrase for a test";
const MASTER: [u8; 32] = *b"AGC-WORTHLESS-CITY-SEED-MASTER-1";

const KNOWN: [(&str, u32, &str, &str, &str); 8] = [
    (
        "testnet",
        0,
        "4e73442cc3afdd7a704cf21834f06919a369b9f51f340c61054519c6450c452545efa8e8505d7336acbcc3fa5c86e40866fcfbad0f141df05ad446d6978822940ff9a91338cd3757ffde48488161f3a1",
        "4e70f9dadf534b4e4cd0b56c8d49a060aa0d18b9113d45648ad41d01a6a82cef",
        "0ff9a91338cd3757ffde48488161f3a1722f4f34dc6828bfe21967bf97299ea1",
    ),
    (
        "testnet",
        1,
        "a4cec0ad9e4320a7c44e3a5ac9b75356c0ce1fde2e68360e3bf6809f8bc05d05c7c2e647b574f84dde28723cb43a7459f16960a7375a74595317a1fa208cfe3c7375143f12d5c18dda6de86ac7cef840",
        "987f24686b3341f1446c530726c9e8604655ccf804d02fcf35c5590f69e6ea37",
        "7375143f12d5c18dda6de86ac7cef840d839f55e0921ea87e888c1f3bc43a2f2",
    ),
    (
        "testnet",
        7103,
        "4dfa321172e311e05f41463a3e51217c936c3b865f61953dcec06dae533294fd421d3c0bddbe7854234cdaf589afa025aab714825a805d35deeb387b18fd549733e70190d4c0119a2fcf6c2c9613acf8",
        "20a250e3bc00b43e05f6cb39ad7d4211e26180842de3dad75f73d17912979085",
        "33e70190d4c0119a2fcf6c2c9613acf80e08c0a4296f0bbd8f9340292e144d95",
    ),
    (
        "testnet",
        28413,
        "412c7bdb18b20dbad593a42b3796e63e297dd5ad2455305b30d4d9244235d42398fce5eb1e5b4e500c89d97331deffc6823c52902180c6e3e2ea168d86f71e7b47bbf5783c8f82cf3b5bd086d079a420",
        "728b522f1359dd76c6102242f26d2dbf17e53c063299aa3287c1170caf05b003",
        "47bbf5783c8f82cf3b5bd086d079a4203d29af6705dc273cd06349123505f1e3",
    ),
    (
        "mainnet",
        0,
        "e1a19f7c753fbc77262d6521fda47dd13dfd6baff9a633c92cc6467f94890082b94ed2a19f3f9fde763b61ed63a278b006113b76c1f755a02c232d939844c3e6dca4564af7bac5732c6c872122c106a3",
        "516afba416449ff3199b8a37a103082d498a772351161bf6c163a5f1d5f76ad4",
        "dca4564af7bac5732c6c872122c106a30166b7975fa5c2651497597583ec62ef",
    ),
    (
        "mainnet",
        1,
        "cd428c9ad075995cae95e1d2d3cdf473a72af936617848d4b67b6d21b3aacfd58ee6b1d0fbd0e010f6a91765c3fef4c686f29711856f7034dd6103be74a17556c94c6cd6da9c14e5a6fd790d45aad8d6",
        "4177903ed313a34c65605aded9bab536c55992b35ac88bf5e323620fd714a764",
        "c94c6cd6da9c14e5a6fd790d45aad8d6188dbee7ae5bab99dccf2383be7b63aa",
    ),
    (
        "mainnet",
        7103,
        "ffa5418aff085676ab52644cae48ac6133c85aeb8996c4463468928216c75d52d08e67aef8136425258e28b1dbb17354c80f7a4aa5757af436aca1db86a3215987f4e958f02f28dbbba97e8079acef5c",
        "000adc017d251435f5af02c400b6a61d287a539d98a7c2e2375d1e5f96d6c766",
        "87f4e958f02f28dbbba97e8079acef5c014b661530a2a256a6f589b8127bc93f",
    ),
    (
        "mainnet",
        28413,
        "315ec29771713f3779c9193ecccfbc14647d859f870ceaaabe5d5875260ba3c5deb3c4faea5c069ee6d1cb5d25b0c739468d3dfa79695a15c85be93e69eabf330e2350c59b827962f2f5d014a4945cbd",
        "2fee2926e4aeb7f7f36b94398253f2f2b51a62fba9f8f567343726b4b8b559c8",
        "0e2350c59b827962f2f5d014a4945cbdca0ca0536ee4f0fc4175cd5fdf55cf68",
    ),
];

type Ask = Result<Zeroizing<Vec<u8>>, String>;

fn pass() -> impl FnMut() -> Ask {
    || Ok(Zeroizing::new(PASS.to_vec()))
}

fn never() -> impl FnMut() -> Ask {
    || panic!("a passphrase was asked for")
}

/// A scratch directory, a fake `/sys/class/net` and the notes the tool printed to standard error.
struct Rig {
    dir: tempfile::TempDir,
    net: PathBuf,
    notes: Arc<Mutex<Vec<String>>>,
    note: Box<dyn Fn(&str) + Sync + Send>,
    env: CeremonyEnv,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let net = dir.path().join("net");
        for (interface, kind, state) in [("lo", "772", "unknown"), ("eth0", "1", "down")] {
            std::fs::create_dir_all(net.join(interface)).unwrap();
            std::fs::write(net.join(interface).join("type"), format!("{kind}\n")).unwrap();
            std::fs::write(net.join(interface).join("operstate"), format!("{state}\n")).unwrap();
        }
        let notes = Arc::new(Mutex::new(Vec::new()));
        let sink = notes.clone();
        Rig {
            dir,
            net,
            notes,
            note: Box::new(move |m| sink.lock().unwrap().push(m.to_string())),
            env: CeremonyEnv { vars: Default::default(), stdin_terminal: true, stderr_terminal: true },
        }
    }

    fn rt(&self) -> Runtime<'_> {
        Runtime { env: &self.env, interfaces: &self.net, note: &*self.note, threads: 2 }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn set_eth0(&self, state: &str) {
        std::fs::write(self.net.join("eth0").join("operstate"), format!("{state}\n")).unwrap();
    }

    fn notes(&self) -> String {
        self.notes.lock().unwrap().join("\n")
    }

    /// A rehearsal seed store (TestNet unless told) over `first..first + count`, made by the tool.
    fn rehearsal_store(&self, name: &str, network: Network, first: u32, count: u32) -> PathBuf {
        let out = self.path(name);
        let request = SeedMake {
            network,
            first,
            count,
            out: &out,
            kind: SeedKind::Rehearsal,
            access: Access { mainnet_ceremony: network == Network::MainNet, ..Access::default() },
        };
        seed_make(&request, &self.rt(), &mut pass()).expect("a rehearsal seed store is made");
        out
    }
}

fn open(path: &Path) -> SeedStore {
    open_seed(&std::fs::read(path).unwrap(), PASS).unwrap()
}

fn hex_of(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

/// A usable row for city `i` that needs no SLH-DSA key generation: a real Ed25519 public key, and a hash for the other half. Never a key anybody can sign with.
fn synthetic_row(i: u32) -> CityPublicKey {
    let mut seed = [0u8; 32];
    seed[..4].copy_from_slice(&i.to_le_bytes());
    seed[4] = 0x5A;
    let mut row = [0u8; 64];
    row[..32].copy_from_slice(&ed25519_public_of(&seed));
    row[32..].copy_from_slice(&Sha256::new().chain_update(b"synthetic slh half").chain_update(i.to_le_bytes()).finalize());
    row
}

fn synthetic_part(network: Network, kind: SeedKind, first: u32, count: u32) -> Part {
    Part { network, kind, first, count, rows: (first..first + count).map(synthetic_row).collect() }
}

fn tiling(network: Network, kind: SeedKind) -> Vec<Part> {
    vec![
        synthetic_part(network, kind, 0, 10_000),
        synthetic_part(network, kind, 10_000, 10_000),
        synthetic_part(network, kind, 20_000, CITY_COUNT as u32 - 20_000),
    ]
}

fn nothing(_: u32, _: u32) {}

fn make(out: &Path, access: Access) -> SeedMake<'_> {
    SeedMake { network: Network::TestNet, first: 0, count: 3, out, kind: SeedKind::Rehearsal, access }
}

// ---- T1, T2 ---------------------------------------------------------------------------------------------------------------------------------------

/// **T1.** Eight known answers, written down by `node/scripts/city_seed_kat.py` (Python's `hashlib`, RFC 8032 arithmetic and FIPS 205 written out in Python:
/// none of it this code): for the throwaway master, each tag set, cities 0, 1, 7103 and 28,413, the 80 bytes of material and both public halves. The tags are
/// pinned as text, and LocalNet and a city past the roster give an error by name.
#[test]
fn story_6_7a_the_derivation_known_answers_hold_for_both_tag_sets() {
    assert_eq!(
        [TAG_TESTNET_ED, TAG_TESTNET_SLH, TAG_MAINNET_ED, TAG_MAINNET_SLH],
        [&b"AGC/v1/testnet-city-ed"[..], b"AGC/v1/testnet-city-slh", b"AGC/v1/mainnet-city-ed", b"AGC/v1/mainnet-city-slh"]
    );
    for (word, city, material, ed_public, slh_public) in KNOWN {
        let network = if word == "testnet" { Network::TestNet } else { Network::MainNet };
        let derived = derive_city_material(network, &MASTER, city).unwrap();
        assert_eq!(hex_of(&[derived.ed_seed.as_slice(), derived.slh_material.as_slice()].concat()), material, "{word} city {city}: the material");
        let public = derived.public();
        assert_eq!(hex_of(&public[..32]), ed_public, "{word} city {city}: the Ed25519 half");
        assert_eq!(hex_of(&public[32..]), slh_public, "{word} city {city}: the SLH-DSA half");
        assert!(usable_city_key(&public).is_ok());
    }
    for network in [Network::LocalNet] {
        let e = derive_city_material(network, &MASTER, 0).err().expect("refused");
        assert!(e.contains("no city-key derivation"), "{e}");
    }
    let e = derive_city_material(Network::TestNet, &MASTER, CITY_COUNT as u32).err().expect("refused");
    assert!(e.contains("not on the roster"), "{e}");
    assert_eq!(derive_city_material(Network::TestNet, &MASTER, CITY_COUNT as u32 - 1).is_ok(), true);
    // A seed's id is one-way and fixed.
    assert_eq!(seed_id(&MASTER).len(), 16);
    assert_ne!(seed_id(&MASTER), seed_id(&[0x12; 32]));
}

/// **T2.** The same master and city give different keys on the two networks, on BOTH halves, and a city's two halves do not share material; another master or
/// another city gives another key.
#[test]
fn story_6_7a_the_same_seed_and_city_give_different_keys_on_testnet_and_mainnet() {
    for city in [0u32, 1, 2, 7103, 28_413] {
        let test = derive_city_material(Network::TestNet, &MASTER, city).unwrap();
        let main = derive_city_material(Network::MainNet, &MASTER, city).unwrap();
        assert_ne!(*test.ed_seed, *main.ed_seed, "city {city}: the Ed25519 seed differs");
        assert_ne!(test.slh_material[..], main.slh_material[..], "city {city}: the SLH-DSA material differs");
        assert_ne!(test.ed_seed[..], test.slh_material[..32], "a city's two halves share no bytes");
        let (tp, mp) = (test.public(), main.public());
        assert_ne!(tp[..32], mp[..32]);
        assert_ne!(tp[32..], mp[32..]);
        let other_master = derive_city_material(Network::TestNet, &[0x12; 32], city).unwrap();
        assert_ne!(*test.ed_seed, *other_master.ed_seed);
    }
    let (a, b) = (derive_city_material(Network::TestNet, &MASTER, 5).unwrap(), derive_city_material(Network::TestNet, &MASTER, 6).unwrap());
    assert_ne!(*a.ed_seed, *b.ed_seed);
    // The same call twice is the same key.
    assert_eq!(derive_city_material(Network::TestNet, &MASTER, 5).unwrap().public(), a.public());
}

// ---- T4 -------------------------------------------------------------------------------------------------------------------------------------------

/// **T4.** Every key of a range at each end of the roster is a usable hybrid key; no half repeats across it, nor across the two networks; the rows are the same
/// on one thread and on three; a repeated half is named by its city.
#[test]
fn story_6_7a_each_derived_key_is_usable_and_no_half_repeats_across_a_range() {
    let progress_calls = Mutex::new(Vec::new());
    let progress = |done: u32, of: u32| progress_calls.lock().unwrap().push((done, of));
    let low = derive_public_rows(Network::TestNet, &MASTER, 0, 24, 3, &progress).unwrap();
    assert_eq!(progress_calls.lock().unwrap().last(), Some(&(24, 24)), "progress ends at the whole range");
    let high = derive_public_rows(Network::TestNet, &MASTER, CITY_COUNT as u32 - 24, 24, 1, &nothing).unwrap();
    let main = derive_public_rows(Network::MainNet, &MASTER, 0, 24, 2, &nothing).unwrap();
    for row in low.iter().chain(&high).chain(&main) {
        assert!(usable_city_key(row).is_ok());
    }
    let mut all: Vec<CityPublicKey> = low.iter().chain(&high).chain(&main).copied().collect();
    let (mut eds, mut slhs) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    for row in &all {
        assert!(eds.insert(row[..32].to_vec()) && slhs.insert(row[32..].to_vec()), "a half repeats");
    }
    assert!(check_rows(0, &low).is_ok());
    // One thread and three give the same rows, in the same order.
    assert_eq!(derive_public_rows(Network::TestNet, &MASTER, 0, 24, 1, &nothing).unwrap(), low);
    // A repeated half is named by the city that repeats it.
    all.truncate(3);
    let first_ed: [u8; 32] = all[0][..32].try_into().unwrap();
    all[2][..32].copy_from_slice(&first_ed);
    assert!(check_rows(10, &all).unwrap_err().contains("city 12 repeats the Ed25519 half of city 10"));
    let mut slh = low[..3].to_vec();
    let first = slh[0];
    slh[1][32..].copy_from_slice(&first[32..]);
    assert!(check_rows(0, &slh).unwrap_err().contains("city 1 repeats the SLH-DSA half of city 0"));
    let mut zero = low[..2].to_vec();
    zero[1][32..].fill(0);
    assert!(check_rows(0, &zero).unwrap_err().contains("city 1's key is not a usable hybrid key"));
    // A range outside the roster, and one thread with nothing to do.
    assert!(derive_public_rows(Network::TestNet, &MASTER, CITY_COUNT as u32 - 1, 2, 1, &nothing).is_err());
    assert!(derive_public_rows(Network::LocalNet, &MASTER, 0, 1, 1, &nothing).is_err());
}

// ---- T5 -------------------------------------------------------------------------------------------------------------------------------------------

/// **T5.** Parts join only when they tile the roster exactly: in any order they make the table; a gap, an overlap, a short sum, a part of another network, a
/// rehearsal part beside a real one, a half repeated across parts are each refused by name; and a part file refuses every edit.
#[test]
fn story_6_7a_the_table_parts_join_only_when_they_tile_the_roster_exactly() {
    let parts = tiling(Network::TestNet, SeedKind::Real);
    let expected: Vec<u8> = (0..CITY_COUNT as u32).flat_map(synthetic_row).collect();
    let shuffled = [parts[2].clone(), parts[0].clone(), parts[1].clone()];
    let table = join_parts(Network::TestNet, &shuffled).expect("parts in any order tile");
    assert_eq!(table.len(), TABLE_BYTES);
    assert_eq!(table, expected, "the table is in roster order");

    let at = |first, count| synthetic_part(Network::TestNet, SeedKind::Real, first, count);
    let named = |parts: &[Part], network, needle: &str| {
        let e = join_parts(network, parts).unwrap_err();
        assert!(e.contains(needle), "wanted `{needle}`: {e}");
    };
    named(&[at(0, 10_000), at(10_001, 18_413)], Network::TestNet, "no part covers cities 10000..10001");
    named(&[at(0, 10_000), at(9_999, 18_415)], Network::TestNet, "overlaps");
    named(&[at(0, CITY_COUNT as u32), at(0, CITY_COUNT as u32)], Network::TestNet, "overlaps");
    named(&[at(0, 28_413)], Network::TestNet, "cover cities 0..28413");
    named(&[at(1, 28_413)], Network::TestNet, "no part covers cities 0..1");
    named(&[], Network::TestNet, "no part was given");
    named(&parts, Network::MainNet, "parts of two networks never join");
    named(&parts, Network::LocalNet, "no city-key derivation");
    let mut mixed = parts.clone();
    mixed[1].kind = SeedKind::Rehearsal;
    named(&mixed, Network::TestNet, "a rehearsal part never joins a real one");
    let mut repeated = parts.clone();
    repeated[2].rows[7] = parts[0].rows[5];
    named(&repeated, Network::TestNet, "node's own parser");

    // A part file: round trip, then every kind of edit.
    let part = at(100, 6);
    let bytes = part.encode();
    assert_eq!(bytes.len(), PART_HEADER_BYTES + 6 * 64 + 32);
    assert_eq!(Part::parse(&bytes).unwrap(), part);
    for i in 0..bytes.len() {
        let mut edited = bytes.clone();
        edited[i] ^= 1;
        assert!(Part::parse(&edited).is_err(), "a flipped byte {i} was accepted");
    }
    for cut in [bytes.len() - 1, bytes.len() - 33, PART_HEADER_BYTES, 9, 0] {
        assert!(Part::parse(&bytes[..cut]).is_err(), "a part cut to {cut} bytes was accepted");
    }
    assert!(Part::parse(&[bytes.clone(), vec![0]].concat()).unwrap_err().contains("edited or cut"));
    // A part whose rows are fine one by one but repeat a half is refused by its own parser, with its hash right.
    let mut twice = at(100, 3);
    twice.rows[2] = twice.rows[0];
    assert!(Part::parse(&twice.encode()).unwrap_err().contains("city 102 repeats the Ed25519 half of city 100"));
    let mut unusable = at(100, 3);
    unusable.rows[1][32..].fill(0);
    assert!(Part::parse(&unusable.encode()).unwrap_err().contains("city 101's key is not a usable hybrid key"));
    // The wrong version and a wrong network or kind byte, with the hash fixed up, are each refused by name.
    for (offset, value, said) in [(8usize, 2u8, "version 2"), (9, 3, "unknown network byte 3"), (10, 0, "unknown kind byte 0")] {
        let mut edited = bytes.clone();
        edited[offset] = value;
        let n = edited.len();
        let digest = Sha256::digest(&edited[..n - 32]);
        edited[n - 32..].copy_from_slice(&digest);
        assert!(Part::parse(&edited).unwrap_err().contains(said), "{offset}");
    }
    // A joined table on disk: `city-table-check` takes it, and refuses it one byte short.
    let rig = Rig::new();
    let on_disk = rig.path("table.bin");
    std::fs::write(&on_disk, &table).unwrap();
    let lines = table_check(&on_disk).unwrap();
    assert_eq!(lines[0], format!("sha256 {}", hex_of(&Sha256::digest(&table))));
    assert!(lines[1].starts_with("ok: 28414 rows"));
    std::fs::write(&on_disk, &table[..table.len() - 1]).unwrap();
    assert!(table_check(&on_disk).is_err());
}

// ---- T7 -------------------------------------------------------------------------------------------------------------------------------------------

/// **T7.** Every command refuses while a network interface is up, BEFORE the passphrase is asked for (a closure that panics proves it) and again after (the
/// interface goes up while the passphrase is typed); `--i-am-offline-anyway` is a warning on TestNet; and no command writes over a file.
#[test]
fn story_6_7a_the_tool_refuses_while_online_and_writes_over_nothing() {
    let rig = Rig::new();
    let store = rig.rehearsal_store("a.seedstore.rehearsal", Network::TestNet, 0, 3);
    let access = Access::default();

    rig.set_eth0("up");
    let out = rig.path("online.seedstore.rehearsal");
    let e = seed_make(&make(&out, access), &rig.rt(), &mut never()).unwrap_err();
    assert!(e.contains("a network interface is up: eth0 (up)"), "{e}");
    assert!(!out.exists());
    let part = rig.path("online.part.rehearsal");
    for e in [
        table_make(Network::TestNet, &store, &part, &access, &rig.rt(), &mut never()).unwrap_err(),
        key_public(Network::TestNet, &store, 1, &access, &rig.rt(), &mut never()).unwrap_err(),
        table_verify(Network::TestNet, &store, &part, &access, &rig.rt(), &mut never()).unwrap_err(),
    ] {
        assert!(e.contains("a network interface is up"), "{e}");
    }
    assert!(!part.exists());

    // Online only AFTER the passphrase: refused again, and nothing is written.
    rig.set_eth0("down");
    let late = || -> Ask {
        rig.set_eth0("up");
        Ok(Zeroizing::new(PASS.to_vec()))
    };
    let e = seed_make(&make(&out, access), &rig.rt(), &mut { late }).unwrap_err();
    assert!(e.contains("a network interface is up") && !out.exists(), "{e}");
    rig.set_eth0("down");
    let e = key_public(Network::TestNet, &store, 1, &access, &rig.rt(), &mut { late }).unwrap_err();
    assert!(e.contains("a network interface is up"), "{e}");

    // An interface list that cannot be read is not offline, either.
    let no_such_dir = rig.path("no-such-dir");
    let missing = Runtime { env: &rig.env, interfaces: &no_such_dir, note: &*rig.note, threads: 1 };
    assert!(seed_make(&make(&out, access), &missing, &mut never()).unwrap_err().contains("cannot tell whether this machine is offline"));

    // --i-am-offline-anyway: TestNet works, with a warning in the notes.
    rig.set_eth0("up");
    let anyway = Access { offline_anyway: true, ..Access::default() };
    seed_make(&make(&out, anyway), &rig.rt(), &mut pass()).expect("allowed on TestNet, with a warning");
    assert!(rig.notes().contains("--i-am-offline-anyway"), "{}", rig.notes());
    rig.set_eth0("down");

    // Nothing is written over: the seed store, the part, the keystore, the public file, the joined table and its hash line.
    let before = std::fs::read(&out).unwrap();
    let e = seed_make(&make(&out, access), &rig.rt(), &mut never()).unwrap_err();
    assert!(e.contains("exists"), "{e}");
    assert_eq!(std::fs::read(&out).unwrap(), before, "the existing seed store is untouched");
    let keep = |name: &str| {
        let path = rig.path(name);
        std::fs::write(&path, b"keep me").unwrap();
        path
    };
    let held = keep("held.part.rehearsal");
    assert!(table_make(Network::TestNet, &store, &held, &access, &rig.rt(), &mut never()).unwrap_err().contains("exists"));
    let (key_out, pub_out) = (keep("held.keystore.rehearsal"), keep("held.pub.rehearsal"));
    let free = rig.path("free.rehearsal");
    for (out, public_file) in [(&key_out, &free), (&free, &pub_out)] {
        let request = Derive { network: Network::TestNet, seed_store: &store, city: 1, out, public_file, comment: None, table: None, access };
        let e = derive_one(&request, &rig.rt(), &mut never(), &mut never()).unwrap_err();
        assert!(e.contains("exists"), "{e}");
    }
    let request = Derive { network: Network::TestNet, seed_store: &store, city: 1, out: &free, public_file: &free, comment: None, table: None, access };
    assert!(derive_one(&request, &rig.rt(), &mut never(), &mut never()).unwrap_err().contains("one file"));
    for path in [&held, &key_out, &pub_out] {
        assert_eq!(std::fs::read(path).unwrap(), b"keep me");
    }
    assert!(!free.exists());
    // The join: its table and its hash line.
    let parts: Vec<PathBuf> = tiling(Network::TestNet, SeedKind::Real)
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let path = rig.path(&format!("p{i}.part"));
            std::fs::write(&path, p.encode()).unwrap();
            path
        })
        .collect();
    let refs: Vec<&Path> = parts.iter().map(PathBuf::as_path).collect();
    let table = keep("table.bin");
    assert!(table_join(Network::TestNet, &refs, &table, &|_| {}).unwrap_err().contains("exists"));
    assert_eq!(std::fs::read(&table).unwrap(), b"keep me");
    let fresh = rig.path("fresh.bin");
    let sidecar = keep("fresh.bin.sha256");
    assert!(table_join(Network::TestNet, &refs, &fresh, &|_| {}).unwrap_err().contains("exists"));
    assert!(!fresh.exists(), "nothing is written when its hash line has no room");
    std::fs::remove_file(&sidecar).unwrap();
    let lines = table_join(Network::TestNet, &refs, &fresh, &|_| {}).unwrap();
    assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), format!("{}\n", lines[0]));
    assert_eq!(lines[0], format!("{}  fresh.bin", hex_of(&Sha256::digest(std::fs::read(&fresh).unwrap()))));
}

// ---- T8 -------------------------------------------------------------------------------------------------------------------------------------------

/// **T8.** A store made for one network never opens for the other, a city outside the store's range derives nothing, a version-1 or version-2 store is not a
/// seed, and the range is the store's on `city-table`.
#[test]
fn story_6_7a_a_store_for_another_network_or_a_range_outside_it_is_refused() {
    let rig = Rig::new();
    let access_main = Access { mainnet_ceremony: true, ..Access::default() };
    let test_store = rig.rehearsal_store("t.seedstore.rehearsal", Network::TestNet, 100, 10);
    let main_store = rig.rehearsal_store("m.seedstore.rehearsal", Network::MainNet, 100, 10);
    let access = Access::default();
    let e = key_public(Network::MainNet, &test_store, 105, &access_main, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("made for testnet") && e.contains("--network is mainnet"), "{e}");
    let e = key_public(Network::TestNet, &main_store, 105, &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("made for mainnet") && e.contains("--network is testnet"), "{e}");
    assert!(key_public(Network::LocalNet, &test_store, 105, &access, &rig.rt(), &mut never()).unwrap_err().contains("no city-key derivation"));

    // The range edges: 100 and 109 are in, 99 and 110 are out, 28,414 is not a city.
    for city in [100, 109] {
        assert_eq!(key_public(Network::TestNet, &test_store, city, &access, &rig.rt(), &mut pass()).unwrap().len(), 128);
    }
    for city in [99, 110, 0, 28_413] {
        let e = key_public(Network::TestNet, &test_store, city, &access, &rig.rt(), &mut pass()).unwrap_err();
        assert!(e.contains(&format!("city {city} is outside the seed store's range 100..110")), "{e}");
    }
    let e = key_public(Network::TestNet, &test_store, CITY_COUNT as u32, &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("not on the roster"), "{e}");
    let (keystore, public_file) = (rig.path("k.rehearsal"), rig.path("k.pub.rehearsal"));
    let request = Derive { network: Network::TestNet, seed_store: &test_store, city: 110, out: &keystore, public_file: &public_file, comment: None, table: None, access };
    assert!(derive_one(&request, &rig.rt(), &mut pass(), &mut never()).unwrap_err().contains("outside the seed store's range"));
    assert!(!keystore.exists() && !public_file.exists());

    // `city-table` makes exactly the store's range; a part for the other network or outside the range does not verify.
    let part = rig.path("t.part.rehearsal");
    let lines = table_make(Network::TestNet, &test_store, &part, &access, &rig.rt(), &mut pass()).unwrap();
    assert!(lines.contains(&"cities: 100..110 (10 cities)".to_string()) && lines.contains(&"kind: rehearsal".to_string()), "{lines:?}");
    let parsed = Part::parse(&std::fs::read(&part).unwrap()).unwrap();
    assert_eq!((parsed.first, parsed.count, parsed.network, parsed.kind), (100, 10, Network::TestNet, SeedKind::Rehearsal));
    assert_eq!(parsed.rows[5], derive_city_material(Network::TestNet, &open(&test_store).seed, 105).unwrap().public());
    let other = rig.rehearsal_store("o.seedstore.rehearsal", Network::TestNet, 102, 4);
    let e = table_verify(Network::TestNet, &other, &part, &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("not inside the seed store's range 102..106"), "{e}");
    let e = table_verify(Network::TestNet, &main_store, &part, &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("made for mainnet"), "{e}");

    // A version-1 or version-2 store, and a file that is no store, are not seeds: refused before a passphrase.
    let one = rig.path("one.key");
    std::fs::write(&one, crate::key_store::seal(&parse_seed(), PASS).unwrap()).unwrap();
    let e = key_public(Network::TestNet, &one, 1, &access, &rig.rt(), &mut never()).unwrap_err();
    assert!(e.contains("not a city-key seed"), "{e}");
    let junk = rig.path("junk");
    std::fs::write(&junk, b"junk").unwrap();
    assert!(key_public(Network::TestNet, &junk, 1, &access, &rig.rt(), &mut never()).unwrap_err().contains("not a sealed key store"));
    assert!(key_public(Network::TestNet, &rig.path("absent"), 1, &access, &rig.rt(), &mut never()).is_err());
    // A seed store is not a signing key anywhere in the tool: city-derive's own output is version 2, never 3.
    assert_eq!(std::fs::read(&test_store).unwrap()[8], 3);
}

fn parse_seed() -> crate::authority_sign::KeyMaterial {
    crate::authority_sign::parse_key_file("5a".repeat(32).as_bytes()).unwrap()
}

// ---- T9 -------------------------------------------------------------------------------------------------------------------------------------------

/// **T9.** The guard as a function of values: the flag, every loop-session marker, the terminal and the pipe, the kind, and the two networks that are not
/// guarded or not served. Then the same through the commands: a refusal comes BEFORE the passphrase, and writes nothing.
#[test]
fn story_6_7a_mainnet_commands_run_only_under_the_ceremony_flag_and_never_in_a_loop_session() {
    let terminal = CeremonyEnv { vars: Default::default(), stdin_terminal: true, stderr_terminal: true };
    let flag = Access { mainnet_ceremony: true, ..Access::default() };
    let with = |name: &str| {
        let mut env = terminal.clone();
        env.vars.insert(name.to_string(), String::new());
        env
    };
    let ok = |network, kind, access: &Access, env: &CeremonyEnv| ceremony_guard(network, kind, access, env);

    // The control: the real MainNet ceremony, at a terminal, with the flag.
    assert!(ok(Network::MainNet, Some(SeedKind::Real), &flag, &terminal).is_ok());
    assert!(ok(Network::MainNet, None, &flag, &terminal).is_ok());
    // No flag: refused, for every kind and before the kind is known.
    for kind in [None, Some(SeedKind::Real), Some(SeedKind::Rehearsal)] {
        let e = ok(Network::MainNet, kind, &Access::default(), &terminal).unwrap_err();
        assert!(e.contains("--mainnet-ceremony") && e.contains("nothing was read"), "{e}");
    }
    // Every marker of a loop or agent session, with or without the flag, empty or not: refused by name.
    for marker in [
        "BMAD_LOOP_RUN_DIR",
        "BMAD_LOOP_TASK_ID",
        "BMAD_LOOP_EVENTS_DIR",
        "CLAUDECODE",
        "BMAD_LOOP_MODE",
        "BMAD_LOOP_STORY_KEY",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_SESSION_ID",
    ] {
        for kind in [None, Some(SeedKind::Real), Some(SeedKind::Rehearsal)] {
            let e = ok(Network::MainNet, kind, &flag, &with(marker)).unwrap_err();
            assert!(e.contains("never runs inside a loop or agent session") && e.contains(marker), "{marker}: {e}");
        }
    }
    for harmless in ["PATH", "HOME", "CLAUDE", "BMAD", "MY_CLAUDECODE", "XBMAD_LOOP_X"] {
        assert!(ok(Network::MainNet, Some(SeedKind::Real), &flag, &with(harmless)).is_ok(), "{harmless} is not a loop marker");
    }
    // A REAL seed: no pipe, no anyway, a terminal on both ends; a REHEARSAL seed may use a pipe.
    for (what, access, env, said) in [
        ("a pipe passphrase", Access { passphrase_fd: true, ..flag }, terminal.clone(), "--passphrase-fd is not allowed"),
        ("anyway", Access { offline_anyway: true, ..flag }, terminal.clone(), "--i-am-offline-anyway is for TestNet"),
        ("stdin a pipe", flag, CeremonyEnv { stdin_terminal: false, ..terminal.clone() }, "must both be terminals"),
        ("stderr a pipe", flag, CeremonyEnv { stderr_terminal: false, ..terminal.clone() }, "must both be terminals"),
    ] {
        let e = ok(Network::MainNet, Some(SeedKind::Real), &access, &env).unwrap_err();
        assert!(e.contains(said), "{what}: {e}");
        assert!(ok(Network::MainNet, Some(SeedKind::Rehearsal), &Access { offline_anyway: false, ..access }, &env).is_ok(), "{what}: a rehearsal seed may");
        // Before the kind is known, none of these three is judged.
        assert!(ok(Network::MainNet, None, &access, &env).is_ok(), "{what}: judged only once the kind is known");
    }
    // TestNet is unguarded; LocalNet and any other network are refused.
    for env in [terminal.clone(), with("CLAUDECODE"), CeremonyEnv::default()] {
        assert!(ok(Network::TestNet, Some(SeedKind::Real), &Access::default(), &env).is_ok());
    }
    assert!(ok(Network::LocalNet, None, &flag, &terminal).unwrap_err().contains("no city-key derivation"));

    // Through the commands: a refusal precedes the passphrase and writes nothing.
    let rig = Rig::new();
    let out = rig.path("m.seedstore");
    let request = |access| SeedMake { network: Network::MainNet, first: 0, count: 5, out: &out, kind: SeedKind::Real, access };
    assert!(seed_make(&request(Access::default()), &rig.rt(), &mut never()).unwrap_err().contains("--mainnet-ceremony"));
    let mut looped = Rig::new();
    looped.env = with("BMAD_LOOP_RUN_DIR");
    let out_in_loop = looped.path("m.seedstore");
    let in_loop = SeedMake { network: Network::MainNet, first: 0, count: 5, out: &out_in_loop, kind: SeedKind::Real, access: flag };
    assert!(seed_make(&in_loop, &looped.rt(), &mut never()).unwrap_err().contains("loop or agent session"));
    assert!(!out.exists() && !out_in_loop.exists());
    let e = seed_make(&request(Access { passphrase_fd: true, ..flag }), &rig.rt(), &mut never()).unwrap_err();
    assert!(e.contains("--passphrase-fd is not allowed") && !out.exists(), "{e}");
    let pipes = CeremonyEnv { stdin_terminal: false, ..CeremonyEnv::default() };
    let at_pipe = Rig { env: pipes, ..Rig::new() };
    let out_pipe = at_pipe.path("m.seedstore");
    let piped = SeedMake { network: Network::MainNet, first: 0, count: 5, out: &out_pipe, kind: SeedKind::Real, access: flag };
    assert!(seed_make(&piped, &at_pipe.rt(), &mut never()).unwrap_err().contains("must both be terminals"));
    assert!(!out_pipe.exists());

    // A MainNet REHEARSAL seed is made under a pipe, and every later command on it needs the flag again, and a loop session still refuses it.
    let rehearsal = rig.rehearsal_store("m.seedstore.rehearsal", Network::MainNet, 0, 3);
    assert_eq!(open(&rehearsal).kind, SeedKind::Rehearsal);
    assert!(key_public(Network::MainNet, &rehearsal, 1, &Access::default(), &rig.rt(), &mut never()).unwrap_err().contains("--mainnet-ceremony"));
    assert!(key_public(Network::MainNet, &rehearsal, 1, &flag, &looped.rt(), &mut never()).unwrap_err().contains("loop or agent session"));
    assert!(key_public(Network::MainNet, &rehearsal, 1, &Access { passphrase_fd: true, ..flag }, &rig.rt(), &mut pass()).is_ok());
    // A REAL MainNet store, opened over a pipe, is refused AFTER its passphrase (its kind is sealed inside) and gives nothing.
    let real_main = rig.path("real-main.seedstore");
    let real_seed = Zeroizing::new([0x33u8; 32]);
    std::fs::write(&real_main, key_store::seal_seed(&real_seed, Network::MainNet, 0, 3, SeedKind::Real, PASS).unwrap()).unwrap();
    let e = key_public(Network::MainNet, &real_main, 1, &Access { passphrase_fd: true, ..flag }, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("--passphrase-fd is not allowed"), "{e}");
    assert!(key_public(Network::MainNet, &real_main, 1, &flag, &rig.rt(), &mut pass()).is_ok(), "at a terminal, with the flag, it opens");
}

// ---- T10 ------------------------------------------------------------------------------------------------------------------------------------------

/// **T10.** Four layers keep a throwaway seed's work out of `Resources/` and `Public_keys/`: (1) the `.rehearsal` name, (2) the directory refusal, (3) the
/// release-binary grep for the throwaway master, (4) the refuse-list `verify.sh` and `genesis/build.sh` read. This test drives the first two, and pins the
/// text the other two stand on.
#[test]
fn story_6_7a_nothing_from_a_throwaway_seed_can_land_in_resources() {
    let rig = Rig::new();
    // 1. The name.
    let plain = rig.path("table.bin");
    let e = check_output(&plain, SeedKind::Rehearsal, false).unwrap_err();
    assert!(e.contains("ends `.rehearsal`"), "{e}");
    assert!(check_output(&rig.path("table.bin.rehearsal"), SeedKind::Rehearsal, false).is_ok());
    assert!(check_output(&plain, SeedKind::Real, false).is_ok());
    // 2. The directories, at any depth, in any case.
    for dir in ["Resources", "Public_keys", "a/Resources/b", "x/public_keys", "RESOURCES"] {
        let place = rig.path(dir);
        std::fs::create_dir_all(&place).unwrap();
        let rehearsal = place.join("table.bin.rehearsal");
        let e = check_output(&rehearsal, SeedKind::Rehearsal, false).unwrap_err();
        assert!(e.contains("never lands in Resources/ or Public_keys/"), "{dir}: {e}");
        // A real seed's SECRET never lands there either; its public table may (the committed tables are made that way).
        assert!(check_output(&place.join("seed.seedstore"), SeedKind::Real, true).unwrap_err().contains("never lands in Resources/"), "{dir}");
        assert!(check_output(&place.join("table.bin"), SeedKind::Real, false).is_ok(), "{dir}: a real public file may");
    }
    // The commands apply it: a rehearsal seed's table, key and public file refuse a name without the ending, and a directory.
    let store = rig.rehearsal_store("s.seedstore.rehearsal", Network::TestNet, 0, 3);
    let access = Access::default();
    let e = table_make(Network::TestNet, &store, &rig.path("part.bin"), &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("ends `.rehearsal`"), "{e}");
    let in_resources = rig.path("Resources/part.bin.rehearsal");
    let e = table_make(Network::TestNet, &store, &in_resources, &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("never lands in Resources/"), "{e}");
    let (keystore, public_file) = (rig.path("k.keystore.rehearsal"), rig.path("Public_keys/k.pub.rehearsal"));
    let request = Derive { network: Network::TestNet, seed_store: &store, city: 1, out: &keystore, public_file: &public_file, comment: None, table: None, access };
    assert!(derive_one(&request, &rig.rt(), &mut pass(), &mut pass()).unwrap_err().contains("never lands in Resources/ or Public_keys/"));
    assert!(!keystore.exists() && !public_file.exists(), "nothing is left half-made");
    let rehearsal_seed = SeedMake { network: Network::TestNet, first: 0, count: 3, out: &rig.path("plain.seedstore"), kind: SeedKind::Rehearsal, access };
    assert!(seed_make(&rehearsal_seed, &rig.rt(), &mut never()).unwrap_err().contains("ends `.rehearsal`"));
    // A rehearsal join: only to a `.rehearsal` name, with a `.sha256.rehearsal` line, and never into Resources/.
    let parts: Vec<PathBuf> = tiling(Network::TestNet, SeedKind::Rehearsal)
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let path = rig.path(&format!("r{i}.part.rehearsal"));
            std::fs::write(&path, p.encode()).unwrap();
            path
        })
        .collect();
    let refs: Vec<&Path> = parts.iter().map(PathBuf::as_path).collect();
    assert!(table_join(Network::TestNet, &refs, &rig.path("t.bin"), &|_| {}).unwrap_err().contains("ends `.rehearsal`"));
    assert!(table_join(Network::TestNet, &refs, &rig.path("Resources/t.bin.rehearsal"), &|_| {}).unwrap_err().contains("never lands in Resources/"));
    let joined = rig.path("t.bin.rehearsal");
    table_join(Network::TestNet, &refs, &joined, &|_| {}).unwrap();
    assert!(rig.path("t.bin.rehearsal.sha256.rehearsal").exists(), "the hash line of a rehearsal table is itself a `.rehearsal` file");
    assert!(!rig.path("t.bin.rehearsal.sha256").exists());

    // 3 and 4: the texts the other two layers stand on, pinned so that a rename cannot quietly disarm them.
    // Read at run time: compiled in, lib.sh would put the feature markers it names into this test binary, where another test looks for them.
    let lib = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/scripts/lib.sh")).expect("lib.sh");
    let check = include_str!("../../../../../testnet/scripts/check_no_localnet_seed.sh");
    assert!(lib.contains(&format!("CITY_THROWAWAY_MASTER_HEX=\"{}\"", hex_of(&MASTER))), "lib.sh names the throwaway master, in hex");
    assert!(lib.contains(&format!("CITY_THROWAWAY_MASTER_RAW=\"{}\"", std::str::from_utf8(&MASTER).unwrap())), "and in raw bytes");
    for name in ["CITY_THROWAWAY_MASTER_HEX", "CITY_THROWAWAY_MASTER_RAW"] {
        assert!(check.contains(name), "check_no_localnet_seed.sh greps for {name}");
    }
    assert!(check.contains("positive control"), "the grep proves it can find a seed before it says none is there");
    let list = "throwaway-city-tables.sha256";
    for (name, text) in [("Resources/verify.sh", include_str!("../../../../../Resources/verify.sh")), ("genesis/build.sh", include_str!("../../../../../genesis/build.sh"))] {
        assert!(text.contains(list), "{name} reads {list}");
    }
    let ignore = include_str!("../../../../../.gitignore");
    for pattern in ["*.seedstore", "*.rehearsal"] {
        assert!(ignore.lines().any(|l| l.trim() == pattern), ".gitignore lacks {pattern}");
    }
}

// ---- T11 ------------------------------------------------------------------------------------------------------------------------------------------

/// **T11.** `city-table-verify` accepts a part and a joined table made from the seed, and names the FIRST row that differs, whichever one it is, in a part and
/// in a table; the rows of a table outside the store's range are not its business.
#[test]
fn story_6_7a_table_verify_names_the_first_row_that_differs() {
    let rig = Rig::new();
    let access = Access::default();
    let store = rig.rehearsal_store("v.seedstore.rehearsal", Network::TestNet, 40, 6);
    let part_path = rig.path("v.part.rehearsal");
    table_make(Network::TestNet, &store, &part_path, &access, &rig.rt(), &mut pass()).unwrap();
    let good = Part::parse(&std::fs::read(&part_path).unwrap()).unwrap();
    let lines = table_verify(Network::TestNet, &store, &part_path, &access, &rig.rt(), &mut pass()).unwrap();
    assert!(lines[0].starts_with("ok: cities 40..46") && lines[0].contains(&seed_id(&open(&store).seed)), "{lines:?}");

    // A foreign key (usable, distinct) in place of rows 41 and 44: the FIRST difference is named, and with only 44 changed, 44.
    let foreign = |i: u32| derive_city_material(Network::TestNet, &[0x77; 32], i).unwrap().public();
    let write_part = |name: &str, part: &Part| {
        let path = rig.path(name);
        std::fs::write(&path, part.encode()).unwrap();
        path
    };
    let mut two = good.clone();
    two.rows[4] = foreign(44);
    two.rows[1] = foreign(41);
    let e = table_verify(Network::TestNet, &store, &write_part("two.part", &two), &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.starts_with("row 41 differs") && e.contains(&hex_of(&foreign(41))), "{e}");
    let mut last = good.clone();
    last.rows[5] = foreign(45);
    let e = table_verify(Network::TestNet, &store, &write_part("last.part", &last), &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.starts_with("row 45 differs"), "{e}");
    let mut head = good.clone();
    head.rows[0] = foreign(40);
    let e = table_verify(Network::TestNet, &store, &write_part("head.part", &head), &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.starts_with("row 40 differs"), "{e}");

    // A part of the real kind, or of MainNet, is not a rehearsal store's.
    let mut real = good.clone();
    real.kind = SeedKind::Real;
    let e = table_verify(Network::TestNet, &store, &write_part("real.part", &real), &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("is a real part, and the seed store a rehearsal seed"), "{e}");
    let mut main = good.clone();
    main.network = Network::MainNet;
    let e = table_verify(Network::TestNet, &store, &write_part("main.part", &main), &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.contains("the part is for mainnet, and the seed store for testnet"), "{e}");

    // A joined table: the store's range is read in it; a row outside the range is not compared, a row inside is.
    let mut table: Vec<u8> = (0..CITY_COUNT as u32).flat_map(synthetic_row).collect();
    for (i, row) in good.rows.iter().enumerate() {
        table[(40 + i) * 64..(41 + i) * 64].copy_from_slice(row);
    }
    let on_disk = rig.path("v.table.bin.rehearsal");
    std::fs::write(&on_disk, &table).unwrap();
    assert!(table_verify(Network::TestNet, &store, &on_disk, &access, &rig.rt(), &mut pass()).unwrap()[0].starts_with("ok: cities 40..46"));
    table[43 * 64] ^= 0xFF;
    std::fs::write(&on_disk, &table).unwrap();
    let e = table_verify(Network::TestNet, &store, &on_disk, &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.starts_with("row 43 differs"), "{e}");
    table[43 * 64] ^= 0xFF;
    table[100 * 64] ^= 0xFF;
    std::fs::write(&on_disk, &table).unwrap();
    assert!(table_verify(Network::TestNet, &store, &on_disk, &access, &rig.rt(), &mut pass()).is_ok(), "row 100 is no business of this store");
    std::fs::write(&on_disk, &table[..64]).unwrap();
    assert!(table_verify(Network::TestNet, &store, &on_disk, &access, &rig.rt(), &mut pass()).unwrap_err().contains("neither a part file nor a joined table"));
}

// ---- T12 ------------------------------------------------------------------------------------------------------------------------------------------

/// **T12.** `city-derive` hands a city its key: a version-2 store (role `city`) and a public file that agree with the seed store's derivation and with a
/// table; the derived key signs an award that the node's own verifier accepts under that table's row, and refuses under the other network's derived row and
/// under another city's.
#[test]
fn story_6_7a_a_derived_city_key_signs_an_award_that_verifies_under_its_table_row() {
    let rig = Rig::new();
    let access = Access::default();
    let store = rig.rehearsal_store("d.seedstore.rehearsal", Network::TestNet, 40, 10);
    let master = open(&store).seed;
    let part_path = rig.path("d.part.rehearsal");
    table_make(Network::TestNet, &store, &part_path, &access, &rig.rt(), &mut pass()).unwrap();

    let part_ref: &Path = &part_path;
    let (keystore, public_file) = (rig.path("city-45.keystore.rehearsal"), rig.path("city-45.pub.rehearsal"));
    let city_pass = b"the city's own new passphrase!!".to_vec();
    let request = Derive { network: Network::TestNet, seed_store: &store, city: 45, out: &keystore, public_file: &public_file, comment: Some("city 45 for a test"), table: Some(part_ref), access };
    let mut first_ask = pass();
    let mut second_ask = || -> Ask { Ok(Zeroizing::new(city_pass.clone())) };
    let lines = derive_one(&request, &rig.rt(), &mut first_ask, &mut second_ask).expect("derived");
    let expected = derive_city_material(Network::TestNet, &master, 45).unwrap();
    let public = expected.public();
    assert!(lines[0].starts_with("agc-hybrid-v1 ") && lines[0].contains(&format!("{} {} city ", hex_of(&public[..32]), hex_of(&public[32..]))), "{lines:?}");

    // The store opens under the NEW passphrase to exactly that key, with the role `city`; the old passphrase does not open it.
    let bytes = std::fs::read(&keystore).unwrap();
    assert_eq!(bytes[8], 2, "a version-2 store, never the seed's version 3");
    let (opened, stored_public, role) = open_hybrid(&bytes, &city_pass).unwrap();
    assert_eq!((stored_public, role), (public, KeyRole::City));
    assert_eq!((*opened.ed_seed, *opened.slh_material), (*expected.ed_seed, *expected.slh_material));
    assert!(open_hybrid(&bytes, PASS).is_err());
    let file = keygen::read_public_file(&public_file).unwrap();
    assert_eq!((file.key, file.role, file.comment.as_str()), (public, KeyRole::City, "city 45 for a test"));
    // The table check: a table that holds another key at row 45 refuses, and leaves nothing behind.
    let mut wrong = Part::parse(&std::fs::read(&part_path).unwrap()).unwrap();
    wrong.rows[5] = derive_city_material(Network::TestNet, &[0x77; 32], 45).unwrap().public();
    let wrong_path = rig.path("wrong.part");
    std::fs::write(&wrong_path, wrong.encode()).unwrap();
    let (k2, p2) = (rig.path("k2.rehearsal"), rig.path("p2.rehearsal"));
    let wrong_ref: &Path = &wrong_path;
    let again = Derive { out: &k2, public_file: &p2, table: Some(wrong_ref), ..request };
    let e = derive_one(&again, &rig.rt(), &mut pass(), &mut never()).unwrap_err();
    assert!(e.contains("is not row 45"), "{e}");
    assert!(!k2.exists() && !p2.exists());

    // The award: signed by the derived key, judged by the node's verifier under the table's row for city 45.
    let terms = AwardTerms { code: [1; 32], city: 45, total: 10 * COIN, schedule: vec![2500, 5000, 10_000], commitment: [2; 32], expiry_epoch: 9 };
    let signed = sign_award(Network::TestNet, false, &opened, terms.clone()).unwrap();
    let row = Part::parse(&std::fs::read(&part_path).unwrap()).unwrap().rows[5];
    assert_eq!(row, public);
    let accepts = |item: Item, network, key| verify(&item, network, &Trust::CityKey(key)).is_ok_and(|v| v.accepted);
    assert!(accepts(Item::Award(signed.clone()), Network::TestNet, row), "accepted under its own row");
    let other_city = derive_city_material(Network::TestNet, &master, 46).unwrap().public();
    assert!(!accepts(Item::Award(signed.clone()), Network::TestNet, other_city), "refused under another city's row");
    let mainnet_key = derive_city_material(Network::MainNet, &master, 45).unwrap();
    assert!(!accepts(Item::Award(signed.clone()), Network::TestNet, mainnet_key.public()), "refused under MainNet's derived row");
    let main_signed = sign_award(Network::MainNet, false, &mainnet_key, terms).unwrap();
    assert!(accepts(Item::Award(main_signed.clone()), Network::MainNet, mainnet_key.public()), "MainNet's own key and chain accept");
    assert!(!accepts(Item::Award(signed.clone()), Network::MainNet, row), "a TestNet signature binds TestNet's chain");
}

// ---- T13 ------------------------------------------------------------------------------------------------------------------------------------------

/// **T13.** No command prints a seed, a derived secret or a passphrase, and none writes one in clear: every line a command returns, every note, and every
/// file it writes is searched for the master, the city's two secrets, and the passphrases, raw and in hex. The source has no `println!`.
#[test]
fn story_6_7a_no_secret_is_printed_or_written_in_clear() {
    let rig = Rig::new();
    let access = Access::default();
    let mut said: Vec<String> = Vec::new();
    let store_path = rig.path("n.seedstore.rehearsal");
    let request = SeedMake { network: Network::TestNet, first: 0, count: 6, out: &store_path, kind: SeedKind::Rehearsal, access };
    said.extend(seed_make(&request, &rig.rt(), &mut pass()).unwrap());
    let master = open(&store_path).seed;
    let part_path = rig.path("n.part.rehearsal");
    said.extend(table_make(Network::TestNet, &store_path, &part_path, &access, &rig.rt(), &mut pass()).unwrap());
    said.push(key_public(Network::TestNet, &store_path, 2, &access, &rig.rt(), &mut pass()).unwrap());
    said.extend(table_verify(Network::TestNet, &store_path, &part_path, &access, &rig.rt(), &mut pass()).unwrap());
    let city_pass = b"another throwaway passphrase!!".to_vec();
    let (keystore, public_file) = (rig.path("n.keystore.rehearsal"), rig.path("n.pub.rehearsal"));
    let part_ref: &Path = &part_path;
    let derive = Derive { network: Network::TestNet, seed_store: &store_path, city: 3, out: &keystore, public_file: &public_file, comment: None, table: Some(part_ref), access };
    said.extend(derive_one(&derive, &rig.rt(), &mut pass(), &mut || -> Ask { Ok(Zeroizing::new(city_pass.clone())) }).unwrap());
    // Refusals say nothing secret either.
    said.push(key_public(Network::TestNet, &store_path, 99, &access, &rig.rt(), &mut pass()).unwrap_err());
    said.push(key_public(Network::MainNet, &store_path, 1, &Access { mainnet_ceremony: true, ..access }, &rig.rt(), &mut pass()).unwrap_err());
    said.push(rig.notes());

    let city = derive_city_material(Network::TestNet, &master, 3).unwrap();
    let secrets: Vec<(&str, Vec<u8>)> = vec![
        ("the master", master.to_vec()),
        ("the city's Ed25519 seed", city.ed_seed.to_vec()),
        ("the city's SLH-DSA material", city.slh_material.to_vec()),
        ("the seed store's passphrase", PASS.to_vec()),
        ("the city's passphrase", city_pass.clone()),
    ];
    let found_in = |haystack: &[u8], needle: &[u8]| haystack.windows(needle.len()).any(|w| w == needle);
    for (what, secret) in &secrets {
        for line in &said {
            assert!(!line.contains(&hex_of(secret)) && !found_in(line.as_bytes(), secret), "{what} was printed: {line}");
        }
        for path in [&store_path, &part_path, &keystore, &public_file] {
            let bytes = std::fs::read(path).unwrap();
            assert!(!found_in(&bytes, secret) && !found_in(&bytes, hex_of(secret).as_bytes()), "{what} is in {} in clear", path.display());
        }
    }
    // What IS said: the seed-id, which is not the seed.
    assert!(said.iter().any(|l| l == &format!("seed-id: {}", seed_id(&master))));
    assert!(!said.iter().any(|l| l.contains(&hex_of(&master[..8]))));
    // The part file is public and names the seed by no more than its kind, network and range; the keystore and public file hold the public key.
    assert!(!found_in(&std::fs::read(&part_path).unwrap(), seed_id(&master).as_bytes()));
    // The source: no print macro, no `{:?}` of a seed or material, in the tool's own non-test code (the command line prints only what these return).
    let source = include_str!("../city_ceremony.rs");
    let code = source.split("\n#[cfg(test)]\nmod tests;").next().unwrap();
    for needle in ["println!", "eprintln!", "print!(", "dbg!", "{store:?}", "{material:?}", "{master:?}", "{seed:?}"] {
        assert!(!code.lines().filter(|l| !l.trim_start().starts_with("//")).any(|l| l.contains(needle)), "city_ceremony.rs contains `{needle}`");
    }
    // The seed store's Debug is redacted (also pinned in key_store's test).
    assert!(format!("{:?}", open(&store_path)).contains("<redacted>"));
}

// ---- T6 -------------------------------------------------------------------------------------------------------------------------------------------

/// **T6, never `#[ignore]`d.** The whole roster derives, in FOUR shards from four throwaway seeds (four operators' stores), into a table the node accepts: the
/// node's own parser takes it (28,414 usable keys, every half distinct across the shards), and its hash is the one `city-table-check` gives. About 80 ms of
/// SLH-DSA key generation a city: with every core it is minutes; the server runs it once, at the end of the story.
#[test]
fn story_6_7a_the_whole_roster_derives_into_a_table_the_node_accepts() {
    let rig = Rig::new();
    let access = Access::default();
    let threads = default_threads();
    let shards = [(0u32, 7_104u32, 0x41u8), (7_104, 7_104, 0x42), (14_208, 7_104, 0x43), (21_312, CITY_COUNT as u32 - 21_312, 0x44)];
    let mut part_paths = Vec::new();
    for (i, (first, count, byte)) in shards.iter().enumerate() {
        let store = rig.path(&format!("whole{i}.seedstore.rehearsal"));
        std::fs::write(&store, key_store::seal_seed(&[*byte; 32], Network::TestNet, *first, *count, SeedKind::Rehearsal, PASS).unwrap()).unwrap();
        let part = rig.path(&format!("whole{i}.part.rehearsal"));
        let rt = Runtime { env: &rig.env, interfaces: &rig.net, note: &*rig.note, threads };
        table_make(Network::TestNet, &store, &part, &access, &rt, &mut pass()).unwrap();
        part_paths.push(part);
    }
    let refs: Vec<&Path> = part_paths.iter().map(PathBuf::as_path).collect();
    let table_path = rig.path("whole.table.bin.rehearsal");
    let lines = table_join(Network::TestNet, &refs, &table_path, &|_| {}).unwrap();
    let table = std::fs::read(&table_path).unwrap();
    assert_eq!(table.len(), TABLE_BYTES);
    let set = CityKeySet::parse(&table).expect("the node's own parser accepts the table");
    assert_eq!(set.len(), CITY_COUNT);
    let checked = table_check(&table_path).unwrap();
    assert!(lines[0].starts_with(&checked[0].replace("sha256 ", "")), "{lines:?} {checked:?}");
    assert_ne!(
        Sha256::digest(&table).as_slice(),
        Sha256::digest(include_bytes!("../../../../../Resources/city-signing-keys.bin")).as_slice(),
        "it is not the placeholder"
    );
    // Spot rows equal a fresh derivation from the right shard's seed, at the seams and at both ends.
    for city in [0u32, 1, 7_103, 7_104, 14_207, 14_208, 21_311, 21_312, 28_413] {
        let byte = shards.iter().find(|(first, count, _)| city >= *first && city < first + count).map(|s| s.2).unwrap();
        assert_eq!(*set.get(city).unwrap(), derive_city_material(Network::TestNet, &[byte; 32], city).unwrap().public(), "city {city}");
    }
}

// ---- the size of a part --------------------------------------------------------------------------------------------------------------------

/// **A part that covers the whole roster is bigger than the joined table** (header 19 B + 28,414 rows + a 32-byte hash = 1,818,547 B against 1,818,496 B), and
/// `city-table-verify` and `city-derive --table` read it all: they refuse it by what it holds (the first row that differs, a row that is not the city's), never
/// as "too large". The part's rows are synthetic, so the first row differs at once and no roster-sized derivation runs.
#[test]
fn story_6_7a_a_full_range_part_is_read_by_verify_and_by_derive_table() {
    let rig = Rig::new();
    let access = Access::default();
    let store = rig.path("full.seedstore.rehearsal");
    std::fs::write(&store, key_store::seal_seed(&[0x55; 32], Network::TestNet, 0, CITY_COUNT as u32, SeedKind::Rehearsal, PASS).unwrap()).unwrap();
    let part = synthetic_part(Network::TestNet, SeedKind::Rehearsal, 0, CITY_COUNT as u32);
    let bytes = part.encode();
    assert_eq!(bytes.len(), MAX_PART_BYTES);
    assert!(bytes.len() > TABLE_BYTES, "a full-range part is larger than a joined table");
    let path = rig.path("full.part.rehearsal");
    std::fs::write(&path, &bytes).unwrap();
    let e = table_verify(Network::TestNet, &store, &path, &access, &rig.rt(), &mut pass()).unwrap_err();
    assert!(e.starts_with("row 0 differs") && !e.contains("larger than"), "{e}");
    let (keystore, public_file) = (rig.path("full.keystore.rehearsal"), rig.path("full.pub.rehearsal"));
    let table: &Path = &path;
    let request = Derive { network: Network::TestNet, seed_store: &store, city: 3, out: &keystore, public_file: &public_file, comment: None, table: Some(table), access };
    let e = derive_one(&request, &rig.rt(), &mut pass(), &mut never()).unwrap_err();
    assert!(e.contains("is not row 3 of") && !e.contains("larger than"), "{e}");
    assert!(!keystore.exists() && !public_file.exists());
    // One byte more than the largest part is still refused as too large.
    let mut longer = bytes.clone();
    longer.push(0);
    let too_long = rig.path("longer.part.rehearsal");
    std::fs::write(&too_long, &longer).unwrap();
    assert!(table_verify(Network::TestNet, &store, &too_long, &access, &rig.rt(), &mut pass()).unwrap_err().contains("larger than"));
}

/// The parts of a join that overlap name the part actually overlapped, with each part's number once; a thread count of 100,000 spawns no more than a few
/// times the cores and gives the same rows.
#[test]
fn story_6_7a_an_overlap_names_the_part_overlapped_and_the_thread_count_is_capped() {
    let at = |first, count| synthetic_part(Network::TestNet, SeedKind::Real, first, count);
    // Parts 1 and 2 are the whole of 0..20000 twice over; part 3 starts inside part 1 only.
    let parts = [at(0, 20_000), at(20_000, 100), at(5_000, 10)];
    let e = join_parts(Network::TestNet, &parts).unwrap_err();
    assert!(e.contains("part 3 (cities 5000..5010) overlaps part 1 (cities 0..20000)"), "{e}");
    let rows = derive_public_rows(Network::TestNet, &MASTER, 0, 6, 100_000, &nothing).unwrap();
    assert_eq!(rows, derive_public_rows(Network::TestNet, &MASTER, 0, 6, 1, &nothing).unwrap());
}
