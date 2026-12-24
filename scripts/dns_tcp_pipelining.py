#!/usr/bin/env python3
"""RFC 7766 DNS-over-TCP pipelining guardrails — issue #27274.

Models the transport rules a pipelining client/server must keep:
2-octet length-prefixed framing that survives partial reads, several
queries in flight on one persistent connection, out-of-order replies
matched on Message ID *and* QNAME/QCLASS/QTYPE (ID alone is only 16
bits and collides), and a bound on idle sessions.
"""

from __future__ import annotations

from dataclasses import dataclass

MAX_MESSAGE = 65535
DEFAULT_MAX_IDLE_SECONDS = 10.0  # RFC 7766 section 6.2.1 guidance


class DnsTcpError(ValueError):
    pass


def frame(message: bytes) -> bytes:
    if not message:
        raise DnsTcpError("empty DNS message")
    if len(message) > MAX_MESSAGE:
        raise DnsTcpError("DNS message exceeds 65535 octets")
    return len(message).to_bytes(2, "big") + message


class FrameDecoder:
    """Incremental decoder: feed arbitrary chunks, get whole messages."""

    def __init__(self) -> None:
        self._buf = bytearray()

    def feed(self, chunk: bytes) -> list[bytes]:
        self._buf += chunk
        out: list[bytes] = []
        while len(self._buf) >= 2:
            length = int.from_bytes(self._buf[:2], "big")
            if length == 0:
                raise DnsTcpError("zero-length DNS frame")
            if len(self._buf) < 2 + length:
                break  # partial frame; wait for the rest
            out.append(bytes(self._buf[2 : 2 + length]))
            del self._buf[: 2 + length]
        return out

    @property
    def pending_bytes(self) -> int:
        return len(self._buf)


def _norm_qname(qname: str) -> str:
    name = qname.strip().lower().rstrip(".")
    if not name:
        raise DnsTcpError("empty QNAME")
    for label in name.split("."):
        if not label or len(label) > 63:
            raise DnsTcpError(f"invalid QNAME label {label!r}")
    if len(name) > 253:
        raise DnsTcpError("QNAME too long")
    return name


@dataclass(frozen=True)
class Query:
    message_id: int
    qname: str
    qtype: int
    qclass: int = 1

    def __post_init__(self) -> None:
        if not 0 <= self.message_id <= 65535:
            raise DnsTcpError("message ID out of range")
        object.__setattr__(self, "qname", _norm_qname(self.qname))
        if not 0 <= self.qtype <= 65535 or not 0 <= self.qclass <= 65535:
            raise DnsTcpError("QTYPE/QCLASS out of range")


class Pipeline:
    """Queries in flight on one connection; replies may arrive in any order."""

    def __init__(self, max_in_flight: int = 128) -> None:
        if max_in_flight < 1:
            raise DnsTcpError("max_in_flight must be positive")
        self._max = max_in_flight
        self._pending: dict[int, Query] = {}

    def register(self, query: Query) -> None:
        if query.message_id in self._pending:
            raise DnsTcpError(
                f"message ID {query.message_id} already in flight; "
                "IDs must be unique per connection while pipelining"
            )
        if len(self._pending) >= self._max:
            raise DnsTcpError(
                "pipeline full; apply backpressure, do not queue unboundedly"
            )
        self._pending[query.message_id] = query

    def match_response(
        self, message_id: int, qname: str, qtype: int, qclass: int = 1
    ) -> Query:
        query = self._pending.get(message_id)
        if query is None:
            raise DnsTcpError(f"response for unknown message ID {message_id}")
        if (
            _norm_qname(qname) != query.qname
            or qtype != query.qtype
            or qclass != query.qclass
        ):
            raise DnsTcpError(
                "response question does not match the query for this ID "
                "(possible spoof or ID collision); not delivered"
            )
        del self._pending[message_id]
        return query

    @property
    def in_flight(self) -> int:
        return len(self._pending)


def idle_expired(
    last_activity: float, now: float, max_idle: float = DEFAULT_MAX_IDLE_SECONDS
) -> bool:
    if max_idle <= 0:
        raise DnsTcpError("idle bound must be positive")
    if now < last_activity:
        raise DnsTcpError("clock went backwards")
    return (now - last_activity) > max_idle


def _self_check() -> None:
    dec = FrameDecoder()
    wire = frame(b"\x00\x01query") + frame(b"\x00\x02other")
    assert dec.feed(wire[:3]) == []
    assert dec.feed(wire[3:]) == [b"\x00\x01query", b"\x00\x02other"]
    pipe = Pipeline()
    pipe.register(Query(1, "Example.COM.", 1))
    pipe.register(Query(2, "example.com", 28))
    assert pipe.match_response(2, "example.com", 28).message_id == 2
    assert pipe.match_response(1, "example.com", 1).message_id == 1
    assert idle_expired(0.0, 11.0) and not idle_expired(0.0, 5.0)
    print("dns_tcp_pipelining: ok")


if __name__ == "__main__":
    _self_check()
