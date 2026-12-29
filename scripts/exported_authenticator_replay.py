#!/usr/bin/env python3
"""RFC 9261 Exported Authenticator replay-context tracking (#25934).

An Exported Authenticator is only as fresh as its
``certificate_request_context``.  RFC 9261 requires the verifier to
remember every context it has accepted *on that connection* and
reject repeats; accepting the same context twice lets a captured
authenticator be replayed verbatim.  Two further gates are easy to
miss:

* the authenticator's security rests on the TLS exporter secret, so
  it must only be accepted over TLS 1.3, or TLS 1.2 with the
  RFC 7627 extended master secret (session hash) negotiated --
  without EMS the exporter secret is not bound to the full
  handshake transcript;
* contexts are per-connection state: they must be dropped when the
  connection closes (a new connection has a new exporter secret,
  so old contexts are meaningless there) and bounded so a peer
  cannot grow verifier memory without limit.

This module implements that tracking and the acceptance decision.
"""

from __future__ import annotations

import sys
from dataclasses import dataclass, field

MAX_CONTEXT_BYTES = 255  # certificate_request_context is <1..2^8-1>
DEFAULT_MAX_CONTEXTS = 1024


@dataclass
class ConnectionState:
    tls_version: str  # "1.3", "1.2", or older
    session_hash_negotiated: bool = False  # RFC 7627 EMS
    max_contexts: int = DEFAULT_MAX_CONTEXTS
    _accepted: set[bytes] = field(default_factory=set)
    closed: bool = False

    @property
    def accepted_count(self) -> int:
        return len(self._accepted)

    def exporter_bound(self) -> bool:
        """Whether the exporter secret binds the full transcript."""
        if self.tls_version == "1.3":
            return True
        if self.tls_version == "1.2":
            return self.session_hash_negotiated
        return False

    def accept(self, context: bytes) -> tuple[bool, str]:
        """Decide one Exported Authenticator presentation.

        Returns ``(accepted, reason)``.  A context is recorded only
        on acceptance, so a rejected presentation (bad version,
        oversized) does not burn the context for a later valid one;
        an accepted context can never be accepted again on this
        connection.
        """
        if self.closed:
            return False, "connection closed; contexts are per-connection"
        if not isinstance(context, (bytes, bytearray)):
            return False, "context must be bytes"
        context = bytes(context)
        if len(context) == 0:
            return False, "empty certificate_request_context"
        if len(context) > MAX_CONTEXT_BYTES:
            return False, (
                f"context of {len(context)} bytes exceeds the "
                f"{MAX_CONTEXT_BYTES}-byte wire limit"
            )
        if not self.exporter_bound():
            return False, (
                "exporter secret not transcript-bound: require TLS 1.3 "
                "or TLS 1.2 with RFC 7627 session hash (EMS)"
            )
        if context in self._accepted:
            return False, "replayed certificate_request_context on this connection"
        if len(self._accepted) >= self.max_contexts:
            return False, (
                f"context store full ({self.max_contexts}); refusing "
                "rather than forgetting accepted contexts"
            )
        self._accepted.add(context)
        return True, "accepted"

    def close(self) -> None:
        """Drop all per-connection context state."""
        self._accepted.clear()
        self.closed = True


@dataclass
class Verifier:
    """Tracks replay state across connections, keyed by connection id."""

    max_contexts_per_connection: int = DEFAULT_MAX_CONTEXTS
    _connections: dict[str, ConnectionState] = field(default_factory=dict)

    def open_connection(
        self,
        connection_id: str,
        tls_version: str,
        session_hash_negotiated: bool = False,
    ) -> ConnectionState:
        if connection_id in self._connections:
            raise ValueError(f"connection {connection_id!r} already open")
        state = ConnectionState(
            tls_version=tls_version,
            session_hash_negotiated=session_hash_negotiated,
            max_contexts=self.max_contexts_per_connection,
        )
        self._connections[connection_id] = state
        return state

    def accept(self, connection_id: str, context: bytes) -> tuple[bool, str]:
        state = self._connections.get(connection_id)
        if state is None:
            return False, f"unknown connection {connection_id!r}"
        return state.accept(context)

    def close_connection(self, connection_id: str) -> None:
        state = self._connections.pop(connection_id, None)
        if state is not None:
            state.close()


def _self_check() -> int:
    verifier = Verifier()
    verifier.open_connection("c1", "1.3")
    assert verifier.accept("c1", b"ctx-1")[0]
    assert not verifier.accept("c1", b"ctx-1")[0]  # replay
    verifier.open_connection("c2", "1.2", session_hash_negotiated=False)
    assert not verifier.accept("c2", b"ctx-2")[0]  # no EMS
    verifier.close_connection("c1")
    verifier.open_connection("c1", "1.3")
    assert verifier.accept("c1", b"ctx-1")[0]  # new connection, new secret
    print("exported_authenticator_replay: ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
