#!/usr/bin/env python3
"""Flat Datacenter Storage architecture checks (#27328).

FDS (OSDI '12) keeps metadata off the data path: a metadata /
placement service hands clients a placement table (tract ->
replica nodes) and clients talk to data nodes directly.  Three
properties make that safe, modelled over a plain config mapping
(nodes with nic/disk bandwidth and a metadata flag, a placement
table, a replication factor, per-node fencing versions):

* Placement tables name only data nodes -- a metadata node in a
  tract's replica set puts metadata back on the data path --
  and every tract gets ``replication`` distinct known nodes.
* Per-node NIC-to-disk bandwidth balance: a NIC slower than the
  node's aggregate disk bandwidth strands disk; a NIC more than
  twice the disk bandwidth is stranded network.  Nodes should
  also be roughly homogeneous, or placement skews.
* Versioned node fencing: a node rejoins only with a fencing
  version strictly greater than the last one recorded for it,
  and a fenced node must not appear in the placement table.
"""


def validate_architecture(config):
    """Return (errors, warnings) for an FDS-style cluster config."""
    errors, warnings = [], []
    config = dict(config or {})
    nodes = {n["name"]: n for n in config.get("nodes") or []}
    if not nodes:
        return ["no nodes defined"], warnings
    replication = config.get("replication", 3)
    placement = dict(config.get("placement") or {})
    fencing = dict(config.get("fencing") or {})
    fenced = set(config.get("fenced") or [])

    for name, node in sorted(nodes.items()):
        nic = float(node.get("nic_gbps") or 0)
        disk = float(node.get("disk_gbps") or 0)
        if nic <= 0 or disk <= 0:
            errors.append(f"{name}: nic_gbps and disk_gbps must be positive")
            continue
        if nic < disk:
            errors.append(
                f"{name}: NIC {nic} Gbps < disk {disk} Gbps; "
                "network strands disk bandwidth"
            )
        elif nic > 2 * disk:
            warnings.append(
                f"{name}: NIC {nic} Gbps is over 2x disk {disk} Gbps; "
                "network bandwidth is stranded"
            )
        version = fencing.get(name)
        if version is None or int(version) < 1:
            errors.append(f"{name}: no fencing version recorded")

    disk_rates = [float(n.get("disk_gbps") or 0) for n in nodes.values()
                  if n.get("disk_gbps")]
    if disk_rates and max(disk_rates) > 1.5 * min(disk_rates):
        warnings.append(
            "heterogeneous disk bandwidth "
            f"({min(disk_rates)}-{max(disk_rates)} Gbps) skews placement"
        )

    tract_counts = {name: 0 for name in nodes}
    for tract, replicas in sorted(placement.items()):
        replicas = list(replicas or [])
        if len(replicas) != replication:
            errors.append(
                f"tract {tract}: {len(replicas)} replicas, "
                f"replication factor is {replication}"
            )
        if len(set(replicas)) != len(replicas):
            errors.append(f"tract {tract}: duplicate replica nodes {replicas}")
        for name in replicas:
            if name not in nodes:
                errors.append(f"tract {tract}: unknown node {name!r}")
                continue
            tract_counts[name] += 1
            if nodes[name].get("metadata"):
                errors.append(
                    f"tract {tract}: metadata node {name} is in the data "
                    "path; metadata must stay off the data path"
                )
            if name in fenced:
                errors.append(
                    f"tract {tract}: fenced node {name} still holds replicas"
                )
    if placement:
        counts = [c for n, c in tract_counts.items()
                  if not nodes[n].get("metadata")]
        if counts and max(counts) > 2 * max(1, sum(counts) / len(counts)):
            warnings.append(
                f"placement skew: tract counts per data node {sorted(counts)}"
            )
    return errors, warnings


def validate_fencing_event(recorded_version, proposed_version):
    """A rejoining node must present a strictly newer version."""
    if proposed_version is None or int(proposed_version) < 1:
        return ["fencing version must be a positive integer"]
    if recorded_version is not None and int(proposed_version) <= int(recorded_version):
        return [
            f"stale fencing version {proposed_version} <= recorded "
            f"{recorded_version}; node must stay fenced"
        ]
    return []
