# The testnet key sittings

For the founder. Four sittings, by hand, on one laptop, with no network: **1** practice, **2** the Foundation key, **3** the checkpoint key, **4** the city seed. Print this page. `[CANDIDATE]`: the tool is unaudited, and no one has yet run these sittings on the real equipment. The reasons for each rule are in [`authority-keys.md`](../authority-keys.md).

## Rules for every sitting

1. **If the screen shows anything else than this page says: STOP.** Do not try again, do not change a command, do not delete anything. Write down what the screen says (never a passphrase), power off, and ask.
2. No secret ever goes to a server, a phone, a camera, a cloud folder or an ordinary computer. **Take no photograph** of the screen or of a paper.
3. A stick that holds a secret never goes into a computer that is on a network. Only `AGC-PUBLIC` does.
4. The Foundation sticks and the checkpoint sticks are never in the laptop, in a bag or in a drawer together.
5. Never add `--i-am-offline-anyway`. Never add `--passphrase-fd`.
6. Type each command on one line, exactly, then press Enter. Capital letters matter. The Tab key completes a long file name.

## Before the first day

**Nine USB sticks**, each with a paper label. Format all but the live one as FAT32, with the label as the volume name.

| Label | Holds |
|---|---|
| live system | Ubuntu 24.04 LTS Desktop, written with an image writer after checking the download's SHA-256 on Ubuntu's page |
| `AGC-PRACT` | practice only; destroyed after sitting 1 |
| `AGC-FND-1`, `AGC-FND-2` | the Foundation key and its backup |
| `AGC-CHK-1`, `AGC-CHK-2` | the checkpoint key and its backup |
| `AGC-SEED-1`, `AGC-SEED-2` | the city seed and its backup |
| `AGC-PUBLIC` | public files only, and the signing tool in a folder `tool` |

The tool `agc_sign` is built as [`agc-sign-build.md`](agc-sign-build.md) says, on two machines. **Copy its sha256 onto paper**, from the build, not from the stick.

A **strong passphrase** for each of the three secrets, all different, at least five random words. Each is written on its own paper, kept away from its sticks.

## START: do this at every power-on

1. Laptop off. No network cable. Only the live stick in. Power on, choose to start from USB, choose **Try Ubuntu**, never Install. Join no Wi-Fi. Never open the laptop's own disk.
2. Press Ctrl+Alt+T: a terminal opens. Use this one window for the whole sitting.
3. `sudo swapoff -a` then `swapon --show`. **Screen:** nothing.
4. `sudo systemctl mask sleep.target suspend.target hibernate.target hybrid-sleep.target`. **Screen:** lines saying `Created symlink`.
5. `sudo sysctl -w kernel.core_pattern=core`. **Screen:** `kernel.core_pattern = core`.
6. `ulimit -c 0` then `ulimit -c`. **Screen:** `0`.
7. `sudo rfkill block all` then `rfkill list`. **Screen:** nothing, or every entry says `Soft blocked: yes`.
8. `ip -br link`. **Screen:** the line `lo` says `UNKNOWN`; **every other line says `DOWN`**.
9. Put in `AGC-PUBLIC`. `cp /media/ubuntu/AGC-PUBLIC/tool/agc_sign ~/agc_sign` then `chmod +x ~/agc_sign`.
10. `sha256sum ~/agc_sign`. **Screen:** the same 64 characters as on your paper.
11. `ldd ~/agc_sign | grep "not found"`. **Screen:** nothing.
12. `umount /media/ubuntu/AGC-PUBLIC` and pull it out. Put in the sticks of this sitting.
13. `lsblk -o NAME,TRAN,SIZE,LABEL,MOUNTPOINTS`. **Screen:** only lines whose TRAN is `usb` have a MOUNTPOINTS entry (the live stick shows `/cdrom`).

## Sitting 1: practice

Everything here is thrown away. Only `AGC-PRACT` is in the laptop (with the live stick).

1. START.
2. `mkdir /media/ubuntu/AGC-PRACT/orig /media/ubuntu/AGC-PRACT/spare`
3. Do **every step of sitting 2**, then **every step of sitting 3**, with these differences and no others:
   - in step 1 of each, and again in step 6, type `ORIG=/media/ubuntu/AGC-PRACT/orig` and `SPARE=/media/ubuntu/AGC-PRACT/spare`;
   - where a step says START "with both sticks", the stick is `AGC-PRACT`;
   - in step 2 of each, the comment is `"REHEARSAL, throwaway"`;
   - wherever a step has an `umount` line, type `umount /media/ubuntu/AGC-PRACT` instead;
   - skip step 11 (the public file): a practice file never goes onto `AGC-PUBLIC`.
