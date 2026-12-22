# Story 14.10: findings index (2026-11-16)

Attackers: Jawad (circuit, setup, verifier), Heiko (verifier, codec, zero-knowledge), Jean (economics, junk, advisories), run as background agents by the orchestrator under D-43; nothing here is external review (I-9). Full records: `jawad.md`, `heiko.md`, `jean.md` in this folder; their scratch tests are under `jawad/`, `heiko/`, `jean/` (keys, binaries and build output left out; `jawad/README-run.txt` says how to run them; they are copies, not yet wired into the repo's test targets).

**Result: no soundness or under-constraint break, no codec or verifier break, no zero-knowledge break found. Nothing is unfixable (D-233 §5 not triggered). This is not a certificate.**

| id | who | sev | what | disposition |
|---|---|---|---|---|
| J1 | Jean | medium | junk budget is a cap, not a reservation: fresh-key junk starves an established peer | carried: DW-1017 (before a public TestNet) |
| J2 | Jean | low | zero-penalty refusals have no per-sender rate | carried: DW-1018 (DW-804's measurement still owed) |
| J3/J4 | Jean | info | a pairing-failing junk proof costs the node a full verify; stale §9 figures | DW-1019 |
| H1,H2,J-5 | Heiko, Jawad | low | README asymmetry list incomplete; verify_parsed/seam/Proof fields public | DW-1020 (DW-809/810/816 stay open until it lands) |
| H3 | Heiko | info | a second valid proof for a seen statement is impossible without the witness | DW-815 RESOLVED |
| H5 | Heiko | low | committed real-payment corpora are default-mode proofs | DW-1021 |
| H6 | Heiko | info | the 16.2 A.4 "sufficiency" step closed by derivation (`[ARGUED]`, ROM) | in `heiko.md` |
| H8 | Heiko | low | a two-input payment leaks an inequality on amounts | DW-1022 (padding is the founder's) |
| J-1 | Jawad | low | mutant survivors' explanation circular; both owed range checks removed is unsound | DW-1023 (kill witness written) |
| J-2 | Jawad | low (medium if a root is shared) | no network id in a payment's statement | DW-1024; a genesis move is P5 (founder), with 1.12 |
| J-4 | Jawad | info | known-tau SRS passes structural checks; only the pins refuse it; FindPins takes the nearest pins.env | DW-1026 |
| T5 | Jean | low | 15 advisory rows, none reaches AGC; govulncheck owed | DW-1025 |

# What was NOT attacked (T7)

Not attacked, with the reason: the Ignition ceremony and the honesty of its participants (out of scope); gnark's and PLONK's own soundness and Poseidon2 as a primitive (external review's work, I-9); multi-wire under-constraint beyond the single-wire sweep (time); the PLONK paper's zero-knowledge section (not read; DW-864 stays open on that point); side channels in the prover and on phones (skill and time); wallet-side encryption, 16.2 Part B (Heiko, not this sitting); a miner's CPU/RSS under a live flood on a running LocalNet node (the machine was loaded and the tree was not editable: driven in simulation on the real `junk_defence.rs` and the verifier timed in-process only); DW-804's pre-admission parse cost per byte and the host thread under unscored refusals; the comms layer (connection churn, handshake cost, inbound slots), gRPC and HTTP/2 limits; compact-relay announcements under junk headers (4.7) beyond reading its checks; the proof-of-work gate; wallet-side economics; `median_sim.py` and the median/surge parameters; two-input junk per list measured (read only); the Go standard library advisories (`govulncheck` not installed); the per-advisory pages of the rows read from the listing's titles; a re-run of `mutants.py`/`mutants2.py` (35 minutes) and of the Go oracle; AVX-512 determinism beyond one second CPU class (DW-805); a commitment smuggled by a later dependency bump.
