#![no_main]
// Story 24.7: one line over `agc_fuzz_targets::checks::check_wallet_handshake` (the pair address and the 800 B handshake trailer). The properties are the check's.
agc_fuzz_targets::install_guard_allocator!();
libfuzzer_sys::fuzz_target!(|data: &[u8]| agc_fuzz_targets::checks::check_wallet_handshake(data));
