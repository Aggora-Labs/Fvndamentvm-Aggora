program l2_probe_settle_real.aleo {
    mapping vk_store: u8 => [u8; 673];
    mapping root: u8 => field;
    @noupgrade
    constructor() {}
    // One real-size proof (957 B) against the batch circuit's real vk (673 B), held in state.
    fn settle_one(public ins: [field; 8], public pf: [u8; 957]) -> Final {
        return final {
            let vk: [u8; 673] = Mapping::get(vk_store, 0u8);
            assert(Snark::verify(vk, 2u8, ins, pf));
            Mapping::set(root, 0u8, ins[0]);
        };
    }
    fn settle_batch128(public ins: [[field; 2]; 128], public pf: [u8; 1024]) -> Final {
        return final {
            let vk: [u8; 673] = Mapping::get(vk_store, 0u8);
            assert(Snark::verify_batch([vk], 2u8, [ins], pf));
            Mapping::set(root, 0u8, ins[0][0]);
        };
    }
    fn settle_batch4(public ins: [[field; 8]; 4], public pf: [u8; 957]) -> Final {
        return final {
            let vk: [u8; 673] = Mapping::get(vk_store, 0u8);
            assert(Snark::verify_batch([vk], 2u8, [ins], pf));
            Mapping::set(root, 0u8, ins[0][0]);
        };
    }
}
