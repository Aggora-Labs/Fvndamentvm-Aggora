program l2_probe_verify.aleo {
    mapping root: u8 => field;
    @noupgrade
    constructor() {}
    // Validity rollup: L1 verifies one Varuna proof per batch, then stores the new state root.
    fn settle_snark(public vk: [u8; 2048], public ins: [field; 4], public pf: [u8; 2048]) -> Final {
        return final {
            let ok: bool = Snark::verify(vk, 1u8, ins, pf);
            assert(ok);
            Mapping::set(root, 0u8, ins[1]);
        };
    }
    // Committee-signed batch: L1 checks one signature per signer, then stores the root.
    fn settle_sig1(public s: signature, public a: address, public new_root: field) -> Final {
        return final {
            assert(signature::verify(s, a, new_root));
            Mapping::set(root, 0u8, new_root);
        };
    }
    fn settle_sig5(public s1: signature, public s2: signature, public s3: signature, public s4: signature, public s5: signature,
                   public a1: address, public a2: address, public a3: address, public a4: address, public a5: address,
                   public new_root: field) -> Final {
        return final {
            assert(signature::verify(s1, a1, new_root));
            assert(signature::verify(s2, a2, new_root));
            assert(signature::verify(s3, a3, new_root));
            assert(signature::verify(s4, a4, new_root));
            assert(signature::verify(s5, a5, new_root));
            Mapping::set(root, 0u8, new_root);
        };
    }
}
