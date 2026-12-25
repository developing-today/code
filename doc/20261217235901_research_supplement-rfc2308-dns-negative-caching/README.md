# RFC 2308: Negative Caching of DNS Queries (NXDOMAIN, NODATA, SOA MINIMUM, and Resolution Failure Bounds)

- **Batch**: `21513-b321` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E424`-`E426`)
- **Primary Source**: https://www.rfc-editor.org/rfc/rfc2308.html (M. Andrews, Standards Track, March 1998)
- **Related Update**: https://www.rfc-editor.org/info/rfc9520/ (RFC 9520, December 2023)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Negative Caching Requirement

RFC 2308 established that negative caching in DNS resolvers is no longer optional: if a resolver caches positive answers, it MUST also cache negative answers (Section 8) to reduce repeated upstream queries for nonexistent names and record types.

## 2. Negative Response Categories

| Category                  | Wire Indicators                                                                                           | Meaning                                                                                  |
| ------------------------- | --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| **NXDOMAIN** (Name Error) | `RCODE=3`, SOA record in Authority section                                                                | The queried domain name (or final CNAME chain target) does not exist for any record type |
| **NODATA** (No Data)      | `RCODE=0` (`NOERROR`), empty Answer section for requested type, SOA in Authority section (not a referral) | The domain name exists, but no resource records of the requested type exist at that name |
| **Resolution Failures**   | `SERVFAIL` (`RCODE=2`) or dead/unreachable authoritative servers                                          | Optional in RFC 2308 (Type 3); updated to mandatory caching by RFC 9520                  |

Note that `NODATA` is not a distinct DNS `RCODE`: resolvers infer it from a `NOERROR` response lacking records of the requested type after ruling out a delegation referral.

## 3. Determining the Negative Caching TTL

RFC 2308 redefined the SOA `MINIMUM` field (originally a default zone TTL in RFC 1035) to carry the negative caching TTL for the zone:

- Authoritative servers MUST include the zone's SOA record in the Authority section of `NXDOMAIN` and `NODATA` responses.
- Resolvers compute the negative caching TTL as `min(SOA RR TTL, SOA MINIMUM field)`.
- Operational implication: setting a large SOA `MINIMUM` (such as 86,400 seconds) causes clients querying a name before its record is published to continue seeing `NXDOMAIN` until the negative cache entry expires or is flushed.

## 4. Resolution Failure Caching Upper Bound

Consistent with RFC 2308 and reinforced by RFC 9520 (which made resolution-failure caching mandatory with a minimum of 1 second and recommended backoff), DNS resolution failures MUST NOT be cached for longer than **5 minutes** (300 seconds).

## 5. Verification Checklist (Static Audit)

- Confirm `NXDOMAIN` vs. `NODATA` distinction (`NODATA` is inferred from `NOERROR` + empty answer + SOA, not a separate `RCODE`).
- Confirm negative caching TTL equals `min(SOA RR TTL, SOA MINIMUM)`.
- Confirm 5-minute upper limit for resolution-failure negative caching and note RFC 9520 update.
