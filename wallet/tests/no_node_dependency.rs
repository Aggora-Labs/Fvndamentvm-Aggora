//! Story 3.3c: what replaced `no_transport_dependency.rs`. That guard said "this crate has no network crate", and was true only
//! until the story that adds the transport (it was deleted in the SAME commit as `src/grpc.rs` was added, and the commit message
//! says so). What must stay true after it is the thing the old guard existed to protect: **the wallet imports nothing from
//! `node/`** (D-41 item 3, D-91 section 2). A transport is a wire, not an import: the node's messages are re-declared in
//! `src/grpc.rs`, never shared.
//!
//! It reads the DIRECT dependencies of every table (dev and build included, `[dependencies.x]` tables with their whole body) and
//! refuses any whose `path` leaves the repository's wallet-side crates for `node/`, any `git` dependency on the node's repository,
//! and any crate that is one of the node's own, by its key or by a `package =` rename.
use std::path::PathBuf;

/// The node workspace's crates by name (a representative, not exhaustive, set; a crate that is found missing is added here).
const NODE_CRATES: &[&str] = &[
    "tari_core",
    "tari_common",
    "tari_common_types",
    "tari_transaction_components",
    "tari_node_components",
    "tari_comms",
    "tari_comms_dht",
    "tari_p2p",
    "tari_storage",
    "tari_mmr",
    "tari_shutdown",
    "tari_service_framework",
    "minotari_app_grpc",
    "minotari_app_utilities",
    "minotari_node",
    "agc_node",
    "base_node_grpc_client",
    "wallet_grpc_client",
];

fn manifest() -> String {
    std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap()
}

/// Every dependency with its spec: a `name = ...` line of a dependency table with the rest of the line, or a `[dependencies.name]`
/// table with its whole body (so a `path`, `package` or `git` on its own line is read, not skipped).
fn dependency_specs(manifest: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut in_deps = false;
    let mut in_dep_table = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']');
            // `[patch.*]` and `[replace]` swap a crate's source for another, so a path into `node/` there is an import too.
            in_deps = header == "dependencies"
                || header.ends_with("-dependencies")
                || header.ends_with(".dependencies")
                || header.starts_with("patch.")
                || header == "replace";
            in_dep_table = false;
            if let Some((table, name)) = header.rsplit_once('.') {
                if table == "dependencies" || table.ends_with("-dependencies") || table.ends_with(".dependencies") {
                    out.push((name.trim().to_string(), String::new()));
                    in_dep_table = true;
                }
            }
            continue;
        }
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if in_dep_table {
            let spec = &mut out.last_mut().expect("a dependency table pushed its name").1;
            spec.push_str(line);
            spec.push(' ');
        } else if in_deps {
            if let Some((name, spec)) = line.split_once('=') {
                // A dotted key (`tari_core.version = "6"`, `tari_core.path = ...`) names the crate before its first dot.
                let name = name.trim().split('.').next().unwrap_or_default().trim_matches('"');
                if !name.is_empty() {
                    out.push((name.to_string(), spec.trim().to_string()));
                }
            }
        }
    }
    out
}

/// The crate a spec really names: `package = "x"` renames a dependency, so the key alone is not the crate.
fn package_of(spec: &str) -> Option<String> {
    let rest = &spec[spec.find("package")? + "package".len()..];
    let rest = rest.trim_start().strip_prefix('=')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

fn offences(manifest: &str) -> Vec<String> {
    dependency_specs(manifest)
        .into_iter()
        .filter(|(name, spec)| {
            let renamed_to_node = package_of(spec).is_some_and(|p| NODE_CRATES.contains(&p.as_str()));
            // A `git` dependency on the node's repository (Tari's, or this one's node tree) is the node by another road.
            let node_by_git = spec.contains("git") && (spec.contains("tari") || spec.contains("node"));
            NODE_CRATES.contains(&name.as_str()) || renamed_to_node || node_by_git || spec.contains("node/") || spec.contains("/node\"")
        })
        .map(|(name, spec)| format!("{name} = {spec}"))
        .collect()
}

#[test]
fn the_wallet_imports_nothing_from_node() {
    let specs = dependency_specs(&manifest());
    assert!(specs.len() > 10, "the parser found only {specs:?}: it is not reading the dependency tables");
    let bad = offences(&manifest());
    assert!(bad.is_empty(), "wallet/Cargo.toml depends on the node: {bad:?}. A transport is a wire, not an import (D-41 item 3): re-declare the message in src/grpc.rs");
}

#[test]
fn the_check_would_catch_a_node_import() {
    // A control: the parser sees every table form and both ways in (by name, by path), so the test above is not vacuous.
    let m = "[dependencies]\nserde = \"1\"\ntari_core = { path = \"../node/base_layer/core\" }\nsneaky = { path = \"../node/x\" }\n[dev-dependencies]\nminotari_app_grpc = \"6\"\n[dependencies.agc_node]\npath = \"../node/applications/agc_node\"\n[profile.release]\nopt-level = 2\n";
    let bad = offences(m);
    assert_eq!(bad.len(), 4, "{bad:?}");
    // The roads around a name list: a table whose `path` is on its own line under an innocent name, a rename by `package`, and a
    // `git` dependency on the node's repository.
    let m = "[dependencies.innocent]\nversion = \"1\"\npath = \"../node/base_layer/core\"\n[dependencies]\nalias = { package = \"tari_core\", version = \"6\" }\nviagit = { git = \"https://github.com/tari-project/tari\" }\nserde = \"1\"\n";
    let bad = offences(m);
    assert_eq!(bad.len(), 3, "{bad:?}");
    assert_eq!(package_of("{ package = \"tari_core\", version = \"6\" }").as_deref(), Some("tari_core"));
    // A dotted key, and a `[patch]` / `[replace]` that swaps a crate's source for the node's.
    let m = "[dependencies]\ntari_core.version = \"6\"\n[patch.crates-io]\nserde = { path = \"../node/x\" }\n[replace]\n\"log:0.4.0\" = { path = \"../node/y\" }\n";
    let bad = offences(m);
    assert_eq!(bad.len(), 3, "{bad:?}");
    assert!(offences("[dependencies]\ntonic = \"0.13\"\nprost = \"0.13\"\nphase1-math = { path = \"../reference/phase1-math\" }\n").is_empty());
}
