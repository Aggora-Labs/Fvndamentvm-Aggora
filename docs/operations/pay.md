# Pay someone

`[CANDIDATE]`. For a **test network only**. The coins are worth nothing and nothing here is audited.

**There is no public testnet yet**, so today these commands work only on a private network that you or someone you know runs.

You pay from one wallet to another and see it arrive, with the downloaded programs alone. [`pay.py`](../../testnet/scripts/pay.py) runs the commands below, taken from this page and from [mine a block](mine-a-block.md), on a private network.

## Before you start

- The release folder and a running node: steps 1 and 2 of [mine a block](mine-a-block.md). Run the commands below from that folder.
- Coins in your wallet. Mine them ([mine a block](mine-a-block.md)) and wait until 6 blocks are on top of yours, or ask for [test coins](test-coins.md).

Here one person plays both sides: your wallet, and a second one for the person you pay (the **payee**). Keep the two in different folders. In real life the payee makes their wallet on their own computer and sends you only the address.

## 1. Point the wallet at the prover

Sending a payment needs the prover, which is in the release folder.

<!-- pay:prover -->
```sh
export AGC_PLONK_DIR="$PWD/plonk"
```

## 2. The payee's address

The address is long, about 1,200 characters. Copy all of it.

<!-- pay:address -->
```sh
bin/agc-wallet --wallet ~/payee/wallet.agcw create --network test
bin/agc-wallet --wallet ~/payee/wallet.agcw address --network test
```

## 3. Mined coins: move them first

A block you mined paid a one-time key. An ordinary payment never picks such a coin, so move it to your own address. Skip this step if your coins were sent to your address. Then wait for one block.

<!-- pay:sweep -->
```sh
bin/agc-wallet sweep --node 127.0.0.1:18142 --network test
```

## 4. Look at what you hold

<!-- pay:hold -->
```sh
bin/agc-wallet scan --node 127.0.0.1:18142 --network test
bin/agc-wallet list --diagnostic --network test
```

`list` shows what each coin is worth today. `--diagnostic` adds its `face` value. A coin loses a little for each month it is held, and on a test network a "month" is 1,440 blocks, about a day.

## 5. Send

`--amount` counts in the smallest unit: 1,000,000,000 of them are 1 AGC. Put the payee's address in place of `ADDRESS`. `city set` picks the city your payment names; take any.

<!-- pay:send -->
```sh
bin/agc-wallet city set 6 --network test
bin/agc-wallet send --to ADDRESS --amount 1000000000 --node 127.0.0.1:18142 --network test
```

The wallet first shows the recipient (the two ends of the address and a fingerprint of all of it), the amount, the fee, the `owed`, the city and your change, and waits. Compare the fingerprint with the payee, by phone or in person: their `address` command shows it. Equal ends are not enough. Then type `yes`. Anything else stops there: nothing is proved or sent. The `sweep` of step 3 asks the same way.

The wallet says how much fee it paid and how much is `owed` to the city, and then `answer: accepted. It holds the payment, pending a block.` **Accepted is not arrived.** The node only holds the payment.

If it says the node did not answer, the payment is kept in a file. Do not run `send` again: run `status` (below), or `submit` that file.

## 6. See it arrive

Wait for two blocks, about two minutes. Then look on the payee's side:

<!-- pay:payee -->
```sh
bin/agc-wallet --wallet ~/payee/wallet.agcw scan --node 127.0.0.1:18142 --network test
bin/agc-wallet --wallet ~/payee/wallet.agcw list --diagnostic --network test
```

The payee's coin has a `face` of `1.000000000 AGC`, and its line ends like this: `Arriving (1 block deep; a reorganisation can still undo it until it is 1440 blocks deep). Spendable.`

And on your side:

<!-- pay:payer -->
```sh
bin/agc-wallet scan --node 127.0.0.1:18142 --network test
bin/agc-wallet status --node 127.0.0.1:18142 --network test
bin/agc-wallet sent --network test
bin/agc-wallet list --diagnostic --network test
```

`status` prints a line that starts `Paid: in block …` and says how deep the block is. `sent` shows the amount you paid. In `list`, your coins' `face` values are lower than before by the amount, the fee and the `owed`.

## How long to wait

**Wait until 1,440 blocks are on top of the block that holds the payment.** At one block a minute that is about a day.

The number comes from the chain's own rule: `MAX_REWIND_DEPTH`, 1,440 blocks, in [`mechanisms.md`](../mechanisms.md) section 2, is the deepest reorganisation a node follows. The wallet waits for the same number ([wallet rules](../wallet/wallet-ux.md), section 4.8). Until then the payee's coin reads **Arriving**: it can be spent, but a reorganisation can still undo it. From then on `list` counts it under `Settled (found 1440 or more blocks below the last block scanned)`, and `status` no longer says that a reorganisation can undo it.

This is not a promise. Your wallet checks no proof of work, so it rests on your node telling the truth. And a network that stays split for longer than that does not heal by itself ([launch security](../security/launch-security.md)). A test network can also be reset.

To see it, run the two blocks of step 6 again after a day.

## More

- What each line of the wallet means: [wallet rules](../wallet/wallet-ux.md)
- [Report a problem](report-a-problem.md)
