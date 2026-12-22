#![no_main]
// Story 19.8: one line over `agc_fuzz_targets::checks::check_monero_merkle_proof`: no panic, no allocation sized by a length field, the node accepts a proof only in its canonical encoding.
agc_fuzz_targets::install_guard_allocator!();
libfuzzer_sys::fuzz_target!(|data: &[u8]| agc_fuzz_targets::checks::check_monero_merkle_proof(data));
