program l2_probe_vk_mapping.aleo {
    mapping vk_store: u8 => [u8; 2048];
    mapping root: u8 => field;
    @noupgrade
    constructor() {}
    fn set_vk(public vk: [u8; 2048]) -> Final {
        return final { Mapping::set(vk_store, 0u8, vk); };
    }
    // Per batch: only the proof and the public inputs travel. vk is read from state.
    fn settle_batch(public ins: [field; 4], public pf: [u8; 2048]) -> Final {
        return final {
            let vk: [u8; 2048] = Mapping::get(vk_store, 0u8);
            assert(Snark::verify(vk, 1u8, ins, pf));
            Mapping::set(root, 0u8, ins[1]);
        };
    }
}