4. City seed practice. START, then:
   - `mkdir ~/city`
   - `~/agc_sign city-seed-make --network testnet --rehearsal --first 0 --count 28414 --out /media/ubuntu/AGC-PRACT/practice.seedstore.rehearsal`
   - `~/agc_sign city-table --network testnet --seed-store /media/ubuntu/AGC-PRACT/practice.seedstore.rehearsal --out ~/city/practice.part.rehearsal`
   - `~/agc_sign city-table-join --network testnet --part ~/city/practice.part.rehearsal --out ~/city/practice-table.rehearsal`
   - `~/agc_sign city-table-check ~/city/practice-table.rehearsal`
   - `~/agc_sign city-table-verify --network testnet --seed-store /media/ubuntu/AGC-PRACT/practice.seedstore.rehearsal --table ~/city/practice-table.rehearsal`

   **Screens:** as in sitting 4, except `kind: rehearsal`, and the hash line of the join names `practice-table.rehearsal`. Note on paper how long `city-table` took.
5. **Destroy the practice:** `umount /media/ubuntu/AGC-PRACT`, then `sudo poweroff`. Break the `AGC-PRACT` stick in pieces (deleting does not erase it). Burn or shred the practice paper.

## Sitting 2: the Foundation key

Sticks: `AGC-FND-1`, `AGC-FND-2`. **No checkpoint stick anywhere near.**

1. START. Then `ORIG=/media/ubuntu/AGC-FND-1` and `SPARE=/media/ubuntu/AGC-FND-2`, then `ls $ORIG $SPARE`. **Screen:** the two folder names, with nothing listed under them.
2. Make the key:
   `~/agc_sign keygen --network testnet --role foundation --out $ORIG/foundation-testnet.store --pub $ORIG/foundation.hybrid.pub --comment "AGC TestNet Foundation"`
   **Screen:** `new key store passphrase:` (nothing shows as you type), `the same passphrase again:`, then a line starting `made a hybrid key:`, then a long line starting `agc-hybrid-v1` and ending `foundation AGC TestNet Foundation`, then a short line starting `SHA256:`. That last line is the **fingerprint**.
3. **Paper:** the date, `testnet`, `foundation`, the whole fingerprint.
4. `~/agc_sign fingerprint --pub $ORIG/foundation.hybrid.pub`. **Screen:** the paper's fingerprint, then `foundation AGC TestNet Foundation`.
5. Copy, and power off:
   `cp $ORIG/foundation-testnet.store $ORIG/foundation.hybrid.pub $SPARE/`
   `sync`
   `umount $ORIG $SPARE` then `sudo poweroff`
6. START again, with both sticks. Type the `ORIG=` and `SPARE=` lines of step 1 again (this time `ls` lists two files in each).
7. Test the original:
   `[ "$(~/agc_sign city-key-public --network testnet --key-file $ORIG/foundation-testnet.store)" = "$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' $ORIG/foundation.hybrid.pub)" ] && echo MATCH || echo MISMATCH`
   **Screen:** `key store passphrase:`, then `fingerprint SHA256:...` with the paper's fingerprint and the word `foundation`, then `MATCH`. (The command's name says "city"; it reads any key.)
8. Test the backup: the same command with both `$ORIG` replaced by `$SPARE`. **Screen:** the same.
9. Test that the original signs. Type each line:
   `ONES=$(printf '01%.0s' {1..32})`
   `KEY=$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' $ORIG/foundation.hybrid.pub)`
   `rm -f ~/test.hex`
   `~/agc_sign foundation-pay --network localnet --no-policy-check --seq 0 --amount 1000000000 --to-pk $ONES --purpose "key ceremony test" --expiry-height 1 --key-file $ORIG/foundation-testnet.store --out ~/test.hex > /dev/null`
   **Screen:** `key store passphrase:`, a line starting `warning: --no-policy-check`, a line starting `wrote`.
   `~/agc_sign verify --network localnet --kind foundation-payment --key $KEY @$HOME/test.hex`
   **Screen:** a line starting `foundation-payment on LocalNet` and containing `accepts its 1 signature(s)`, then a line starting `fields:`. (This test signature works on no real network. Never send it anywhere.)
