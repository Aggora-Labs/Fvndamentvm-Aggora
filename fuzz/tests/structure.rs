//! T8: the rules that keep the harness complete. A new decoder a peer can reach ships with its `check_*`, its seed and its target; these tests fail when it does not.
mod common;
use agc_fuzz_targets::registry::targets;
use common::*;

fn read(p: &std::path::Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn every_wireitem_implementor_has_a_check_item_target() {
    // The trait's implementors, listed from the source (a regex-free scan of `impl WireItem for X`), against the table of the targets that cover them.
    let covered = [("SignedAward", "item_award"), ("SignedCancel", "item_cancel"), ("FoundationPayment", "item_foundation"), ("TermItem", "item_term"), ("StageAction", "item_stage_action")];
    let core = crate_dir().join("..").join("node").join("base_layer").join("core").join("src");
    let mut files = Vec::new();
    walk(&core, &mut files);
    // Types that exist only in a test build, each with the one cargo feature that gates it (DW-1303). No release carries them (CI greps the release binaries for
    // their marker), so no peer can reach their decoder. The exemption holds ONLY while the `impl` itself sits directly under that `cfg`: without it, the type
    // needs a check like any other.
    let test_only = [("TestSeventhItem", "test-list7")];
    let mut found = Vec::new();
    for f in files {
        let text = read(&f);
        let mut previous = "";
        for line in text.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("impl WireItem for ") {
                let ty = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap().to_string();
                let gated = test_only.iter().any(|(t, feature)| *t == ty && previous == format!("#[cfg(feature = \"{feature}\")]"));
                if !gated {
                    found.push(ty);
                }
            }
            if !line.trim().is_empty() {
                previous = line.trim();
            }
        }
    }
    assert!(found.len() >= 5, "the scan found {found:?}: has the trait moved?");
    let names: Vec<_> = targets().iter().map(|t| t.name).collect();
    for ty in &found {
        let target = covered.iter().find(|(t, _)| t == ty).unwrap_or_else(|| panic!("`impl WireItem for {ty}` has no check_item_* in fuzz/: add its check, its seed (examples/make_seeds.rs), its target (targets.tsv) and a row here")).1;
        assert!(names.contains(&target), "{ty}: target {target} is not in targets.tsv");
    }
}

#[test]
fn targets_tsv_the_target_files_and_the_cargo_manifest_agree() {
    let manifest = read(&crate_dir().join("fuzz").join("Cargo.toml"));
    for t in targets() {
        let file = crate_dir().join("fuzz").join("fuzz_targets").join(format!("{}.rs", t.name));
        let body = read(&file);
        assert!(body.contains(&format!("check_{}(data)", t.name)), "{}: the target must call check_{}", t.name, t.name);
        assert!(body.contains("install_guard_allocator!()"), "{}: the target must install the guard allocator, or property 2 is not enforced in the real fuzz runs", t.name);
        assert!(manifest.contains(&format!("name = \"{}\"", t.name)), "fuzz/fuzz/Cargo.toml has no [[bin]] {}", t.name);
        assert!(t.max_len >= 1 && t.cpu_minutes >= 1);
    }
    let n_files = std::fs::read_dir(crate_dir().join("fuzz").join("fuzz_targets")).unwrap().count();
    assert_eq!(n_files, targets().len(), "a file in fuzz_targets/ that targets.tsv does not list");
    assert_eq!(manifest.lines().filter(|l| l.trim() == "[[bin]]").count(), targets().len());
}

#[test]
fn every_seed_directory_is_a_target_and_the_committed_corpora_stay_small() {
    let known: Vec<_> = targets().iter().map(|t| t.name).collect();
    let mut total = 0u64;
    for root in [crate_dir().join("seeds"), crate_dir().join("fuzz").join("corpus"), crate_dir().join("fuzz").join("artifacts")] {
        for d in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            if d.path().is_dir() {
                let n = d.file_name().to_string_lossy().to_string();
                assert!(known.contains(&n.as_str()), "{}/{n} is not a target", root.display());
                for f in read_dir_sorted(&d.path()) {
                    total += std::fs::metadata(&f).unwrap().len();
                }
            }
        }
    }
    assert!(total <= 2 << 20, "the committed corpora (seeds, corpus, artifacts) are {total} bytes, over 2 MiB: run `cargo fuzz cmin` on the larger targets");
    eprintln!("committed corpora: {total} bytes");
}

#[test]
fn the_fuzzing_feature_of_the_wallet_is_off_by_default() {
    let m = read(&crate_dir().join("..").join("wallet").join("Cargo.toml"));
    assert!(m.contains("fuzzing = []"), "the wallet declares the feature");
    let features = m.split("[features]").nth(1).expect("[features]").split("\n[").next().unwrap();
    assert!(!features.contains("default"), "no default feature set may switch the wallet's fuzz hook on");
    let g = read(&crate_dir().join("..").join("wallet").join("src").join("grpc.rs"));
    assert!(g.contains("#[cfg(feature = \"fuzzing\")]\n#[doc(hidden)]\npub mod fuzz_entry"));
}

