# Instructions for coding agents

AggoraCoin is a privacy-preserving proof-of-work currency, before genesis and unaudited. Mistakes on consensus paths are permanent after launch, so prefer asking to guessing.

## Read first
- `docs/architecture.md`: components and how a payment flows.
- `CONTRIBUTING.md`: kinds of change, and what each needs.
- `docs/mechanisms.md`: normative. Its §2 is the only place a mechanism constant is defined.
- `docs/design.md`: the authority for everything else. §10 lists the invariants.

## Hard rules
- Never edit `Resources/`, `Public_keys/`, `genesis/MANIFEST.*`, `reference/phase1-math/*.bin` or `circuits/plonk/vk/`. Never regenerate them unless the task is exactly that.
- Never change a validity rule, a constant or anything in `toolchain/consensus_paths.txt` without an accepted proposal in `proposals/`. A commit that touches those paths names it (`AIP-nnnn`).
- No floating point, and no reordering of the per-step floor, in consensus arithmetic.
- `docs/note-encryption.md` is an input to the genesis manifest: moving or renaming it changes the genesis.
- Never skip, ignore, weaken or delete a test to make a change pass.
- Never call this software secure, audited or production-ready. The label is `[CANDIDATE]`.
- `archive/` is history. Do not edit `archive/eras/`, and do not treat anything there as current.
- No secrets, private keys or personal data in commits.

## Commands
- `make help` lists the targets. Run `make check` before you finish.
- Test by name, not by whole suite: `cargo test --locked --release -p <crate> <filter>`. The node's tests need `-- --test-threads=1`.
- Builds are heavy. Use `-j 4` on a machine with 16 GB of RAM or less.
- Each of `node/`, `wallet/`, `fuzz/`, `plonk-verifier/`, `poseidon2/`, `constants/` and `reference/phase1-math/` is its own cargo workspace; run cargo inside it.

## Style
- Follow the code around you. Do not reformat lines you did not change; much of the tree is deliberately not `rustfmt` output.
- New comments explain why, in plain words. Do not add `D-`, `DW-` or `Story` ids; use issue or AIP numbers.
- Documents use simple English, short sentences and relative links. `make check` validates the links.
