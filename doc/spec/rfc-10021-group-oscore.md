# RFC 10021: Group Object Security for Constrained RESTful Environments (Group OSCORE)

- **Source:** [RFC 10021](https://www.rfc-editor.org/info/rfc10021/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Published:** November 2026
- **Authors:** M. Tiloca, G. Selander, F. Palombini, J. Preuss Mattsson, R. Hoglund
- **Foundations:** OSCORE (RFC 8613), CoAP (RFC 7252), CoAP Group Communication (RFC 10020), COSE (RFC 9052, RFC 9053), COSE Countersignatures (RFC 9338), CoAP Observe (RFC 7641), CoAP Echo Option (RFC 9175)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Architecture

Group OSCORE extends Object Security for Constrained RESTful Environments (OSCORE, RFC 8613) to provide end-to-end security for Constrained Application Protocol (CoAP) messages exchanged among members of an OSCORE group. It supports one-to-many multicast/group requests and corresponding unicast responses, as well as unicast requests and responses between two group members.

A trusted **Group Manager** manages group membership, distributes common keying material, allocates unique Sender IDs within a group, maintains group rekeying state, and prevents nonce reuse across group epochs.

## 2. Protection Modes

Group OSCORE defines two complementary protection modes signaled by the **Group Flag** (bit position 2 of the OSCORE Option flag byte):

### 2.1 Group Mode (`Group Flag = 1`)

- **Use case:** Multicast/group requests and responses (and optionally unicast exchanges requiring source authentication verifiable by any group member or external signature checker).
- **Construction:** Encrypt-then-sign.
  1. The CoAP plaintext is encrypted with the **Group Encryption Algorithm**:
     - Either an AEAD algorithm (e.g., `AES-CCM-16-64-128`), or
     - A non-AEAD stream/counter cipher (`A128CTR`, `A192CTR`, `A256CTR`) using a 12-byte nonce concatenated with a `0x00000000` 4-byte block counter IV and subject to a 64 GB encryption limit per key.
     - CBC-mode ciphers (`A128CBC`, `A192CBC`, `A256CBC`) **MUST NOT** be used.
  2. Source authentication is provided by a COSE `Countersignature0 version 2` (RFC 9338) computed over the ciphertext and bound AAD using the sender's private signature key.
  3. The raw signature is encrypted before appending to the OSCORE payload to preserve ciphertext indistinguishability against non-members:
     - `KEYSTREAM = HKDF(PIV, Signature Encryption Key, [id, id_context, type, L], L)`
     - `ENC_SIGNATURE = SIGNATURE XOR KEYSTREAM`
- **External Signature Checkers:** Section 7.5 and Section 12.3 permit authorized non-member signature checkers holding group public metadata and the `Signature Encryption Key` to verify signatures without decrypting application payloads.

### 2.2 Pairwise Mode (`Group Flag = 0`)

- **Use case:** Unicast requests and unicast responses between two group members where asymmetric signing overhead is unnecessary.
- **Construction:** Two-party symmetric AEAD using pairwise keys derived via static-static cofactor ECDH (`Pairwise Key Agreement Algorithm`, e.g., `ECDH-SS + HKDF-256` = COSE `-27` or `ECDH-SS + HKDF-512` = COSE `-28`).
- **Key Mapping:** Ed25519 and Ed448 signature keys may be mapped to Montgomery curves X25519 and X448 for pairwise ECDH, aborting if the Edwards y-coordinate equals `1` or `-1 mod p`. HashEdDSA **MUST NOT** be used, and RSA keys are incompatible with pairwise mode.
- **Pairwise Key Derivation:**
  - `Pairwise Sender Key = HKDF(Sender Key, Sender Auth Cred | Recipient Auth Cred | Shared Secret, info, L)`
  - Symmetric AEAD (such as `AES-CCM-16-64-128`) provides both confidentiality and mutual two-party authentication.

## 3. Security Context and AAD Binding

Group OSCORE extends the RFC 8613 Common Context with:

- `Authentication Credential Format`: format identifier for member credentials (CWT/CCS per RFC 8392, X.509 certificates, or C509 certificates).
- `Group Manager Authentication Credential`: credential identifying the Group Manager.
- `Group Encryption Algorithm`: AEAD or approved CTR cipher for group mode.
- `Signature Algorithm`: asymmetric signature algorithm for group-mode countersignatures.
- `Signature Encryption Key`: derived via HKDF using label `"SEKey"` to mask group-mode signatures.
- `Pairwise Key Agreement Algorithm`: static-static ECDH KDF algorithm for pairwise mode.

### 3.1 OSCORE Option Requirements

- `kid context` (Group Identifier, `Gid`) is **ALWAYS** present in Group OSCORE requests.
- `kid` (Sender ID, maximum length `L - 6` octets where `L` is the nonce length) is **ALWAYS** present in responses to group-mode requests.

### 3.2 External AAD Construction

The `external_aad` CBOR array binds all active cryptographic parameters, identities, and option bytes:

```text
external_aad = [
  oscore_version,
  [alg_aead, alg_group_enc, alg_signature, alg_pairwise_key_agreement],
  request_kid,
  request_piv,
  options,
  request_kid_context,
  OSCORE_option,
  sender_cred,
  gm_cred
]
```

- Binding `OSCORE_option` prevents cross-group injection and flag-manipulation attacks (Section 13.7).
- Binding `gm_cred` prevents group cloning attacks across distinct Group Managers (Section 13.8).

## 4. Replay Protection, Freshness, and Long Exchanges

- **Replay Window Recovery:** When a server's Replay Window for a sender is invalid or uninitialized (e.g., after reboot or first contact), the server challenges the client with a `4.01 Unauthorized` response containing the CoAP Echo Option (RFC 9175). When pairwise mode is enabled, the client MUST reply via unicast in pairwise mode with the echoed value to re-establish freshness.
- **Long Exchanges (Observe / Block-wise):** Servers track a per-server `Response Number` for notifications and preserve the original `request_kid` and `request_kid_context` across group rekeying events so ongoing observations remain cryptographically bound to the originating request.
- **Group Manager Epoch Hygiene:** The Group Manager maintains a monotonic `Key Generation Number`, tracks stale Sender IDs to prevent reuse under the same Master Secret, and records each member's `Birth Gid`, evicting elder members before `Gid` recycling occurs.

## 5. Mandatory-to-Implement Algorithms (Section 10)

| Component                        | Mandatory-to-Implement Algorithm(s)           |
| -------------------------------- | --------------------------------------------- |
| Key Derivation (HKDF)            | HKDF SHA-256                                  |
| Group Mode Encryption (AEAD)     | `AES-CCM-16-64-128`                           |
| Group Mode Encryption (Non-AEAD) | `A128CTR`                                     |
| Group Mode Signature             | Ed25519 and/or ECDSA P-256                    |
| Pairwise Mode AEAD               | `AES-CCM-16-64-128`                           |
| Pairwise Key Agreement           | `ECDH-SS + HKDF-256` with X25519 and/or P-256 |

## 6. IANA Registrations (Section 14)

- **OSCORE Flag Bits Registry:** Bit position `2` registered as `Group Flag`.
- **CoRE Target Attributes Registry:** Attribute `gosc` registered with no value; any resource advertising `gosc` **MUST** also include the `osc` target attribute.

## 7. Implementation Checklist

1. Validate `Group Flag` (bit 2) before selecting group-mode vs. pairwise-mode decode pipelines.
2. Enforce strict `external_aad` encoding including `OSCORE_option`, `sender_cred`, and `gm_cred`.
3. Reject CBC-mode ciphers (`A128CBC`/`A192CBC`/`A256CBC`) and HashEdDSA in group security contexts.
4. Enforce the 64 GB per-key limit and `0x00000000` IV suffix when using `A128CTR`/`A192CTR`/`A256CTR`.
5. Implement RFC 9175 Echo Option `4.01` replay-window synchronization and preserve original `request_kid`/`request_kid_context` on long exchanges.
