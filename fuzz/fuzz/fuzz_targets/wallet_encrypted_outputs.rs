#![no_main]
// Story 16.13: one line over `agc_fuzz_targets::checks::check_wallet_encrypted_outputs`. The three properties (no panic, no allocation sized by a length field, decode-then-encode identity) are the check's.
agc_fuzz_targets::install_guard_allocator!();
libfuzzer_sys::fuzz_target!(|data: &[u8]| agc_fuzz_targets::checks::check_wallet_encrypted_outputs(data));
