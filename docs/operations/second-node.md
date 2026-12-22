# Choosing a second node that is really someone else's (Story 21.32) `[CANDIDATE]`

**Who this is for.** A holder who runs the AGC wallet against their own node and has to choose a second one (`--second-node`). It takes five minutes. It is advice about reducing one risk, not a guarantee, and nothing in it is audited (I-9).

**The rule behind it (D-803).** Your wallet trusts your own node. A second node, chosen by you and never by the wallet, is there so that a lie by one of them can show up as a difference between the two. That only works if the second node is **independent** of the first. This page says what that means, what the wallet can and cannot tell about it, and how to choose.

## 1. What independence means

Two nodes are independent when nobody and nothing can change both of their answers at once. There are three places where two nodes can turn out to be one, and a fourth worth one line.

**Operator.** Who runs the node. Whoever runs a node can be made, paid or tricked into serving you a false chain. One person or one company running both nodes is one point of failure, whatever machines they sit on. *Case:* a friend runs a node and tells you they also run "the other one for the neighbourhood". The two have one operator. Asking both is asking your friend twice.

**Host.** The machine, and the company or person that provides it. Two nodes on one machine, in one datacentre account, or on one hypervisor fail together, and so does anything done to the provider. Two addresses that have an IP address in common are one machine: that is what the wallet looks for. *Case:* two names that point at one rented server are one host, however different the names look.

**Network path.** What sits between you and each node. If both links are plaintext (not encrypted), one intermediary on the path can rewrite both answers: a shared office network, one VPN exit, one rewriting proxy. Two plaintext links that share any hop (the first, the last or one between) are, for this purpose, one link, and two plaintext links from your own machine always share its first: your router. An encrypted link where the node's certificate is pinned (Story 21.24b) or an SSH tunnel (Story 21.24a) is the answer to a reader or rewriter on the path.

**Software, said once.** Two nodes running the same build share its bugs. The wallet cannot tell.

### Three worked cases

1. **Two names on one rented server.** Both are the same host, and probably the same operator. The wallet sees two names. If they resolve to a common address and the same port, it refuses them as one node; a common address on another port, it says "one machine"; if the provider puts them on different addresses, it says nothing. **Not independent.**
2. **Your own node, and your neighbour's, both reached over your shared router, unencrypted.** Two operators and two machines, but one network path: whoever controls the router sees and can rewrite both. **Independent in operator and host, not in path.** An encrypted link to at least one of them is what repairs it. (The wallet refuses a plaintext link beyond your own machine unless you pass `--allow-plaintext`, so this case needs that flag, which is for a lab and never for a real balance: `wallet/README.md`.)
3. **A friend's node in another country, reached over an SSH tunnel to the friend's machine (Story 21.24a).** A different operator, a different host, a different path, and an intermediary on the path cannot rewrite the answer. **Independent in all three**, as far as you can know it. (Whether the friend is who you think, and whether the node is run honestly, remains a judgement about a person.) Two things the wallet will do here: it sees the tunnel's near end, a loopback address, so if your own node is a loopback address too it says the two are "one machine", because it sees where the tunnels start and not where they end; and a pinned certificate (Story 21.24b) cannot replace the tunnel for this case today, because the wallet takes one pin per command and holds every node address of that command to it, so two nodes with two certificates cannot both be pinned.

## 2. What the wallet can tell, and what it cannot

**What it can tell.** Each of these is a check in the wallet's code, and a refusal or a line you can read:

- The **same endpoint** is refused: two spellings of one address (a name and its address, `localhost` and the loopback address) are one node (`wallet/src/twonodes.rs::classify_with`, `check_addresses_with`).
- The **same machine** is said, not refused: two loopback addresses, or two addresses with an IP in common, are one machine and one operator, and "two nodes on one machine show nothing about independence" (`wallet/src/words.rs::same_machine`).
- A name that **does not resolve** is refused by name, and never read as "different".
- The **same identity key** is refused (`compare_identity`). This catches a mistake only: a proxy passes the key along, and one operator can run two keys.
- The two nodes' **block hashes and note roots are compared** over whole header windows that end at their common tip, at every run, and the first height where they differ is named. The second node is sent range requests and never a payment (`compare_at_common_tip`).
- A **plaintext address beyond this machine is refused** unless you pass `--allow-plaintext` (`wallet/src/grpc.rs::check_node_address`).
- For an encrypted address, a **pinned certificate** names the machine you reached. One pin covers every node address of a command (Story 21.24b; `wallet/README.md`).

