program l2_probe_da_size.aleo {
    mapping m: u8 => field;
    @noupgrade
    constructor() {}
    fn u8_64(public d: [u8; 64]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn u8_256(public d: [u8; 256]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn u8_512(public d: [u8; 512]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn u8_1024(public d: [u8; 1024]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn u8_2048(public d: [u8; 2048]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn f_2(public d: [field; 2]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn f_8(public d: [field; 8]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn f_32(public d: [field; 32]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn f_64(public d: [field; 64]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn f_128(public d: [field; 128]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn f_256(public d: [field; 256]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn f_512(public d: [field; 512]) -> Final { return final { Mapping::set(m, 0u8, 1field); }; }
    fn f_0(public x: field) -> Final { return final { Mapping::set(m, 0u8, x); }; }
}
