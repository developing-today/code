# RFC 10057: A YANG Data Model for Traffic Engineering Tunnels, Label Switched Paths, and Interfaces

- **Source**: [RFC 10057](https://www.rfc-editor.org/info/rfc10057/) (DOI: `https://doi.org/10.17487/RFC10057`)
- **Status**: Proposed Standard (IETF TEAS Working Group, Routing Area)
- **Published**: November 2026
- **Authors**: T. Saad, R. Gandhi, X. Liu, V. P. Beeram, I. Bryskin
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Exclusions

RFC 10057 defines a protocol- and data-plane-independent YANG 1.1 data model for managing point-to-point (P2P) Traffic Engineering (TE) tunnels, Label Switched Paths (LSPs), and TE interfaces on network devices and TE controllers.

- **In Scope**: P2P TE tunnels (unidirectional and bidirectional), primary/secondary and reverse path computation/signaling attributes, protection and restoration controls, hierarchical TE tunnels (RFC 4206), device-level TE interface parameters, and operational LSP state.
- **Out of Scope**: Point-to-multipoint (P2MP) TE tunnels (RFC 4875) and Segment Routing (SR) Policies (RFC 9256), which are modeled in separate specifications.

## 2. Module Structure

RFC 10057 defines two YANG 1.1 modules, both dated `2026-11-18`, building on `ietf-te-types` (RFC 10056):

| Module           | XML Namespace                                | Prefix                                       | Deployment Target                                           |
| :--------------- | :------------------------------------------- | :------------------------------------------- | :---------------------------------------------------------- |
| `ietf-te`        | `urn:ietf:params:xml:ns:yang:ietf-te`        | `te`                                         | Device-independent (routers and centralized TE controllers) |
| `ietf-te-device` | `urn:ietf:params:xml:ns:yang:ietf-te-device` | `te-dev` (module) / `te-device` (IANA table) | Network device augmentations for interfaces and LSP timers  |

## 3. Core Model (`ietf-te`)

All operational and configuration state resides under the top-level `/te` container with a global `enable` switch:

1. **Global TE Templates (`/te/globals`)**:
   - `named-admin-groups`: maps symbolic names to classic 32-bit administrative groups (bits 0-31) or Extended Administrative Groups (EAG, bit positions >= 32 per RFC 7308).
   - `named-srlgs`: named Shared Risk Link Groups with optional penalty cost for soft-avoidance path computation.
   - `named-path-constraints`: reusable path constraint profiles including `route-object-exclude-always`, ordered `route-object-include-exclude` lists, and `path-in-segment` / `path-out-segment` label restrictions.
2. **TE Tunnels (`/te/tunnels/tunnel* [name]`)**:
   - Identification and classification: `alias`, `identifier`, `color` (aligned with RFC 9012 / RFC 9256), `encoding`, `switching-type`, `source` and `destination` Tunnel Termination Points (TTPs), and `bidirectional` flag.
   - Controller ownership: `controller` container carrying `protocol-origin` and `controller-entity-id` (RFC 8232).
   - Lifecycle and resilience: `reoptimize-timer`, `association-objects`, `protection` / `restoration` (including ITU-T G.808.1 `aps-signal-id`), and `hierarchy` (`dependency-tunnels` and `hierarchical-link` per RFC 4206).
   - Path containers: `primary-paths`, `primary-reverse-path`, `candidate-secondary-paths`, `secondary-paths`, and `secondary-reverse-paths`, plus computation controls `compute-only`, `lockdown`, and `k-requested-paths`.
   - Tunnel-scoped actions: `tunnel-action` and `protection-external-commands`.
3. **Operational LSP State (`/te/lsps/lsp* [tunnel-name lsp-id node]`)**:
   - Read-only state tracking `origin-type` (`ingress`, `egress`, `transit`), `lsp-resource-status`, `lsp-protection-role`, and `lsp-actual-route-information`.
4. **Top-Level RPCs**:
   - `tunnels-path-compute` for stateless or dry-run path computation requests.
   - `tunnels-actions` for batch operational actions across tunnels.

## 4. Device Augmentations (`ietf-te-device`)

`ietf-te-device` augments `ietf-te` with hardware- and router-specific controls:

- **TE Interfaces (`/te:te/interfaces`)**: references `ietf-interfaces` (RFC 8343) and adds `te-metric`, `admin-group-type`, `srlg-type`, `switching-capabilities`, IGP flooding thresholds (`delta` vs. `threshold-crossed` using `mirrored-up-down` or `separate-up-down`), and read-only `te-advertisements-state`.
- **Device Timers**: augments `/te:te/te:globals` and `/te:te/te:tunnels/te:tunnel` with `lsp-device-timers` (`lsp-install-interval`, `lsp-cleanup-interval`, `lsp-invalidation-interval`, plus per-tunnel `path-invalidation-action`).
- **Per-LSP Device Telemetry**: augments `/te:te/te:lsps/te:lsp` with `lsp-timers` (`uptime`, `time-to-install`, `time-to-destroy`), `downstream-info`, and `upstream-info`.
- **Link-State RPC**: defines `link-state-update` to trigger immediate IGP-TE link-state advertisement refreshes.

## 5. Notifications, Security, and Operational Requirements

- **Telemetry Subscriptions**: Event streaming relies on YANG Push and Subscribed Notifications (RFC 8639, RFC 8641) rather than bespoke legacy notification blocks.
- **NACM Sensitivity Boundaries**:
  - **Sensitive writable subtrees**: `/te/globals`, `/te/tunnels`, and `/te/interfaces` (unauthorized edits can reroute traffic, induce blackholes, or exhaust network capacity).
  - **Sensitive readable subtree**: `/te/lsps` (exposes active paths, roles, and actual route hops).
  - **Sensitive RPCs**: `/te/tunnels-actions` and `/te/tunnels-path-compute` (can trigger disruptive reoptimization, protection switchovers, or PCE compute exhaustion).
- **Prefix Discrepancy Note**: Implementations parsing module metadata should note that `ietf-te-device` declares prefix `te-dev` inside the YANG module while the IANA registration table lists `te-device`.

## 6. Verification Checklist for Consumers

- Confirm `named-admin-groups` bit handling supports both classic 0-31 bits and EAG bit positions >= 32 (RFC 7308).
- Verify `compute-only` and `lockdown` flags suppress data-plane installation and automatic reoptimization respectively.
- Enforce NACM rules restricting write access to `/te/globals`, `/te/tunnels`, `/te/interfaces` and execution of `/te/tunnels-actions` and `/te/tunnels-path-compute`.
