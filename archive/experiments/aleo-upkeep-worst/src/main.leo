// Q0 / G-1 — the TRUE worst case, split out of q0_upkeep so that program stays small.
//
// 2036 epochs is the longest a coin can age before k(n) floors (reference/phase1-math).
// Because Leo loop bounds are compile-time constants, EVERY spend pays for all 2036
// iterations whatever the coin's real age. This program exists to put a fee on that.
//
// ⛔ NOT the AGC implementation. A benchmark, and only that.

const SCALE: u128 = 18446744073709551616u128;

program q0_worst.aleo {
    mapping demurrage_in: u64 => u128;

    @noupgrade
    constructor() {}

    fn settle_loop2036(public amount: u128, public age: u32, public city: u64) -> Final {
        return final {
            let k: u128 = SCALE;
            for i: u32 in 0u32..2036u32 {
                let num: u128 = i < 6u32 ? 995u128 : 980u128;
                k = i < age ? k * num / 1000u128 : k;
            }
            let owed: u128 = (amount * (SCALE - k) + SCALE - 1u128) / SCALE;
            let prior: u128 = Mapping::get_or_use(demurrage_in, city, 0u128);
            Mapping::set(demurrage_in, city, prior + owed);
        };
    }
}
