# Run a first-contact (seed) node

`[CANDIDATE]`. Nothing in AGC is audited, and nothing here clears I-9. This is research-grade software.

A **seed** is the first node that a new node speaks to. It has a public address that stays the same, it keeps every block, and it starts again by itself.

**Read this first.**

- **No public testnet runs yet, and no testnet seed is named.** Your node will start and stand alone. That is expected. Do not add addresses that you found somewhere: none is the project's. There is also no way yet to apply or register as a seed operator.
- **No release is published.** You build the programs from the source.
- Coins of a test network are worth nothing. The software and the start of the test chain may still change, and then you rebuild and start the chain again.
- Steps 2 to the end were walked through once on a clean Ubuntu 24.04 virtual machine, with an archive built earlier, before `seeds.toml` existed: its commands have not been walked through. Building (step 1) is checked separately. If a command fails, [report it](#report-a-problem).

## What you need

- A machine that is always on, x86-64, with **Ubuntu 24.04** and `systemd`, and rights to use `sudo`.
- A **public IPv4 address that does not change**, or a DNS name that points to it. This page does not cover IPv6.
- **TCP port 18189** open to the internet. It is the only port to open.
- A correct clock: `timedatectl` must say `System clock synchronized: yes`.
- To build: about 15 GB of free disk, 8 GB of memory and half an hour to an hour and a half (estimates, not measured). The disk a seed needs over time has not been measured: it keeps every block, so watch it (`df -h /var/lib/agc`).

## Do not use these setups

| Do not | Why |
|---|---|
| Leave pruning on (`prune_proofs = true`) | The first start writes a settings file that **prunes**. A seed must keep every block, or it cannot help a node that is far behind. Step 3 turns it off. |
| Put the node behind a forwarder or translator that hides where a connection comes from: Docker's userland proxy, `nginx`, `haproxy` or `socat` in front of the port, or a NAT that rewrites the source address | All peers then share one set of per-address limits, so one of them can lock the others out. A forwarder on the same machine reaches the node over loopback, which has **no limits at all**. A plain port forward that keeps the source address is fine. |
| Run it where nobody can dial in: carrier-grade NAT, a VPN exit, a home router with no port forward | Peers cannot reach it. A private address (`10.x`, `192.168.x` and so on) is dropped by other nodes, and your node does **not** warn you. |
| Use Tor, an onion address or a SOCKS proxy | Not supported. The programs built here refuse a Tor setting at start. |
| Set `connect_only = true` or `force_sync_peers` | The first refuses every stranger. The second syncs only from the named peers. A seed exists for strangers. |
| Set `allow_test_addresses`, `listener_self_liveness_check_interval` or `dht.enable_forwarding` | The first is for tests. The other two open ways in whose limits are not built. |
| Open gRPC (18142), the read server (9005) or the merge-mining port to the network | gRPC has no password by default. All of these listen on the machine itself only; leave them so. |
| Run the same identity file on two machines at once | They are then one node in two places. |
| Run a build with any `localnet-*` feature | Those carry published keys. The build below has none. |

If you also serve DNS seed names, read [`eclipse-runbook.md`](eclipse-runbook.md) §6 first (DNSSEC is required, and no wildcard record).

## 1. Build the programs

```sh
sudo apt-get update
sudo apt-get install -y git docker.io curl netcat-openbsd
sudo usermod -aG docker "$USER"     # then log out and in again. Docker rights are as strong as root.
git clone https://github.com/Aggora-Labs/Fvndamentvm-Aggora.git agc
cd agc
bash toolchain/release_build.sh ~/agc-build
```

[`verify-a-build.md`](verify-a-build.md) says what this does and how to compare it with another build. Stay in the `agc` folder for the next steps.

## 2. Install

```sh
sudo mkdir -p /opt/agc
sudo tar -xzf ~/agc-build/agc-*.tar.gz -C /opt/agc --strip-components=1 --no-same-owner
(cd /opt/agc && sha256sum -c --quiet SHA256SUMS)
sudo useradd --system --create-home --home-dir /var/lib/agc --shell /usr/sbin/nologin agc
sudo chmod 700 /var/lib/agc
sudo -u agc /opt/agc/bin/agc_node --network testnet --base-path /var/lib/agc --init --non-interactive-mode
sudo -u agc cp -n /opt/agc/seeds.toml /var/lib/agc/testnet/config/seeds.toml
```

`sha256sum` prints nothing when all is well. The last two commands make the settings file and the node's identity, and put the list of [first contacts](#first-contacts), which is empty, beside the settings file.

## 3. Set the address and keep every block

Put your public IPv4 address in the first line. For a DNS name, use `/dns4/NAME/tcp/18189` in place of `/ip4/$IP/tcp/18189`.

```sh
IP=PUT.YOUR.ADDRESS.HERE
CFG=/var/lib/agc/testnet/config/config.toml
sudo -u agc sed -i 's/^prune_proofs = true$/prune_proofs = false/' $CFG
sudo -u agc sed -i "s|^#public_addresses = \[\"/ip4/172.2.3.4/tcp/18189\",\]$|public_addresses = [\"/ip4/$IP/tcp/18189\"]|" $CFG
sudo grep -E '^(prune_proofs|public_addresses)' $CFG
```

The last command must print exactly two lines: `prune_proofs = false` and your address. If it does not, edit the file by hand: both keys are there, `prune_proofs` under `[base_node]` and `public_addresses` under `[base_node.p2p]`.

Open the port. With `ufw` it is `sudo ufw allow 18189/tcp`. Also open it in your provider's firewall or router.

## 4. Start it

The start file is [`agc_node.service`](../../node/applications/agc_node/deploy/agc_node.service). It already names the paths used above.

```sh
sudo cp node/applications/agc_node/deploy/agc_node.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now agc_node
```

It now starts at every boot, and starts again after a crash.

## 5. Check it

**Running:**

```sh
systemctl is-active agc_node                      # active
curl -s http://127.0.0.1:9005/get_agc_tip         # "has_tip":true, "health":"healthy"
sudo ss -ltnp | grep 18189                        # agc_node listens on 0.0.0.0:18189
sudo grep -h "Pruning:" /var/lib/agc/testnet/log/base_node/base_layer.log | tail -1   # KEEPS every block
```

With no other node, `curl -s http://127.0.0.1:9005/get_agc_alerts` shows `no_peers` after a minute. A seed that others call, and that names no peer itself, also shows `no_outbound`. Both are expected today.

**Reachable**, from a machine on **another network**:

```sh
nc -vz YOUR.ADDRESS 18189
```

This shows only that the port is open. The full test is a second AGC node that uses yours as its seed. Get your node's public key, which is safe to give out:

```sh
sudo grep -h "Your node's public key" /var/lib/agc/testnet/log/base_node/network.log | tail -1
```

On the second machine, do steps 1 to 4 (there the address of step 3 may be left out), then:

```sh
echo 'peer_seeds = ["PUBLIC_KEY::/ip4/YOUR.ADDRESS/tcp/18189"]' | sudo -u agc tee /var/lib/agc/testnet/config/seeds.toml
sudo systemctl restart agc_node
```

Put your key and address in the line first. Wait three minutes (a node that knows only seeds takes about two to connect). On the second machine `get_agc_alerts` must not show `no_peers`, and on yours `sudo ss -tnp | grep 18189` shows an `ESTAB` line with the second machine's address.

**Test the restart after a crash** once:

```sh
systemctl show agc_node -p NRestarts              # note the number
sudo systemctl kill --kill-whom=main -s SIGKILL agc_node
sleep 30
systemctl is-active agc_node                      # active
systemctl show agc_node -p NRestarts              # one more than before
```

## First contacts

A node's first contacts are in `/var/lib/agc/testnet/config/seeds.toml`, beside the settings file. The programs name none.

```toml
peer_seeds = [
  "PUBLIC_KEY::/ip4/FIRST.ADDRESS/tcp/18189",
  "OTHER_PUBLIC_KEY::/dns4/NAME/tcp/18189",
]
```

- The node reads the file at each start. After a change, `sudo systemctl restart agc_node`.
- Nothing writes the file or fetches it, and an upgrade does not touch it. Change it only on the word of someone you trust.
- A file that the node cannot read or understand stops the start (exit code 101), and the message names the file. A missing file is the same as an empty list.
- `peer_seeds` in `config.toml` still works; both lists are used.
- A seed that you remove is no longer treated as one after the restart. The node may still know it as an ordinary peer, and if its address changed the old one is kept beside the new one. To shut a hostile one out, see [`eclipse-runbook.md`](eclipse-runbook.md) §6.3.

## Every day

| To | Do |
|---|---|
| See what it says | `sudo journalctl -u agc_node -f` |
| Restart | `sudo systemctl restart agc_node` |
| Stop, start | `sudo systemctl stop agc_node`, `sudo systemctl start agc_node` |

If it runs but stops answering after a split of the network, it may be switching to a longer chain: do not restart it on silence alone ([`incident-runbook.md`](incident-runbook.md) §2.4).

A stop shuts the node down in order, on the signal that `systemd` sends (SIGTERM). If that takes more than 60 seconds, the node ends itself; it is built to open again at its last saved block.

If it stays down:

- `sudo journalctl -u agc_node -n 50` shows why. `systemctl show agc_node -p ExecMainStatus` shows the exit code.
- **101**: a setting or `seeds.toml` is wrong, or the identity file cannot be read. It is not restarted. Correct it, then `sudo systemctl start agc_node`.
- **115**: the saved chain state is damaged. It is not restarted. See [`incident-runbook.md`](incident-runbook.md) §2.
- After ten restarts in ten minutes `systemd` gives up: fix the cause, then `sudo systemctl reset-failed agc_node` and start it.

To change the programs later: build again, stop the node, unpack over `/opt/agc` as in step 2, start it. Nothing tells you yet that a new version exists.

## After a testnet reset

The testnet can be started again from a new genesis block. A seed that is not updated keeps serving the old chain, and may say nothing about it.

1. Build the new version and unpack it over `/opt/agc`, as in steps 1 and 2 (`git pull` first), with the node stopped.
2. Start it. It stops again, and `sudo journalctl -u agc_node -n 50` shows one `mv` command for the old data directory (exit code 114).
3. Stop the service, run that command as the node's user (`sudo -u agc mv -- ...`), and start the service: `sudo systemctl reset-failed agc_node && sudo systemctl start agc_node`.

The identity and the settings are in `config/`, so the seed keeps its public key and its address. The old chain stays in the directory the command made; delete it yourself when you no longer want it.

## Back up the identity

**One file matters:** `/var/lib/agc/testnet/config/base_node_id.json`. It holds the node's secret key. New nodes find you by the public key that belongs to it, so if it is lost, everyone who lists your node must change their entry.

```sh
(umask 077; sudo cat /var/lib/agc/testnet/config/base_node_id.json > agc-seed-identity.json)
```

Keep the copy away from this machine, encrypted, and never send it to anyone. Do the backup after step 3, and also keep a note of your settings changes. The chain itself needs no backup while other nodes hold it.

## Restore

On the old machine, run the lines below. On a new machine, first do steps 1 to 3 and the `cp` and `daemon-reload` lines of step 4.

```sh
sudo systemctl stop agc_node
sudo install -o agc -g agc -m 600 agc-seed-identity.json /var/lib/agc/testnet/config/base_node_id.json
sudo systemctl enable --now agc_node
```

Then check that the public key in the log is your old one. **Never start without the file in place if you want the old identity**: when the file is missing, the node makes a new one and says nothing on the screen. The file must belong to `agc` with mode 600. Stop the old machine before you start the new one.

## Report a problem

```sh
sudo -u agc /opt/agc/agc-report.sh --network testnet --base-path /var/lib/agc --out /tmp/agc-report.txt
sudo less /tmp/agc-report.txt
```

It sends nothing. Read the file, then follow [`report-a-problem.md`](report-a-problem.md). **A possible security problem is never a public issue**: send it privately, as [`SECURITY.md`](../../SECURITY.md) says.

## What a seed does not give you

- Other nodes can see, to the second, when your node last signed its identity. It signs again only when something in it changed, for example its address.
- A seed that only waits to be called can be shut off from the honest network by an attacker with addresses in four networks ([`design.md`](../design.md) §7b). Once other seeds or nodes that you trust are named, keep a connection to them with `pinned_peers` ([`eclipse-runbook.md`](eclipse-runbook.md) §2).
- One seed is one point of failure. Seeds should be run by different people on different networks.
- Running a seed has been tried only in tests on one operator's machines, never on a public network.
