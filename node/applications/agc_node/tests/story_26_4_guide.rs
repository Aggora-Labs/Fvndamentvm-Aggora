// Story 26.4: the founder's guide (`docs/operations/testnet-key-sittings.md`) against the built `agc_sign` binary, and (DW-2338) the city commands driven
// through the real binary: what the flags mean once clap has read them, and what the guard reads from the real process.
//
// ⛔ No real key is here: every seed is made by the test's own run in a temporary directory, under a passphrase this file chose, and is deleted with it.
use std::{
    collections::BTreeSet,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const BIN: &str = env!("CARGO_BIN_EXE_agc_sign");
const GUIDE: &str = include_str!("../../../../docs/operations/testnet-key-sittings.md");
const PASSPHRASE: &str = "a throwaway passphrase for a test";

struct Out {
    ok: bool,
    stdout: String,
    stderr: String,
}

/// Runs the binary with the throwaway passphrase on stdin, and without the variables that mark a loop or agent session unless `vars` sets one.
fn run_with(args: &[&str], vars: &[(&str, &str)]) -> Out {
    let mut command = Command::new(BIN);
    command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy().into_owned();
        if name == "CLAUDECODE" || name.starts_with("BMAD_LOOP_") || name.starts_with("CLAUDE_CODE_") {
            command.env_remove(name);
        }
    }
    command.envs(vars.iter().copied());
    let mut child = command.spawn().expect("agc_sign runs");
    let _ = child.stdin.take().expect("piped").write_all(format!("{PASSPHRASE}\n").as_bytes());
    let o = child.wait_with_output().expect("agc_sign exits");
    Out { ok: o.status.success(), stdout: String::from_utf8_lossy(&o.stdout).into_owned(), stderr: String::from_utf8_lossy(&o.stderr).into_owned() }
}

fn run(args: &[&str]) -> Out {
    run_with(args, &[])
}

/// Every `agc_sign <command> ...` the guide tells the founder to type, as (command, its `--` flags).
fn guide_commands() -> Vec<(String, Vec<String>)> {
    let mut found = Vec::new();
    for (i, span) in GUIDE.split('`').enumerate() {
        // Odd pieces are inside backticks.
        if i % 2 == 0 {
            continue;
        }
        for part in span.split("agc_sign ").skip(1) {
            // The command ends where the shell's next word begins.
            let part = part.split(['|', ')', '>']).next().unwrap_or_default();
            let mut words = part.split_whitespace();
            let Some(command) = words.next().filter(|w| w.chars().all(|c| c.is_ascii_lowercase() || c == '-')) else { continue };
            found.push((command.to_string(), words.filter(|w| w.starts_with("--")).map(str::to_string).collect()));
        }
    }
    found
}

/// **The guide names only commands and flags the tool has.** A wrong flag in that page is met by a person, offline, with a real key in hand.
#[test]
fn story_26_4_every_command_and_flag_of_the_founders_guide_exists() {
    let commands = guide_commands();
    let names: BTreeSet<&str> = commands.iter().map(|(c, _)| c.as_str()).collect();
    for expected in ["keygen", "fingerprint", "city-key-public", "foundation-pay", "checkpoint", "verify", "city-seed-make", "city-table", "city-table-join", "city-table-check", "city-table-verify"] {
        assert!(names.contains(expected), "the guide was not read: no {expected} in {names:?}");
    }
    for (command, flags) in &commands {
        let help = run(&[command, "--help"]);
        assert!(help.ok, "`agc_sign {command}` is no command: {}", help.stderr);
        let known: BTreeSet<&str> = help.stdout.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).filter(|w| w.starts_with("--")).collect();
        for flag in flags {
            assert!(known.contains(flag.as_str()), "`agc_sign {command}` has no {flag}");
        }
    }
    // The two flags the guide forbids are never part of a command in it.
    assert!(commands.iter().all(|(_, flags)| flags.iter().all(|f| f != "--i-am-offline-anyway" && f != "--passphrase-fd")));
}

/// The shell lines of the guide that start with one of the comparison's three assignments or its test, in the page's order.
fn comparison_lines() -> Vec<&'static str> {
    GUIDE
        .split('`')
        .enumerate()
        .filter(|(i, span)| i % 2 == 1 && ["D=$ORIG", "P=$(", "S=$(", "[ ${#P}"].iter().any(|start| span.starts_with(start)))
        .map(|(_, span)| span)
        .collect()
}

