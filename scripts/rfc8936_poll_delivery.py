#!/usr/bin/env python3
"""RFC 8936 poll-based SET delivery conformance model (#27317).

Receiver-side state machine for the three named behaviours:
- ``maxEvents: 0`` is a final acknowledgement: it drains (acks) pending
  events and requests no new ones,
- ``jti`` idempotency: a redelivered SET with an already-acked jti is
  acked again without reprocessing,
- ``setErrs`` scope is strict: errors may only reference jtis in the
  ack set of the same request, with known error codes.
"""
from __future__ import annotations

import sys

KNOWN_SET_ERRS = {
    "invalid_request",
    "invalid_key",
    "invalid_issuer",
    "authentication_failed",
    "access_denied",
}


class PollReceiver:
    def __init__(self) -> None:
        self._pending: list[str] = []      # jtis delivered, unacked
        self._acked: set[str] = set()      # jtis ever acked
        self._processed: list[str] = []    # jtis actually processed

    def deliver(self, jtis: list[str]) -> list[str]:
        """Deliver SETs; returns jtis newly processed (dupes skipped)."""
        fresh = []
        for jti in jtis:
            if jti in self._acked or jti in self._pending:
                continue  # idempotent redelivery: no reprocessing
            self._pending.append(jti)
            self._processed.append(jti)
            fresh.append(jti)
        return fresh

    def poll(self, max_events: int, ack: list[str],
             set_errs: dict[str, str] | None = None) -> dict:
        """One poll request. maxEvents=0 drains without new delivery."""
        if max_events < 0:
            raise ValueError("maxEvents must be >= 0")
        set_errs = set_errs or {}
        for jti, code in set_errs.items():
            if jti not in ack:
                raise ValueError(
                    f"setErrs references {jti!r} outside the ack set")
            if code not in KNOWN_SET_ERRS:
                raise ValueError(f"unknown setErrs code {code!r}")
        for jti in ack:
            if jti in self._pending:
                self._pending.remove(jti)
            self._acked.add(jti)  # acking an acked jti is a no-op
        return {
            "final": max_events == 0,
            "want_more": max_events > 0,
            "pending": list(self._pending),
            "acked": sorted(self._acked),
        }

    @property
    def processed(self) -> list[str]:
        return list(self._processed)


def main() -> int:
    r = PollReceiver()
    r.deliver(["a", "b"])
    out = r.poll(max_events=0, ack=["a", "b"])
    ok = out["final"] and out["pending"] == [] and r.processed == ["a", "b"]
    print("rfc8936_poll_delivery self-check:", "ok" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
