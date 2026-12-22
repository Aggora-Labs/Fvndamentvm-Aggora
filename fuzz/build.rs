//! Story 16.13 (T6): one `#[test]` per committed crash input, GENERATED from the directory so none can be forgotten.
//!
//! `fuzz/fuzz/artifacts/<target>/<file>` is a crashing input a fuzzer found (cargo-fuzz names it `crash-<sha1>`, `timeout-<sha1>` or `oom-<sha1>`). Each becomes a test in
//! `tests/regressions.rs` that runs the target's `check_*` on the input under the guard allocator and `catch_unwind`, on the pinned stable toolchain.
//! A finding that is still OPEN has a sidecar `<file>.open` holding its DW id; the generated test is then `#[ignore = "DW-9xx"]` and the sidecar is the only way a
//! regression may be ignored (a test that guards a fixed defect is never ignored). A directory entry that is neither an input nor a sidecar is an error.
use std::{fmt::Write, fs, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let artifacts = manifest.join("fuzz").join("artifacts");
    println!("cargo:rerun-if-changed={}", artifacts.display());
    let mut out = String::new();
    let mut seen = std::collections::HashSet::new();
    let mut targets: Vec<_> = fs::read_dir(&artifacts).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).collect();
    targets.sort_by_key(|e| e.file_name());
    for t in targets {
        let target = t.file_name().to_string_lossy().to_string();
        println!("cargo:rerun-if-changed={}", t.path().display());
        let mut files: Vec<_> = fs::read_dir(t.path()).unwrap().flatten().filter(|e| e.path().is_file() && e.file_name() != ".gitkeep").collect();
        files.sort_by_key(|e| e.file_name());
        let names: Vec<String> = files.iter().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        for n in &names {
            if let Some(input) = n.strip_suffix(".open") {
                assert!(names.iter().any(|m| m == input), "fuzz/fuzz/artifacts/{target}/{n} is a sidecar with no input file {input}");
            }
        }
        for f in files {
            let name = f.file_name().to_string_lossy().to_string();
            if name.ends_with(".open") {
                continue;
            }
            let ident: String = format!("{target}__{name}").chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            assert!(seen.insert(ident.clone()), "two artifacts of {target} give the test name {ident}");
            let open = f.path().with_file_name(format!("{name}.open"));
            let ignore = match fs::read_to_string(&open) {
                Ok(dw) => {
                    let dw = dw.trim();
                    assert!(
                        dw.starts_with("DW-") && dw.len() > 3 && dw.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                        "{open:?} must hold one DW id (DW-nnn), got {dw:?}"
                    );
                    format!("#[ignore = \"{dw}\"]\n")
                }
                Err(_) => String::new(),
            };
            let path = f.path().display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
            writeln!(
                out,
                "{ignore}#[test]\nfn {ident}() {{\n    replay_artifact({target:?}, {name:?}, include_bytes!(\"{path}\"));\n}}\n"
            )
            .unwrap();
        }
    }
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("regressions_generated.rs");
    fs::write(dest, out).unwrap();
}
