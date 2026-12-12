# Friend invitation ticket URI — #22017

oc-code-07 bounded implementation slice.

## Intent and design

`id world invite --share` already packages a bearer capability, exact world,
node identity, module hash, signed release identity and publisher; its optional
QR SVG carries the same text consumed by `id world join --invitation`.
Emit that existing versioned JSON envelope as `id://ticket/<base32>` using
RFC 4648 uppercase, unpadded base32. Continue reading legacy
`idworld:invite:v1:<base64url>` links without changing validation or release
verification. Keep the 16 KiB textual bound and reject malformed, noncanonical
base32, duplicate JSON fields and unsupported envelope versions before dialing.
The URI is a transport envelope, not a signature: the existing join path still
verifies the publisher's signed release, and the host validates the capability.

Verified when: the existing paste/QR roundtrip test requires the URI prefix;
property tests roundtrip arbitrary valid bearer strings and assert the canonical
alphabet; legacy links still decode; malformed URI payloads fail offline.

## Scope and remaining criteria

Checked on main: CLI world invite/share and join/invitation, one-use share default
(`crates/id-cli/src/commands/world.rs:91-132`), release pinning and QR generation
(`commands/world/invitation.rs`). Partial: packaged friend ticket criterion (a).
Unchecked: EndpointAddr hints, top-level share/join and Web/TUI action, browser
WASM preflight, offline queued-turn UX, NAT path badge/fail-closed diagnosis,
full ticket nonce revocation criterion and NAT lab E2E evidence. This PR does not
claim any of these or promise queued delivery when a host sleeps.

## References

- https://github.com/developing-today/code/issues/22017
- [Source design](../2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md)
- Dependency: `data-encoding = "2.11.1"`, already present transitively in
  Cargo.lock; promoted to a direct id-cli dependency for strict RFC 4648 encoding.
- Atlas public-surface (shareable ceiling), query_id
  `01a264e5-6791-7c91-9cbf-8bf68ecf3f01`: no disclosed results; 184 withheld.
