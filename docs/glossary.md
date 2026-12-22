# Glossary

## Terms

| Term | Meaning |
|---|---|
| **AGC** | The currency, and its unit. 1 AGC = 1,000,000,000 base units |
| **AIP** | An AggoraCoin Improvement Proposal, in [`../proposals/`](../proposals/README.md) |
| **Award** | A city's signed promise to pay a person for a job, in stages |
| **Checkpoint** | A founder-signed statement that a block is part of the chain. It cannot move money |
| **City** | One of the 28,414 places on the roster. It has public counters, not coins |
| **Demurrage** | The loss of value of held coins: 995/1000 for each epoch |
| **Epoch** | 43,200 blocks, about one month |
| **Foundation** | A public account that mints a fixed amount each year, directed by the founder in this phase |
| **Handshake** | The 800 bytes added the first time one wallet pays another, which set up their later payment keys |
| **`k(n)`** | The fraction of value left after `n` epochs, read from a frozen table |
| **Merge-mining** | Using the same proof of work for Monero and AGC |
| **Note** | A private coin: a commitment in the note tree that only its owner can recognise |
| **Nullifier** | The public value that marks a note as spent without showing which note it was |
| **`owed`** | The decay due on a note, published when it is spent |
| **Roster** | The frozen list of cities and their yearly amounts |
| **Social layer** | aggora.org, where people decide what work a city pays for |
| **Term** | 25 years, after which the Foundation may adjust cities' yearly amounts within a ceiling |

## Labels

| Label | Meaning |
|---|---|
| `[CANDIDATE]` | Built and tested by the project. Not audited, not final |
| `[RESEARCH-GRADE]` | Not ready for any real use |
| `[MEASURED]` | Came from running code |
| `[DERIVED]`, `[ESTIMATE]` | Came from arithmetic or judgement |
| `[DECIDED]` | A ruling, with its decision id |

## Ids used before publication

| Id | What it is | Where to look |
|---|---|---|
| `D-nnn` | A decision | [`decisions/README.md`](decisions/README.md) |
| `DW-nnn` | A known issue or a piece of owed work ("deferred work") | [`decisions/ledger.md`](decisions/ledger.md) |
| `Story n.m`, `Epic n` | A unit of work | [`../archive/planning/stories.md`](../archive/planning/stories.md) |
| `Q-Cn` | An open question | [`decisions/open-questions.md`](decisions/open-questions.md) |
| `I-n` | An invariant | [`design.md`](design.md) §10 |
| `R-n`, `Gn` | Requirements and gates of the first design | [`../archive/eras/monero/`](../archive/eras/monero/README.md) |
| `AGC-nn`, `EA-nn` | Findings of internal security assessments, which are not published here | |

## Names in the records

Before publication the project was developed by its founder with AI assistants. Some of them were given names and roles for reviewing work. The records and some code comments still mention them:

| Name | Role it was given |
|---|---|
| Ege | Professor: research and economics |
| Heiko | Cryptographer |
| Jean | Adversary: attacks on privacy, consensus and incentives |
| Jawad | Attacks on the circuits and the verifier |
| Vikram | Attacks on the code inherited from Tari |
| Winston, Amelia, John, Mary, Murat | Architecture, development, product, analysis and testing |
| "The room" | Several of these reading the same question separately |

**These are AI personas, not people.** Phrases such as "Heiko's review" mean an AI-assisted internal review. None of it is an external review or an audit.

"The founder" is the project's owner. "The server" and "the laptop" are the two machines used in development.
