# Research Supplement: Track H (H904-H906) -- RFC 9742 A YANG Data Model for Syslog Management

- **Batch**: `21513-b684` (`offset-producer-seat`)
- **Workstream**: Continuation target `developing-today/code #21513` (Refs #21513, #18437, #20785)
- **Primary Source**: [RFC 9742: A YANG Data Model for Syslog Management](https://www.rfc-editor.org/info/rfc9742/) (Proposed Standard, April 2025; J. Clarke, Ed., M. Jethanandani, Ed., C. Wildes, Ed., K. Koushik, Ed.; NETMOD WG)
- **Related Standards**: RFC 5424 (Syslog), RFC 5425 (Syslog over TLS), RFC 5426 (Syslog over UDP), RFC 5848 (Signed Syslog), RFC 7950 (YANG 1.1), RFC 8342 (NMDA), RFC 9640 (YANG Crypto Types), RFC 9645 (YANG TLS Client/Server)

## 1. Executive Summary

RFC 9742 standardizes the NMDA-compliant YANG 1.1 module `ietf-syslog` (`urn:ietf:params:xml:ns:yang:ietf-syslog`, revision `2025-04-30`) for configuring syslog collectors and relays over NETCONF/RESTCONF. Using fine-grained YANG `feature` flags so heterogeneous devices advertise only their supported capabilities, the model covers console, local rotating log-file (`file:` URI), and remote UDP/TLS destinations, facility/severity/regex selectors, structured-data toggling, and RFC 5848 cryptographic message signing.

## 2. Normative Data Model & Feature Architecture (H904)

### 2.1 Actions & Capability Gating (Sections 4-5)

The root presence container `/syslog/actions` organizes three feature-gated output collectors:

- `console` (`console-action`): local console logging with selector filtering.
- `file` (`file-action`): `log-file` list keyed by `inet:uri` constrained to `file:.*` (RFC 8089), supporting `structured-data` (RFC 5424) and `file-rotation` (`number-of-files`, `max-file-size` in megabytes under `file-limit-size`; `rollover` and `retention` in minutes under `file-limit-duration`).
- `remote` (`remote-action`): named destinations with a mandatory `transport` choice between `udp` (default port `514`, RFC 5426) and `tls` (default port `6514`, RFC 5425, reusing `ietf-tls-client` from RFC 9645), plus `facility-override`, optional `source-interface` (`remote-source-interface`), and optional `signing` (`signed-messages`, RFC 5848) importing `ietf-crypto-types` (RFC 9640).

### 2.2 Selector & Severity Filtering Semantics

- `syslog-severity` enumerates RFC 5424 levels `0` (`emergency`) through `7` (`debug`), where a lower numeric value denotes higher severity, extended with `none` and `all`.
- `facility-list` is `ordered-by user`, pairing a `syslog-facility` identity (base `kern`..`local7`, extensible by vendors via `identity` inheritance per Appendix B.1) with a severity filter.
- Default severity matching is `equals-or-higher`; enabling `select-adv-compare` unlocks exact `equals` matching and explicit `action` identities (`log`, `block`, `stop`).
- Enabling `select-match` adds a POSIX 1003.2 regex `pattern-match` applied to `SYSLOG-MSG` (ANDed with `facility-list` when both are set).

## 3. Security & Operational Considerations (H905)

Section 8 calls out specific high-risk nodes requiring strict NACM (RFC 8341) access control:

- **ReDoS Prevention (`pattern-match`)**: Implementations MUST guard against catastrophic backtracking regular expressions that cause exponential CPU consumption on incoming log messages.
- **Key Isolation (`remote/destination/signing/cert-signer`)**: Implementations MUST NOT reuse a syslog signing private key for any other cryptographic purpose.
- **Reconnaissance Exposure (`remote/destination/transport` & `signing`)**: Read access exposes peer collector endpoints, open UDP/514 or TLS/6514 ports, and signing certificate metadata.

## 4. Relevance to `developing-today/code` (`pkgs/id`) (H906)

1. **Feature-Flagged Config Schemas**: Modeling optional runtime capabilities (console, rotating files, TLS relays, regex filters, signed logs) as explicit schema features avoids lowest-common-denominator config formats across `pkgs/id` CLI, mobile, and hosted-worker targets.
2. **ReDoS-Safe Log & Event Filtering**: Any user-configurable log or audit `pattern-match` filter in `pkgs/id` should use linear-time regex engines (such as Rust's `regex` crate) or strict complexity bounds to satisfy RFC 9742 Section 8's anti-ReDoS mandate.
3. **Dedicated Signing Keys for Audit Trails**: Enforcing strict key-purpose separation for signed audit/telemetry streams (mirroring `cert-signer` key isolation and RFC 9734 EKU scoping) limits blast radius if a logging host is compromised.

## 5. Verification Notes

This research supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm that the primary RFC URL resolves, module name `ietf-syslog`, namespace `urn:ietf:params:xml:ns:yang:ietf-syslog`, and default ports (`514`/`6514`) match RFC 9742 Sections 5-7, and the file introduces no broken links or non-ASCII characters.
