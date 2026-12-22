#!/bin/bash
# Deploys Aztec's standard Token contract on a local network and sends the three
# transactions measured in README.md, printing the fee each was charged.
# Prereq: aztec 5.2.0 installed, and `aztec start --local-network` running on :8080.
export PATH="$HOME/.aztec/current/bin:$HOME/.aztec/current/node_modules/.bin:$HOME/.aztec/bin:$PATH"
cd "$(dirname "$0")"; W=$PWD/wallet
aztec-wallet -d $W import-test-accounts
aztec-wallet -d $W deploy --from accounts:test0 TokenContractArtifact --args accounts:test0 Token TOK 18 -a token
aztec-wallet -d $W send mint_to_private     --from accounts:test0 --contract-address token --args accounts:test0 1000000 -v
aztec-wallet -d $W send transfer            --from accounts:test0 --contract-address token --args accounts:test1 100 -v
aztec-wallet -d $W send transfer_to_public  --from accounts:test0 --contract-address token --args accounts:test0 accounts:test2 100 0 -v
# The live mainnet price per gas (same node version, 5.2.0):
curl -s -X POST https://aztec-mainnet.drpc.org -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","method":"node_getCurrentMinFees","params":[],"id":1}'
