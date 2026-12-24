#!/usr/bin/env python3
"""WebRTC SDP out-of-band data channels (RFC 8864, #29442).

Separates SDP-negotiated (a=dcmap / a=dcsa) channels from DCEP-opened
ones, enforces stream-ID parity by DTLS role, and makes offer/answer
application atomic: any invalid answer line rolls the whole set back.
"""
from __future__ import annotations

import re
import sys
from dataclasses import dataclass, field

MAX_STREAM_ID = 65534  # 65535 is reserved in SCTP stream negotiation
_DCMAP = re.compile(r"^a=dcmap:(\d+)(?:\s+(.*))?$")
_DCSA = re.compile(r"^a=dcsa:(\d+)\s+(\S+)$")
_PARAM = re.compile(r'^([A-Za-z0-9-]+)=(?:"([^"]*)"|(\S+))$')
KNOWN_PARAMS = {"label", "subprotocol", "max-message-size", "ordered",
                "max-retransmits", "max-packet-life-time"}


@dataclass(frozen=True)
class DcMap:
    stream_id: int
    params: dict = field(default_factory=dict)


def parse_dcmap(line: str) -> DcMap:
    m = _DCMAP.match(line.strip())
    if not m:
        raise ValueError(f"malformed dcmap line: {line!r}")
    sid = int(m.group(1))
    if sid > MAX_STREAM_ID:
        raise ValueError(f"stream-id {sid} out of range")
    params = {}
    rest = (m.group(2) or "").strip()
    if rest:
        for token in re.findall(r'[A-Za-z0-9-]+=(?:"[^"]*"|\S+)', rest):
            pm = _PARAM.match(token)
            if not pm:
                raise ValueError(f"malformed dcmap param: {token!r}")
            key = pm.group(1).lower()
            if key in params:
                raise ValueError(f"duplicate dcmap param: {key}")
            params[key] = pm.group(2) if pm.group(2) is not None else pm.group(3)
        # Anything not consumed as a param is a syntax error, not ignored.
        leftover = re.sub(r'[A-Za-z0-9-]+=(?:"[^"]*"|\S+)', "", rest).strip()
        if leftover:
            raise ValueError(f"unparsed dcmap trailing text: {leftover!r}")
    if "max-message-size" in params:
        try:
            if int(params["max-message-size"]) < 0:
                raise ValueError("max-message-size must be >= 0")
        except ValueError:
            raise ValueError("max-message-size must be a non-negative integer")
    return DcMap(sid, params)


def parse_dcsa(line: str) -> tuple[int, str]:
    m = _DCSA.match(line.strip())
    if not m:
        raise ValueError(f"malformed dcsa line: {line!r}")
    sid = int(m.group(1))
    if sid > MAX_STREAM_ID:
        raise ValueError(f"stream-id {sid} out of range")
    return sid, m.group(2)


def parity_ok(stream_id: int, dtls_role: str) -> bool:
    """DTLS client allocates even stream IDs, server odd (DCEP parity,
    carried over so out-of-band and DCEP IDs can never collide)."""
    if dtls_role == "client":
        return stream_id % 2 == 0
    if dtls_role == "server":
        return stream_id % 2 == 1
    raise ValueError(f"unknown DTLS role: {dtls_role!r}")


def validate_negotiation(offer_lines, answer_lines, offerer_role: str,
                         dcep_stream_ids=()) -> list[str]:
    """Return a list of errors; empty means the negotiation is sound."""
    errors: list[str] = []
    try:
        offer = [parse_dcmap(l) for l in offer_lines if l.startswith("a=dcmap:")]
    except ValueError as e:
        return [f"offer: {e}"]
    try:
        answer = [parse_dcmap(l) for l in answer_lines if l.startswith("a=dcmap:")]
    except ValueError as e:
        return [f"answer: {e}"]
    # Parity binds the allocator (the offerer); the answer echoes the
    # same stream-ids, so checking answerer parity would reject every
    # valid negotiation.
    for name, chans in (("offer", offer), ("answer", answer)):
        seen = set()
        for c in chans:
            if c.stream_id in seen:
                errors.append(f"{name}: duplicate stream-id {c.stream_id}")
            seen.add(c.stream_id)
            if name == "offer" and not parity_ok(c.stream_id, offerer_role):
                errors.append(
                    f"offer: stream-id {c.stream_id} violates "
                    f"{offerer_role} parity")
            if c.stream_id in set(dcep_stream_ids):
                errors.append(
                    f"{name}: stream-id {c.stream_id} already used by a "
                    "DCEP-opened channel")
    # dcsa lines must reference a dcmap channel in the same description.
    for name, lines, chans in (("offer", offer_lines, offer),
                               ("answer", answer_lines, answer)):
        ids = {c.stream_id for c in chans}
        for l in lines:
            if l.startswith("a=dcsa:"):
                try:
                    sid, _ = parse_dcsa(l)
                except ValueError as e:
                    errors.append(f"{name}: {e}")
                    continue
                if sid not in ids:
                    errors.append(f"{name}: dcsa for unknown stream-id {sid}")
    # Answer may accept a subset, but never invent channels or change label.
    offer_by_id = {c.stream_id: c for c in offer}
    for c in answer:
        o = offer_by_id.get(c.stream_id)
        if o is None:
            errors.append(f"answer: stream-id {c.stream_id} was not offered")
        elif o.params.get("label") != c.params.get("label"):
            errors.append(f"answer: label changed for stream-id {c.stream_id}")
    return errors


def apply_negotiation(current: dict, offer_lines, answer_lines,
                      offerer_role: str, dcep_stream_ids=()) -> dict:
    """Atomically apply an accepted negotiation.

    On any error the current channel set is returned unchanged
    (rollback): a partially-valid answer never half-applies.
    """
    errors = validate_negotiation(offer_lines, answer_lines, offerer_role,
                                  dcep_stream_ids)
    if errors:
        return dict(current)
    result = dict(current)
    for l in answer_lines:
        if l.startswith("a=dcmap:"):
            c = parse_dcmap(l)
            result[c.stream_id] = c
    return result


def _self_check() -> None:
    offer = ['a=dcmap:0 label="chat"', 'a=dcsa:0 fmtp:example']
    answer = ['a=dcmap:0 label="chat"']
    assert validate_negotiation(offer, answer, "client") == []
    assert validate_negotiation(offer, answer, "server") != []
    cur = {2: parse_dcmap('a=dcmap:2 label="old"')}
    bad = ['a=dcmap:1 label="chat"']  # odd id from client offerer set
    assert apply_negotiation(cur, offer, bad, "client") == cur
    print("sdp_dcmap_check: ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
