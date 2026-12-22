//! Story 3.5's acceptance. Needs no `bb`: the roster and the store's setting involve no Poseidon2.
use wallet::city::{self, check_index, resolve, CityError, Roster, Source, ROSTER_SHA256};
use wallet::keys::Address;
use wallet::store::{Kdf, Store, StoreError};

fn roster() -> Roster {
    Roster::embedded().expect("the compiled-in roster matches its genesis hash")
}

fn new_store(name: &str) -> (std::path::PathBuf, Store) {
    let d = std::env::temp_dir().join(format!("agc-city-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("w.agcw");
    let addr = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
    let s = Store::create(&p, "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, &addr, true).unwrap();
    (p, s)
}

#[test]
fn city_the_genesis_constant_is_the_committed_hash_file() {
    let committed = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../Resources/city-zone-roster.csv.sha256")).unwrap();
    assert!(committed.starts_with(ROSTER_SHA256), "city::ROSTER_SHA256 drifted from Resources/city-zone-roster.csv.sha256");
}

#[test]
fn city_a_roster_city_resolves_with_its_zone() {
    let r = roster();
    assert_eq!(r.len(), 28_414);
    let i = r.resolve_name("Lagos", Some("Nigeria")).unwrap();
    let c = r.get(i).unwrap();
    assert_eq!((c.name.as_str(), c.country.as_str(), c.zone.as_str()), ("Lagos", "Nigeria", "Z1"));
    assert_eq!(c.index, i);
    assert!(r.search("lagos").iter().any(|c| c.index == i));
    assert!(r.search("nigeria").iter().any(|c| c.index == i));
}

/// D-807: the chain roster names a country by its ISO code only; the wallet shows the name from its own table, and accepts either.
#[test]
fn city_the_country_is_named_from_the_code_and_either_narrows_a_name() {
    let r = roster();
    let i = r.resolve_name("Lagos", Some("NG")).unwrap();
    assert_eq!(i, r.resolve_name("Lagos", Some("Nigeria")).unwrap());
    let c = r.get(i).unwrap();
    assert_eq!((c.country_iso2.as_str(), c.country.as_str()), ("NG", "Nigeria"));
    assert_ne!(r.resolve_name("Lagos", Some("pt")).unwrap(), i, "the Portuguese Lagos, by its code in lower case");
}

#[test]
fn city_search_lists_the_largest_city_first() {
    // The CLI shows only the first 25 hits, so the order decides what the user sees.
    let r = roster();
    let hits = r.search("san");
    assert!(hits.len() > 25);
    assert!(hits.windows(2).all(|w| w[0].population >= w[1].population), "search must be largest city first");
}

#[test]
fn city_a_quoted_comma_name_parses() {
    let r = roster();
    // The one name on the D-806 roster with a literal comma; the old file's "Sant Pere, Santa Caterina i La Ribera" merged into Barcelona.
    assert!(!r.search("Mianzhu, Deyang").is_empty());
}

#[test]
fn city_a_name_not_on_the_roster_is_not_selectable() {
    let r = roster();
    assert!(r.search("Zzyzxville").is_empty());
    assert_eq!(r.resolve_name("Zzyzxville", None), Err(CityError::UnknownName("Zzyzxville".into())));
    assert!(r.search("   ").is_empty());
}

#[test]
fn city_an_ambiguous_name_is_never_guessed() {
    let r = roster();
    // "Lagos" is both Nigeria and Portugal.
    assert!(matches!(r.resolve_name("Lagos", None), Err(CityError::Ambiguous { count, .. }) if count >= 2));
}

#[test]
fn city_index_28_414_is_rejected_and_28_413_is_not() {
    assert_eq!(check_index(28_413), Ok(28_413));
    assert_eq!(check_index(28_414), Err(CityError::NotOnRoster(28_414)));
    assert_eq!(check_index(u32::MAX), Err(CityError::NotOnRoster(u32::MAX)));
    assert!(roster().get(28_414).is_err());
    assert_eq!(resolve(None, Some(28_414)), Err(CityError::NotOnRoster(28_414)));
    assert_eq!(resolve(Some(28_414), None), Err(CityError::NotOnRoster(28_414)));
    let (_p, mut s) = new_store("bound");
    assert!(matches!(s.set_default_city(28_414), Err(StoreError::CityNotOnRoster(28_414))));
    assert_eq!(s.default_city(), None, "a refusal changes nothing");
}

#[test]
fn city_a_roster_that_fails_its_hash_offers_no_city() {
    let mut bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../Resources/city-zone-roster.csv")).unwrap();
    assert!(Roster::from_bytes(&bytes, ROSTER_SHA256).is_ok());
    let n = bytes.len();
    bytes[n - 3] ^= 1;
    assert!(matches!(Roster::from_bytes(&bytes, ROSTER_SHA256), Err(CityError::RosterHashMismatch { .. })));
    // And a file that hashes right but is not the roster still offers nothing.
    use sha2::{Digest, Sha256};
    let junk = b"not a roster";
    let h: String = Sha256::digest(junk).iter().map(|b| format!("{b:02x}")).collect();
    assert!(matches!(Roster::from_bytes(junk, &h), Err(CityError::RosterMalformed(_))));
    // Story 1.24: a file that hashes right but writes an amount with a leading '+' (which Rust's parse would take) is refused too.
    let text = String::from_utf8(std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../Resources/city-zone-roster.csv")).unwrap()).unwrap();
    let plus = text.replacen(",Z4,8000\n", ",Z4,+8000\n", 1);
    assert_ne!(plus, text);
    let h: String = Sha256::digest(plus.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert!(matches!(Roster::from_bytes(plus.as_bytes(), &h), Err(CityError::RosterMalformed(m)) if m.contains("agc_per_year")));
}

#[test]
fn city_the_default_survives_a_restart_and_can_change_at_any_time() {
    let (p, mut s) = new_store("persist");
    assert_eq!(s.default_city(), None);
    s.set_default_city(5).unwrap();
    drop(s);
    let mut s = Store::open(&p, "pw").unwrap();
    assert_eq!(s.default_city(), Some(5));
    s.set_default_city(77).unwrap();
    drop(s);
    assert_eq!(Store::open(&p, "pw").unwrap().default_city(), Some(77));
}

#[test]
fn city_the_per_spend_rule_follows_d49() {
    let c = resolve(Some(5), None).unwrap();
    assert_eq!((c.city, c.source), (5, Source::Default));
    assert_eq!(c.warning(), city::LINKABILITY_WARNING, "the warning fires when the default is used");
    let c = resolve(Some(5), Some(9)).unwrap();
    assert_eq!((c.city, c.source), (9, Source::Override));
    assert_eq!(c.warning(), city::OVERRIDE_WARNING);
    // No default and no choice: refused, never a heuristic pick.
    assert_eq!(resolve(None, None), Err(CityError::NoCityChosen));
    assert_eq!(resolve(None, Some(9)).unwrap().city, 9);
}

#[test]
fn city_the_override_does_not_change_the_default() {
    let (_p, mut s) = new_store("override");
    s.set_default_city(5).unwrap();
    let _ = resolve(s.default_city(), Some(9)).unwrap();
    assert_eq!(s.default_city(), Some(5));
}

#[test]
fn city_a_small_zone_city_carries_the_extra_warning() {
    let r = roster();
    let small = r.search("a").into_iter().find(|c| c.is_smallest_zone()).unwrap();
    assert!(small.default_warnings(false).contains(&city::SMALL_CITY_WARNING));
    let big = r.get(r.resolve_name("Lagos", Some("Nigeria")).unwrap()).unwrap();
    assert!(!big.default_warnings(false).contains(&city::SMALL_CITY_WARNING));
    assert!(big.default_warnings(false).contains(&city::LINKABILITY_WARNING));
    // wallet-ux 5.2 step 6 is about CHANGING a default; a first choice is not told value stays with an old city.
    assert!(!big.default_warnings(false).contains(&city::CHANGE_NOTE));
    assert!(big.default_warnings(true).contains(&city::CHANGE_NOTE));
}

/// The intent's "saved; used on the next spend", at the send surface Story 3.3a landed: the city `resolve` returns
/// from the STORED default is the city `value::preview` (and so `PaymentRequest::city`) routes to; an override
/// replaces it for that one spend; with neither, the spend is refused before any preview is built.
#[test]
fn city_the_stored_default_is_the_city_the_send_preview_routes_to() {
    use wallet::hash::from_u64;
    use wallet::note::Note;
    use wallet::value::preview;
    let notes = [Note { pk: from_u64(1), amount: 1_000_000_000_000, r: from_u64(2), stamp: 3, commitment: from_u64(9), leaf_index: None }];
    let (p, mut s) = new_store("spend");
    s.set_default_city(17).unwrap();
    drop(s);
    let s = Store::open(&p, "pw").unwrap();
    let chosen = resolve(s.default_city(), None).unwrap();
    let pv = preview(&notes, 15, 100_000_000_000, 1_000, chosen.city, &[]).unwrap();
    assert_eq!((pv.city, chosen.source), (17, Source::Default));
    let chosen = resolve(s.default_city(), Some(9)).unwrap();
    assert_eq!(preview(&notes, 15, 100_000_000_000, 1_000, chosen.city, &[]).unwrap().city, 9);
    assert_eq!(s.default_city(), Some(17), "the override is for one spend");
    let (_q, empty) = new_store("spend-none");
    assert_eq!(resolve(empty.default_city(), None), Err(CityError::NoCityChosen));
}

#[test]
fn city_a_default_that_cannot_be_saved_leaves_the_old_one() {
    let (p, mut s) = new_store("rollback");
    s.set_default_city(5).unwrap();
    // The store writes a temporary file beside the wallet and renames it; with the directory gone the save fails.
    std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    assert!(s.set_default_city(9).is_err());
    assert_eq!(s.default_city(), Some(5), "a failed save must not leave the new city in memory");
}

/// Runs the real `agc-wallet` binary with `pw` on stdin; returns (success, stdout, stderr).
fn run_cli(wallet: &std::path::Path, args: &[&str]) -> (bool, String, String) {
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
    // A command that needs no passphrase may exit before reading it; a broken pipe here is not the test's failure.
    let _ = c.stdin.take().unwrap().write_all(b"pw\n");
    let o = c.wait_with_output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn city_the_command_saves_warns_and_survives_a_new_process() {
    let (p, s) = new_store("cli");
    drop(s); // Story 18.5: one process holds a store at a time
    let (ok, out, _) = run_cli(&p, &["city", "set", "Lagos", "Nigeria"]);
    assert!(ok, "city set failed: {out}");
    assert!(out.contains(city::LINKABILITY_WARNING), "the linkability warning must print when a default is set: {out}");
    assert!(!out.contains(city::CHANGE_NOTE), "a first choice is not told value stays with an old city: {out}");
    let (ok, out, _) = run_cli(&p, &["city", "show"]);
    assert!(ok && out.contains("Lagos"), "a fresh process must show the saved city: {out}");
    // A bound-violating index and an unknown name are refused and leave the default alone.
    assert!(!run_cli(&p, &["city", "set", "28414"]).0);
    assert!(!run_cli(&p, &["city", "set", "Zzyzxville"]).0);
    let (ok, out, _) = run_cli(&p, &["city", "show"]);
    assert!(ok && out.contains("Lagos"), "refused changes must not alter the default: {out}");
    let (ok, out, _) = run_cli(&p, &["city", "search", "zzzz"]);
    assert!(ok && out.contains("No city on the roster"), "{out}");
    // An index takes no country: refused rather than silently dropping it.
    assert!(!run_cli(&p, &["city", "set", "5", "Nigeria"]).0);
    // An ambiguous name is refused and lists the rows to choose from; the default is untouched.
    let (ok, _, err) = run_cli(&p, &["city", "set", "Lagos"]);
    assert!(!ok && err.contains("Portugal") && err.contains("Nigeria"), "the ambiguous rows must be listed: {err}");
    // A multi-word name needs no quoting.
    let (ok, out, _) = run_cli(&p, &["city", "set", "Buenos", "Aires"]);
    assert!(ok && out.contains("Buenos Aires (Argentina)"), "{out}");
    assert!(out.contains(city::CHANGE_NOTE), "replacing a default says value stays with the old city: {out}");
    // A valid index sets that city: the path the ambiguous-name error sends the user to.
    let portugal = roster().resolve_name("Lagos", Some("Portugal")).unwrap();
    assert!(run_cli(&p, &["city", "set", &portugal.to_string()]).0);
    let (ok, out, _) = run_cli(&p, &["city", "show"]);
    assert!(ok && out.contains("Lagos (Portugal)"), "{out}");
    // A country of several words narrows an ambiguous name, unquoted.
    let (ok, out, _) = run_cli(&p, &["city", "set", "Birmingham", "United", "Kingdom"]);
    assert!(ok && out.contains("Birmingham (United Kingdom)"), "{out}");
    // An unknown name is reported as typed, not as a fragment left after splitting off a country.
    let (ok, _, err) = run_cli(&p, &["city", "set", "Foo", "Bar"]);
    assert!(!ok && err.contains("\"Foo Bar\""), "{err}");
    // An index too large for any city is out of range, not an unknown name.
    let (ok, _, err) = run_cli(&p, &["city", "set", "99999999999"]);
    assert!(!ok && err.contains("not on the roster"), "{err}");
}
