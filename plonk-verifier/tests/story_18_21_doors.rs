//! Story 18.21, criteria 4 and 12: the doors stay shut, and the README says what the code and the runner say. `[CANDIDATE]`; nothing clears I-9.
//!
//! - `verify_parsed`, `seam` and the `Proof` fields exist only under the non-default feature `internals` (DW-1020). The RESOLVED feature set of the release
//!   builds of `agc_node` and the wallet (`cargo tree -e normal,build --target all`, offline; dev-dependencies are not built by a release build) must not turn
//!   `internals` on. The control: the same query on this crate's own test build (its dev-dependency on itself) DOES show it, so the probe can see it.
//!   DW-809 and DW-810 close by pointer to this test.
//! - The README's asymmetry list is the list the differentials use (`ASYMMETRIES`, and the corpus tags `tests/differential.rs` and `differential2.rs` list):
//!   DW-816 closes by pointer to this test.
//! - The README's mutation-suite table and counts are the runner's (`mutants.py`: its `m(` entries and `EXPECTED_SURVIVORS`), so "argued, not proved" cannot
//!   linger beside a survivor the suite kills (criterion 4: the lambda survivors were killed by Story 14.8 task 10).

mod common;
mod story_18_21_support;
use story_18_21_support::*;

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

/// The features `cargo tree` resolves for the verifier in the build of `manifest` (`[]` when none), `edges` as cargo's `-e`.
fn verifier_features(manifest: &Path, package: Option<&str>, edges: &str, extra: &[&str]) -> String {
    let mut c = Command::new(cargo());
    c.arg("tree").arg("--manifest-path").arg(manifest);
    if let Some(p) = package {
        c.args(["-p", p]);
    }
    c.args(["-e", edges, "--offline", "--locked", "-i", "agc-plonk-verifier", "-f", "{p} [{f}]", "--depth", "0"]);
    c.args(extra);
    let out = c.output().unwrap_or_else(|e| panic!("cargo tree for {}: {e}", manifest.display()));
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "cargo tree --manifest-path {} failed (offline; the crates must be in the local registry): {}",
        manifest.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    let line = text.lines().find(|l| l.starts_with("agc-plonk-verifier ")).unwrap_or_else(|| panic!("{}: the build does not depend on the verifier:\n{text}", manifest.display()));
    line.rsplit('[').next().unwrap_or("").trim_end_matches(']').to_string()
}

#[test]
fn story_18_21_the_release_builds_do_not_turn_on_internals() {
    let root = repo_root();
    let node = root.join("node/Cargo.toml");
    let wallet = root.join("wallet/Cargo.toml");
    let mut seen = vec![];
    for (manifest, package, extra) in [
        (&node, Some("agc_node"), vec!["--target", "all"]),
        (&node, Some("agc_node"), vec!["--target", "all", "--no-default-features"]),
        (&node, Some("agc_node"), vec!["--target", "all", "--all-features"]),
        (&node, Some("tari_core"), vec!["--target", "all"]),
        (&wallet, None, vec!["--target", "all"]),
        (&wallet, None, vec!["--target", "all", "--no-default-features"]),
    ] {
        let f = verifier_features(manifest, package, "normal,build", &extra);
        println!("{} {:?} {extra:?}: agc-plonk-verifier features [{f}]", manifest.display(), package);
        assert!(!f.split(',').any(|x| x.trim() == "internals"), "{} {package:?} {extra:?}: a release build turns `internals` on: [{f}]", manifest.display());
        seen.push(f);
    }
    // the verifier's own manifest: `internals` is in no default feature list (a default would turn it on for every dependent; read from THIS crate's copy)
    let manifest = std::fs::read_to_string(crate_dir().join("Cargo.toml")).expect("Cargo.toml");
    for l in manifest.lines().map(str::trim).filter(|l| l.starts_with("default")) {
        assert!(!l.contains("internals"), "plonk-verifier/Cargo.toml: `internals` in a default feature list: {l}");
    }
    // the control: this crate's own TEST build (normal + dev edges) resolves `internals`, so the probe would see it
    let me = verifier_features(&crate_dir().join("Cargo.toml"), None, "normal,build,dev", &[]);
    assert!(me.split(',').any(|x| x.trim() == "internals"), "the control: the crate's test build must show `internals` (got [{me}])");
    assert_eq!(seen.len(), 6);
}

