# RFC 9576: The Privacy Pass Architecture

- **Batch**: `21513-b252` (`Track B`, cells `B334`-`B336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**:
  - A. Davidson, J. Iyengar, C. A. Wood, "The Privacy Pass Architecture", RFC 9576 (Informational, June 2024): https://www.rfc-editor.org/info/rfc9576/

## 1. Four Architectural Roles & Information Flow

RFC 9576 defines the trust model, entities, and privacy boundaries underlying the Privacy Pass ecosystem (complementing the HTTP wire scheme in RFC 9577 and issuance protocols in RFC 9578):

1. **Client**: User agent requesting access to an Origin and obtaining anonymous authorization tokens.
2. **Origin**: Resource server that chooses trusted Issuers, constructs a **token challenge** bound to its redemption context, and validates presented tokens (checking issuer authenticity and non-reuse for the challenge).
3. **Attester**: Entity that evaluates Client properties (such as device attestation or anti-abuse checks) during an attestation context before authorizing token issuance.
4. **Issuer**: Cryptographic signer that mints tokens for attested Clients via a blind/oblivious issuance protocol without learning which Origin or challenge the token will be redeemed against.

Splitting the **Attester** and **Issuer** into separate parties (rather than a joint Attester-Issuer) prevents any single entity from observing both the Client's identity/attestation attributes and the Issuer's signing metadata.

## 2. Four Unlinkability Privacy Goals

Privacy Pass frames privacy in terms of **anonymity sets** across redemption, issuance, and attestation contexts:

| Privacy Goal                         | Property Guaranteed                                                                                                                                                          |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Origin-Client unlinkability**      | Given two redemption contexts, the Origin cannot tell whether they belong to the same Client or two distinct Clients within the redemption anonymity set.                    |
| **Issuer-Client unlinkability**      | Given two issuance contexts, the Issuer cannot distinguish whether they came from the same Client within the issuance anonymity set.                                         |
| **Attester-Origin unlinkability**    | Given two attestation contexts, the Attester cannot determine whether they correspond to the same Origin or different Origins within the attestation anonymity set.          |
| **Redemption context unlinkability** | Even if the Origin, Issuer, and Attester collude, they cannot correlate a specific redemption context back to the issuance and attestation contexts that produced the token. |

## 3. Mandatory Cryptographic Properties of Issuance Protocols

RFC 9576 requires every Privacy Pass issuance protocol to satisfy three formal security properties:

- **Unconditional input privacy (blindness)**: The issuance protocol MUST NOT leak the Client's private input (including challenge and nonce) to the Attester or Issuer, regardless of computational hardness assumptions.
- **One-more forgery security**: Neither malicious Clients nor a malicious Attester acting as a Client can forge extra valid tokens offline without interacting directly with the Issuer.
- **Concurrent security**: Issuance MUST remain secure when executed concurrently across arbitrarily many Clients, Attesters, and Issuers.

## 4. Trust Failure & Blast Radius

If an Attester is compromised, Origins can no longer trust the Issuer that relies on that Attester until the attestation procedure is remediated. Notably, tokens issued by that Issuer to Clients verified by _other_ uncompromised Attesters may also lose Origin trust if Origins cannot distinguish which Attester vouched for a given Issuer key -- making strict key scoping per Attester-Issuer trust boundary essential in production deployments.
