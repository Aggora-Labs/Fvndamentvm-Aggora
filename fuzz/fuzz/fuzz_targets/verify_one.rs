#![no_main]
// Story 18.21 (criterion 9): one line over `agc_fuzz_targets::checks::check_verify_one`: the whole call, parse then verify under the committed one-input key.
agc_fuzz_targets::install_guard_allocator!();
libfuzzer_sys::fuzz_target!(|data: &[u8]| agc_fuzz_targets::checks::check_verify_one(data));
