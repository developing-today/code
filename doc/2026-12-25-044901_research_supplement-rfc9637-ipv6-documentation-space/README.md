# Research Supplement: RFC 9637 -- Expanding the IPv6 Documentation Space

- **Batch**: `21513-b663` (`code-producer-seat`)
- **Track / Cells**: Track B (`B877-B879`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9637, *Expanding the IPv6 Documentation Space* (Informational, August 2024) -- https://www.rfc-editor.org/info/rfc9637/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9637 (authored by G. Huston and N. Buraglio in the IETF IPv6 Operations (V6OPS) Working Group) reserves an additional `/20` IPv6 prefix (`3fff::/20`) from the Global Unicast Address pool (RFC 4291) for documentation and configuration examples, complementing the original `2001:db8::/32` reservation from RFC 3849.

Key rationale and operational requirements documented in RFC 9637:

- **Realistic allocation sizing**: Regional Internet Registry (RIR) allocation data from August 2023 showed 25.9% of 62,770 recorded IPv6 unicast allocations and assignments exceeded `/32` (with `/29` accounting for 24.8%). Reserving a `/20` allows documentation and examples to represent large multi-site or ISP topologies without colliding with live or future production allocations.
- **Strict non-production filtering (Sections 4-5)**: Documentation prefixes MUST NOT be used for actual traffic, MUST NOT be globally advertised, and SHOULD NOT be used internally for routed production traffic. They are classified as bogon prefixes and packets sourcing from or destined to `3fff::/20` should be dropped over the public Internet.
- **IANA Special-Purpose Address Registry attributes (Section 6)**: `3fff::/20` is registered with `Source: False`, `Destination: False`, `Forwardable: False`, `Globally Reachable: False`, and `Reserved-by-Protocol: False` (allocation date `2024-07`).

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` peer address validation, bogon filtering, and multi-region documentation/test fixtures:

1. **Bogon and martian filter updates**: Any IPv6 global-reachability check or SSRF/peer-address admission filter in `pkgs/id` (e.g., `id-sync` or relay address validators) should treat `3fff::/20` alongside `2001:db8::/32` as non-routable documentation space.
2. **Large-topology test corpora**: Documentation and integration test fixtures modeling multi-site federated `pkgs/id` deployments can safely draw `/29`-to-`/48` slices from `3fff::/20` without risking accidental overlap with real user or ISP prefixes.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9637/ resolves and matches the August 2024 V6OPS RFC.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track auditing IPv6 bogon/documentation prefix tables for `3fff::/20` coverage under `#21513`.
