# Track D (D934-D936): YANG Data Model for Augmenting VPN Service and Network Models with Attachment Circuits (RFC 9836)

- **Batch**: `21513-b706` (`offset-producer-seat`)
- **Primary Source**: [RFC 9836](https://www.rfc-editor.org/info/rfc9836/) (_A YANG Data Model for Augmenting VPN Service and Network Models with Attachment Circuits_, Proposed Standard, September 2025, IETF OPSAWG; M. Boucadair, Ed., R. Roberts, S. Barguil, O. Gonzalez de Dios)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## D934: Core Contract and Augmentation Surface

RFC 9836 specifies the NMDA-compliant (RFC 8342) YANG 1.1 module **`ietf-ac-glue@2025-09-29`** (namespace `urn:ietf:params:xml:ns:yang:ietf-ac-glue`, prefix `ac-glue`), which binds pre-provisioned or concurrently provisioned Attachment Circuits (`ietf-ac-svc` per RFC 9834 and `ietf-ac-ntw` per RFC 9835) to four existing IETF VPN modules:

1. **L2SM (`ietf-l2vpn-svc`, RFC 8466)**: Augments `.../site/site-network-accesses` with `leaf-list ac-svc-ref` (unconditional) and `.../site-network-access` with single `leaf ac-svc-ref` gated by `if-feature "ac-glue"`.
2. **L3SM (`ietf-l3vpn-svc`, RFC 8299)**: Augments `.../site/site-network-accesses` with `leaf-list ac-svc-ref` (unconditional) and `.../site-network-access` with single `leaf ac-svc-ref` gated by `if-feature "ac-glue"`.
3. **L2NM (`ietf-l2vpn-ntw`, RFC 9291)**: Augments `.../vpn-node/vpn-network-accesses` with `leaf-list ac-svc-ref` and `list ac-ntw-ref` (keyed by `ac-ref`, carrying `node-ref` and `network-ref`), and augments `.../vpn-network-access` with single `leaf ac-svc-ref` and container `ac-ntw-ref` gated by `if-feature "ac-glue"`.
4. **L3NM (`ietf-l3vpn-ntw`, RFC 9182)**: Mirrors the L2NM augmentations for Layer 2 + Layer 3 AC bindings at both `vpn-network-accesses` and `vpn-network-access` levels.

## D935: Precedence, Groupings, and Provisioning Decoupling

- **Reusable Groupings**: Defines four compact groupings -- `single-ac-svc-ref`, `single-ac-svc-ntw-ref`, `ac-svc-ref`, and `ac-svc-ntw-ref` -- referencing `ac-svc:attachment-circuit-reference` and `ac-ntw:attachment-circuit-reference`.
- **Precedence Rule**: Whenever an AC is referenced inside a specific `site-network-access` or `vpn-network-access`, the referenced ACaaS / AC network information takes strict precedence over any overlapping attributes configured directly on that network access entry.
- **Two Binding Patterns**: Container-level `ac-svc-ref` / `ac-ntw-ref` lists allow referencing ACs outside individual network access entries (supporting workflows where ACs are created before or after VPN instances), while per-access references (gated by feature `ac-glue`) bind a specific VPWS/VPLS/L3VPN access directly to one AC.

## D936: Security, IANA, and Integration Notes

- **Security Sensitivities**: Unauthorized write/delete access to `ac-svc-ref` or `ac-ntw-ref` can sever active VPN bindings and trigger SLA violations; read access to `ac-svc-ref` can reveal which VPN instances belong to a given customer, whereas `ac-ntw-ref` is node-scoped and may multiplex peer CEs. Deployments must enforce NACM (RFC 8341) over mutually authenticated NETCONF/RESTCONF (SSH, TLS 1.3, or QUIC).
- **IANA Registrations**: Registered XML namespace `urn:ietf:params:xml:ns:yang:ietf-ac-glue` and YANG module `ietf-ac-glue` (prefix `ac-glue`, not IANA-maintained).

## Fleet Schedule & CI Cross-Reference

- Canonical schedule registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Surface 4 GitHub Actions cron workflows and Surface 7 Cloudflare Worker cron triggers audited cleanly at `380616c419ee`, zero drift).
- Scheduled repository checks covering living documentation and book builds: [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *` UTC, `workflow_dispatch`) and [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *` UTC, `workflow_dispatch`).
