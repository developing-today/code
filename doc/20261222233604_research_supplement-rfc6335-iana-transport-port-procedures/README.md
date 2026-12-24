# Research Supplement: RFC 6335 (BCP 165) -- IANA Service Name and Transport Protocol Port Number Registry

- Batch: `21513-b558` (Track B, items `B742-B744`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - IETF RFC 6335 / BCP 165 (Best Current Practice, August 2011, M. Cotton, L. Eggert, J. Touch, M. Westerlund, S. Cheshire): `https://www.rfc-editor.org/info/rfc6335/`
  - BCP 165 Subseries Index: `https://www.rfc-editor.org/info/bcp165/`
  - IANA Service Name and Transport Protocol Port Number Registry: `https://www.iana.org/assignments/service-names-port-numbers?&page=136`

## 1. Scope and Unification of Transport Registries

RFC 6335 (part of BCP 165) defines the IANA procedures governing the unified **Service Name and Transport Protocol Port Number Registry** across four transport protocols: **TCP**, **UDP**, **SCTP** (`RFC 4960`), and **DCCP** (`RFC 4340`, `RFC 5595`). It also updates DNS SRV (`RFC 2782`) usage by clarifying how canonical service names are registered and discovered (for example, advertising only canonical `"http"` in SRV records rather than historic aliases like `"www"`).

## 2. Port Number Ranges and Allocation Policies (Section 8.1.2)

RFC 6335 divides the 16-bit transport port space into three ranges with distinct IANA allocation policies:

| Range                                  | Port Numbers      | Assignment Policy                                          |
| -------------------------------------- | ----------------- | ---------------------------------------------------------- |
| **System Ports** (formerly Well-Known) | `0` - `1023`      | IETF Review or IESG Approval                               |
| **User Ports** (formerly Registered)   | `1024` - `49151`  | IETF Review, IESG Approval, or Expert Review               |
| **Dynamic and/or Private Ports**       | `49152` - `65535` | Not assigned by IANA (available for ephemeral/private use) |

Service-name-only registrations (without requesting a dedicated port number, e.g., for DNS-SD/SRV discovery) follow a lightweight **First Come First Served** (`RFC 5226`) policy, while still requiring the applicant to declare the underlying transport protocol(s).

## 3. Mandatory Registration Metadata and Lifecycle

Every assignment request under Section 8.1 must supply:

- **Transport Protocol**: One or more of TCP, UDP, SCTP, or DCCP.
- **Assignee** and **Contact**: Name and email of the rights holder (Assignee takes precedence over Contact in any conflict).
- **Description** and **Reference**: Concise service summary and protocol specification explicitly noting any IP-layer broadcast, multicast, or anycast usage.
- **Optional Operational Fields**: `Known Unauthorized Uses` (squatting/conflicts recorded by IANA) and `Assignment Notes`.

Lifecycle transitions include **De-assignment** (Section 8.2) and IANA-initiated **Revocation** (Section 8.4), both of which mark retired ports or service names as `Reserved` with historical notes rather than immediately recycling them into active use.

## 4. Engineering Relevance for `developing-today/code`

- **Service Discovery and Internal Ports**: Services in `fleet`, `super`, and `id` should allocate ad-hoc or ephemeral cluster/dev ports strictly inside the Dynamic/Private range (`49152-65535`) or via dynamic port binding (`:0`) plus DNS SRV/service discovery, avoiding collisions with IANA System (`0-1023`) and User (`1024-49151`) assignments.
