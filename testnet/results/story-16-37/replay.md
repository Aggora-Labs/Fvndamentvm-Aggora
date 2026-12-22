# Story 16.37: the replay (T3)

Run 2026-11-16 on `main` (3387b796 plus this story's working tree), `[CANDIDATE]`, nothing clears I-9.

```
cd node && cargo test --release -p tari_core --lib -- --test-threads=1 --ignored story_16_37
```

Red: `story_16_37_a_payment_proved_on_one_network_is_refused_on_every_other ... FAILED`.
All 24 cases accepted: 6 directed pairs x 2 doors (admission, block) x 2 shapes (one-input, two-input). For example:

- LocalNet -> TestNet at TestNet's tip 11 (admission and block, one-input and two-input): ACCEPTED
- LocalNet -> MainNet at MainNet's tip 1445: ACCEPTED (all four)
- the other four pairs: ACCEPTED (all four each)

No scratch worktree was needed: the bug is real on `main`, so the test is red as it stands (the scratch step of the spec existed to show the test can fail; the real chains show it). The green control: `story_16_37_the_positive_control_...` passes, so the refusals in `result.md` before the root exists and after it left the window are the named root and epoch checks, not a malformed input.

Cause as read: a statement names a root, an epoch and a nullifier, and no network. With one miner key, the chains' note trees pass through the same root (LocalNet at height 7 = TestNet at 11 = MainNet at 1445), so a payment proved on one verifies on the others while that root is in the window. `roots.md` lists every shared root.
