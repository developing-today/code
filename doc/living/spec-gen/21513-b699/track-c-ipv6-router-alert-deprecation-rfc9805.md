# RFC 9805: Deprecation of the IPv6 Router Alert Option for New Protocols (C925-C927)

- **Primary Source**: [RFC 9805 -- Deprecation of the IPv6 Router Alert Option for New Protocols](https://www.rfc-editor.org/info/rfc9805/) (R. Bonica; 6MAN WG; June 2025; Proposed Standard; updates RFC 2711; DOI `https://doi.org/10.17487/RFC9805`)
- **Batch / Track**: `21513-b699` / Track C (`C925-C927`)
- **Related Issues**: Refs #21513, Refs #18437, Refs #20785

## 1. Normative Deprecation Rule

RFC 9805 updates RFC 2711 to formally deprecate the IPv6 Router Alert option (carried in the IPv6 Hop-by-Hop Options extension header, RFC 8200) for all new protocol designs:

- **New Protocols**: Protocols standardized in the future **MUST NOT** use the IPv6 Router Alert option.
- **Grandfathered Protocols**: Existing protocols listed in Appendix A **MAY** continue to use the IPv6 Router Alert option, including in future versions, referencing RFC 2711 for option details.

## 2. Operational and Security Drivers

- **Control-Plane DoS Exposure (RFC 6398)**: Because routers separate ASIC/NP forwarding planes from general-purpose control-plane CPUs, the Router Alert option lacks a universal discriminator between legitimate alerts and unwanted traffic, exposing control planes to flooding.
- **ACL Limitations (RFC 6192)**: Fixed-offset control-plane protection ACLs degrade in efficiency and operational simplicity when required to parse variable-length Hop-by-Hop Options chains.
- **Edge Filtering and RFC 9673**: Operators routinely ignore Router Alert or drop/rate-limit Hop-by-Hop packets at network edges; RFC 9673 aims to remove control-plane hop-by-hop processing.

## 3. Exhaustive Grandfathered Protocol List (Appendix A)

| Protocol                                | References                             | Application / Deployment Status                                                 |
| --------------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------- |
| Multicast Listener Discovery v2 (MLDv2) | RFC 9777                               | IPv6 Multicast (widespread deployment; future non-RA version out of scope)      |
| Multicast Router Discovery (MRD)        | RFC 4286                               | IPv6 Multicast (widespread deployment; future non-RA version out of scope)      |
| Pragmatic General Multicast (PGM)       | RFC 3208                               | IPv6 Multicast (experimental; no known IPv6 implementations)                    |
| MPLS Ping                               | RFC 7506, RFC 8029, RFC 9570           | MPLS OAM (Router Alert usage already deprecated; no known IPv6 implementations) |
| RSVP (IPv4 and IPv6)                    | RFC 3175, RFC 5946, RFC 6016, RFC 6401 | Intserv (RFC 1633) and MPLS (RFC 3031) (limited deployment)                     |
| Next Steps in Signaling (NSIS)          | RFC 5979, RFC 5971, RFC 4080           | NSIS (experimental; not widely deployed)                                        |

## 4. IANA Registry Updates

- **Destination Options and Hop-by-Hop Options Registry**: IPv6 Router Alert option marked `"DEPRECATED for New Protocols"` with RFC 9805 added as reference.
- **IPv6 Router Alert Option Values Registry**: Closed for new allocations (RFC 9805 referenced); all experimental codepoints changed to `"Reserved"` and are no longer available for experimentation.

## 5. Verification Checklist (Producer Static Audit)

- Confirm no newly authored IPv6 protocol parser/emitter emits the Hop-by-Hop Router Alert option.
- Restrict legacy Router Alert acceptance strictly to the Appendix A allowlist (primarily MLDv2 and MRD in production deployments).
- Reject experimental IPv6 Router Alert Option Values now marked `Reserved` by IANA.

## Fleet Schedule & CI Cross-Reference

- Canonical schedule registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (re-audited statically at `70c9a1b9d419` in `20270102-1929z`: Surface 6 `L943–L1014` `17/17` rows / `14/14` literal repo paths verified; Surface 4 `L801–L922` matches `107/107` top-level `on.schedule` workflows across `202` `.github/workflows/*.yml` files, with `.github/workflows/id-mark-assets.yml` at `L920` and `.github/workflows/tofu-cloudflare.yml` at `L921`; `compiled_by_producer: false`).
- Scheduled repository checks covering living documentation and book builds: [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *` UTC, `workflow_dispatch`) and [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main` on scoped paths, cron `17 7 * * *` UTC, `workflow_dispatch`).
