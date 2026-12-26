# RFC 9594: Key Provisioning for Group Communication Using ACE

## Primary Source

- **Standard**: IETF RFC 9594 (Proposed Standard, Security Area, September 2024)
- **Author**: F. Palombini
- **Canonical Reference**: https://www.rfc-editor.org/rfc/rfc9594.html
- **Related Specifications**: RFC 9200 (ACE Framework for Authentication and Authorization), RFC 8613 (OSCORE), RFC 6749 (OAuth 2.0)

## Scope and Purpose

RFC 9594 defines a message format and RESTful key-provisioning workflow based on the Authentication and Authorization for Constrained Environments (ACE) framework (RFC 9200). It enables constrained IoT and RESTful devices to obtain keying material and group membership parameters needed to participate in secure group communication.

## Architecture and Roles

- **Authorization Server (AS)**: Authenticates requesting clients, enforces group-access policies, and issues OAuth 2.0 proof-of-possession (PoP) access tokens scoped to specific groups and roles.
- **Key Distribution Center (KDC)**: Acts as an ACE Resource Server that verifies client access tokens, manages group keying material, and exposes standardized join and key-management endpoints.
- **Client (Group Member)**: Obtains an access token from the AS, establishes a secure channel (such as OSCORE) with the KDC, and requests admission and keying material for a target group.

## Provisioning Workflow

1. **Authorization and Token Issuance**: The Client requests an access token from the AS specifying the target group identifier and desired roles in the `scope` parameter.
2. **Token Posting and Secure Channel**: The Client posts the access token to the KDC's authorization-info endpoint and establishes a PoP-bound secure channel (for example, using OSCORE or DTLS) to authenticate subsequent exchanges.
3. **Join Request and Key Retrieval**: The Client sends a CoAP/HTTP `POST` join request to the KDC's group-membership resource, optionally supplying its public key or authentication credential.
4. **Group Keying Material Delivery**: The KDC validates permissions and responds with the group keying material, key version/epoch metadata, group policies, and member identifiers.
5. **Rekeying and Departure**: Supports ongoing key rotation (rekeying) upon membership changes and explicit leave/eviction flows to preserve forward and backward secrecy.

## Security Considerations

- **Delegated Authorization**: Constrained KDCs offload complex policy evaluation to the AS while relying on cryptographic proof-of-possession bound to OAuth 2.0 access tokens.
- **Communication Security**: All join requests and key distribution responses MUST be protected for confidentiality, integrity, and replay resistance (e.g., via OSCORE).
- **Least Privilege**: Role-scoped tokens allow separating group senders, listeners, and administrators within the same group communication domain.
