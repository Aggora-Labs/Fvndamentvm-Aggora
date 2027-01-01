# Security documents

Internal analysis, labelled `[CANDIDATE]`. **None of it is an external audit.** To report a problem, see [`../../SECURITY.md`](../../SECURITY.md).

| Document | Question it answers |
|---|---|
| [`crypto-assumptions.md`](crypto-assumptions.md) | What must be true of each primitive, and at what strength? |
| [`zk-and-encryption-arguments.md`](zk-and-encryption-arguments.md) | Why should the proofs and the encryption hide what they claim to? |
| [`wallet-threat-model.md`](wallet-threat-model.md) | Which attackers on the user's own machine are in scope? |
| [`launch-security.md`](launch-security.md) | How is a young chain protected, and when does that protection end? |
| [`incentives.md`](incentives.md) | What would a rational miner, pool or holder do against the rules? |
| [`supply-audit.md`](supply-audit.md) | How can anyone check that no coins were created secretly, and what does that check leave out? |
| [`soundness-break-playbook.md`](soundness-break-playbook.md) | What happens on the day someone can forge a proof? |
| [`quantum-playbook.md`](quantum-playbook.md) | What happens when a quantum computer threatens the curves used? |
| [`quantum-emergency-mode.md`](quantum-emergency-mode.md) | How could notes be moved without a proof? (Specified, not built) |

AGC is not quantum-safe, and AGC does not hide which node first sent a payment.
