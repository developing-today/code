# ACME Client State-Machine Test: Replay-Nonce, POST-as-GET, and Challenge Validation (RFC 8555)

Test record for any ACME client this fleet operates: the client's
state machine is where certificate issuance fails in production —
a stale nonce retried forever, a POST-as-GET framed with a payload,
a challenge polled past its expiry. RFC 8555 defines the transitions
exactly; this record turns them into a scripted test against a local
test CA (a stub server implementing the server's half of each
exchange, so the client's behaviour is the only variable).

Filed for developing-today/code#25234 (batch 21513-b127, Track E
follow-up; refs #21513, #18437, #20785). Source supplement:
research-supplement-rfc8555-acme-replay-nonce-post-as-get-challenges-21513-b127-v1.

## 1. Scope and method

In scope: the ACME client library and every in-repo caller that
drives it (issuance, renewal, revocation paths). The stub CA scripts
each scenario below by pre-programming its responses (nonce values,
error documents, challenge states, Retry-After headers); the test
asserts the client's requests byte-for-byte where the RFC fixes the
framing, and asserts the client's state transitions everywhere else.
A client that cannot be driven against a stub CA (hard-coded
directory URL, no test seam) is recorded as "untestable seam —
finding", which is a completed result, not a gap in this record.

## 2. Replay-Nonce rotation and badNonce recovery (§6.2, §6.5)

- [ ] Every POST carries the freshest `Replay-Nonce` the client has
      seen: the nonce from the most recent response (including error
      responses, which also carry a fresh nonce) replaces any older
      one; the initial nonce comes from a HEAD to the newNonce URL.
      The test scripts three consecutive POSTs and asserts each
      request's JWS `nonce` matches the nonce issued in the previous
      response, in order.
- [ ] On a `badNonce` problem response the client retries the same
      request exactly once with the fresh nonce carried by the error
      response — no more, no less: a second scripted `badNonce` ends
      the operation with an error surfaced to the caller. A client
      that loops, that retries with the same stale nonce, or that
      re-fetches newNonce instead of using the error's nonce fails.
- [ ] A response with no `Replay-Nonce` header leaves the client's
      current nonce unchanged and is not treated as an error by
      itself; the next POST's nonce is asserted to prove it.

## 3. POST-as-GET framing (§6.3)

- [ ] Every query operation (order status, authorization, challenge,
      certificate download, account lookup) is a POST whose JWS
      payload is the empty string — the test decodes the JWS of each
      scripted request and asserts `payload == ""`, the protected
      header carries `alg`, `nonce`, `url`, and exactly one of
      `jwk` / `kid` as the operation requires, and the signature
      verifies against the account key.
- [ ] The `url` protected header equals the actual request URL
      byte-for-byte on every request (a mismatch the stub CA rejects
      with `malformed`, and the client must surface, not retry).
- [ ] Content-Type is `application/jose+json` on every POST; a
      client that sends form encoding or plain JSON fails.

## 4. Challenge validation: http-01 and dns-01 (§8)

- [ ] http-01: the client provisions the key authorization at
      `/.well-known/acme-challenge/<token>` before notifying the CA,
      serves exactly `token.thumbprint` (no trailing newline
      tolerated unless the client's own HTTP layer adds none —
      the test fetches the resource the way the CA would), and
      removes it only after the authorization reaches a terminal
      state.
- [ ] dns-01: the client publishes the TXT record whose value is the
      base64url SHA-256 digest of the key authorization (never the
      key authorization itself), waits for propagation it can
      observe, and only then notifies the CA.
- [ ] State handling: the client polls the authorization, honouring
      `Retry-After` when present, until `valid`, `invalid`,
      `deactivated`, `expired`, or `revoked`; on `invalid` it
      surfaces the challenge `error` problem document verbatim to
      the caller and stops — retrying a failed challenge as if it
      were pending is a failure. Polling a `valid` order through
      finalization and certificate download completes the happy
      path for both challenge types.

## 5. ARI renewal-window polling (RFC 9444)

- [ ] Where the client supports ACME Renewal Information, it GETs
      (POST-as-GET) the `renewalInfo` resource for each held
      certificate, honours the response's `suggestedWindow`, and
      schedules renewal inside it — with the RFC's jitter applied
      so a fleet of clients does not renew in lockstep at window
      start.
- [ ] An `explanationURL`, when present, is recorded with the
      renewal decision; a `Retry-After` on the renewalInfo response
      bounds the polling interval (the test asserts no poll arrives
      earlier than the header allows).
- [ ] Absence of ARI (directory metadata without `renewalInfo`)
      falls back to the client's static renewal threshold, and the
      fallback is logged as such — never silently treated as an
      empty window.

## 6. Verdict recording

Each scenario records: client + version, scripted server responses,
observed requests (method, URL, decoded JWS headers, payload),
observed state transitions, pass/fail against the section's rule.
The suite is green only when §§2–5 pass in full; any failing
scenario is recorded here by name, and unattended issuance/renewal
with that client is a finding until it passes. Non-goals: testing
the CA itself, TLS-ALPN-01 (not used by this fleet's issuance
paths), and external account binding.
