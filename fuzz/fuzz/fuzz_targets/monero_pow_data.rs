#![no_main]
// Story 19.8: one line over `agc_fuzz_targets::checks::check_monero_pow_data`: no panic, no allocation sized by a length field, accepted implies canonical re-encoding. Story 16.34's R16 merge-mining target is this one.
agc_fuzz_targets::install_guard_allocator!();
libfuzzer_sys::fuzz_target!(|data: &[u8]| agc_fuzz_targets::checks::check_monero_pow_data(data));
