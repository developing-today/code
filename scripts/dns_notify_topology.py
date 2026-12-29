#!/usr/bin/env python3
"""DNS NOTIFY topology validator (RFC 1996, issue #27416).

Checks an authoritative zone's server set for the two failure modes
that silently stall zone-change propagation:

* a stealth secondary (one absent from the zone's NS set) that no
  primary lists in its also-notify set never receives NOTIFY, so it
  only refreshes on SOA expiry; and
* a cycle in the multi-tier transfer graph (A transfers from B, B
  transfers from A, directly or through intermediates) makes serial
  propagation loop instead of converging.

Pure core: callers describe servers as ``Server`` records; the
validator returns a list of human-readable findings (empty = sound).
No DNS traffic is generated.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Server:
    """One authoritative server for a zone.

    ``primaries`` names the servers this one transfers the zone from
    (empty for a primary). ``also_notify`` names extra servers this
    one sends NOTIFY to beyond the NS set. ``stealth`` marks a
    secondary that is not published in the NS records. ``notify``
    mirrors BIND's ``notify yes/no`` on a primary.
    """

    name: str
    addresses: tuple[str, ...] = ()
    primaries: tuple[str, ...] = ()
    also_notify: tuple[str, ...] = ()
    stealth: bool = False
    notify: bool = True


def _normalise(name: str) -> str:
    return name.strip().rstrip(".").lower()


def find_transfer_cycle(servers: list[Server]) -> list[str] | None:
    """Return one transfer-graph cycle as a name path, or None.

    Edges point from a secondary to each of its primaries. A cycle
    means following primaries eventually returns to the start.
    """
    by_name = {_normalise(s.name): s for s in servers}
    WHITE, GREY, BLACK = 0, 1, 2
    colour = {name: WHITE for name in by_name}
    stack: list[str] = []

    def visit(name: str) -> list[str] | None:
        colour[name] = GREY
        stack.append(name)
        for primary in by_name[name].primaries:
            target = _normalise(primary)
            if target not in by_name:
                continue
            if colour[target] == GREY:
                start = stack.index(target)
                return stack[start:] + [target]
            if colour[target] == WHITE:
                found = visit(target)
                if found is not None:
                    return found
        stack.pop()
        colour[name] = BLACK
        return None

    for name in by_name:
        if colour[name] == WHITE:
            found = visit(name)
            if found is not None:
                return found
    return None


def validate_zone(servers: list[Server]) -> list[str]:
    """Return topology findings for one zone; empty list is sound."""
    findings: list[str] = []
    if not servers:
        return ["zone has no authoritative servers"]

    by_name: dict[str, Server] = {}
    for server in servers:
        key = _normalise(server.name)
        if not key:
            findings.append("server with empty name")
            continue
        if key in by_name:
            findings.append(f"duplicate server name: {server.name}")
        by_name[key] = server

    # also-notify targets may be written as a server name or as one of
    # its addresses; resolve both to the server.
    by_address: dict[str, str] = {}
    for server in servers:
        for address in server.addresses:
            by_address[address.strip().lower()] = _normalise(server.name)

    def resolve(target: str) -> str | None:
        key = _normalise(target)
        if key in by_name:
            return key
        return by_address.get(target.strip().lower())

    primaries = [s for s in servers if not s.primaries]
    if not primaries:
        findings.append("zone has no primary (every server transfers from another)")

    notified_by: dict[str, set[str]] = {name: set() for name in by_name}
    for server in servers:
        key = _normalise(server.name)
        seen_targets: set[str] = set()
        for target in server.also_notify:
            resolved = resolve(target)
            if resolved is None:
                findings.append(
                    f"{server.name}: also-notify target {target!r} is not a known server"
                )
                continue
            if resolved == key:
                findings.append(f"{server.name}: also-notify lists itself")
                continue
            if resolved in seen_targets:
                findings.append(
                    f"{server.name}: duplicate also-notify target {target!r}"
                )
                continue
            seen_targets.add(resolved)
            notified_by[resolved].add(key)
        for primary in server.primaries:
            if resolve(primary) is None:
                findings.append(
                    f"{server.name}: primary {primary!r} is not a known server"
                )
            elif resolve(primary) == key:
                findings.append(f"{server.name}: lists itself as a primary")

    for server in servers:
        key = _normalise(server.name)
        if server.stealth and not server.primaries:
            findings.append(
                f"{server.name}: stealth server has no primaries to notify it"
            )
        if server.stealth:
            # A stealth secondary is invisible in the NS set, so the
            # only NOTIFY it can ever get is an explicit also-notify
            # from one of its primaries (or an upstream tier).
            upstream = {
                resolved
                for primary in server.primaries
                if (resolved := resolve(primary)) is not None
            }
            if not (notified_by.get(key, set()) & upstream):
                findings.append(
                    f"{server.name}: stealth secondary is not in also-notify "
                    "of any of its primaries; it will only refresh on SOA expiry"
                )
        if not server.notify and not server.primaries:
            dependents = [
                s.name for s in servers if key in {resolve(p) for p in s.primaries}
            ]
            if dependents:
                findings.append(
                    f"{server.name}: notify is disabled but secondaries "
                    f"transfer from it: {', '.join(sorted(dependents))}"
                )

    cycle = find_transfer_cycle(servers)
    if cycle is not None:
        findings.append("transfer graph cycle: " + " -> ".join(cycle))

    return findings


def main() -> int:
    demo = [
        Server("ns1.example", ("192.0.2.1",), also_notify=("stealth.example",)),
        Server("ns2.example", ("192.0.2.2",), primaries=("ns1.example",)),
        Server(
            "stealth.example",
            ("192.0.2.3",),
            primaries=("ns1.example",),
            stealth=True,
        ),
    ]
    findings = validate_zone(demo)
    for finding in findings:
        print(finding)
    print(
        "dns-notify-topology: ok" if not findings else "dns-notify-topology: findings"
    )
    return 0 if not findings else 1


if __name__ == "__main__":
    raise SystemExit(main())
