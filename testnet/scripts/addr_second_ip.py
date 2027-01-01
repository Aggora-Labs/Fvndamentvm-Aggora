#!/usr/bin/env python3
"""Story 20.9 (DW-1478): a second address for a hostile container's OWN honest probe, so a limit keyed by the attacker's address does not refuse the probe.

Kept apart from addr_net.py on purpose: Story 20.7's own test bans `NET_ADMIN` from that file ("net-admin is never granted"), and this is the one place it is.
Only a HOSTILE container gets it, for ONE command: `ip addr add` of an address in the honest range (10.246.0.0/16, no node and no hostile container there),
after which `setpriv` drops every capability and the uid to the caller's. No node container has it. `[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import os

import addr_net as AN


def honest_second_ip(h: dict) -> str:
    """Host 100 + j of the honest range for hostile container j."""
    assert 100 + h["j"] <= 254, "hostile container index too high for the honest range"
    return f"10.{240 + AN.PLAN['honest_range']}.0.{100 + h['j']}"


def docker_args(h: dict, name: str, detach: bool = False) -> list[str]:
    """`AN.hostile_docker_args`, started as root with the one capability the `ip addr add` needs (the command tail from `with_second_ip` drops it)."""
    args = AN.hostile_docker_args(h, name, detach)
    if "--user" not in args:
        raise ValueError("hostile_docker_args has no --user")
    i = args.index("--user")
    return [*args[:i], "--user", "0:0", "--cap-add", "NET_ADMIN", *args[i + 2:]]


def with_second_ip(second_ip: str, argv: list[str]) -> list[str]:
    """The command tail: add the address, drop to the caller's uid with no capability, run `argv`."""
    return with_ips([second_ip], argv)


def with_ips(ips: list[str], argv: list[str]) -> list[str]:
    """`with_second_ip` for any number of addresses: one hostile container then speaks from all of them."""
    add = " && ".join(f"ip addr add {ip}/13 dev eth0" for ip in ips)
    return ["sh", "-c", f'{add} && exec setpriv --reuid={os.getuid()} --regid={os.getgid()} --clear-groups --inh-caps=-all --bounding-set=-all -- "$@"',
            "sh", *argv]
