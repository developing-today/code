"""RFC 1995 IXFR zone-transfer framing helper (issue #27445).

Validates transfer Answer-section framing: NSCOUNT and TC must be
zero, an AXFR fallback is SOA ... SOA with no interior SOA, and an
IXFR incremental transfer is framed by the new SOA and consists of
delete/add chunks each headed by the old/new SOA respectively.

Grounded in doc/20261217202802_research_supplement-rfc1995-dns-ixfr-incremental-zone-transfer/README.md
(batch 21513-b314 Track E, cells E415-E417). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""
from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Record:
    name: str
    rtype: str
    serial: int | None = None  # SOA serial; required for SOA records


def classify_transfer(records: list[Record], *, nscount: int = 0,
                      tc: bool = False) -> str:
    """Return "axfr" or "ixfr"; raise ValueError on framing violations."""
    if nscount != 0:
        raise ValueError("zone transfer responses must have NSCOUNT == 0")
    if tc:
        raise ValueError("zone transfer responses must have TC == 0")
    if len(records) < 2:
        raise ValueError("transfer needs at least framing SOA records")
    first, last = records[0], records[-1]
    if first.rtype.upper() != "SOA" or last.rtype.upper() != "SOA":
        raise ValueError("transfer must start and end with the apex SOA")
    if first.name.lower() != last.name.lower():
        raise ValueError("framing SOA records must share the apex name")
    if first.serial is None or last.serial is None:
        raise ValueError("SOA records must carry a serial")
    if first.serial != last.serial:
        raise ValueError("framing SOA serials must match (single SOA)")
    interior_soa = [r for r in records[1:-1] if r.rtype.upper() == "SOA"]
    if not interior_soa:
        return "axfr"
    # IXFR: chunks alternate delete (old SOA) / add (new SOA), each
    # chunk holding at least one non-SOA record, ending at the frame.
    new_serial = first.serial
    old_serials = {r.serial for r in interior_soa} - {new_serial}
    if len(old_serials) != 1:
        raise ValueError("IXFR chunks must reference one old serial")
    old_serial = next(iter(old_serials))
    # Interior: (SOA-old deletes SOA-new adds)+ with nonempty chunks.
    phase = "delete-head"
    chunk_records = 0
    for record in records[1:-1]:
        if record.rtype.upper() == "SOA":
            if phase == "delete-head":
                if record.serial != old_serial:
                    raise ValueError("IXFR must open with old-serial SOA")
                phase, chunk_records = "delete", 0
            elif phase == "delete":
                if chunk_records == 0 or record.serial != new_serial:
                    raise ValueError("IXFR delete chunk empty or out of order")
                phase, chunk_records = "add", 0
            elif phase == "add":
                if chunk_records == 0 or record.serial != old_serial:
                    raise ValueError("IXFR add chunk empty or out of order")
                phase, chunk_records = "delete", 0
        else:
            if phase == "delete-head":
                raise ValueError("IXFR records before first chunk SOA")
            chunk_records += 1
    if phase != "add" or chunk_records == 0:
        raise ValueError("IXFR must end with a nonempty add chunk")
    return "ixfr"
