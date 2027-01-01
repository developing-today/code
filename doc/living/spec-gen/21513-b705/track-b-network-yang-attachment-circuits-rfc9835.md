# Track B Living Spec: Network YANG Data Model for Attachment Circuits (RFC 9835)

- Batch: `21513-b705`
- Cells: `B934`, `B935`, `B936`
- Primary Source: RFC 9835, _A Network YANG Data Model for Attachment Circuits_ (Proposed Standard, September 2025, IETF OPSAWG; M. Boucadair, Ed., R. Roberts, O. Gonzalez de Dios, S. Barguil, B. Wu; https://www.rfc-editor.org/info/rfc9835/)
- Related Standards: RFC 7950 (YANG 1.1), RFC 8341 (NACM), RFC 8342 (NMDA), RFC 8345 (`ietf-network`), RFC 9067 (`ietf-routing-policy`), RFC 9181, RFC 9182 (L3NM), RFC 9291 (L2NM), RFC 9408 (`ietf-sap-ntw`), RFC 9568 (VRRPv3), RFC 9833 (`ietf-ac-common`), RFC 9834 (`ietf-ac-svc`), RFC 9836 (`ietf-ac-glue`)

## Module Registration & Augmentations

RFC 9835 defines the NMDA-compliant YANG 1.1 network module **`ietf-ac-ntw`** (`revision 2025-09-29`, prefix `ac-ntw`, XML namespace `urn:ietf:params:xml:ns:yang:ietf-ac-ntw`) for provisioning the Provider Edge (PE) side of Attachment Circuits across UNI and NNI deployments. It defines three augmentations:

1. **`/nw:networks/nw:network`**: adds `specific-provisioning-profiles` (using `ac-common:ac-profile-cfg` with `nacm:default-deny-write`) and reusable network-wide `ac-profile* [name]` (factorizing routing protocols and BFD OAM; node-level overrides take precedence).
2. **`/nw:networks/nw:network/nw:node`** (guarded by `when '../nw:network-types/sap:sap-network'`): adds node-scoped `ac* [name]` carrying `svc-ref` (correlating with `ietf-ac-svc`), `profile*`, `parent-ref` / read-only `child-ref`, `peer-sap-id*`, `redundancy-group`, `service-status`, and full L2/L3/routing/OAM/security/service subtrees.
3. **`/nw:networks/nw:network/nw:node/sap:service/sap:sap`** (guarded by `sap-network`): adds `ac* [ac-ref]` binding SAPs to terminated ACs.

## Key Provisioning Semantics & Invariants

- **Parent/Child AC Hierarchy**: A Parent AC may list multiple peer SAPs (e.g., multipoint CEs) while Child ACs inherit parent properties via `parent-ref` and narrow `peer-sap-id`. Deleting a Parent AC MUST delete all of its Child ACs.
- **L2 Connection (`{ac-common:layer2-ac}`)**: Supports `dot1q` (pop/push/translate 1-2 tags), `priority-tagged`, and `qinq` (pop `1|2`, push, translate `1|2`), symmetric PE-CE reverse tag operations by default, `l2-tunnel-service` or `l2vpn-id` (IRB), `l2-termination-point`, `local-bridge-reference`, `bearer-reference` (`{server-assigned-reference}`), and `lag-interface`.
- **L3 Connection (`{ac-common:layer3-ac}`)**: Dual-stack `ipv4` and `ipv6` containers supporting `l3-termination-point`, provider DHCP server/relay, DHCP relay, SLAAC prefix derivation from `local-address` + `prefix-length`, and static addresses with per-address `failure-detection-profile-ref`.
- **Routing Protocols**: Supports multiple keyed `routing-protocol* [id]` instances covering `static` (with per-prefix BFD and `preference`), `bgp` (peer-groups + neighbors, `apply-policy`, `role`, `as-override`, `allow-own-as`, `site-of-origin`, `bgp-max-prefix`, `bgp-timers`, BFD, TCP-AO/MD5/explicit auth), `ospf` (including `sham-links`, `max-lsa`, `passive`, auth trailers), `isis`, `rip` (v2/RIPng timers), and `vrrp` (VRRPv3, `vrrp-group` `1..255`, `priority` `1..254`, no auth per RFC 9568 Section 9).
- **OAM, Security & Service**: Per-session `oam/bfd` (`dest-addr`, `source-address`, intervals in microseconds, `local-multiplier` `1..255`, `holdtime` in ms, `meticulous` auth), `security/encryption` (`layer2`/`layer3`, provider profile or `customer-key-chain`), and `service` (`mtu`, inbound `svc-pe-to-ce-bandwidth`, outbound `svc-ce-to-pe-bandwidth`, `qos-profiles`, `acl-profiles`).

## Security & Conformance Targets

- High-sensitivity writable nodes (`specific-provisioning-profiles`, `ac`) and readable nodes (`peer-sap-id`, `l2/ip-connection`, `keying-material`, `customer-key-chain`) MUST be protected by mutual-auth NETCONF/RESTCONF and NACM rules.
- Cross-module `leafref` pointers (`require-instance false` in reference groupings) enable independent lifecycle ordering across SAP, service AC, and network AC datastores.

## Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Surface 1 Muse cron L298–L451 verified 3/3 in-repo script pointers present; Surface 4 GitHub Actions schedules L732–L841 audited at `9844a8a7c7f3`: 95/96 scheduled `.github/workflows/*.yml` files match with 0 cron mismatches, with [`.github/workflows/id-mark-assets.yml`](../../../../.github/workflows/id-mark-assets.yml) `17 7 * * *` unregistered while the registry is locked).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`) and [`.github/workflows/code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, cron `17 7 * * *`, `workflow_dispatch`).
