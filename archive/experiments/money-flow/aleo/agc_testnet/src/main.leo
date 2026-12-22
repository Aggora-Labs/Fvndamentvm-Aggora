// AGC test chain on Aleo (archive/experiments/money-flow/RULES.md). Same rule as archive/experiments/money-flow/noir/pay.
// A Note is a private Aleo record. A payment consumes one Note and makes two: one to the
// recipient and the change back to the payer. PUBLIC per payment: epoch, k, age, city, owed.
// The chain's finalize checks k against the frozen table and credits the city.
//
// ⛔ TEST CHAIN ONLY: `mint8`, `seed_k` and `set_epoch` have no access control, and the epoch is
// advanced by the harness rather than derived from block height.

const SCALE: u128 = 18446744073709551616u128;

program agc_testnet.aleo {
    record Note { owner: address, amount: u64, stamp: u32 }

    mapping city_in: u32 => u128;      // the 15,000 public city counters
    mapping k_table: u32 => u128;      // frozen k(age)
    mapping current_epoch: u8 => u32;

    @noupgrade
    constructor() {}

    // Genesis: 1,000 AGC notes, stamped epoch 0, eight wallets per transaction.
    fn mint8(o0: address, o1: address, o2: address, o3: address,
             o4: address, o5: address, o6: address, o7: address)
        -> (Note, Note, Note, Note, Note, Note, Note, Note) {
        let a: u64 = 1000000000000u64;
        return (Note { owner: o0, amount: a, stamp: 0u32 }, Note { owner: o1, amount: a, stamp: 0u32 },
                Note { owner: o2, amount: a, stamp: 0u32 }, Note { owner: o3, amount: a, stamp: 0u32 },
                Note { owner: o4, amount: a, stamp: 0u32 }, Note { owner: o5, amount: a, stamp: 0u32 },
                Note { owner: o6, amount: a, stamp: 0u32 }, Note { owner: o7, amount: a, stamp: 0u32 });
    }

    fn seed_k(public age: u32, public k: u128) -> Final {
        return final { Mapping::set(k_table, age, k); };
    }

    fn set_epoch(public e: u32) -> Final {
        return final { Mapping::set(current_epoch, 0u8, e); };
    }

    // One payment. The note, the recipient and the amounts stay private.
    fn pay(note: Note, public epoch: u32, public k: u128, public age: u32, public city: u32,
           to: address, v: u64) -> (Note, Note, Final) {
        assert(city < 34100u32);                      // the frozen roster (D-9)
        assert(note.stamp < epoch);
        assert(age == epoch - note.stamp);            // the published age is the note's true age
        let a: u128 = note.amount as u128;
        let owed: u128 = (a * (SCALE - k) + SCALE - 1u128) / SCALE;   // the MINIMUM owed
        assert(owed + (v as u128) <= a);
        let change: u64 = (a - owed - (v as u128)) as u64;
        let paid: Note = Note { owner: to, amount: v, stamp: epoch };
        let back: Note = Note { owner: std::ctx::signer(), amount: change, stamp: epoch };
        return (paid, back, final {
            assert(Mapping::get(k_table, age) == k);              // k is the table's value
            assert(Mapping::get(current_epoch, 0u8) == epoch);    // spent in the right epoch
            let prior: u128 = Mapping::get_or_use(city_in, city, 0u128);
            Mapping::set(city_in, city, prior + owed);           // demurrage to the city
        });
    }
}
