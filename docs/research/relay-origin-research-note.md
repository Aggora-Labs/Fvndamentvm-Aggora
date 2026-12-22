# Relay origin cover: not built (research note, D-906, Story 22.26a)

`[RESEARCH-GRADE]` `[CANDIDATE]`. Written by reading, 2026-12-07; nothing built or run for it. Nothing here is external review (I-9).

## What is true today

**AGC gives no origin privacy.** An admitted payment is sent whole, at once, to every active connection but the one it came from
(`node/applications/agc_node/src/agc_relay.rs::offer`). Blocks are pushed the same way, and get no origin cover **by design** (propagation speed).

## The figure, and what it does and does not show

`testnet/results/story-22-25/RESULTS.md`. Re-counted from the three `spy_log.jsonl` and `truth.json` files on 2026-12-07: first-seen named the true origin
for 116, 116 and 119 of 120 payments (351 of 360, 97.5 %; chance 10 %) and for 90 of 90 blocks.

- **Shows:** under today's relay, a spy holding one connection to every node names the origin on this test network, and distinct addresses do not change it.
- **Does not show:** anything about real latency, loss or routing (one machine; the first delivery's median lead was about 55 ms, and its make-up was not
  measured, so a real network may blur it by an unknown amount); a spy that reaches only some nodes; a node behind NAT; a sparse or large graph (here each node
  held 7 to 9 of the other 9); load; the home wallet's path; a better estimator than first-seen; **or what any fix would gain.** Three runs are three samples.

## Why a stem phase was not built (item 22.26b, 8 points, retired)

- It changes node behaviour, not consensus, so it can be added after genesis.
- Its cover is a crowd of honest nodes. At launch there will be few. (From the room's knowledge of Dandelion++, not re-read for this note, and not measured:
  an attacker chosen as the next hop sees the origin as its predecessor.)
- It does nothing against whoever watches the payer's own link, or against a borrowed node the wallet submits to. The shipped home preset has the wallet door
  off, so by default a holder borrows one.
- It costs 8 points and adds delay (the founder's second priority).

**This is not a small leak and must never be written as one.** A node's address tied to a payment ties it to the public city and, at age 1 or more, to the
spent note's amount.

## The cheaper measures that were looked at, none adopted

| measure | why not |
|---|---|
| Send one's own payment to one peer only, or only to outbound peers | By reading: when it comes back it is already held and is not relayed again (`chain_storage/agc_selector.rs`, the submit arm relays only what was admitted), so the one node that never delivers it to the spy is the origin |
| Delay at the origin alone | Nobody else can send it before the origin does, so the origin is still first |
| Random delays or a shuffled order everywhere | Only blurs; a spy with several connections takes the earliest and averages over a node's payments. Not measured |
| Not relaying to inbound peers | Likely cuts off nodes behind NAT. Not measured |
| Submitting through another node or a proxy | Moves who sees the address; it is not cover |
| Pinned peers only (`connect_only`, `config.rs`, exists today) | A stranger may no longer connect, but the pinned peer sees you, and it costs resistance to eclipse. Not measured, not advised as privacy |

**A candidate for whoever reopens this (the chair's, not examined by Heiko or Jean, not shown to work):** send one's own payment to one outbound peer, relay it
as any other node would when it comes back, and flood it after a timeout if it does not. It needs no new message, but it is new relay logic with a timer: a
one-hop stem. Measure it beside a full stem; do not adopt it unmeasured.

## Trigger: reopen on any of these (checked at Story 6.1 and again before mainnet)

1. evidence of a spy, or of harm from this leak, on a live network;
2. before any text or product promises network privacy;
3. an outside privacy reader asks for it;
4. at least 100 reachable nodes the project does not run, in at least 25 IPv4 /16 ranges, **and** a shipped default path on which a holder submits through
   their own node `[ESTIMATE]` (Jean's thresholds; Heiko put the size at a few hundred);
5. a measurement with a spy that reaches only some nodes shows a stem would help materially.

## Conditions if a stem is ever built

Fanti et al. 2018's known pitfalls (an embargo timer, per-epoch routing); a stem pool of its own that no peer can probe (DW-1400, DW-1401); a stem node relays
the later flooded copy normally, or the silent nodes draw the path; own and relayed items indistinguishable; a rebroadcast rule (DW-1830); Story 22.25's runs
repeated, with a partial spy; no added bandwidth (I-10).

## The wording approved for the figure (Story 22.29 places it)

"On a test network of ten nodes on one machine, with no network latency, a spy connected to all ten named the sending node of 351 of 360 payments. This says
nothing about a real network or about a spy that reaches only some nodes."
