//! Story 19.1: the laboratory's median is the node's own `calc_median_timestamp`. The node declares `validation::helpers` `pub(crate)`, so it
//! cannot be called by path; this takes the function's SOURCE TEXT from the node's file into `OUT_DIR`, and `src/lib.rs` `include!`s it.
//! Nothing under `node/` changes. The build fails loudly if the function is not found exactly once or its end is not found.

use std::{env, fs, path::PathBuf};

const SOURCE: &str = "../../node/base_layer/core/src/validation/helpers.rs";
const SIGNATURE: &str = "pub fn calc_median_timestamp(";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={SOURCE}");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let path = manifest.join(SOURCE);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("difficulty_lab: cannot read {}: {e}", path.display()));
    let lines: Vec<&str> = text.lines().collect();
    let starts: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].starts_with(SIGNATURE)).collect();
    assert!(
        starts.len() == 1,
        "difficulty_lab: expected exactly one `{SIGNATURE}` at column 0 in {}, found {}",
        path.display(),
        starts.len()
    );
    // rustfmt'd source: the function ends at the first closing brace at column 0
    let end = (starts[0]..lines.len())
        .find(|i| lines[*i] == "}")
        .unwrap_or_else(|| panic!("difficulty_lab: no end of `{SIGNATURE}` in {}", path.display()));
    let function = lines[starts[0]..=end].join("\n") + "\n";
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join("node_median.rs");
    fs::write(&out, function).unwrap_or_else(|e| panic!("difficulty_lab: cannot write {}: {e}", out.display()));
}