fn bash(script: &str) -> String {
    let o = Command::new("bash").args(["-c", script]).stdin(Stdio::null()).output().expect("bash runs");
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// **No comparison of the guide says MATCH on two empty values** (two missing files give an empty string on both sides). The guide's own lines are run
/// with `ORIG` an empty directory; the test line is also run on two equal keys, so that a test that could never say MATCH does not pass.
#[test]
fn story_26_4_no_comparison_of_the_guide_matches_two_missing_files() {
    let lines = comparison_lines();
    assert_eq!(GUIDE.matches("echo MATCH").count(), 2, "one comparison a key sitting");
    assert_eq!(lines.len(), 8, "D, P, S and the test, for two sittings: {lines:?}");
    let dir = tempfile::tempdir().expect("a temp dir");
    for sitting in lines.chunks(4) {
        let script = format!("ORIG='{}'\n{}", dir.path().display(), sitting.join("\n").replace("~/agc_sign", BIN));
        let said = bash(&script);
        assert!(said.ends_with("MISMATCH\n") && !said.lines().any(|l| l == "MATCH"), "{script}\n{said}");
        let test = sitting[3];
        let key = "a".repeat(128);
        assert_eq!(bash(&format!("P={key}; S={key}; {test}")), "MATCH\n");
        assert_eq!(bash(&format!("P=; S=; {test}")), "MISMATCH\n");
    }
}

fn path(dir: &Path, name: &str) -> String {
    dir.join(name).to_string_lossy().into_owned()
}

/// **DW-2338.** `--rehearsal` reaches the store as a rehearsal and its absence as a real seed; a part and its verify go through the binary.
#[test]
fn story_26_4_the_city_commands_of_the_binary_mean_what_their_flags_say() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let common = ["--passphrase-fd", "0", "--i-am-offline-anyway"];
    let make = |out: &str, extra: &[&str]| {
        let mut args = vec!["city-seed-make", "--network", "testnet", "--first", "0", "--count", "2", "--out", out];
        args.extend_from_slice(extra);
        args.extend_from_slice(&common);
        run(&args)
    };
    let plain = path(dir.path(), "plain.seedstore");
    let refused = make(&plain, &["--rehearsal"]);
    assert!(!refused.ok && refused.stderr.contains(".rehearsal") && !Path::new(&plain).exists(), "{}", refused.stderr);
    let real = make(&plain, &[]);
    assert!(real.ok && real.stdout.contains("kind: real"), "{}{}", real.stdout, real.stderr);
    let practice = path(dir.path(), "p.seedstore.rehearsal");
    let made = make(&practice, &["--rehearsal"]);
    assert!(made.ok && made.stdout.contains("kind: rehearsal") && made.stdout.contains("cities: 0..2 (2 cities)"), "{}{}", made.stdout, made.stderr);

    let part = path(dir.path(), "p.part.rehearsal");
    let mut args = vec!["city-table", "--network", "testnet", "--seed-store", &practice, "--out", &part];
    args.extend_from_slice(&common);
    let table = run(&args);
    assert!(table.ok && table.stdout.contains("kind: rehearsal"), "{}", table.stderr);
    let mut args = vec!["city-table-verify", "--network", "testnet", "--seed-store", &practice, "--table", &part];
    args.extend_from_slice(&common);
    let verified = run(&args);
    assert!(verified.ok && verified.stdout.starts_with("ok: cities 0..2 of "), "{}{}", verified.stdout, verified.stderr);
}

/// **DW-2338.** The MainNet guard reads the real process: no flag, a session marker, and a standard input that is no terminal each refuse, with
/// nothing written.
#[test]
fn story_26_4_the_binary_guards_mainnet_with_what_the_real_process_shows() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = path(dir.path(), "m.seedstore");
    let base = ["city-seed-make", "--network", "mainnet", "--first", "0", "--count", "1", "--out", out.as_str()];
    let with = |extra: &[&'static str], vars: &[(&str, &str)]| {
        let mut args = base.to_vec();
        args.extend_from_slice(extra);
        let got = run_with(&args, vars);
        assert!(!got.ok && !Path::new(&out).exists(), "{args:?} {vars:?} was accepted");
        got.stderr
    };
    let e = with(&[], &[]);
    assert!(e.contains("--mainnet-ceremony"), "{e}");
    let e = with(&["--mainnet-ceremony"], &[("CLAUDECODE", "1")]);
    assert!(e.contains("loop or agent session") && e.contains("CLAUDECODE"), "{e}");
    let e = with(&["--mainnet-ceremony"], &[]);
    assert!(e.contains("real terminal"), "{e}");
}

/// **The practice run and the one-page checklist follow the guide.** `toolchain/practice_sittings.py` takes its commands from the guide and pins every
/// step: a step that has changed, a checklist short of a step, fails here until the script has learnt it. The check is also shown to say no.
#[test]
fn story_26_4_the_practice_script_and_the_checklist_follow_the_guide() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../toolchain/practice_sittings.py");
    let check = |extra: &[&str]| {
        let o = Command::new("python3").arg("-B").arg(&script).arg("--check-guide").args(extra).output().expect("python3 runs");
        (o.status.success(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let (ok, said) = check(&[]);
    assert!(ok, "{said}");
    let dir = tempfile::tempdir().expect("a temp dir");
    let other = path(dir.path(), "guide.md");
    for (from, to, named) in [
        // A command, a screen, and a step of the checklist.
        ("city-seed-make --network testnet --first 0 --count 28414 --out $ORIG", "city-seed-make --network testnet --first 0 --count 28413 --out $ORIG", "S4.2"),
        ("`ok: 28414 rows of 64 bytes, every half distinct`", "`ok: 28414 rows`", "S4.8"),
        (" · 14 verify spare", "", "[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16] for S4"),
    ] {
        assert_eq!(GUIDE.matches(from).count(), 1, "{from}");
        std::fs::write(&other, GUIDE.replace(from, to)).expect("written");
        let (ok, said) = check(&["--guide", &other]);
        assert!(!ok && said.contains(named), "{from} -> {to}: {said}");
    }
}
