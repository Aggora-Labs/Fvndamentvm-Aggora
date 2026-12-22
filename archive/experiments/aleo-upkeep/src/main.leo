// Q0 / G-1 benchmark — does a frozen k(n) table beat computing the rule?
//
// archive/eras/aleo/phase-1.md §0 asked one question: what does settling demurrage on ONE spend
// cost, and is it O(1) in the coin's age? This exists to answer it with numbers
// from the compiler rather than with an argument.
//
// ⛔ NOT the AGC implementation. A benchmark, and only that.

// 2^64 — the fixed-point scale. NOT 1e18; the Monero-era prototype is stale.
const SCALE: u128 = 18446744073709551616u128;

program q0_upkeep.aleo {
    // The genesis-frozen decay table. §0.3 option C.
    mapping k_table: u32 => u128;
    // A city's public accounts. §3.2 — counters that only ever rise.
    mapping demurrage_in: u64 => u128;

    @noupgrade
    constructor() {}

    // ── OPTION C — one table read, O(1) in the coin's age ────────────────
    fn settle_table(public amount: u128, public age: u32, public city: u64) -> Final {
        return final {
            let k: u128 = Mapping::get_or_use(k_table, age, 0u128);
            // owed = the MINIMUM integer with owed*2^64 >= amount*(2^64 - k).
            // §4.1: the slack must be minimal and deterministic, or nodes fork.
            let owed: u128 = (amount * (SCALE - k) + SCALE - 1u128) / SCALE;
            let prior: u128 = Mapping::get_or_use(demurrage_in, city, 0u128);
            Mapping::set(demurrage_in, city, prior + owed);
        };
    }

    // ── OPTION A — compute the rule. 120 epochs = TEN YEARS only. ────────
    // The true worst case is 2036 epochs (reference/phase1-math).
    fn settle_loop120(public amount: u128, public age: u32, public city: u64) -> Final {
        return final {
            let k: u128 = SCALE;
            // ⚠️ Leo forbids reassigning from a conditional scope in a final
            // block, so this must be a ternary — which means the multiply runs
            // on EVERY iteration whatever the coin's real age.
            for i: u32 in 0u32..120u32 {
                let num: u128 = i < 6u32 ? 995u128 : 980u128;
                k = i < age ? k * num / 1000u128 : k;
            }
            let owed: u128 = (amount * (SCALE - k) + SCALE - 1u128) / SCALE;
            let prior: u128 = Mapping::get_or_use(demurrage_in, city, 0u128);
            Mapping::set(demurrage_in, city, prior + owed);
        };
    }

    // ── OPTION A, one year only — to show how cost scales with the bound ─
    fn settle_loop12(public amount: u128, public age: u32, public city: u64) -> Final {
        return final {
            let k: u128 = SCALE;
            for i: u32 in 0u32..12u32 {
                let num: u128 = i < 6u32 ? 995u128 : 980u128;
                k = i < age ? k * num / 1000u128 : k;
            }
            let owed: u128 = (amount * (SCALE - k) + SCALE - 1u128) / SCALE;
            let prior: u128 = Mapping::get_or_use(demurrage_in, city, 0u128);
            Mapping::set(demurrage_in, city, prior + owed);
        };
    }


    // ── Correctness: the two paths must agree, or the benchmark is meaningless ──
    // Pure, off-chain, returns the value so it can be compared directly.
    fn owed_from_k(public amount: u128, public k: u128) -> u128 {
        return (amount * (SCALE - k) + SCALE - 1u128) / SCALE;
    }

    fn owed_by_loop(public amount: u128, public age: u32) -> u128 {
        let k: u128 = SCALE;
        for i: u32 in 0u32..120u32 {
            let num: u128 = i < 6u32 ? 995u128 : 980u128;
            k = i < age ? k * num / 1000u128 : k;
        }
        return (amount * (SCALE - k) + SCALE - 1u128) / SCALE;
    }

    fn k_by_loop(public age: u32) -> u128 {
        let k: u128 = SCALE;
        for i: u32 in 0u32..120u32 {
            let num: u128 = i < 6u32 ? 995u128 : 980u128;
            k = i < age ? k * num / 1000u128 : k;
        }
        return k;
    }

    // Genesis seeding. Not a per-spend cost.
    fn seed(public age: u32, public k: u128) -> Final {
        return final { Mapping::set(k_table, age, k); };
    }
}
