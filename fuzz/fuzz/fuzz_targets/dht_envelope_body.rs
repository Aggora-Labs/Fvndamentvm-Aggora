#![no_main]
// Story 20.20: one line over `agc_fuzz_targets::checks::check_dht_envelope_body`. The three properties (no panic, no allocation sized by a length field, decode-then-encode identity or the fixed point of a protobuf message) are the check's.
agc_fuzz_targets::install_guard_allocator!();
libfuzzer_sys::fuzz_target!(|data: &[u8]| agc_fuzz_targets::checks::check_dht_envelope_body(data));