/// What this checks, exactly: (1) the README's asymmetry line (item 2 of "What differs from gnark, on purpose") lists, in backticks, exactly the four names of
/// `story_18_21_support::ASYMMETRIES`; (2) `tests/differential.rs` and `tests/differential2.rs` list their corpus asymmetries under the exact tags
/// `"gnark_native_520 (length_512_only)"` and `"input_{k}_plus_r (input_alias_refused)"`, which are the README's `gnark_native_520` and `input_k_plus_r`
/// (`k` standing for the input's index); (3) the generated differential's generator emits the same two tags (`"gnark_native_520"`, `"input_{k}_plus_r"`);
/// (4) `src/error.rs` has the variants `DegenerateChallenge` and `DegenerateBatch`. It does NOT show that these are the ONLY asymmetries (that is the
/// generated differential's job, criterion 1).
#[test]
fn story_18_21_the_readme_asymmetries_are_the_differentials() {
    let text = readme();
    let marker = "The asymmetries as the differentials tag them (Story 18.21):";
    let line = text.lines().find(|l| l.contains(marker)).unwrap_or_else(|| panic!("README: no line with {marker:?}"));
    let listed: BTreeSet<String> = backticked(line.split(marker).nth(1).unwrap_or("")).into_iter().collect();
    let want: BTreeSet<String> = ASYMMETRIES.iter().map(|s| s.to_string()).collect();
    assert_eq!(listed, want, "the README's asymmetry list is not the differential's (story_18_21_support::ASYMMETRIES)");
    // (2) the committed differentials' exact corpus tags
    for f in ["tests/differential.rs", "tests/differential2.rs"] {
        let src = std::fs::read_to_string(crate_dir().join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        for tag in ["\"gnark_native_520 (length_512_only)\"", "format!(\"input_{k}_plus_r (input_alias_refused)\")"] {
            assert!(src.contains(tag), "{f} does not list the corpus asymmetry {tag}");
        }
    }
    // (3) the generator's own tags
    let gen = std::fs::read_to_string(crate_dir().join("tests/story_18_21_support/mod.rs")).expect("the support module");
    for tag in ["Some(\"gnark_native_520\".into())", "Some(format!(\"input_{k}_plus_r\"))"] {
        assert!(gen.contains(tag), "the generator does not emit the tag {tag}");
    }
    // (4) the two refusals of the verifier that gnark does not make are variants of its error type
    let err = std::fs::read_to_string(crate_dir().join("src/error.rs")).expect("src/error.rs");
    for e in ["DegenerateChallenge", "DegenerateBatch"] {
        assert!(err.lines().any(|l| l.trim_start().starts_with(e)), "src/error.rs has no variant {e}: the list names a refusal the verifier does not have");
    }
}

/// The README's mutation-suite counts and survivor table are `mutants.py`'s.
#[test]
fn story_18_21_the_readme_survivors_are_the_runners() {
    let runner = std::fs::read_to_string(crate_dir().join("mutants.py")).expect("mutants.py");
    // the runner's survivors: the keys of EXPECTED_SURVIVORS
    let start = runner.find("EXPECTED_SURVIVORS = {").expect("EXPECTED_SURVIVORS");
    let body = &runner[start..start + runner[start..].find("\n}").expect("the end of EXPECTED_SURVIVORS")];
    let survivors: BTreeSet<String> = body
        .lines()
        .skip(1)
        .filter_map(|l| l.trim().strip_prefix('"').and_then(|r| r.split('"').next()).map(str::to_string))
        .collect();
    // the runner's mutants: every m("id", ...) line, the eight of the gamma loop counted as eight (the loop's list has eight names)
    let mut ids = BTreeSet::new();
    let mut loop_lines = 0;
    for l in runner.lines() {
        let t = l.trim_start();
        if t.starts_with("m(\"transcript-gamma-no-\" + ") {
            loop_lines += 1;
        } else if let Some(rest) = t.strip_prefix("m(\"") {
            ids.insert(rest.split('"').next().unwrap_or("").to_string());
        }
    }
    assert_eq!(loop_lines, 1, "the gamma-binding loop of mutants.py");
    let total = ids.len() + 8;
    let text = readme();
    let heading = format!("**The {} survivors, each explained**", survivors.len());
    assert!(text.contains(&heading), "README: want {heading:?}");
    let table = readme_table(&text, &heading);
    let readme_survivors: BTreeSet<String> = table.iter().flat_map(|c| backticked(&c[0])).collect();
    assert_eq!(readme_survivors, survivors, "the README's survivor table is not mutants.py's EXPECTED_SURVIVORS");
    let headline = format!("**{total} mutants, {} killed, {} survived, every survivor explained, 0 problems**", total - survivors.len(), survivors.len());
    assert!(text.contains(&headline), "README: the mutation suite's headline is not the runner's: want {headline:?}");
    for line in text.lines().filter(|l| l.contains("argued, not proved")) {
        for s in &survivors {
            assert!(!line.contains(&format!("`{s}`")), "README calls the survivor {s} 'argued, not proved' on: {line}");
        }
        for killed in ["batch-lambda-no-h1-only", "batch-lambda-no-h2-only"] {
            assert!(!line.contains(killed), "README still calls the KILLED mutant {killed} 'argued, not proved': {line}");
        }
    }
    for killed in ["batch-lambda-no-h1-only", "batch-lambda-no-h2-only"] {
        assert!(ids.contains(killed) && !survivors.contains(killed), "{killed} is a mutant of the runner and not a survivor");
    }
}