/// Every `Cargo.toml` outside `fuzz/` (the one workspace allowed to turn the feature on): the node, the wallet, `bench/` and the rest. Hidden directories, build output, vendored
/// trees and local-CI worktrees are skipped; symlinks are not followed.
fn manifests_outside_fuzz(root: &std::path::Path) -> Vec<(std::path::PathBuf, toml::Table)> {
    let mut found = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let kind = e.file_type().unwrap();
            if kind.is_dir() {
                let skipped = name.starts_with('.') || ["target", "vendor", "node_modules", "ci-local"].contains(&name.as_str()) || (dir == root && name == "fuzz");
                if !skipped {
                    dirs.push(p);
                }
            } else if name == "Cargo.toml" {
                let table = toml::from_str::<toml::Table>(&read(&p)).unwrap_or_else(|e| panic!("{}: not TOML: {e}", p.display()));
                found.push((p, table));
            }
        }
    }
    found
}

/// Every dependency entry `(key, value)` of a manifest: the three dependency tables, the same three under every `[target.*]`, and `[workspace.dependencies]`.
fn dependency_entries(manifest: &toml::Table) -> Vec<(&String, &toml::Value)> {
    const KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
    let mut tables: Vec<&toml::Table> = KINDS.iter().filter_map(|k| manifest.get(*k)?.as_table()).collect();
    if let Some(targets) = manifest.get("target").and_then(|t| t.as_table()) {
        for target in targets.values() {
            tables.extend(KINDS.iter().filter_map(|k| target.get(*k)?.as_table()));
        }
    }
    tables.extend(manifest.get("workspace").and_then(|w| w.get("dependencies")).and_then(|d| d.as_table()));
    tables.into_iter().flat_map(|t| t.iter()).collect()
}

fn strings(value: Option<&toml::Value>) -> Vec<&str> {
    value.and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default()
}

#[test]
fn the_fuzzing_feature_of_tari_core_is_off_by_default() {
    // Story 19.8: the node's doorway to the fuzz crate. Declared empty, in no default set, named by no manifest outside `fuzz/`, and the module exists only under it.
    // `--all-features` (developer aliases, coverage scripts) turns every feature on and is outside what a manifest can say.
    let root = crate_dir().join("..");
    let manifests = manifests_outside_fuzz(&root);

    // The names `tari_core` goes by anywhere: its own, and every key that renames it with `package = "tari_core"`.
    let mut aliases = vec!["tari_core".to_string()];
    for (_, manifest) in &manifests {
        for (key, value) in dependency_entries(manifest) {
            if value.get("package").and_then(|v| v.as_str()) == Some("tari_core") && !aliases.contains(key) {
                aliases.push(key.clone());
            }
        }
    }

    let mut dependants = Vec::new();
    let mut core_manifests = 0usize;
    for (path, manifest) in &manifests {
        let at = path.display();
        for (key, value) in dependency_entries(manifest) {
            let package = value.get("package").and_then(|v| v.as_str());
            let is_core = package == Some("tari_core") || (package.is_none() && aliases.contains(key));
            if is_core {
                dependants.push(path.clone());
                assert!(!strings(value.get("features")).contains(&"fuzzing"), "{at}: the dependency `{key}` turns tari_core's `fuzzing` on");
            }
        }
        let is_core_itself = manifest.get("package").and_then(|p| p.get("name")).and_then(|n| n.as_str()) == Some("tari_core");
        if let Some(features) = manifest.get("features").and_then(|f| f.as_table()) {
            for (feature, list) in features {
                for item in strings(Some(list)) {
                    for alias in &aliases {
                        assert!(
                            item != format!("{alias}/fuzzing") && item != format!("{alias}?/fuzzing"),
                            "{at}: the feature `{feature}` turns tari_core's `fuzzing` on through `{item}`"
                        );
                    }
                    assert!(!(is_core_itself && item == "fuzzing"), "{at}: tari_core's feature `{feature}` turns `fuzzing` on");
                }
            }
        }
        if is_core_itself {
            core_manifests += 1;
            let features = manifest.get("features").and_then(|f| f.as_table()).expect("tari_core has [features]");
            assert_eq!(features.get("fuzzing").and_then(|f| f.as_array()).map(Vec::len), Some(0), "tari_core declares the feature, and it pulls nothing in");
            assert!(strings(features.get("default")).is_empty(), "tari_core's default feature set is empty");
        }
    }
    assert_eq!(core_manifests, 1, "the scan must read tari_core's own manifest exactly once");
    for must in ["bench/difficulty_lab/Cargo.toml", "node/Cargo.toml", "node/applications/agc_node/Cargo.toml"] {
        assert!(dependants.iter().any(|p| p.ends_with(must)), "the scan no longer sees {must} depending on tari_core: {dependants:?}");
    }
    let module = read(&root.join("node/base_layer/core/src/proof_of_work/monero_rx/mod.rs"));
    assert!(module.contains("#[cfg(feature = \"fuzzing\")]\n#[doc(hidden)]\npub mod fuzz_entry"));
}

#[test]
fn the_nightly_fuzz_build_forces_the_serial_curve25519_backend() {
    // DW-1568 (RUSTSEC-2026-0620): on nightly, curve25519-dalek 4.1.3 takes a faulty AVX-512 backend unless the build forces another.
    let run = read(&crate_dir().join("run.sh"));
    let flag = run.find("export RUSTFLAGS=\"${RUSTFLAGS:-} --cfg curve25519_dalek_backend=\\\"serial\\\"\"").expect("fuzz/run.sh must force the serial backend");
    let build = run.find("fuzz build) ||").expect("fuzz/run.sh builds the targets");
    assert!(flag < build, "the flag must be set before the build");
}