**What it cannot tell** (the wallet's own words for the first, third, fourth and fifth lines are `wallet/src/words.rs::TWO_NODES_CANNOT_SHOW` and `COMPARE_NOT_PROOF`; the provider line is this page's):

- **One operator running two nodes.** The wallet sees addresses, keys and answers. It does not see people or companies.
- **A provider.** Two addresses at one provider look different.
- **One intermediary on two plaintext links** (Story 21.14's rewriter shows it working).
- **Two nodes that serve one invented chain consistently.** Two nodes that agree are not proof.
- **A chain with more work than the honest one.** The wallet checks no proof of work (Story 21.27).

The wallet cannot see operators, hosts or paths. It checks the things you can type: addresses, keys and the answers. Choosing the second node is therefore your judgement, and the rest of this page is how to make it.

## 3. Why one machine, or one intermediary, adds nothing

A second node on the same machine, or behind the same intermediary, is not a second witness. It is the same witness twice. A check that cannot fail is not a check: if one party can make both answers agree, then "they agree" tells you nothing you did not already know. The wallet still runs the comparison and still says what it found, and it will catch a node that is honestly wrong or misconfigured. It cannot catch a lie that one party tells in both places.

## 4. What to do

- The best second node is run by a person or an organisation **you can name**, who is **not** the operator of your first node, on a **different provider**, in a **different place**, reached over a **different network path**.
- Ask yourself: *could one phone call, one court order or one mistake change both answers?* If yes, they are one node for your purposes.
- Your own node plus one a friend runs is better than two public ones.
- Two nodes you run yourself, on two machines in your own house, are **one operator and one network path**. They help only against the fault of one machine.
- Prefer an encrypted link. To a second node that is someone else's, that is today an SSH tunnel to their machine (Story 21.24a); a pinned certificate (Story 21.24b) suits your own node, since one pin covers both addresses of a command. Take the tunnel's host key, or the pin, from the operator directly (in person, or on a channel you already trust), never over the path you are trying to protect.
- Keep your receipts (`agc-wallet receipt`): they are yours, whatever any node says later.

## 5. Where to find one

**No list of public nodes exists yet, and none is offered here.** A list can be written only after the project names its operators, people and organisations who run nodes in the open on different hosts and networks, and that is a decision of the project's director (D-837 R1; the seed nodes of epics.md story 20.27b; DW-1069). Until then:

- The way to find a second node is the way of section 4: **a person you can name**.
- A list of nodes found anywhere else is not the project's, and the wallet does not vouch for it.
- The project's own server may one day run **one** public node (D-837 R1). If it does, it will be labelled as the project's, **never as independent**, and a holder who uses it as the first node must not take it as the second. No such node is announced.
- The wallet has **no default node**: every command that takes `--node` says it needs one (`wallet/src/main.rs`). It never chooses a second node for you either. That is deliberate: a default is a single point of trust you never chose.

When the project names operators, this section will list them with the date, the operator's own statement of host and network, and the words "named by the project", never "vetted".

## 6. What a second node learns

A second node learns something from the requests you send it, as your own node does: which block ranges you ask for, when, and from which address. It is never sent a payment, a nullifier or a commitment. The rows that state this, and what is not yet accepted, are in `docs/design.md` section 7 (the privacy statement, the second-node rows). This page repeats no figure from it.

## Where this is read from

`docs/README.md` (the index), `wallet/README.md` (item 3 of "What this wallet trusts"), `docs/wallet/wallet-ux.md` (section 6.5 and the `--second-node` paragraph), `docs/design.md` (section 7a, "What a second node adds"), and the wallet itself, which names this page whenever a second node is used.
