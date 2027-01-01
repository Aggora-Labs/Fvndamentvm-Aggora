# The testnet key sittings

For the founder. Four sittings, by hand, on one laptop, with no network: **1** practice, **2** the Foundation key, **3** the checkpoint key, **4** the city seed. Print this page. `[CANDIDATE]`: the tool is unaudited, and no one has yet run these sittings on the real equipment (their `agc_sign` commands and screens have been run by software, `toolchain/practice_sittings.py`). The reasons for each rule are in [`authority-keys.md`](../authority-keys.md).

## One page: every step in order

Print it and tick. The commands and the screens are in the sections below; this page only keeps the order.

**STOP** when a screen shows anything the full text does not say: change nothing, write down what it says (never a passphrase),
power off, ask (only rule 1's two cases may be typed again). No photograph. No secret near a network.

**On paper:** tool sha256 · keyboard's name · three passphrases, two copies each · each key: date, network, role, fingerprint ·
seed: date, seed-id, table hash · how long `city-table` took.

**Before the first day**
- Nine labelled sticks, all but the live one FAT32 (formatted on Ubuntu) · live stick: check the download, write it, check the stick on a second computer
- Build `agc_sign` on two machines: equal sha256, onto paper; put it on `AGC-PUBLIC` in `tool`
- Three passphrases, made with dice

**START** (at every power-on)
- [ ] 1 boot "Try Ubuntu", no network · 2 keyboard test · 3 swap off · 4 no sleep · 5 core dumps · 6 `ulimit` 0
- [ ] 7 radios off · 8 links `DOWN` · 9 copy the tool · 10 sha256 equals the paper · 11 libraries · 12 `AGC-PUBLIC` out, sticks in · 13 `OK`

**Sitting 1: practice** (`AGC-PRACT`, a made-up passphrase)
- [ ] 1 START · 2 practice folders · 3 all of sittings 2 and 3, with its differences · 4 START, city seed practice, note the time
- [ ] 5 destroy the practice stick and paper

**Sitting 2: Foundation key** (`AGC-FND-1`, `-2`; no checkpoint stick near)
- [ ] 1 START, sticks empty · 2 make the key · 3 paper: fingerprint · 4 check it · 5 copy to spare, power off · 6 START
- [ ] 7 original: `MATCH` · 8 spare: `MATCH` · 9 original signs · 10 spare signs · 11 public file (key sticks OUT first) · 12 off, store apart

**Sitting 3: checkpoint key** (`AGC-CHK-1`, `-2`; no Foundation stick near) · a new sheet, a different fingerprint
- [ ] 1 START, sticks empty · 2 make the key · 3 paper: fingerprint · 4 check it · 5 copy to spare, power off · 6 START
- [ ] 7 original: `MATCH` · 8 spare: `MATCH` · 9 original signs · 10 spare signs · 11 public file (key sticks OUT first) · 12 off, store apart

**Sitting 4: city seed** (`AGC-SEED-1`, `-2`; mains power, lid open)
- [ ] 1 START · 2 make the seed · 3 paper: seed-id · 4 copy to spare · 5 public keys (long) · 6 join · 7 paper: table hash · 8 check
- [ ] 9 save the table (seed sticks OUT first), off · 10 START, table back · 11 its hash · 12 check · 13 verify original · 14 verify spare
- [ ] 15 `AGC-PUBLIC` holds no `.store` or `.seedstore` · 16 off, store apart

**After:** only `AGC-PUBLIC` leaves. Compare the two fingerprints and the table hash with your paper before anything is used.

## Rules for every sitting

1. **If the screen shows anything else than this page says: STOP.** Do not try again, do not change a command, do not delete anything. Write down what the screen says (never a passphrase), power off, and ask. **Two exceptions**, where nothing was made or changed and the same command may be typed again: a line starting `agc_sign:` that ends `the two passphrases differ: nothing is sealed`, or ends `the key store does not open: a wrong passphrase, or the store was edited` (three times at most, then STOP). Type a passphrase only right after the words `passphrase:` or `passphrase again:`.
2. No secret ever goes to a server, a phone, a camera, a cloud folder or an ordinary computer. **Take no photograph** of the screen or of a paper.
3. A stick that holds a secret never goes into a computer that is on a network. Only `AGC-PUBLIC` does.
4. The Foundation sticks and the checkpoint sticks are never in the laptop, in a bag or in a drawer together.
5. Never add `--i-am-offline-anyway`. Never add `--passphrase-fd`.
6. Type each command on one line, exactly, then press Enter. Capital letters matter. The Tab key completes a long file name.

## Before the first day

**Nine USB sticks**, each with a paper label. Format all but the live one as FAT32, with the label as the volume name, **on Ubuntu** (Windows and macOS add folders of their own that `ls` may show).

| Label | Holds |
|---|---|
| live system | Ubuntu 24.04 LTS Desktop, written with an image writer after checking the download's SHA-256 on Ubuntu's page |
| `AGC-PRACT` | practice only; destroyed after sitting 1 |
| `AGC-FND-1`, `AGC-FND-2` | the Foundation key and its backup |
| `AGC-CHK-1`, `AGC-CHK-2` | the checkpoint key and its backup |
| `AGC-SEED-1`, `AGC-SEED-2` | the city seed and its backup |
| `AGC-PUBLIC` | public files only, and the signing tool in a folder `tool` |

**The live stick is checked twice**, because every later check runs on it. After writing it, and before it is started for the first time (a live system may write to its own stick), put it into a second computer. There, download only Ubuntu's `SHA256SUMS` page again, then type `sudo head -c <size of the .iso file in bytes> /dev/<the stick> | sha256sum`. The result must equal the line for the `.iso` file. If it does not, do not use the stick. Find the stick's name with `lsblk`; the command only reads.

The tool `agc_sign` is built as [`agc-sign-build.md`](agc-sign-build.md) says (one command, in a pinned system), on two machines. **The two sha256 must be equal before any real key is made** (before sitting 2). **Copy it onto paper**, from the build, not from the stick.

A **strong passphrase** for each of the three secrets, all different: at least seven words, chosen with dice from a printed word list, never on a computer or a phone. Write each on its own paper, with which key it opens, and make a second copy by hand. Keep the two copies in two places, both away from the sticks.

## START: do this at every power-on

1. Laptop off. No network cable. Only the live stick in. Power on, choose to start from USB, choose **Try Ubuntu**, never Install. Choose the same language and the same keyboard at every START, and write the keyboard's name on paper. Where it asks about the internet, choose no connection. Never open the laptop's own disk.
2. Press Ctrl+Alt+T: a terminal opens. Use this one window for the whole sitting. Test the keyboard: type `echo '`, then every letter, digit and sign that your passphrases use (**never a passphrase itself**, and never the sign `'`), then `'`, and press Enter. **Screen:** exactly what you typed between the two `'`.
3. `sudo swapoff -a` then `swapon --show`. **Screen:** nothing.
4. `sudo systemctl mask sleep.target suspend.target hibernate.target hybrid-sleep.target`. **Screen:** lines saying `Created symlink`.
5. `sudo sysctl -w kernel.core_pattern=core`. **Screen:** `kernel.core_pattern = core`.
6. `ulimit -c 0` then `ulimit -c`. **Screen:** `0`.
7. `sudo rfkill block all` then `rfkill list`. **Screen:** nothing, or every entry says `Soft blocked: yes`. If the laptop's setup screen (BIOS) can switch Wi-Fi and Bluetooth off, do that as well.
8. `ip -br link`. **Screen:** the line `lo` says `UNKNOWN`; **every other line says `DOWN`**.
9. Put in `AGC-PUBLIC`. `cp /media/ubuntu/AGC-PUBLIC/tool/agc_sign ~/agc_sign` then `chmod +x ~/agc_sign`.
10. `sha256sum ~/agc_sign`. **Screen:** the same 64 characters as on your paper.
11. `ldd ~/agc_sign | grep "not found"`. **Screen:** nothing.
12. `umount /media/ubuntu/AGC-PUBLIC` and pull it out. Put in the sticks of this sitting.
13. Check that nothing but USB sticks is open. Type it as one line:
    `n=0; bad=0; for d in $(lsblk -e 7 -nrpo NAME,MOUNTPOINT | awk 'NF>1{print $1}'); do if lsblk -snro TRAN $d | grep -qx usb; then n=$((n+1)); else bad=1; echo $d; fi; done; [ $n -gt 0 ] && [ $bad = 0 ] && echo OK || echo STOP`
    **Screen:** `OK`, alone. `STOP`, with or without names above it, means something that is not a USB stick is open (the laptop's own disk, usually).

## Sitting 1: practice

Everything here is thrown away. Only `AGC-PRACT` is in the laptop (with the live stick). `AGC-PUBLIC` is used in START only. **Use a made-up practice passphrase, never one of the three real ones.**

1. START. (Sitting 2's step 1 says START again: this one counts, do not power off.)
2. `cd /media/ubuntu/AGC-PRACT && mkdir fnd-1 fnd-2 chk-1 chk-2; cd`
3. Do **every step of sitting 2**, then **every step of sitting 3**, with these differences and no others:
   - in sitting 2, steps 1 and 6, type `ORIG=/media/ubuntu/AGC-PRACT/fnd-1` and `SPARE=/media/ubuntu/AGC-PRACT/fnd-2`;
   - in sitting 3, steps 1 and 6, type `ORIG=/media/ubuntu/AGC-PRACT/chk-1` and `SPARE=/media/ubuntu/AGC-PRACT/chk-2`;
   - where a step says START "with both sticks", the stick is `AGC-PRACT`;
   - in step 2 of each, the comment is `"REHEARSAL, throwaway"`, so in steps 2 and 4 the screen ends `foundation REHEARSAL, throwaway` (or `founder REHEARSAL, throwaway`);
   - wherever a step has an `umount` line, type `umount /media/ubuntu/AGC-PRACT` instead;
   - skip step 11 (the public file): a practice file never goes onto `AGC-PUBLIC`;
   - in step 12, put nothing away.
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
7. Test the original. Type each line:
   `D=$ORIG`
   `P=$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' $D/foundation.hybrid.pub); echo $D ${#P}`
   **Screen:** the stick's folder, then `128`.
   `S=$(~/agc_sign city-key-public --network testnet --key-file $D/foundation-testnet.store)`
   **Screen:** `key store passphrase:`, then `fingerprint SHA256:...` with the paper's fingerprint and the word `foundation`. (The command's name says "city"; it reads any key. A refused passphrase: rule 1, then type this `S=` line again.)
   `[ ${#P} = 128 ] && [ "$S" = "$P" ] && echo MATCH || echo MISMATCH`
   **Screen:** `MATCH`.
8. Test the backup: type `D=$SPARE`, then the last three lines of step 7 again (`P=`, `S=`, the test). **Screen:** the same, with the spare stick's folder.
9. Test that the original signs. Type each line:
   `ONES=$(printf '01%.0s' {1..32})`
   `KEY=$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' $ORIG/foundation.hybrid.pub)`
   `rm -f ~/test.hex`
   `~/agc_sign foundation-pay --network localnet --no-policy-check --seq 0 --amount 1000000000 --to-pk $ONES --purpose "key ceremony test" --expiry-height 1 --key-file $ORIG/foundation-testnet.store --out ~/test.hex --yes > /dev/null`
   **Screen:** `key store passphrase:`, a line starting `warning: --no-policy-check`, a line starting `to be signed on LocalNet` and the lines under it (what the signature will cover), a line starting `wrote`.
   `~/agc_sign verify --network localnet --kind foundation-payment --key $KEY @$HOME/test.hex`
   **Screen:** a line starting `foundation-payment on LocalNet` and containing `accepts its 1 signature(s)`, then a line starting `fields:`. (This test signature works on no real network. Never send it anywhere.)
10. The backup signs too: repeat the last three commands of step 9 (`rm`, `foundation-pay`, `verify`) with `$SPARE` in place of `$ORIG`.
11. The public file. **`AGC-PUBLIC` is never in the laptop beside a stick that holds a key.**
    `cp $ORIG/foundation.hybrid.pub ~/`
    `sync`
    `umount $ORIG $SPARE`
    Pull both `AGC-FND` sticks out. **Only then** put in `AGC-PUBLIC`.
    `mkdir -p /media/ubuntu/AGC-PUBLIC/testnet`
    `cp ~/foundation.hybrid.pub /media/ubuntu/AGC-PUBLIC/testnet/`
    `~/agc_sign fingerprint --pub /media/ubuntu/AGC-PUBLIC/testnet/foundation.hybrid.pub` **Screen:** the paper's fingerprint.
    `ls /media/ubuntu/AGC-PUBLIC/testnet` **Screen:** only names ending `.pub`. If a `.store` name is there: STOP. That stick now holds a secret for ever; it never goes into another computer.
12. `rm -f ~/test.hex`, `sync`, `umount /media/ubuntu/AGC-PUBLIC`, `sudo poweroff`. Put `AGC-FND-1` and `AGC-FND-2` away in two different places, the passphrase paper in a third place.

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
7. Test the original. Type each line:
   `D=$ORIG`
   `P=$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' $D/checkpoint.hybrid.pub); echo $D ${#P}`
   **Screen:** the stick's folder, then `128`.
   `S=$(~/agc_sign city-key-public --network testnet --key-file $D/founder-testnet.store)`
   **Screen:** `key store passphrase:`, then `fingerprint SHA256:...` with the paper's fingerprint and the word `founder`. (The command's name says "city"; it reads any key. A refused passphrase: rule 1, then type this `S=` line again.)
   `[ ${#P} = 128 ] && [ "$S" = "$P" ] && echo MATCH || echo MISMATCH`
   **Screen:** `MATCH`.
8. Test the backup: type `D=$SPARE`, then the last three lines of step 7 again (`P=`, `S=`, the test). **Screen:** the same, with the spare stick's folder.
9. Test that the original signs:
   `ONES=$(printf '01%.0s' {1..32})`
   `KEY=$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' $ORIG/checkpoint.hybrid.pub)`
   `rm -f ~/test.hex`
   `~/agc_sign checkpoint --network localnet --no-policy-check --height 1 --hash $ONES --key-file $ORIG/founder-testnet.store --out ~/test.hex --yes > /dev/null`
   **Screen:** `key store passphrase:`, a line starting `to be signed on LocalNet` and the lines under it (what the signature will cover), one or more lines starting `warning:`, a line starting `wrote`.
   `~/agc_sign verify --network localnet --kind checkpoint --key $KEY @$HOME/test.hex`
   **Screen:** a line starting `checkpoint on LocalNet` and containing `accepts its 1 signature(s)`, then a line starting `fields:`. (It names "the LocalNet founder key set"; it means the key you gave.)
10. The backup signs too: repeat the last three commands of step 9 (`rm`, `checkpoint`, `verify`) with `$SPARE` in place of `$ORIG`.
11. The public file. **`AGC-PUBLIC` is never in the laptop beside a stick that holds a key.**
    `cp $ORIG/checkpoint.hybrid.pub ~/`
    `sync`
    `umount $ORIG $SPARE`
    Pull both `AGC-CHK` sticks out. **Only then** put in `AGC-PUBLIC`.
    `mkdir -p /media/ubuntu/AGC-PUBLIC/testnet`
    `cp ~/checkpoint.hybrid.pub /media/ubuntu/AGC-PUBLIC/testnet/`
    `~/agc_sign fingerprint --pub /media/ubuntu/AGC-PUBLIC/testnet/checkpoint.hybrid.pub` **Screen:** the paper's fingerprint.
    `ls /media/ubuntu/AGC-PUBLIC/testnet` **Screen:** only names ending `.pub`. If a `.store` name is there: STOP. That stick now holds a secret for ever; it never goes into another computer.
12. `rm -f ~/test.hex`, `sync`, `umount /media/ubuntu/AGC-PUBLIC`, `sudo poweroff`. Put `AGC-CHK-1` and `AGC-CHK-2` away in two different places, both away from the Foundation's, the passphrase paper in a third place.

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
9. Save the public table. **`AGC-PUBLIC` is never in the laptop beside a stick that holds the seed.**
   `sync`
   `umount $ORIG $SPARE`
   Pull both `AGC-SEED` sticks out. **Only then** put in `AGC-PUBLIC`.
   `mkdir -p /media/ubuntu/AGC-PUBLIC/testnet`
   `cp ~/city/testnet-city-table.bin ~/city/testnet-city-table.bin.sha256 /media/ubuntu/AGC-PUBLIC/testnet/`
   `sync`
   `umount /media/ubuntu/AGC-PUBLIC` then `sudo poweroff`
10. START again. At START step 9, while `AGC-PUBLIC` is in, also type `mkdir ~/city` and `cp /media/ubuntu/AGC-PUBLIC/testnet/testnet-city-table.bin ~/city/`. Then go on with START (step 12 pulls `AGC-PUBLIC` out; the sticks of this sitting are `AGC-SEED-1` and `AGC-SEED-2`). Type the `ORIG=` and `SPARE=` lines of step 1 again.
11. `sha256sum ~/city/testnet-city-table.bin` **Screen:** your table hash.
12. `~/agc_sign city-table-check ~/city/testnet-city-table.bin` **Screen:** as in step 8.
13. Check the table against the original seed:
    `~/agc_sign city-table-verify --network testnet --seed-store $ORIG/testnet-city.seedstore --table ~/city/testnet-city-table.bin`
    **Screen:** `key store passphrase:`, lines `verified ... of 28414 cities`, then `ok: cities 0..28414 of ...` `equal what seed` (your seed-id) `derives for testnet`.
14. The same command with `$SPARE` in place of `$ORIG`: the backup opens. **Screen:** the same.
15. `sync`, `umount $ORIG $SPARE`, pull both `AGC-SEED` sticks out, **then** put in `AGC-PUBLIC`.
    `ls /media/ubuntu/AGC-PUBLIC/testnet` **Screen:** only names ending `.pub`, and `testnet-city-table.bin` and `testnet-city-table.bin.sha256`. If a `.store` or `.seedstore` name is there: STOP. That stick now holds a secret for ever; it never goes into another computer.
16. `umount /media/ubuntu/AGC-PUBLIC`, `sudo poweroff`. Put the two seed sticks away in two different places, the passphrase paper in a third place.

## What leaves, and what you keep

Only `AGC-PUBLIC` goes to the computer that builds the node: two `.hybrid.pub` files, the table and its `.sha256`. Before they are used, **you compare your paper with them**: the two fingerprints (`agc_sign fingerprint --pub FILE` on that computer) and the table hash (`sha256sum`). The seed-id is in no public file: it names your seed on your own paper, and step 13 of sitting 4 is where it is checked. Six sticks with secrets and your papers stay with you. Losing a secret's two sticks, or its passphrase, loses it: there is no recovery.
