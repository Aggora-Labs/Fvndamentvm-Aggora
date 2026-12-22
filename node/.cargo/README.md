# The advisory gate (Story 12.8)

CI job `audit` in the root `.github/workflows/ci.yml` runs `cargo audit --file Cargo.lock` from `node/`
(`cargo-audit` 0.22.2, `--locked`) with `node/.cargo/audit.toml` as the ignore list, on every push and
pull request. It fails on any vulnerability in `node/Cargo.lock` that is not in the ignore list. Softer
kinds (`unmaintained`, `unsound`, `yanked`) are reported, not denied, as in the inherited Tari workflow.

A second step, `testnet/scripts/audit_gate_osv.sh` (`osv-scanner` 2.6.0, pinned and sha256-checked, ignore list
`node/osv-scanner.toml`), reads GitHub advisories (GHSA) and fails on any finding that carries no RUSTSEC id; findings
that do carry one are `cargo audit`'s to judge. The job also runs **daily on a schedule** (`ci.yml` `schedule:`), so an
advisory published against an unchanged lock is seen within a day (GitHub pauses scheduled workflows after 60 days without repository activity). Every other CI job is skipped on that trigger.

`testnet/scripts/audit_gate_plant.sh <real|hickory|atty|gitrustls|blake2pre>` runs the whole gate on a planted copy of
the lock: `hickory` (hickory-resolver 0.26.1, three GHSA-only advisories) FAILS it, `real` PASSES. CI checks both.

Its self-test is `testnet/scripts/audit_gate_selftest.sh`: it pins `rustls` back to the vulnerable
`0.23.45` in a copy of the lock and requires `cargo audit` to FAIL on it.

## What it does NOT cover

- **Unsound advisories pass.** Only vulnerabilities deny; `unmaintained`, `unsound` and `yanked` are warnings. tokio 1.52.3
  carries RUSTSEC-2026-0386 (`AsyncFd::new`, unsound; fixed in 1.53.3 or 1.51.6): not bumped, and no `AsyncFd` call was found
  in the AGC tree.
- **Git and `[patch]` sources skip the check entirely** (neither tool matches non-crates.io sources). The live case is
  `liblmdb-sys` (`node/Cargo.toml` `[patch.crates-io]`, the Tari LMDB fork, C code no database covers).
- **GitHub-only advisories are covered only by the osv-scanner step**, and only as well as OSV's data: a GHSA that OSV does
  not yet carry, or that has no package mapping, is not seen. Its ignore list is `node/osv-scanner.toml`.
- **Timing: commits land before the gate reports.** The loop and the founder commit to `main` directly, so a red audit lands
  after the merge: a signal, not a gate.
- ~~`barretenberg-rs`~~: removed from every lockfile by Story 14.8 (the node verifies in process with the pure-Rust `plonk-verifier/`, which has its own pinned, audited-by-nobody dependency list: `plonk-verifier/Cargo.toml`).
- **The bundled C Tor** (`libtor-src` 47.13.0+0.4.7.13): neither database tracks C Tor.
- The two ledger-wallet lockfiles under `node/applications/minotari_ledger_wallet/` (not built).
- `node/.github/workflows/audit.yml` is inherited from Tari and INERT: GitHub reads only the root
  `.github/workflows/`.

Evidence: an internal planning record (not published) §6-§8.
