# Research Supplement: QUIC Connection Migration, Path Validation & Stateless Reset (`RFC 9000`)

- **Batch**: `21513-b97` (`code-producer-seat`)
- **Track / Cells**: Track B (`B127`-`B129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes QUIC connection migration, path validation, and stateless reset mechanics from [RFC 9000: QUIC: A UDP-Based Multiplexed and Secure Transport](https://datatracker.ietf.org/doc/html/rfc9000) and [RFC 10069: Managing Multiple Paths for a QUIC Connection](https://www.rfc-editor.org/info/rfc10069/). It explains how QUIC decouples connection identity from the 4-tuple, validates new paths with `PATH_CHALLENGE`/`PATH_RESPONSE`, and prevents off-path forged resets via 16-byte Stateless Reset tokens.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Path Validation (`PATH_CHALLENGE` / `PATH_RESPONSE`)

When a client migrates to a new local address (or experiences a NAT rebinding), QUIC validates reachability of the new path before sending unconstrained traffic:

- **Challenge/Response Frames**: Endpoints exchange `PATH_CHALLENGE` (`0x1a`) and `PATH_RESPONSE` (`0x1b`) frames carrying **8 bytes of unpredictable random data** to prove bidirectional reachability and prevent off-path address spoofing/amplification.
- **Bundling & PMTUD**: Endpoints may bundle `PADDING` frames with `PATH_CHALLENGE` to perform Path MTU Discovery (RFC 9000 Section 14.2.1), and may include their own `PATH_CHALLENGE` alongside a `PATH_RESPONSE`.
- **Fresh Connection IDs (Section 9.5)**: An endpoint uses a **new, previously unused Connection ID** when probing from a new local address so passive network observers cannot trivially link the old and new 4-tuples. For server `preferred_address` migration, the transport parameter carries an alternative Connection ID (sequence number `1`) paired with its 16-byte Stateless Reset Token.

### 2.2 Stateless Reset Tokens & Retired CIDs (Section 10.3)

- A **Stateless Reset** lets an endpoint that lost connection state (e.g., after a restart) signal immediate closure without holding per-connection keys: the packet looks indistinguishable from random short-header noise except its final **16 bytes** match the Stateless Reset Token previously issued alongside an active Connection ID.
- Because the 16-byte token is communicated encrypted inside the handshake or `NEW_CONNECTION_ID` frames, off-path attackers cannot forge resets the way they can spoof TCP `RST`.
- **Retired CID Safety**: Per RFC 9000 Section 10.3 (and reinforced in RFC 10069 Section 3.4.2 for multipath `PATH_ABANDON`), Stateless Reset Tokens associated with **retired** Connection IDs must **not** be accepted to close the connection, avoiding spurious resets from delayed packets on abandoned paths.

## 3. Architecture & Security Guardrails

| Hazard                                                    | Root Cause                                                                             | Guardrail                                                                                                  |
| --------------------------------------------------------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Cross-network user tracking across Wi-Fi/cellular handoff | Client reuses the same Destination Connection ID after changing local IP               | Rotate to a fresh peer-issued Connection ID on every initiated path probe/migration (RFC 9000 Section 9.5) |
| Spurious connection teardown on delayed packets           | Endpoint still honors Stateless Reset Tokens belonging to retired Connection IDs       | Immediately stop matching Stateless Reset Tokens once their associated Connection ID is retired            |
| Amplification via unvalidated migrated address            | Server sends large bursts to a newly observed peer IP before receiving `PATH_RESPONSE` | Enforce the 3x anti-amplification limit until `PATH_CHALLENGE`/`PATH_RESPONSE` validation succeeds         |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9000: QUIC: A UDP-Based Multiplexed and Secure Transport -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc9000)
- [RFC 10069: Managing Multiple Paths for a QUIC Connection -- RFC Editor](https://www.rfc-editor.org/info/rfc10069/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cross-network user tracking across Wi-Fi/cellular handoff | Client reuses the same Destination Connection ID after changing local IP | Rotate to a fresh peer-issued Connection ID on every initiated path probe/migration (RFC 9000 Section 9.5) |
  | Spurious connection teardown on delayed packets | Endpoint still honors Stateless Reset Tokens belonging to retired Connection IDs | Immediately stop matching Stateless Reset Tokens once their associated Connection ID is retired |
  | Amplification via unvalidated migrated address | Server sends large bursts to a newly observed peer IP before receiving `PATH_RESPONSE` | Enforce the 3x anti-amplification limit until `PATH_CHALLENGE`/`PATH_RESPONSE` validation succeeds |
