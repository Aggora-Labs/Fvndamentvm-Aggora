import json, sys
K=int(sys.argv[1]); T=int(sys.argv[2])
vk=json.load(open('../b1/target/rec/vk.json')); pf=json.load(open('../b1/target/rec/proof.json')); pi=json.load(open('../b1/target/rec/public_inputs.json'))
src='''// Aggregator: verifies K users' own payment proofs, never their witnesses.
fn main(vk: [Field; 115], key_hash: Field, proofs: [[Field; 458]; %d], pis: pub [[Field; 5]; %d]) {
    for i in 0..%d { std::verify_proof_with_type(vk, proofs[i], pis[i], key_hash, %d); }
}
''' % (K,K,K,T)
open('src/main.nr','w').write(src)
q=lambda xs: "["+", ".join('"%s"'%x for x in xs)+"]"
toml='vk = %s\nkey_hash = "%s"\nproofs = [%s]\npis = [%s]\n' % (q(vk['vk']), vk['hash'], ", ".join([q(pf['proof'])]*K), ", ".join([q(pi['public_inputs'])]*K))
open('Prover.toml','w').write(toml)
