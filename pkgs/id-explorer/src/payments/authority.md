# Payments authority (#32537)

`paymentAuthority(request, env)` is a stateless Worker handler for the
[per-currency ledger](README.md). Its default export exposes the same
`fetch` method. It has no live route, provisioned unit or production token.
Only the host has the ledger binding. Verification is available without
a token within this handler. All responses prohibit caching.

## Caller access

Use `Authorization: Bearer idp_<64 lowercase hex digits>`. The host resolves
the SHA-256 digest of the full token against its private `PAYMENT_CALLERS`
binding. The `paymentTokenHash` helper implements that digest. Publisher
tokens and session cookies confer no payment access. Never put a caller
token in a URL or a log.

Each trusted entry has `unit`, `account` (signer public key), `role`,
`expires` (exclusive Unix milliseconds), explicit `revoked: false` and
`scopes`. The Worker checks these inputs on every request. Caller records
are trusted host inputs pending the currency library and registry. No
request attribute can select another account.

- An `admin` must be the configured operator with an active
  `operator_capability`. A separately provisioned admin matching the
  configured issuer can only submit direct issuance operations, and
  only if its `capability_id` matches the unit's explicit, active
  `issuance_capability`. A separate issuer reads through the library.
- A `library` caller's token references its signed Meadowcap `chain`
  in that entry. The root signer is the account itself. The leaf must be
  the unit's pinned `library` key. Every link signs its `grant` with
  domain `grant`. Use the existing payment chain format with path
  `["payments"]`, the permitted access scopes as `kinds` and no spending
  fields. The verifier walks the whole chain for issuer, unit, key status,
  revocation, signature, path, kinds, expiry and delegation depth.
  Spending requires its own authorization on the signed operation.
- All other access fails closed. A missing binding or key never falls
  back to an anonymous principal.

## Requests

Paths are relative to `/payments/<unit>/`. A POST needs an
`application/json` body of at most 120 KiB. All mutations share one
account-scoped idempotency key space. An identical, authenticated retry
returns its prior result. A failed signature cannot consume a fresh key.

| Method and path               | Scope     | Result                                                                                      |
| ----------------------------- | --------- | ------------------------------------------------------------------------------------------- |
| GET account                   | account   | Caller balance, held balance and current freeze reference                                   |
| GET statement                 | statement | Owner's transactions with their legs, counterparty public IDs and posting details           |
| GET hold/&lt;id&gt;           | hold-read | Hold terms for the owner or beneficiary                                                     |
| GET verify/&lt;encoded ID&gt; | public    | Signed settled output record, digest, receipt policy, signatures, contestations and rulings |
| POST submit                   | submit    | Proposal, authorization and settlement in one serialized ledger call                        |
| POST after                    | after     | Result acknowledgment event                                                                 |
| POST contest                  | contest   | Affected party's signed contestation                                                        |
| POST appeal                   | appeal    | Operator's signed decision on a specific contestation                                       |

The statement accepts `after` (initially 0) and `limit` (1–100, default 25).
Continue with `next` until it is null. Authentication failures cannot create
statement entries by naming another user. Authenticated failures are
visible to the caller. Use `encodeURIComponent(tx_id)` for verification.
Verification omits private intent contents, including hold conditions.

Submit the LedgerCore proposal unchanged. A failed authorization returns
the ledger's signed `failed` result with its reason. Successful authorization
settles in the same serialized operation. A freeze, reversal or revocation
must carry a direct operator actor, its `admin_id` and `capability_id`.
Freeze and reversal require a rationale class. Revocation permits one.
The unit must explicitly enable `revocation: "operator"`. A revocation
from a frozen account must link its exact prior `freeze_id`. Existing
holds can drain. Insufficient recoverable proceeds on a reversal create
a signed obligation with no fabricated postings.

## Result evidence

A proof has `{record,signature}`. Use the action name as the signing
domain. Every record binds `unit`, `account`, `tx_id`, `digest`,
`idempotency_key` and `valid_until`. The digest is
`commitment("outputs", verification.record)`, excluding projected links.
The ledger verifies the account's signature and the digest against the
actual settled transaction before appending a signed journal entry.

- Class A signatures are voluntary acknowledgments after settlement.
  Unsigned receipts become absent at the signed deadline. The unit's
  `receipt_ms` determines that deadline, defaulting to 24 hours. Late
  signatures append evidence marked late. Settlement never waits.
- Class B escrow holds additionally require the `next_intent` commitment
  on the confirming signature. The authority stores the exact evidence.
  Order and phase authorization belong to #32540 and #32569.
- Class C unilateral instruments expect no counter-signature. A party
  can sign a contestation with a `rationale` class on any settled result.

An appeal decision adds `contest_id` (the contest event hash), `admin_id`,
`capability_id`, `rationale` and `decision` (`upheld` or `denied`).
Upholding the affected party's appeal lifts only the exact matching
active freeze. Monetary remedies require a separate signed operation.
Journal links, idempotency records and any thaw commit atomically.
The same hourly checkpoint schedule covers all evidence.

Run `node --test test/payments*.test.mjs` from `pkgs/id-explorer`
on Fleet or CI with Worker dependencies installed.
