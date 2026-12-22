//! Static tests over the crate itself: nothing in the parsing or verifying paths can panic on input, there is no I/O or Go, and every
//! dependency is pinned with `=`.

use std::fs;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn sources() -> Vec<(String, String)> {
    let mut out = vec![];
    for e in fs::read_dir(root().join("src")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().map(|x| x == "rs").unwrap_or(false) {
            out.push((p.file_name().unwrap().to_string_lossy().to_string(), fs::read_to_string(&p).unwrap()));
        }
    }
    assert!(out.len() >= 7, "expected the crate's source files");
    out.sort();
    out
}

/// Remove comments and string literals so only code is scanned.
fn code_only(s: &str) -> String {
    let mut out = String::new();
    for line in s.lines() {
        let mut l = String::new();
        let mut in_str = false;
        let mut prev = ' ';
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if in_str {
                if ch == '\\' {
                    i += 2;
                    continue;
                }
                if ch == '"' {
                    in_str = false;
                    l.push('"');
                }
                i += 1;
                continue;
            }
            if ch == '"' {
                in_str = true;
                l.push('"');
                i += 1;
                continue;
            }
            if ch == '/' && chars.get(i + 1) == Some(&'/') {
                break;
            }
            l.push(ch);
            prev = ch;
            i += 1;
        }
        let _ = prev;
        out.push_str(&l);
        out.push('\n');
    }
    out
}

#[test]
fn no_unwrap_expect_panic_or_unchecked_index_on_the_input_paths() {
    let forbidden = [
        ".unwrap()", ".expect(", "panic!", "unreachable!", "todo!", "unimplemented!", "assert!", "assert_eq!", "assert_ne!", "debug_assert",
        "unsafe", "get_unchecked", "from_utf8_unchecked", "transmute",
    ];
    for (name, src) in sources() {
        let code = code_only(&src);
        for (n, line) in code.lines().enumerate() {
            for f in forbidden {
                // `#![forbid(unsafe_code)]` is the one allowed mention
                if f == "unsafe" && line.contains("forbid(unsafe_code)") {
                    continue;
                }
                assert!(!line.contains(f), "src/{name}:{}: `{f}` on a path that sees input: {line}", n + 1);
            }
            // indexing: an identifier, `)` or `]` directly followed by `[` is an index expression. A constant index into a fixed-size array
            // (`vk.s[0]`) cannot panic (the compiler refuses an out-of-range constant), so a digits-only index is allowed.
            let b: Vec<char> = line.chars().collect();
            for i in 1..b.len() {
                if b[i] == '[' && (b[i - 1].is_alphanumeric() || b[i - 1] == '_' || b[i - 1] == ')' || b[i - 1] == ']') {
                    let rest: String = b[i + 1..].iter().take_while(|&&c| c != ']').collect();
                    let constant = !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
                    assert!(constant, "src/{name}:{}: a non-constant index expression: {line}", n + 1);
                }
            }
        }
    }
}

#[test]
fn no_io_no_clock_no_process_no_randomness_in_the_crate() {
    for (name, src) in sources() {
        let code = code_only(&src);
        for f in ["std::fs", "std::net", "std::process", "Command", "std::env", "std::time", "SystemTime", "Instant", "thread_rng", "OsRng", "getrandom", "rand::"] {
            assert!(!code.contains(f), "src/{name}: `{f}`: the crate has no I/O, no clock, no process and no randomness");
        }
    }
}

#[test]
fn every_dependency_is_pinned_with_equals_and_nothing_comes_from_go() {
    let toml = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    let mut deps = vec![];
    for line in toml.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_deps = t == "[dependencies]" || t == "[dev-dependencies]" || t == "[build-dependencies]";
            assert!(t != "[build-dependencies]", "a build script is a way to run Go or C");
            assert!(!t.starts_with("[patch") && !t.starts_with("[replace"), "no patching of dependencies");
            continue;
        }
        if in_deps && !t.is_empty() && !t.starts_with('#') {
            deps.push(t.to_string());
        }
    }
    assert!(!deps.is_empty());
    // DW-1020: the one path dependency allowed is the crate's own `internals` feature, as a dev-dependency (it makes `verify_parsed`, `seam` and the Proof fields
    // visible to this crate's tests and to nothing downstream).
    deps.retain(|d| d != "agc-plonk-verifier = { path = \".\", features = [\"internals\"] }");
    for d in &deps {
        assert!(d.contains("version = \"="), "dependency not pinned with `=`: {d}");
        assert!(!d.contains("git") && !d.contains("path"), "a git or path dependency: {d}");
    }
    assert!(!root().join("build.rs").exists(), "no build script");
    // the lock file is committed, and holds only crates from the pinned closure of arkworks and sha2
    let lock = fs::read_to_string(root().join("Cargo.lock")).expect("Cargo.lock is committed");
    let allowed = [
        "agc-plonk-verifier", "ahash", "allocator-api2", "ark-bn254", "ark-ec", "ark-ff", "ark-ff-asm", "ark-ff-macros", "ark-poly",
        "ark-serialize", "ark-serialize-derive", "ark-std", "arrayvec", "autocfg", "block-buffer", "cfg-if", "cpufeatures", "crypto-common",
        "digest", "educe", "either", "enum-ordinalize", "enum-ordinalize-derive", "fnv", "generic-array", "hashbrown", "itertools", "libc",
        "num-bigint", "num-integer", "num-traits", "once_cell", "paste", "ppv-lite86", "proc-macro2", "quote", "rand", "rand_chacha",
        "rand_core", "sha2", "syn", "typenum", "unicode-ident", "version_check", "zerocopy", "zerocopy-derive", "zeroize", "zeroize_derive",
    ];
    for line in lock.lines() {
        if let Some(name) = line.strip_prefix("name = \"") {
            let name = name.trim_end_matches('"');
            assert!(allowed.contains(&name), "Cargo.lock holds a crate outside the pinned list: {name}");
            for bad in ["gnark", "cgo", "bindgen", "cc", "cmake", "libloading", "pyo3", "jni"] {
                assert!(name != bad, "a Go/C bridge crate: {name}");
            }
        }
        assert!(!line.starts_with("source = \"git+"), "a git source in Cargo.lock: {line}");
    }
    for c in ["ark-bn254", "ark-ec", "ark-ff", "sha2"] {
        assert!(lock.contains(&format!("name = \"{c}\"")), "{c} missing from the lock");
    }
}
