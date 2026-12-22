#![no_main]
// Story 21.16: one line over `agc_fuzz_targets::checks::check_wallet_state`; what it asserts is the check's.
agc_fuzz_targets::install_guard_allocator!();
libfuzzer_sys::fuzz_target!(|data: &[u8]| agc_fuzz_targets::checks::check_wallet_state(data));
