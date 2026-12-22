#![no_main]
// Story 19.8: one line over `agc_fuzz_targets::checks::check_monero_extra_field`: no panic, bounded reservation, equal to the monero library's own parser.
agc_fuzz_targets::install_guard_allocator!();
libfuzzer_sys::fuzz_target!(|data: &[u8]| agc_fuzz_targets::checks::check_monero_extra_field(data));
