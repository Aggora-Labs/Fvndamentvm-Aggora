# `archive/eras/monero/` — the Monero-era plan, in full

**This is the design AGC had while it was a Monero fork.** It was moved here wholesale on
2026-09-17, a few days after the founder decided (2026-09-12) to rebase the project onto **Aleo**.

## Read this first

⛔ **[`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) is the canonical register** — per-document
standing for everything in this folder, what the move to Aleo preserved, what it broke, and
what stayed behind in the Monero-era repo. **Every other file here predates the move, so a
status line in one of them is not evidence.**

## Why the whole plan is in one quarantined folder rather than filtered

**Most of it is still right.** The purpose, the invariants, the economics, the four
elements, the reasoning that killed every rejected idea — none of that was ever
Monero-specific. What changed is the base underneath it.

Filtering would have cost more than it bought. Splitting the live documents from the
Monero-specific ones would have broken **~90 cross-references**, and a partial link rewrite
is worse than none. So everything moved together, every internal link still resolves, and
each document carries its own Aleo standing at the top.

**The keystone is [`AGC-core-requirements.md`](AGC-core-requirements.md)** — written
deliberately to outlive a change of framework, and it did.

## What goes where now

- **`archive/eras/monero/`** — this folder. The Monero-era plan. Cite it; don't build from it unedited.
- **`docs/`** — does not exist yet. **The Aleo design goes there when it is written**, and
  it should be written *from* `AGC-core-requirements.md`, not by editing these files in place.

⚠️ **A path written `docs/…` anywhere in this project — in an agent's memory, a session
log, an older document — means this folder.** The rename happened on 2026-09-17 and those
references were deliberately left alone, because many of them are dated records of work and
rewriting a record falsifies it.

## The first question waiting

**Air, Water, Earth and Fire each name *miners* as a counterparty, and Aleo has none.**
Four mechanisms, one hole. Nothing downstream can be specified around it.
