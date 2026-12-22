//! Story 16.13: the checks behind AGC's coverage-guided fuzzers.
//!
//! Every decoder a peer (or a hostile node, to the wallet) can reach has ONE `check_*` function here. A check takes the raw bytes a fuzzer (or a replay) offers and
//! asserts, for every input, the three properties of the story:
//!
//! 1. **no panic** (libFuzzer reports it; the replay uses `catch_unwind`; overflow is a panic: this crate builds with `overflow-checks = true`);
//! 2. **no single allocation sized by an attacker's length field** (the counting allocator of [`alloc_guard`]: at most `8 * len + 1 MiB`, or a per-decoder constant with its reason);
//! 3. **decode-then-encode is the identity** wherever an encoder exists (a second encoding of one value is a fork), and conversion idempotence for the proto messages,
//!    which are not canonical encodings.
//!
//! The checks are an ordinary library that builds and tests on the pinned stable toolchain; the libFuzzer targets (`fuzz/fuzz/fuzz_targets/*.rs`, one line each) need the pinned
//! nightly and are built only by `cargo fuzz`. Nothing under a release profile builds either. `[CANDIDATE]`: a clean run is evidence about the inputs tried, not proof (I-9).
pub mod alloc_guard;
pub mod checks;
pub mod registry;
pub mod sync_gate;
pub mod wallet_state;
