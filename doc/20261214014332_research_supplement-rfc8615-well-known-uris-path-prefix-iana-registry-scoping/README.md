# Research Supplement: RFC 8615 -- Well-Known Uniform Resource Identifiers (`/.well-known/`)

- **Batch**: `21513-b136` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E178`-`E180`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the `/.well-known/` URI path-prefix reservation, IANA registration requirements, URI-scheme scope, and Section 4 security considerations from [RFC 8615: Well-Known Uniform Resource Identifiers (URIs)](https://www.rfc-editor.org/info/rfc8615/) and its [IETF Datatracker History](https://datatracker.ietf.org/doc/rfc8615/history/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Root-Only Path Prefix & Standards Updates

- **Origin-Rooted Metadata Sandbox**: RFC 8615 (May 2019, M. Nottingham; obsoleting RFC 5785) defines the `/.well-known/` path prefix as a sandbox for discovering site-wide metadata about an origin (RFC 6454) while minimizing collisions with pre-existing application paths.
- **Strictly Rooted at Top of Path Hierarchy**: Well-known URIs exist **only** at the root of the path hierarchy. `/.well-known/example` is a well-known URI, whereas `/foo/.well-known/example` is **not** a well-known URI under RFC 8615.
- **Protocol Updates**: RFC 8615 updates RFC 7230 to reserve `/.well-known/` in HTTP/HTTPS URI schemes and updates RFC 7595 so the IANA URI Schemes registry tracks which schemes support well-known URIs.

### 2.2 IANA Well-Known URIs Registry & Security Considerations (Section 4)

- **Registration Lifecycle**: New suffixes following `/.well-known/` (e.g., `oauth-authorization-server`, `security.txt`, `coap-eap`) are registered in the IANA **Well-Known URIs** registry (`https://www.iana.org/assignments/well-known-uris/`) with a specification reference and a status of either **`permanent`** or **`provisional`**.
- **Security Boundaries (Section 4)**:
  - **Protecting Well-Known Resources (4.1)**: Site administrators must ensure unprivileged users or tenants sharing an origin cannot upload or overwrite resources under `/.well-known/`, because clients treat those documents as authoritative for the entire origin.
  - **Interaction with Web Browsing (4.2)**: Serving arbitrary or user-influenced content under `/.well-known/` with active browser media types can introduce same-origin scripting hazards.
  - **Scoping Applications (4.3) & Hidden Capabilities (4.4)**: Specifications must bound the authority granted by a well-known resource to the intended origin/protocol and avoid exposing sensitive internal topology or hidden administrative capabilities at unauthenticated discovery paths.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                               | Guardrail                                                                                                                                                  |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Multi-tenant privilege escalation over origin metadata | Allowing user-controlled routes or static uploads to claim `/.well-known/*` on a shared hostname         | Reserve `/.well-known/` at the edge router/reverse proxy and restrict writes strictly to platform-controlled metadata handlers                             |
| Misplaced subpath well-known lookups                   | Mounting a discovery document at `/tenant/.well-known/foo` while expecting RFC 8615 well-known semantics | Root well-known URIs at `/.well-known/<suffix>` (with any path-based tenant component placed _after_ the suffix when the protocol permits, as in RFC 8414) |
| Ad-hoc unregistered suffix collisions                  | Inventing private `/.well-known/<name>` paths without checking the IANA registry                         | Check the IANA Well-Known URIs registry before deploying new suffixes and register public protocol suffixes (`provisional` or `permanent`)                 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8615: Well-Known Uniform Resource Identifiers (URIs) -- RFC Editor](https://www.rfc-editor.org/info/rfc8615/)
- [RFC 8615 History -- IETF Datatracker](https://datatracker.ietf.org/doc/rfc8615/history/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Multi-tenant privilege escalation over origin metadata | Allowing user-controlled routes or static uploads to claim `/.well-known/*` on a shared hostname | Reserve `/.well-known/` at the edge router/reverse proxy and restrict writes strictly to platform-controlled metadata handlers |
  | Misplaced subpath well-known lookups | Mounting a discovery document at `/tenant/.well-known/foo` while expecting RFC 8615 well-known semantics | Root well-known URIs at `/.well-known/<suffix>` (with any path-based tenant component placed _after_ the suffix when the protocol permits, as in RFC 8414) |
  | Ad-hoc unregistered suffix collisions | Inventing private `/.well-known/<name>` paths without checking the IANA registry | Check the IANA Well-Known URIs registry before deploying new suffixes and register public protocol suffixes (`provisional` or `permanent`) |
