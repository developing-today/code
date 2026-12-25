# Research Supplement: RFC 9644 -- YANG Groupings for SSH Clients and SSH Servers

- **Batch**: `21513-b664` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I877-I879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9644, _YANG Groupings for SSH Clients and SSH Servers_ (Standards Track, October 2024) -- https://www.rfc-editor.org/info/rfc9644/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9644 defines reusable YANG 1.1 groupings for configuring SSH clients (`ietf-ssh-client`) and SSH servers (`ietf-ssh-server`), layered above `ietf-crypto-types` (RFC 9640), `ietf-truststore` (RFC 9641), `ietf-keystore` (RFC 9642), and `ietf-tcp-client`/`ietf-tcp-server` (RFC 9643).

Key schema and security-policy design points in RFC 9644:

- **Explicit client authentication feature flags (Section 3.1.1)**: Models `ietf-ssh-client` capabilities as distinct YANG features -- `ssh-client-keepalives`, `client-ident-password`, `client-ident-publickey`, `client-ident-hostbased`, and `client-ident-none` -- so implementations advertise exact supported identity methods.
- **Policy-driven algorithm restriction**: Provides explicit configuration groupings allowing SSH clients and servers to restrict allowed cryptographic algorithms to comply with organizational security policies.
- **Registry-generated IANA modules (Appendix A)**: Separates protocol groupings from four IANA-maintained SSH algorithm YANG modules, supplying a generator script in Appendix A rather than hardcoding static algorithm enumerations in the RFC body.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` remote shell/tunnel auth policies, capability advertisement, and cipher-suite governance:

1. **Feature-gated auth methods**: Separating password, publickey, hostbased, and none auth methods as explicit feature flags makes disabling weaker auth paths verifiable at schema/build time.
2. **Decoupled algorithm registries**: Generating allowed-algorithm lists from a maintained registry rather than hardcoding enums into core protocol modules eases deprecation of weak suites across `pkgs/id` nodes.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9644/ resolves and matches the October 2024 Standards Track specification.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track explicit auth-method feature gating and algorithm-allowlist policies for remote transport configs under `#21513`.
