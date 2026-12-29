# Research Supplement: RFC 9368 -- Compatible Version Negotiation for QUIC

- **Batch**: `21513-b396` (Track B, cells `B526-B528`)
- **Primary Sources**:
  - D. Schinazi and E. Rescorla, "Compatible Version Negotiation for QUIC," RFC 9368, Proposed Standard, May 2023 (updates RFC 8999): <https://www.rfc-editor.org/info/rfc9368/>
  - M. Duke, "QUIC Version 2," RFC 9369, May 2023 (exercises RFC 9368 compatible negotiation with QUIC v1): <https://www.rfc-editor.org/info/rfc9369/>

## 1. Zero-RTT-Overhead Compatible Negotiation & Downgrade Protection

RFC 9368 updates RFC 8999 to provide both downgrade protection and low-latency version switching:

- **Downgrade Prevention**: Endpoints exchange and validate the `version_information` transport parameter so a malicious on-path attacker cannot silently force endpoints onto a less-preferred QUIC version.
- **Compatible vs. Incompatible Negotiation**: When the client's Original Version and the server's chosen Negotiated Version share a compatible first-flight format (such as QUIC v1 and QUIC v2 in RFC 9369), negotiation completes without an extra round trip. Under incompatible version negotiation, the client creates a second connection and MUST restart application-layer protocol negotiation without carrying over assumptions from the Original Version.
- **Application-Layer & Security Bounds**: Clients only treat versions as compatible if they support an intended application-layer protocol; security of compatible negotiation is bounded by the weakest common version.

## 2. Three-Step Fleet Rollout Sequence

To prevent spurious downgrade-check failures across multi-instance server fleets, RFC 9368 defines three server version sets -- **Acceptable Versions**, **Offered Versions**, and **Fully Deployed Versions** -- and prescribes a staged rollout separated by at least one Maximum Segment Lifetime (MSL) between phases:

1. Add the new version to **Acceptable Versions** across all instances, then wait >= 1 MSL.
2. Add the new version to **Offered Versions** across all instances, then wait >= 1 MSL.
3. Add the new version to **Fully Deployed Versions** across all instances.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC Editor URLs resolve.
