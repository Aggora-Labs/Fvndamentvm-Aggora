# Attack-lessons checklist (D-218)

One page. Every story's dev pass and reviewer answers these before `done`. Each rule is a class that an attacker (Vikram, Jawad) has already broken once after a story landed. Sources: `23-10-2026-vikram.md`, `24-10-2026-vikram.md`, Jawad on 10.4a. No attack here is external review (I-9).

**How to use it.** For each rule, write in the spec's Change Log either `n/a: <why>` or the test name that answers it. A reviewer who finds a rule unanswered raises it as a finding. A new attack class is added here in the same commit that records the attack.

| # | Rule | The question to ask | Where it bit |
|---|------|---------------------|--------------|
| 1 | **No skippable check.** A security check must sit on the only path, not on an opt-in one. | Can the sender leave the field out, choose the lighter path, or send the claim after the gate? | 12.3: sync gated on a claim the peer could omit |
| 2 | **No budget keyed on a free key.** A quota, score or seed budget is only as strong as the cost of a new key. | Who can mint this key for free? What does ten thousand of them do? If the key earns something (credit, score, slot), can a free key evict it, and did earning cost work? Is the EVENT that grants protection (a dial, a mark, a pool slot) itself free to trigger: trace what feeds the choice, since a choice is only as scarce as its inputs. Does eviction from a protected set demote what was earned, or destroy it? Is a slot held by continued use, or by arriving first? | 12.2: per-node-id seed budget; 12.16: a credit ledger flushed by free ids (D-219); 12.26: a free dial evicted and destroyed a dialled holder's credits (D-220) |
| 3 | **A defence must not hurt honest peers.** | Can a peer that sends only valid data reach the penalty? What does real use cost it? (I-10) | 12.4: over-budget got an honest relayer banned for 2 h; branch sync tripped `StalledStream` |
| 4 | **A failure must kill or heal, never leave a zombie.** | If this task panics or this thread dies, does the node still say "ready"? Who notices, and after how long? Does it also hang (blocked read, lock, disk)? A heal that restarts makes every peer-reachable panic a repeatable remote restart: is any reachable? | 12.6, 12.17: node ready but its chain-model thread dead; 12.17: a hung thread is still a zombie (D-219) |
| 5 | **A tooling failure is not the block's fault.** | Does an error from a helper (hasher, `bb`, disk) convert into "bad block", "bad proof" or a ban with `?`? | 13.1, 13.2 |
| 6 | **A test must cover what it names.** | Mutate the code under test: does the test go red? Does the gate cover every target, or only the one the author thought of? | 12.7 target selection; 12.8 gate checked RustSec only |
| 7 | **Leave the suite green.** | Since D-838 (2026-11-27) a story runs only its named tests (consensus and circuit stories: the touched crates' suites); the whole suite is the 20-story batch. Answer `n/a: D-838` outside that class. | 12.7 left it red |
| 8 | **An off-by-one at every caller.** | List every caller of the changed function (template, mempool, block validation, reorg/replay). Is the height or bound the same at each? | 12.9 |
| 9 | **Inherited behaviour is guilty until read.** | What did upstream Tari do here, and does the fork still call it? (read upstream first) | 12.5a, 12.6 |
| 10 | **Edges: 0, MAX, empty, exact limit.** | Is there a test at `0`, `u64::MAX`, empty input, and one past the limit? | 12.9 |
| 11 | **Policy is not consensus.** | Does this change what is a valid block? If yes, name it loudly; if no, prove no consensus path reads it. | 13.5 |
| 12 | **Name the unproven assumption.** | What does this fix rely on that no test proves? Write it as a clearance line. | every report's "Clearances" |

**Cost rule (D-26, I-10).** If a rule's answer is "a single party can raise node cost without real use", the story fails regardless of the other eleven.

**Ownership.** The reviewer law's "Attack-lessons checklist" section points here (D-218). Specs written from 12.18 on cite it in their Done-When. Update this file when a new attack class lands; do not renumber rules (specs cite them by number).