10. The backup signs too: repeat the last three commands of step 9 (`rm`, `foundation-pay`, `verify`) with `$SPARE` in place of `$ORIG`.
11. The public file. Put in `AGC-PUBLIC`.
    `mkdir -p /media/ubuntu/AGC-PUBLIC/testnet`
    `cp $ORIG/foundation.hybrid.pub /media/ubuntu/AGC-PUBLIC/testnet/`
    `~/agc_sign fingerprint --pub /media/ubuntu/AGC-PUBLIC/testnet/foundation.hybrid.pub` **Screen:** the paper's fingerprint.
    `ls /media/ubuntu/AGC-PUBLIC/testnet` **Screen:** only names ending `.pub`.
12. `rm -f ~/test.hex`, `sync`, `umount $ORIG $SPARE /media/ubuntu/AGC-PUBLIC`, `sudo poweroff`. Put `AGC-FND-1` and `AGC-FND-2` away in two different places, the passphrase paper in a third.

## Sitting 3: the checkpoint key

Only after sitting 2's sticks are put away, and after a power-off. Sticks: `AGC-CHK-1`, `AGC-CHK-2`. **No Foundation stick anywhere near.** The tool calls this key `founder`.

1. START. Then `ORIG=/media/ubuntu/AGC-CHK-1` and `SPARE=/media/ubuntu/AGC-CHK-2`, then `ls $ORIG $SPARE`. **Screen:** the two folder names, with nothing listed under them.
2. Make the key:
   `~/agc_sign keygen --network testnet --role founder --out $ORIG/founder-testnet.store --pub $ORIG/checkpoint.hybrid.pub --comment "AGC TestNet founder"`
   **Screen:** `new key store passphrase:`, `the same passphrase again:`, a line starting `made a hybrid key:`, a line starting `agc-hybrid-v1` and ending `founder AGC TestNet founder`, then the fingerprint, `SHA256:...`.
3. **Paper** (a new sheet): the date, `testnet`, `founder`, the whole fingerprint. It must differ from the Foundation's.
4. `~/agc_sign fingerprint --pub $ORIG/checkpoint.hybrid.pub`. **Screen:** the paper's fingerprint, then `founder AGC TestNet founder`.
5. Copy, and power off:
   `cp $ORIG/founder-testnet.store $ORIG/checkpoint.hybrid.pub $SPARE/`
   `sync`
   `umount $ORIG $SPARE` then `sudo poweroff`
6. START again, with both sticks. Type the `ORIG=` and `SPARE=` lines of step 1 again (this time `ls` lists two files in each).
7. Test the original:
   `[ "$(~/agc_sign city-key-public --network testnet --key-file $ORIG/founder-testnet.store)" = "$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' $ORIG/checkpoint.hybrid.pub)" ] && echo MATCH || echo MISMATCH`
   **Screen:** `key store passphrase:`, then `fingerprint SHA256:...` with the paper's fingerprint and the word `founder`, then `MATCH`.
8. Test the backup: the same command with both `$ORIG` replaced by `$SPARE`. **Screen:** the same.
9. Test that the original signs:
   `ONES=$(printf '01%.0s' {1..32})`
   `KEY=$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' $ORIG/checkpoint.hybrid.pub)`
   `rm -f ~/test.hex`
   `~/agc_sign checkpoint --network localnet --no-policy-check --height 1 --hash $ONES --key-file $ORIG/founder-testnet.store --out ~/test.hex > /dev/null`
   **Screen:** `key store passphrase:`, one or more lines starting `warning:`, a line starting `wrote`.
   `~/agc_sign verify --network localnet --kind checkpoint --key $KEY @$HOME/test.hex`
   **Screen:** a line starting `checkpoint on LocalNet` and containing `accepts its 1 signature(s)`, then a line starting `fields:`. (It names "the LocalNet founder key set"; it means the key you gave.)
10. The backup signs too: repeat the last three commands of step 9 (`rm`, `checkpoint`, `verify`) with `$SPARE` in place of `$ORIG`.
11. The public file. Put in `AGC-PUBLIC`.
    `mkdir -p /media/ubuntu/AGC-PUBLIC/testnet`
    `cp $ORIG/checkpoint.hybrid.pub /media/ubuntu/AGC-PUBLIC/testnet/`
    `~/agc_sign fingerprint --pub /media/ubuntu/AGC-PUBLIC/testnet/checkpoint.hybrid.pub` **Screen:** the paper's fingerprint.
    `ls /media/ubuntu/AGC-PUBLIC/testnet` **Screen:** only names ending `.pub`.
