#!/usr/bin/env python3
"""UDP transport checklist (issue #25307, RFC 8085 / BCP 145).

Verifies the three named invariants for a UDP-based transport:
  * initial retransmission timeout (RTO) defaults to 1 second;
  * Karn's algorithm: RTT samples from retransmitted packets are
    ambiguous and must never update the RTT estimator;
  * a single DSCP marking per flow and a stable ECMP source port
    (same flow key -> same port, so load balancers do not rehash
    a flow mid-flight).
"""

import hashlib

INITIAL_RTO_SECONDS = 1.0
MAX_RTO_SECONDS = 60.0
EPHEMERAL_MIN = 49152
EPHEMERAL_MAX = 65535


class RtoEstimator:
    """Jacobson/Karels estimator with Karn's exclusion."""

    def __init__(self, initial_rto=INITIAL_RTO_SECONDS):
        if initial_rto <= 0:
            raise ValueError("initial_rto must be positive")
        self.srtt = None
        self.rttvar = None
        self.rto = float(initial_rto)
        self.samples_used = 0
        self.samples_excluded = 0

    def sample(self, rtt_seconds, retransmitted=False):
        """Feed an RTT measurement. Returns True if it was used.

        Karn's algorithm: an ACK for a retransmitted packet cannot be
        attributed to a specific transmission, so the sample is
        discarded and the backed-off RTO is kept.
        """
        if rtt_seconds <= 0:
            raise ValueError("rtt must be positive")
        if retransmitted:
            self.samples_excluded += 1
            return False
        if self.srtt is None:
            self.srtt = float(rtt_seconds)
            self.rttvar = rtt_seconds / 2.0
        else:
            err = abs(self.srtt - rtt_seconds)
            self.rttvar = 0.75 * self.rttvar + 0.25 * err
            self.srtt = 0.875 * self.srtt + 0.125 * rtt_seconds
        self.rto = min(MAX_RTO_SECONDS, max(0.2, self.srtt + 4.0 * self.rttvar))
        self.samples_used += 1
        return True

    def on_timeout(self):
        """Exponential backoff, capped; returns the new RTO."""
        self.rto = min(MAX_RTO_SECONDS, self.rto * 2.0)
        return self.rto


def stable_source_port(flow_key, port_min=EPHEMERAL_MIN, port_max=EPHEMERAL_MAX):
    """Deterministic ECMP-friendly source port for a flow key.

    The same key always yields the same port (stable hashing), and
    distinct keys spread across the ephemeral range.
    """
    if not (0 < port_min <= port_max <= 65535):
        raise ValueError("invalid port range")
    digest = hashlib.sha256(repr(flow_key).encode()).digest()
    span = port_max - port_min + 1
    return port_min + int.from_bytes(digest[:8], "big") % span


def check_config(cfg):
    """Return a list of checklist findings (empty = compliant)."""
    findings = []
    initial = cfg.get("initial_rto_seconds")
    if initial is None:
        findings.append("initial RTO unset: must default to 1s")
    elif initial < INITIAL_RTO_SECONDS:
        findings.append(f"initial RTO {initial}s below 1s floor (RFC 8085)")
    if not cfg.get("karn_exclusion", False):
        findings.append(
            "Karn's algorithm not enabled: retransmitted-packet RTT "
            "samples would corrupt the estimator"
        )
    dscps = cfg.get("dscp_values") or []
    if len(set(dscps)) > 1:
        findings.append(
            f"multiple DSCP markings {sorted(set(dscps))}: a flow "
            "must use a single DSCP or ECMP/QoS treatment splits"
        )
    if cfg.get("source_port_per_packet_random", False):
        findings.append(
            "source port randomized per packet: breaks stable ECMP hashing for the flow"
        )
    if not cfg.get("ecmp_hash_includes_source_port", False):
        findings.append(
            "ECMP hash does not include source port: flows cannot spread across paths"
        )
    return findings


def main():
    est = RtoEstimator()
    assert est.rto == 1.0
    assert est.sample(0.1) is True
    assert est.sample(5.0, retransmitted=True) is False
    assert (
        check_config(
            {
                "initial_rto_seconds": 1.0,
                "karn_exclusion": True,
                "dscp_values": [46],
                "ecmp_hash_includes_source_port": True,
            }
        )
        == []
    )
    print(
        "udp-transport-checklist ok: initial RTO 1s, Karn "
        "exclusion, single DSCP, stable ECMP port"
    )


if __name__ == "__main__":
    main()
