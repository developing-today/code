# Named namespace claims

The account catalog applies #32490 to an enrolled ID. The first eligible
claimant of a free normalized spelling gets the claim. The server preserves
the display string and computes the normalized uniqueness key and confusable
skeleton with its pinned Unicode normalizer. A claimant supplies a raw
spelling. The catalog owns identity, verification and classification
evidence. This internal interface does not expose a public claim endpoint.

## Decision and registration

The registry checks eligibility while serializing claims for the same
normalized key. It checks again at commit after the asynchronous receipt
signature. The durable uniqueness constraint arbitrates insertion. A
policy result by itself cannot allocate, transfer or replace a namespace.

The trusted account service supplies `evidence(actor, normalized, skeleton)`
synchronously. Its snapshot has these fields.

| Fields                      | Required meaning                                                              |
| --------------------------- | ----------------------------------------------------------------------------- |
| `actor`, `owner`            | Both equal the authenticated, enrolled public account ID.                     |
| `normalized`, `skeleton`    | The exact entity key and visual comparison key being evaluated.               |
| `standing`                  | Explicitly `good`.                                                            |
| `issued`, `expires`         | Integer milliseconds since epoch. Issuance is inclusive and expiry exclusive. |
| `classification`, `ceiling` | Trusted #30923 stamp and #31062 reader ceiling.                               |
| `minAgeMs`, `minActivity`   | Explicit integer thresholds. Age may be zero. Activity must be at least one.  |
| `gate`                      | One of `standard`, `verified`, `reserved`, `auction` or `blocked`.            |
| `verification`              | Null or the service's verified evidence described below.                      |

Missing, expired, future or mismatched evidence cannot authorize a claim.
An account service must establish facts and verify the referenced proof
before returning its snapshot. Do not deserialize this interface from an
HTTP request. Only the verified graph reference enters the decision.
Activity counts come from committed, deduplicated events. A different
spelling with the same skeleton is established only when **both** its
age and activity meet the supplied thresholds.

This check covers both named claims and primary public-ID namespaces.
The first trusted activity event for a primary indexes the normalized
public ID's skeleton using the same Unicode release as named claims.
Age comes from the immutable primary assignment receipt, including
for backfilled accounts. The activity source and index are committed
together in the private account catalog. A source graph ID counts once
per namespace. Distinct roots with a common skeleton never pool their
activity. A dormant primary cannot qualify through age alone. The claim
transaction receives only a collision boolean. No account inventory or
activity list is published.

- A standard claim requires good standing. Per-account quotas are off
  under Drew's December 26 ruling. The policy accepts no quota setting.
- A protected identity or established skeleton collision requires matching
  verification. A proof binds `actor`, `normalized` and `skeleton` to a
  graph ID in `reference`. Its `kind` is `organization`, `project` or
  `public-identity`. Its own `issued` and `expires` must cover the decision
  time. A valid proof produces a verified claim.
- The operator can place an auction hold or verification gate on a specific
  entity. An auction hold cannot be bypassed by supplying proof. This
  policy runs no auction and assigns no payment rights.
- `RESERVED_NAMESPACES` and `reservedNamespace` in
  `src/namespace-policy.mjs` are shared with #32496. The list covers
  system and infrastructure names, server identities and `qotd`. Public
  ID spellings and stable graph IDs are protected separately by shape.
  Verification cannot grant a user a reserved namespace. Operator
  canonical bindings and their signed history belong to #32496.

## Classification

The #32434 §0 ladder, in increasing order, is public, internal, private,
sensitive. A read requires a ceiling at least as high as the record's
classification. The #32434 issue body under **Classification position for
namespaces**, Drew's choice (9), explicitly caps user namespaces at
private. A sensitive reader ceiling therefore permits an otherwise
authorized private read but never enables a sensitive user namespace.
Unlisted is a discovery choice for public material. It confers no
confidentiality and is not a fifth classification level. The permanent
public-ID primary is assigned separately under #32488.

## Abuse reports before verification

An abusive name or content may be reported for takedown even before
there is a verification regime. The operator handles requests manually
until the separate takedown mechanisms apply. Eligibility checks do not
displace that right.

Under #32490 G1 and #32532, the operator view identifies the accuser
prominently. The public log omits the accuser by default. Policy is to
leave the option to publish that identity unused. The banned party's
username is shown by default. The operator decides per case whether
to anonymize it on request or by operator judgment and records that
decision. This policy module creates no public reports or transparency
log entries.
