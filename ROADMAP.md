# Roadmap

The order follows one rule: **settle everything that changes the frozen format, freeze it, then open the public testnet and go to auditors.** There are no dates, because the gates are conditions rather than deadlines.

| Stage | State | Exit condition |
|---|---|---|
| **1. Private network** | Done | All four mechanisms run together on ten nodes from a clean genesis ([`docs/operations/mvp-acceptance.md`](docs/operations/mvp-acceptance.md)) |
| **2. Specification freeze** | **In progress** | Every open question that affects the format is closed; a reader outside the project has examined the consensus changes; the authority keys exist |
| **3. Public testnet** | Not started | Independent operators run nodes for months under real load and open attack |
| **4. External audits** | Not started, **not funded** | Independent cryptographers review the circuits and verifier, and a second firm reviews the consensus code. Findings are fixed and re-checked |
| **5. Genesis** | Not started | A reproducible build, reproduced by people outside the project |

Two of the largest pieces of work, **a wallet for everyday people** and **aggora.org**, have no builder yet. They run beside the stages and are described [below](#work-that-has-no-builder-yet).

"Founder" in the tables means a decision or an act that only the founder can do. "Open" means anyone can take it: see [`CONTRIBUTING.md`](CONTRIBUTING.md).

## What is left in stage 2: the freeze

| Work | Who |
|---|---|
| Make every consensus rule an input to the genesis identity, so that two nodes with different rules refuse each other at once | Core team |
| Finish measuring the mining difficulty rule on ten nodes, then for about a week on two machines at the testnet's settings | Core team |
| Run the main network tests over a real link between machines. Most have run on one machine only | Core team |
| Settle each open finding that touches the frozen format | Core team |
| Decide who holds the Foundation's key and how many signatures a payment needs. A change after genesis needs an upgrade of the whole network | Founder |
| Create the hybrid post-quantum halves of the authority keys, offline and after a rehearsal. Mainnet and testnet carry placeholders today | Founder |
| Have someone outside the project read the consensus changes made since the internal reviews | Outside reader, not found yet |

## What is left before stage 3: the public testnet

| Work | Who |
|---|---|
| Name at least three operators of first-contact (seed) nodes, on separate networks | Founder, volunteers |
| Show that a stranger can mine at the testnet's difficulty, beside Monero and through P2Pool. So far this has run only as a trial on a private chain | Core team, miners |
| Create the testnet's 28,414 city keys, and build a small stand-in for aggora.org, so that testers can be paid by a city | Core team |
| Bring over the upstream Tari fixes to the network code | Open |
| Publish checked builds to download, and a guide that lets a new operator install, watch and upgrade a node without asking us | Open |
| Decide how testers get their first test coins | Founder |
| Close or accept every finding rated high. 20 were open in the [ledger](docs/decisions/ledger.md) on 23 December 2026, some of which may be out of date. Their details are withheld until a disclosure is decided ([`SECURITY.md`](SECURITY.md)) | Core team |

During the testnet we hold a stated load for weeks, measure what spam costs, count the nodes that keep full history, and attack the network ourselves.

## What is left before stages 4 and 5: audits and genesis

| Work | Who |
|---|---|
| Fund the audits and choose the auditors. Internal review does not replace them | Founder, supporters |
| Have the security benchmark run and scored by someone who built none of it | Outside reviewer |
| Take legal advice on launching a currency and on the Foundation. The project has no such advice on record | Founder, a professional |
| Create the 28,414 mainnet city keys offline, and write down how each is handed to its city as the city organises | Founder |
| Meet the launch gate: at least five independent operators have each mined a set share of the testnet's blocks. Until then no genesis time is announced ([`docs/security/launch-security.md`](docs/security/launch-security.md)) | Miners |
| Publish a genesis that people outside the project can rebuild and check | Everyone |

A young chain is the easiest to attack, because a large Monero pool could overpower it cheaply. The launch gate, the limits on any one pool and the founder's early checkpoints exist for that reason.

## Work that has no builder yet

### A wallet for everyday people

The [wallet](wallet/README.md) makes keys, proves payments on your own device and sends them with no company in between. It works only through typed commands, and it needs a node you trust. For most people these are still missing:

- **An app** for Android and iPhone in which a person can create a wallet, back it up and pay a friend within minutes. One mid-range Android phone has [made a proof in a few seconds](docs/research/phone-proving.md). Cheap phones, iPhones and proving in the background are not measured.
- **A node to rely on.** A phone cannot easily run one. The app needs a way to reach a node that does not put a company back in the middle, and that tells the node as little as possible.
- **Cheap scanning.** Payments are private, so a wallet must search the chain for its own. That costs battery and data, more as AGC grows.
- **Recovery people can manage.** 24 words are the only way back to the coins, and nobody can restore them.
- **An outside review** of the app, like the rest of the code.

The first step is a written design that settles how a phone reaches a node. An app is not needed to open the testnet, but AGC should not launch to the public without one.

### aggora.org

The chain moves the money. People decide on aggora.org which work a city pays for. The [contract between the two](docs/social-layer-contract.md) is written, and none of the site is built:

- proposals, juries drawn by lot, and the checking of each stage;
- signing awards with a city's key, and keeping those keys safe until cities take them over;
- a public record of every award, and of every reason the Foundation gives;
- a first city willing to try it.

## Where help matters most

1. **Cryptographers:** the two payment circuits and the Rust verifier ([`circuits/plonk/`](circuits/plonk/README.md), [`plonk-verifier/`](plonk-verifier/README.md)).
2. **Mobile developers:** the wallet app, starting with its design.
3. **Rust engineers who know Tari or Monero:** the inherited network code, sync and merge-mining.
4. **Web developers, and people who know participatory budgeting:** aggora.org.
5. **People with modest hardware:** measurements on phones, single-board computers and slow links.
6. **Node operators and miners** for the testnet, independent of the founder.
7. **Anyone who can help fund or arrange an audit.**

Ideas for later are in [`archive/ideas/future-ideas.md`](archive/ideas/future-ideas.md).
