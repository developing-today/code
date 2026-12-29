#!/usr/bin/env python3
"""RFC 9539 unilateral DoT/DoQ probing decision core (#27092).

Pure state machine for a recursive resolver evaluating an authoritative
server: probe port 853 with ALPN ``dot``/``doq`` only when connectivity
checks pass (no query leak on failed checks), fall back to Do53
automatically on session failure, and remember negative results for a
bounded TTL so probing does not hammer the server.
"""

from __future__ import annotations

PROBE_PORT = 853
ALPN = {"dot": "dot", "doq": "doq"}
NEGATIVE_TTL_S = 3600
POSITIVE_TTL_S = 86400


class UnilateralProbe:
    def __init__(
        self, negative_ttl: int = NEGATIVE_TTL_S, positive_ttl: int = POSITIVE_TTL_S
    ):
        self.negative_ttl = negative_ttl
        self.positive_ttl = positive_ttl
        self._state: dict[str, dict] = {}

    def decide(self, server: str, now: float, connectivity_ok: bool) -> dict:
        """What transport to use / probe for ``server`` at ``now``."""
        st = self._state.get(server)
        if st and now < st["expires"]:
            if st["result"] == "encrypted":
                return {
                    "action": "use",
                    "transport": st["transport"],
                    "port": PROBE_PORT,
                    "alpn": ALPN[st["transport"]],
                }
            return {"action": "use", "transport": "do53", "port": 53, "alpn": None}
        if not connectivity_ok:
            # Gating: never emit a probe (or a query) when checks fail.
            return {
                "action": "defer",
                "transport": "do53",
                "port": 53,
                "alpn": None,
                "reason": "connectivity-check-failed",
            }
        return {
            "action": "probe",
            "transport": "dot",
            "port": PROBE_PORT,
            "alpn": "dot",
            "fallback_alpn": "doq",
        }

    def record(
        self, server: str, now: float, outcome: str, transport: str = "dot"
    ) -> dict:
        """Record a probe/session outcome; failure => Do53 fallback."""
        if outcome == "success":
            if transport not in ALPN:
                raise ValueError(f"bad transport {transport!r}")
            self._state[server] = {
                "result": "encrypted",
                "transport": transport,
                "expires": now + self.positive_ttl,
            }
            return {
                "transport": transport,
                "port": PROBE_PORT,
                "alpn": ALPN[transport],
                "fallback": False,
            }
        if outcome in ("session-failure", "refused", "timeout"):
            self._state[server] = {
                "result": "plain",
                "transport": "do53",
                "expires": now + self.negative_ttl,
            }
            return {"transport": "do53", "port": 53, "alpn": None, "fallback": True}
        raise ValueError(f"unknown outcome {outcome!r}")


if __name__ == "__main__":
    p = UnilateralProbe()
    assert p.decide("ns.example", 0, True)["action"] == "probe"
    assert p.record("ns.example", 0, "timeout")["fallback"] is True
    assert p.decide("ns.example", 10, True)["transport"] == "do53"
    print("rfc9539_unilateral_probe ok")
