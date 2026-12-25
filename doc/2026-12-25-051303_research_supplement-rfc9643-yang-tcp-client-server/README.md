# Research Supplement: RFC 9643 -- YANG Groupings for TCP Clients and TCP Servers

- **Batch**: `21513-b664` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H877-H879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9643, *YANG Groupings for TCP Clients and TCP Servers* (Standards Track, October 2024) -- https://www.rfc-editor.org/info/rfc9643/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9643 defines three reusable YANG 1.1 grouping-only modules -- `ietf-tcp-common` (`tcpcmn`), `ietf-tcp-client` (`tcpc`), and `ietf-tcp-server` (`tcps`) -- that define no standalone protocol-accessible nodes and are imported by higher-layer SSH, TLS, HTTP, NETCONF, and RESTCONF configuration models.

Key configuration constraints specified in RFC 9643:

- **Presence-gated keepalives (`tcp-common-grouping`, Section 2.1.3.1)**: Wraps `idle-time`, `max-probes`, and `probe-interval` inside a YANG `presence` container (`keepalives`) so mandatory descendant parameters do not force keepalives to be enabled when the container is absent.
- **Congestion floor on keepalive probes**: Normatively requires that `probe-interval` MUST NOT be smaller than one second to avoid congestion, and SHOULD use significantly longer intervals.
- **Feature-gated client capabilities**: Uses YANG features (`local-binding-supported`, `tcp-client-keepalives`) so servers advertise whether local address/port binding and client keepalives are configurable, and reuses `password-grouping` from RFC 9640 for proxy authentication.
- **Mandatory server binding (`tcp-server-grouping`, Section 4.1.2.1)**: Requires `local-address` as an IPv4 address, IPv6 address, or explicit wildcard value, while noting that security considerations must be evaluated in the context of each importing module.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` transport listener configs, bridge HTTP/TCP servers, and keepalive tuning:

1. **Presence-gated optional sub-configs**: Using presence-gated `Option<KeepaliveConfig>` structs in Rust/TOML configs prevents default-value ambiguity while requiring all three keepalive fields once enabled.
2. **Minimum probe-interval guardrail**: Enforcing a hard `>= 1s` lower bound on TCP keepalive `probe_interval` in config validation directly prevents pathological probe storms on flaky mobile or relay links.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9643/ resolves and matches the October 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track adding `>= 1s` keepalive probe-interval validation bounds to `pkgs/id` TCP listener/client configs under `#21513`.