12. `rm -f ~/test.hex`, `sync`, `umount $ORIG $SPARE /media/ubuntu/AGC-PUBLIC`, `sudo poweroff`. Put the two sticks away in two different places, and away from the Foundation's.

## Sitting 4: the city seed

One secret from which all 28,414 testnet city keys come. After another power-off. Sticks: `AGC-SEED-1`, `AGC-SEED-2`. Laptop on mains power; do not close the lid. Some steps run for a long time (minutes to an hour; your practice note says how long).

1. START. Then `ORIG=/media/ubuntu/AGC-SEED-1` and `SPARE=/media/ubuntu/AGC-SEED-2`, then `mkdir ~/city`.
2. Make the seed:
   `~/agc_sign city-seed-make --network testnet --first 0 --count 28414 --out $ORIG/testnet-city.seedstore`
   **Screen:** `new key store passphrase:`, `the same passphrase again:`, a line starting `made a city-key seed store.`, then `seed store: ...`, `network: testnet`, `cities: 0..28414 (28414 cities)`, `kind: real`, `seed-id:` and 16 characters.
3. **Paper** (a new sheet): the date and the **seed-id**.
4. `cp $ORIG/testnet-city.seedstore $SPARE/` then `sync`.
5. Make the public keys:
   `~/agc_sign city-table --network testnet --seed-store $ORIG/testnet-city.seedstore --out ~/city/testnet-city.part`
   **Screen:** `key store passphrase:`, then `derived 500 of 28414 cities` and so on up to `derived 28414 of 28414 cities`, then lines starting `part:`, `network:`, `cities:`, `kind: real`, `seed-id:` (your paper's) and one line of 64 characters and a file name.
6. `~/agc_sign city-table-join --network testnet --part ~/city/testnet-city.part --out ~/city/testnet-city-table.bin`
   **Screen:** a line starting `wrote 1818496 bytes`, then one of 64 characters and `testnet-city-table.bin` (the **table hash**), then `table:` and `kind: real`.
7. **Paper:** the table hash, all 64 characters.
8. `~/agc_sign city-table-check ~/city/testnet-city-table.bin`
   **Screen:** `sha256` and your table hash, then `ok: 28414 rows of 64 bytes, every half distinct`.
9. Save the public table. Put in `AGC-PUBLIC`.
   `mkdir -p /media/ubuntu/AGC-PUBLIC/testnet`
   `cp ~/city/testnet-city-table.bin ~/city/testnet-city-table.bin.sha256 /media/ubuntu/AGC-PUBLIC/testnet/`
   `sync`
   `umount $ORIG $SPARE /media/ubuntu/AGC-PUBLIC` then `sudo poweroff`
10. START again, with `AGC-SEED-1`, `AGC-SEED-2` and `AGC-PUBLIC`. Type the `ORIG=` and `SPARE=` lines of step 1 again.
11. `sha256sum /media/ubuntu/AGC-PUBLIC/testnet/testnet-city-table.bin` **Screen:** your table hash.
12. `~/agc_sign city-table-check /media/ubuntu/AGC-PUBLIC/testnet/testnet-city-table.bin` **Screen:** as in step 8.
13. Check the table against the original seed:
    `~/agc_sign city-table-verify --network testnet --seed-store $ORIG/testnet-city.seedstore --table /media/ubuntu/AGC-PUBLIC/testnet/testnet-city-table.bin`
    **Screen:** `key store passphrase:`, lines `verified ... of 28414 cities`, then `ok: cities 0..28414 of ...` `equal what seed` (your seed-id) `derives for testnet`.
14. The same command with `$SPARE` in place of `$ORIG`: the backup opens. **Screen:** the same.
15. `ls /media/ubuntu/AGC-PUBLIC/testnet` **Screen:** only names ending `.pub`, `testnet-city-table.bin` and `testnet-city-table.bin.sha256`. **Never a name ending `.store` or `.seedstore`.**
16. `sync`, `umount $ORIG $SPARE /media/ubuntu/AGC-PUBLIC`, `sudo poweroff`. Put the two seed sticks away in two different places.

## What leaves, and what you keep

Only `AGC-PUBLIC` goes to the computer that builds the node: two `.hybrid.pub` files, the table and its `.sha256`. Before they are used, **you compare your paper with them**: the two fingerprints (`agc_sign fingerprint --pub FILE` on that computer) and the table hash (`sha256sum`). The seed-id is in no public file: it names your seed on your own paper, and step 13 of sitting 4 is where it is checked. Six sticks with secrets and your papers stay with you. Losing a secret's two sticks, or its passphrase, loses it: there is no recovery.
