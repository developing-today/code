# Research Supplement: RFC 9471 -- DNS Glue Requirements in Referral Responses (E502-E504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b379` / `E502-E504` (Track E)
- **Primary Sources**:
  - M. Andrews, S. Huque, P. Wouters, and D. Wessels, _DNS Glue Requirements in Referral Responses_, RFC 9471 (Proposed Standard, September 2023; Updates RFC 1034): https://www.rfc-editor.org/info/rfc9471/
  - IETF Datatracker History (`rfc9471`): https://datatracker.ietf.org/doc/rfc9471/history/
  - IETF Datatracker (`draft-ietf-dnsop-glue-is-not-optional`): https://datatracker.ietf.org/doc/html/draft-ietf-dnsop-glue-is-not-optional

## 1. Classification of Glue Records

RFC 9471 updates RFC 1034 to clarify authoritative server obligations when emitting referral responses containing `NS` records in the Authority section:

- **In-Domain Name Server Glue**: Address records (`A`/`AAAA`) for name servers whose names are at or below the delegated child zone apex. Without this glue, an iterative resolver faces a direct bootstrap dependency and cannot locate the child zone.
- **Sibling Domain Name Server Glue**: Address records for name servers outside the delegated child domain but still inside the parent zone's bailiwick (another delegation under the same parent). A single name server name can be in-domain for one referral response and in a sibling domain for another.

## 2. Normative Inclusion and `TC=1` Truncation Rules

RFC 9471 tightens referral construction around transport-agnostic message size constraints:

- **Mandatory In-Domain Glue**: An authoritative server MUST include all available glue records for in-domain name servers in the Additional section of a referral response.
- **Truncation Signaling (`TC=1`)**: If message size constraints prevent all glue records for in-domain name servers from fitting in the response, the server MUST set the `TC` (Truncated) flag so the iterative client knows the referral is incomplete and can retry over a larger transport (such as TCP).
- **Optional Sibling Glue and Cyclic Dependencies**: Sibling domain glue is optional (omitting sibling glue due to size limits does not by itself require setting `TC=1`), though Section 2.3 highlights that mutually referencing sibling name servers can create cyclic dependencies where missing sibling glue stalls resolution.

## 3. Architecture and Verification Notes

- Authoritative DNS server tests should assert that dropping even one in-domain `A` or `AAAA` glue RR under a tight EDNS0/UDP payload cap triggers `TC=1`, while omitting out-of-domain sibling glue does not falsely force truncation when all in-domain glue fits.
- Zone operators delegating critical domains should avoid cyclic sibling `NS` graphs across peer zones so resolvers do not depend on optional sibling glue to break resolution deadlocks.
  - M. Andrews, S. Huque, P. Wouters, and D. Wessels, _DNS Glue Requirements in Referral Responses_, RFC 9471 (Proposed Standard, September 2023; Updates RFC 1034): https://www.rfc-editor.org/info/rfc9471/
