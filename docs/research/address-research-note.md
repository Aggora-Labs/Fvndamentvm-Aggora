# More than one address per wallet: not MVP (research note, D-906, Story 22.16)

`[RESEARCH-GRADE]` `[CANDIDATE]`. Written by reading, 2026-12-07; nothing built or run. Nothing here is external review (I-9).

## What is true today

A wallet has one address and gives it to every payer (`wallet/src/keys.rs::assemble`, `wallet/src/keys.rs::Address`). Any two who have it can tell they paid
one wallet, and anyone who has it can list the coinbases and Foundation payments made to its key. It does not by itself let them read other encrypted payments.

## What more addresses would and would not give

- They would stop one thing: two payers comparing address strings. Every part must differ (`pk`, `pk_d`, and after Story 24.7 the encapsulation key); one shared
  part links the addresses.
- The two-input circuit takes one spend key for both inputs (`circuits/plonk/payment2/circuit.go`), so coins under different addresses cannot be spent together.
  The wallet fragments. Joining them is a payment between one's own addresses, which can link them again, and each payer can recognise the later spend of the
  note it made (finding L6).
- Scanning work would grow with the number of addresses (not measured), against the founder's second priority. Encrypted finds are recorded under the one address key
  today (`wallet/src/scan.rs`), so it is more than a new derivation label.
- The coinbase and Foundation half of the leak is Story 22.12's, not this.

## What waits, and what closes

| form | can it be added after genesis? |
|---|---|
| Independent keys per address index, derived from the seed | **Yes.** Wallet only: no circuit, verification key or consensus change. Index 0 must stay what D-902 and Story 24.7 define |
| Addresses whose coins are spent together (one spend key with a diversifier, or a two-input circuit with two keys) | **Not cheaply.** `pk = H(sk)` with no diversifier and one key per two-input payment are in the circuits. It needs a new circuit: before genesis, inside Story 24.7a's one new key or before the Story 1.12 freeze; after genesis, a new body list (`docs/design.md` section 3.3) |

**The room recommends not widening Story 24.7a for it** (D-906). That closes the cheap window for the second form. The founder is told and may reverse this until
Story 24.7a has run (DW-1832).

**Today, without any change:** two wallets (two seeds) give two addresses. Their coins cannot be spent together, and moving coins between them, or using one node
and network address for both, can link them.

## Trigger: reopen on any of these

1. a holder, or a testnet report, says payers compared addresses, or a merchant, payroll or city use asks for an address per payer;
2. Story 22.12 builds scanning for several keys (the cost of an address index then needs measuring again);
3. any new payment circuit is designed (take the spend-together form into that design, or say why not).
