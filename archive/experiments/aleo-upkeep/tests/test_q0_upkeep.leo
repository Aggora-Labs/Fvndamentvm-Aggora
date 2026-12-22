// The 'test_q0_upkeep' test program.
import q0_upkeep.aleo;
program test_q0_upkeep.aleo {
    @test
    @should_fail
    fn test_main_fails() {
        let result: u32 = q0_upkeep.aleo::main(2u32, 3u32);
        assert_eq(result, 3u32);
    }

    @noupgrade
    constructor() {}
}
